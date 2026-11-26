//! MIDI output adapter using midir for Computharp.
//! Implements the MidiPort trait for sending MIDI note on/off, pressure, modulation, etc.

use computharp_core::midi::MidiPort;
use midir::{MidiOutput, MidiOutputConnection, MidiOutputPort};

/// MIDI output using the midir crate.
/// Implements the `MidiPort` trait from `computharp-core`.
///
/// Note: midir's `MidiOutput::connect(self, ...)` consumes the `MidiOutput`,
/// so we create a fresh `MidiOutput` each time we (re)connect to a port.
pub struct MidirPort {
    connection: Option<MidiOutputConnection>,
    ports: Vec<(MidiOutputPort, String)>,
    current_port_name: Option<String>,
    channel: u8,
}

impl MidirPort {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let mut this = Self {
            connection: None,
            ports: Vec::new(),
            current_port_name: None,
            channel: 1,
        };
        this.refresh_ports()?;
        Ok(this)
    }

    pub fn with_port_name(name: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let mut this = Self::new()?;
        if !this.set_output_device_by_name(name) {
            return Err(format!("Could not connect to MIDI output {name}").into());
        }
        Ok(this)
    }

    fn note_status(&self) -> u8 {
        0x90 | (self.channel - 1)
    }

    fn cc_status(&self) -> u8 {
        0xB0 | (self.channel - 1)
    }

    fn send(&mut self, message: &[u8]) {
        match &mut self.connection {
            Some(connection) => {
                if let Err(error) = connection.send(message) {
                    eprintln!("MIDI send failed: {error}");
                }
            }
            None => eprintln!("Cannot send MIDI message: no output is connected"),
        }
    }

    /// Enumerate available MIDI output ports and cache their names.
    fn enumerate_ports() -> Result<Vec<(MidiOutputPort, String)>, Box<dyn std::error::Error>> {
        let midi_output = MidiOutput::new("Computharp")?;
        midi_output.ports().into_iter()
            .map(|port| midi_output.port_name(&port).map(|name| (port, name)))
            .collect::<Result<_, _>>()
            .map_err(Into::into)
    }

    /// Connect to the port at the given index.
    fn connect_port(&mut self, index: usize) -> Result<(), Box<dyn std::error::Error>> {
        let midi_output = MidiOutput::new("Computharp")?;
        let (port, name) = self.ports.get(index).ok_or("Port index out of range")?;
        let conn = midi_output.connect(port, "Computharp")?;
        self.connection = Some(conn);
        self.current_port_name = Some(name.clone());
        Ok(())
    }
}

impl MidiPort for MidirPort {
    fn note_on(&mut self, note: u8, velocity: u8) {
        let status = self.note_status();
        self.send(&[status, note, velocity]);
    }

    fn note_off(&mut self, note: u8) {
        let status = self.note_status();
        self.send(&[status, note, 0]);
    }

    fn set_pressure(&mut self, pressure: u8) {
        self.send(&[0xD0 | (self.channel - 1), pressure]);
    }

    fn set_modulation(&mut self, modulation: u8) {
        let status = self.cc_status();
        self.send(&[status, 1, modulation]);
    }

    fn set_pitch_bend(&mut self, value: i16) {
        let bent = ((value as i32 + 8192) as u16).clamp(0, 16383);
        let lsb = (bent & 0x7F) as u8;
        let msb = ((bent >> 7) & 0x7F) as u8;
        self.send(&[0xE0 | (self.channel - 1), lsb, msb]);
    }

    fn set_pitch_no_bend(&mut self) {
        self.set_pitch_bend(0);
    }

    fn send_message(&mut self, byte1: u8, byte2: u8, byte3: u8) {
        self.send(&[byte1, byte2, byte3]);
    }

    fn set_expression(&mut self, expression: u8) {
        let status = self.cc_status();
        self.send(&[status, 11, expression]);
    }

    fn get_interfaces(&self) -> Vec<String> {
        self.ports.iter().map(|(_, name)| name.clone()).collect()
    }

    fn refresh_interfaces(&mut self) -> Result<(), String> {
        self.refresh_ports().map_err(|error| error.to_string())
    }

    fn get_current_device_name(&self) -> Option<String> {
        self.current_port_name.clone()
    }

    fn set_output_device(&mut self, index: usize) -> bool {
        if index >= self.ports.len() {
            eprintln!("MIDI output index {index} is out of range");
            return false;
        }
        match self.connect_port(index) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("Could not connect to MIDI output '{}': {error}", self.ports[index].1);
                false
            }
        }
    }
}

impl MidirPort {
    pub fn port_count(&self) -> usize {
        self.ports.len()
    }

    pub fn refresh_ports(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.ports = Self::enumerate_ports()?;
        Ok(())
    }

    pub fn set_output_device_by_name(&mut self, name: &str) -> bool {
        if let Some(index) = self.ports.iter().position(|(_, port_name)| port_name == name) {
            self.set_output_device(index)
        } else {
            eprintln!("MIDI output '{name}' was not found");
            false
        }
    }

    pub fn all_notes_off(&mut self) {
        let status = self.note_status();
        if let Some(conn) = &mut self.connection {
            for note in 0..128 {
                let _ = conn.send(&[status, note, 0]);
            }
        }
    }
}

impl Drop for MidirPort {
    fn drop(&mut self) {
        self.connection = None;
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use midir::os::unix::{VirtualInput, VirtualOutput};
    use midir::MidiInput;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    #[ignore = "requires an ALSA sequencer"]
    fn cycles_connectable_ports_and_keeps_stable_destinations() {
        let prefix = format!("Computharp-test-{}", std::process::id());
        let (sender, receiver) = mpsc::channel();
        let sender_a = sender.clone();
        let _input_a = MidiInput::new(&format!("{prefix}-a")).unwrap()
            .create_virtual("input", move |_, message, _| {
                sender_a.send((0, message.to_vec())).unwrap();
            }, ()).unwrap();
        let _input_b = MidiInput::new(&format!("{prefix}-b")).unwrap()
            .create_virtual("input", move |_, message, _| {
                sender.send((1, message.to_vec())).unwrap();
            }, ()).unwrap();
        let _source = MidiOutput::new(&format!("{prefix}-source")).unwrap()
            .create_virtual("output").unwrap();

        let mut midi = MidirPort::new().unwrap();
        let names = midi.get_interfaces();
        assert!(!names.iter().any(|name| name.contains(&format!("{prefix}-source"))));
        let a = names.iter().position(|name| name.contains(&format!("{prefix}-a:"))).unwrap();
        let b = names.iter().position(|name| name.contains(&format!("{prefix}-b:"))).unwrap();

        let _extra = MidiInput::new(&format!("{prefix}-extra")).unwrap()
            .create_virtual("input", |_, _, _| {}, ()).unwrap();
        assert!(midi.set_output_device(a));
        midi.note_on(60, 127);
        assert_eq!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(), (0, vec![0x90, 60, 127]));
        assert!(midi.set_output_device(b));
        midi.note_on(61, 127);
        assert_eq!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(), (1, vec![0x90, 61, 127]));

        midi.refresh_interfaces().unwrap();
        assert_eq!(midi.get_current_device_name().as_deref(), Some(names[b].as_str()));
        assert!(midi.get_interfaces().iter().any(|name| name.contains(&format!("{prefix}-extra:"))));
    }
}
