use alsa::seq::{Addr, ClientIter, MidiEvent, PortCap, PortIter, PortType};
use alsa::{Direction, Seq};

pub fn resolve_destination<T: Copy>(ports: &[(T, String)], name: Option<&str>) -> Result<Option<T>, String> {
    let Some(name) = name else { return Ok(None); };
    let mut matches = ports.iter().filter(|(_, candidate)| candidate == name);
    let address = matches.next().ok_or_else(|| format!("MIDI output '{name}' was not found"))?.0;
    if matches.next().is_some() { return Err(format!("MIDI output name '{name}' is ambiguous")); }
    Ok(Some(address))
}

pub fn numpad_source(player: usize, dedicated: bool) -> Result<usize, &'static str> {
    if player >= 2 { return Err("Invalid numpad player"); }
    Ok(if dedicated { player + 2 } else { player })
}

pub struct AlsaOutput {
    seq: Seq,
    ports: [i32; 2],
    keypad_ports: [Option<i32>; 2],
    drum_ports: [i32; 2],
    destination: Option<Addr>,
}

#[cfg(test)]
mod tests {
    use super::{numpad_source, resolve_destination};

    #[test]
    fn resolves_only_unique_existing_destinations() {
        let ports = [(1, "synth".into()), (2, "duplicate".into()), (3, "duplicate".into())];
        assert_eq!(resolve_destination(&ports, None), Ok(None));
        assert_eq!(resolve_destination(&ports, Some("synth")), Ok(Some(1)));
        assert!(resolve_destination(&ports, Some("missing")).is_err());
        assert!(resolve_destination(&ports, Some("duplicate")).is_err());
    }

    #[test]
    fn numpad_sources_are_independent_when_selected() {
        assert_eq!(numpad_source(0, false), Ok(0));
        assert_eq!(numpad_source(1, false), Ok(1));
        assert!(numpad_source(2, false).is_err());
        assert_eq!(numpad_source(0, true), Ok(2));
        assert_eq!(numpad_source(1, true), Ok(3));
        assert!(numpad_source(2, true).is_err());
    }
}

impl AlsaOutput {
    #[cfg(test)]
    pub fn client_id(&self) -> i32 { self.seq.client_id().unwrap() }

    pub fn new() -> Result<Self, String> {
        let seq = Seq::open(None, Some(Direction::Playback), false).map_err(|e| e.to_string())?;
        seq.set_client_name(c"Computharp").map_err(|e| e.to_string())?;
        let create = |name| seq.create_simple_port(
            name, PortCap::READ | PortCap::SUBS_READ,
            PortType::MIDI_GENERIC | PortType::APPLICATION,
        ).map_err(|e| e.to_string());
        let ports = [create(c"KB1")?, create(c"KB2")?];
        let drum_ports = [create(c"Drums KB1")?, create(c"Drums KB2")?];
        Ok(Self { seq, ports, keypad_ports: [None, None], drum_ports, destination: None })
    }

    pub fn configure_keypad(&mut self, player: usize, enabled: bool) -> Result<(), String> {
        let current = *self.keypad_ports.get(player).ok_or("Invalid numpad player")?;
        match (current, enabled) {
            (None, true) => {
                let name = if player == 0 { c"KB1 keypad" } else { c"KB2 keypad" };
                let port = self.seq.create_simple_port(name, PortCap::READ | PortCap::SUBS_READ,
                    PortType::MIDI_GENERIC | PortType::APPLICATION)
                    .map_err(|error| format!("Could not create keypad MIDI output: {error}"))?;
                self.keypad_ports[player] = Some(port);
            }
            (Some(port), false) => {
                self.seq.delete_port(port).map_err(|error| format!("Could not remove keypad MIDI output: {error}"))?;
                self.keypad_ports[player] = None;
            }
            _ => {}
        }
        Ok(())
    }

    pub fn destinations(&self) -> Result<Vec<(Addr, String)>, String> {
        let mut result = Vec::new();
        for client in ClientIter::new(&self.seq) {
            for port in PortIter::new(&self.seq, client.get_client()) {
                if port.get_capability().contains(PortCap::WRITE | PortCap::SUBS_WRITE)
                    && port.get_type().intersects(PortType::MIDI_GENERIC | PortType::SYNTH | PortType::APPLICATION)
                {
                    let addr = port.addr();
                    let name = format!("{}:{} {}:{}",
                        client.get_name().map_err(|e| e.to_string())?,
                        port.get_name().map_err(|e| e.to_string())?, addr.client, addr.port);
                    result.push((addr, name));
                }
            }
        }
        Ok(result)
    }

    pub fn set_destination(&mut self, destination: Option<Addr>) -> Result<(), String> {
        if let Some(addr) = destination {
            let port = self.seq.get_any_port_info(addr).map_err(|e| e.to_string())?;
            if !port.get_capability().contains(PortCap::WRITE | PortCap::SUBS_WRITE) {
                return Err("MIDI destination is no longer writable".into());
            }
        }
        self.destination = destination;
        Ok(())
    }

    pub fn send(&mut self, player: usize, message: &[u8]) -> Result<(), String> {
        let port = match player {
            0..=1 => self.ports[player],
            2..=3 => self.keypad_ports[player - 2].ok_or("Keypad MIDI output is not enabled")?,
            4..=5 => self.drum_ports[player - 4],
            _ => return Err("Invalid MIDI output source".into()),
        };
        let mut encoder = MidiEvent::new(32).map_err(|e| e.to_string())?;
        encoder.enable_running_status(false);
        let (consumed, event) = encoder.encode(message).map_err(|e| e.to_string())?;
        let mut event = event.ok_or("Incomplete MIDI message")?;
        if consumed != message.len() { return Err("Expected one MIDI message".into()); }
        event.set_source(port);
        event.set_subs();
        event.set_direct();
        self.seq.event_output_direct(&mut event).map_err(|e| e.to_string())?;
        if let Some(destination) = self.destination.filter(|_| player < 2) {
            event.set_dest(destination);
            self.seq.event_output_direct(&mut event).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
