//! MIDI input and output adapters using midir for Computharp.
//! Implements the MidiPort trait for sending MIDI note on/off, pressure, modulation, etc.

use computharp_core::midi::{MidiOutputSelections, MidiPort};
use computharp_core::view_model::ControlSource;
use midir::{MidiOutput, MidiOutputConnection};
#[cfg(not(target_os = "linux"))]
use midir::MidiOutputPort;
#[cfg(not(target_os = "linux"))]
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;
#[cfg(not(target_os = "linux"))]
use std::time::Instant;

#[cfg(target_os = "linux")]
mod alsa_input;
#[cfg(target_os = "linux")]
mod alsa_output;
#[cfg(target_os = "linux")]
pub use alsa_input::AlsaInput as MidirInput;
#[cfg(target_os = "linux")]
pub use alsa_input::AlsaClockInput as MidirClockInput;

#[cfg(target_os = "linux")]
const SHARED_VIRTUAL_NAME: &str = "Computharp: MIDI output";

#[cfg(any(test, not(target_os = "linux")))]
fn validate_player_selections(enabled: bool, players: &Option<[String; 2]>) -> Result<(), String> {
    if enabled && players.is_none() {
        return Err("Cannot remove active multiplayer MIDI destinations; disable multiplayer before restoring this snapshot".into());
    }
    if let Some(players) = players {
        if players[0] == players[1] {
            return Err("Multiplayer MIDI destinations must be different".into());
        }
    }
    Ok(())
}

pub struct MidiInputEvent {
    message: [u8; 3],
    len: usize,
    pub at: Duration,
}

impl MidiInputEvent {
    fn from_message(message: &[u8], at: Duration) -> Option<Self> {
        if message.is_empty() {
            return None;
        }
        let len = message.len().min(3);
        let mut preview = [0; 3];
        preview[..len].copy_from_slice(&message[..len]);
        Some(Self { message: preview, len, at })
    }

    pub fn message(&self) -> &[u8] {
        &self.message[..self.len]
    }
}

#[cfg(not(target_os = "linux"))]
pub struct MidirInput {
    _connection: midir::MidiInputConnection<()>,
    receiver: Receiver<MidiInputEvent>,
}

#[cfg(not(target_os = "linux"))]
pub struct MidirClockInput {
    _connection: midir::MidiInputConnection<()>,
    errors: Receiver<String>,
}

#[cfg(not(target_os = "linux"))]
impl MidirClockInput {
    pub fn open(source_name: Option<&str>, sink: computharp_core::ClockInput) -> Result<Self, String> {
        let name = source_name.ok_or("Select a MIDI Clock input")?;
        let mut input = midir::MidiInput::new("Computharp MIDI Clock").map_err(|error| error.to_string())?;
        input.ignore(midir::Ignore::None);
        let port = input.ports().into_iter()
            .find(|port| input.port_name(port).is_ok_and(|candidate| candidate == name))
            .ok_or_else(|| format!("MIDI Clock input '{name}' was not found"))?;
        let (sender, errors) = mpsc::channel();
        let connection = input.connect(&port, "Computharp MIDI Clock input", move |_, message, _| {
            if matches!(message.first(), Some(0xF8 | 0xFA | 0xFB | 0xFC | 0xF2)) {
                if let Err(error) = sink.midi(message, Instant::now()) {
                    if let Err(delivery_error) = sender.send(error) {
                        eprintln!("MIDI clock error delivery: {delivery_error}");
                    }
                }
            }
        }, ()).map_err(|error| error.to_string())?;
        Ok(Self { _connection: connection, errors })
    }

    pub fn poll_error(&mut self) -> Option<String> { self.errors.try_recv().ok() }
}

#[cfg(not(target_os = "linux"))]
impl MidirInput {
    pub fn port_names() -> Result<Vec<String>, String> {
        let input = midir::MidiInput::new("Computharp input").map_err(|error| error.to_string())?;
        input.ports().iter()
            .map(|port| input.port_name(port).map_err(|error| error.to_string()))
            .collect()
    }

    pub fn connect(name: &str, clock: Instant) -> Result<Self, String> {
        let mut input = midir::MidiInput::new("Computharp input").map_err(|error| error.to_string())?;
        input.ignore(midir::Ignore::None);
        let mut selected = None;
        for port in input.ports() {
            if input.port_name(&port).map_err(|error| error.to_string())? == name {
                selected = Some(port);
                break;
            }
        }
        let port = selected.ok_or_else(|| format!("MIDI input '{name}' was not found"))?;
        let (sender, receiver) = mpsc::channel();
        let connection = input.connect(&port, "Computharp PMP input", move |_, message, _| {
            Self::forward_message(&sender, clock, message);
        }, ()).map_err(|error| error.to_string())?;
        Ok(Self { _connection: connection, receiver })
    }

    fn forward_message(sender: &mpsc::Sender<MidiInputEvent>, clock: Instant, message: &[u8]) {
        if let Some(event) = MidiInputEvent::from_message(message, clock.elapsed()) {
            if let Err(error) = sender.send(event) {
                eprintln!("MIDI input delivery failed: {error}");
            }
        }
    }

    pub fn poll_events(&mut self) -> Result<Vec<MidiInputEvent>, String> {
        let mut events = Vec::new();
        loop {
            match self.receiver.try_recv() {
                Ok(event) => events.push(event),
                Err(TryRecvError::Empty) => return Ok(events),
                Err(TryRecvError::Disconnected) => return Err("MIDI input disconnected".into()),
            }
        }
    }
}

/// MIDI output using the midir crate.
/// Implements the `MidiPort` trait from `computharp-core`.
///
/// Note: midir's `MidiOutput::connect(self, ...)` consumes the `MidiOutput`,
/// so we create a fresh `MidiOutput` each time we (re)connect to a port.
pub struct MidirPort {
    #[cfg(target_os = "linux")]
    output: alsa_output::AlsaOutput,
    #[cfg(not(target_os = "linux"))]
    connection: Option<MidiOutputConnection>,
    #[cfg(not(target_os = "linux"))]
    ports: Vec<(MidiOutputPort, String)>,
    #[cfg(target_os = "linux")]
    ports: Vec<(alsa::seq::Addr, String)>,
    current_port_name: Option<String>,
    channel: u8,
    source: ControlSource,
    #[cfg(not(target_os = "linux"))]
    player_connections: Option<[MidiOutputConnection; 2]>,
    #[cfg(not(target_os = "linux"))]
    player_names: [Option<String>; 2],
    multiplayer_output_enabled: bool,
    #[cfg(not(target_os = "linux"))]
    numpad_connections: [Option<MidiOutputConnection>; 2],
    #[cfg(not(target_os = "linux"))]
    numpad_names: [Option<String>; 2],
    #[cfg(not(target_os = "linux"))]
    drum_connections: [Option<MidiOutputConnection>; 2],
    #[cfg(not(target_os = "linux"))]
    drum_names: [Option<String>; 2],
}

/// Dedicated virtual clock output on Linux, or a separately selected output on Windows.
pub struct MidirClockOutput(MidiOutputConnection);

impl MidirClockOutput {
    pub fn open(destination: Option<&str>) -> Result<Self, String> {
        let output = MidiOutput::new("Computharp Clock").map_err(|error| error.to_string())?;
        #[cfg(target_os = "linux")]
        {
            use midir::os::unix::VirtualOutput;
            let _ = destination;
            output.create_virtual("MIDI Clock").map(Self).map_err(|error| error.to_string())
        }
        #[cfg(not(target_os = "linux"))]
        {
            let name = destination.ok_or("Select a MIDI output before enabling clock output")?;
            let mut matching = Vec::new();
            for port in output.ports() {
                if output.port_name(&port).map_err(|error| error.to_string())? == name {
                    matching.push(port);
                }
            }
            if matching.len() != 1 { return Err(format!("MIDI clock output '{name}' is missing or ambiguous")); }
            output.connect(&matching[0], "Computharp Clock").map(Self).map_err(|error| error.to_string())
        }
    }

    pub fn send(&mut self, byte: u8) -> Result<(), String> {
        self.0.send(&[byte]).map_err(|error| error.to_string())
    }
}

impl MidirPort {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let mut this = Self {
            #[cfg(target_os = "linux")]
            output: alsa_output::AlsaOutput::new()?,
            #[cfg(not(target_os = "linux"))]
            connection: None,
            ports: Vec::new(),
            #[cfg(target_os = "linux")]
            current_port_name: Some(SHARED_VIRTUAL_NAME.into()),
            #[cfg(not(target_os = "linux"))]
            current_port_name: None,
            channel: 1,
            source: ControlSource::Touchpad,
            #[cfg(not(target_os = "linux"))]
            player_connections: None,
            #[cfg(not(target_os = "linux"))]
            player_names: [None, None],
            multiplayer_output_enabled: false,
            #[cfg(not(target_os = "linux"))]
            numpad_connections: [None, None],
            #[cfg(not(target_os = "linux"))]
            numpad_names: [None, None],
            #[cfg(not(target_os = "linux"))]
            drum_connections: [None, None],
            #[cfg(not(target_os = "linux"))]
            drum_names: [None, None],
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

    fn send_numpad_bytes(&mut self, player: usize, dedicated: bool, message: &[u8]) {
        #[cfg(target_os = "linux")]
        {
            match alsa_output::numpad_source(player, dedicated) {
                Ok(source) => if let Err(error) = self.output.send(source, message) {
                    eprintln!("Numpad MIDI send failed: {error}");
                },
                Err(error) => eprintln!("Cannot send MIDI: {error}"),
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            if !dedicated { self.send(message); return; }
            match self.numpad_connections.get_mut(player).and_then(Option::as_mut) {
                Some(connection) => if let Err(error) = connection.send(message) {
                    eprintln!("Numpad MIDI send failed: {error}");
                },
                None => eprintln!("Cannot send MIDI: numpad output is not connected"),
            }
        }
    }

    fn note_status(&self) -> u8 {
        0x90 | (self.channel - 1)
    }

    fn cc_status(&self) -> u8 {
        0xB0 | (self.channel - 1)
    }

    fn send(&mut self, message: &[u8]) {
        #[cfg(target_os = "linux")]
        if let Err(error) = self.output.send(self.source.index(), message) {
            eprintln!("MIDI send failed: {error}");
        }
        #[cfg(not(target_os = "linux"))]
        {
        let connection = if self.multiplayer_output_enabled {
            self.player_connections.as_mut().map(|players| &mut players[self.source.index()])
        } else {
            self.connection.as_mut()
        };
        match connection {
            Some(connection) => {
                if let Err(error) = connection.send(message) {
                    eprintln!("MIDI send failed: {error}");
                }
            }
            None => eprintln!("Cannot send MIDI message: no output is connected"),
        }
        }
    }

    /// Enumerate available MIDI output ports and cache their names.
    #[cfg(not(target_os = "linux"))]
    fn enumerate_ports() -> Result<Vec<(MidiOutputPort, String)>, Box<dyn std::error::Error>> {
        let midi_output = MidiOutput::new("Computharp")?;
        midi_output.ports().into_iter()
            .map(|port| midi_output.port_name(&port).map(|name| (port, name)))
            .collect::<Result<_, _>>()
            .map_err(Into::into)
    }

    /// Connect to the port at the given index.
    #[cfg(not(target_os = "linux"))]
    fn connect_port(&mut self, index: usize) -> Result<(), Box<dyn std::error::Error>> {
        let midi_output = MidiOutput::new("Computharp")?;
        let (port, name) = self.ports.get(index).ok_or("Port index out of range")?;
        let conn = midi_output.connect(port, "Computharp")?;
        self.connection = Some(conn);
        self.current_port_name = Some(name.clone());
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub fn connect_virtual_fallback(&mut self) -> Result<(), String> {
        self.output.set_destination(None)?;
        self.current_port_name = Some(SHARED_VIRTUAL_NAME.into());
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    fn create_player_outputs(&self) -> Result<([MidiOutputConnection; 2], [Option<String>; 2]), String> {
        let first = self.ports.iter().position(|(_, name)| Some(name) == self.current_port_name.as_ref())
            .ok_or("The current MIDI output is no longer available")?;
        let second = self.ports.iter().position(|(_, name)| {
            name != &self.ports[first].1 && !self.numpad_names.iter().flatten().any(|pad| pad == name)
                && !self.drum_names.iter().flatten().any(|drum| drum == name)
        }).ok_or("Multiplayer needs two MIDI destinations not used by a numpad; create loopback ports and refresh outputs")?;
        let connect = |index: usize| -> Result<MidiOutputConnection, String> {
            MidiOutput::new("Computharp").map_err(|error| error.to_string())?
                .connect(&self.ports[index].0, "Computharp").map_err(|error| error.to_string())
        };
        Ok(([connect(first)?, connect(second)?],
            [Some(self.ports[first].1.clone()), Some(self.ports[second].1.clone())]))
    }
}

impl MidiPort for MidirPort {
    fn drum_output_choices(&self) -> Vec<String> {
        #[cfg(target_os = "linux")]
        { vec!["Drums virtual output".into()] }
        #[cfg(not(target_os = "linux"))]
        { self.ports.iter().map(|(_, name)| name.clone()).collect() }
    }

    fn configure_drum_output(&mut self, player: usize, destination: Option<&str>) -> Result<(), String> {
        if player >= 2 { return Err("Invalid drum player".into()); }
        #[cfg(target_os = "linux")]
        {
            if destination.is_none() || destination == Some("Drums virtual output") { Ok(()) }
            else { Err("Linux drum outputs are fixed virtual ports".into()) }
        }
        #[cfg(not(target_os = "linux"))]
        {
            if self.drum_names[player].as_deref() == destination { return Ok(()); }
            let Some(name) = destination else {
                self.drum_connections[player] = None;
                self.drum_names[player] = None;
                return Ok(());
            };
            if self.current_port_name.as_deref() == Some(name)
                || self.player_names.iter().flatten().any(|other| other == name)
                || self.numpad_names.iter().flatten().any(|other| other == name)
                || self.drum_names[1 - player].as_deref() == Some(name)
            {
                return Err("Choose a MIDI port not used by another output".into());
            }
            let ports = Self::enumerate_ports().map_err(|error| error.to_string())?;
            let mut matching = ports.iter().filter(|(_, candidate)| candidate == name);
            let (port, _) = matching.next().ok_or_else(|| format!("MIDI output '{name}' was not found"))?;
            if matching.next().is_some() { return Err(format!("MIDI output name '{name}' is ambiguous")); }
            let connection = MidiOutput::new("Computharp Drums").map_err(|error| error.to_string())?
                .connect(port, "Computharp Drums")
                .map_err(|error| format!("Could not connect drum MIDI output '{name}': {error}"))?;
            self.drum_connections[player] = Some(connection);
            self.drum_names[player] = Some(name.into());
            Ok(())
        }
    }

    fn send_drum_message(&mut self, player: usize, message: [u8; 3]) -> Result<(), String> {
        if player >= 2 { return Err("Invalid drum player".into()); }
        #[cfg(target_os = "linux")]
        { self.output.send(player + 4, &message) }
        #[cfg(not(target_os = "linux"))]
        {
            self.drum_connections[player].as_mut().ok_or("Drum MIDI output is not connected")?
                .send(&message).map_err(|error| format!("Drum MIDI send failed: {error}"))
        }
    }

    fn numpad_output_choices(&self) -> Vec<String> {
        #[cfg(target_os = "linux")]
        { vec![computharp_core::midi::NUMPAD_LINUX_OUTPUT.into()] }
        #[cfg(not(target_os = "linux"))]
        { self.ports.iter().map(|(_, name)| name.clone()).collect() }
    }

    fn configure_numpad_output(&mut self, player: usize, destination: Option<&str>) -> Result<(), String> {
        if player >= 2 { return Err("Invalid numpad player".into()); }
        #[cfg(target_os = "linux")]
        {
            match destination {
                None => self.output.configure_keypad(player, false),
                Some(computharp_core::midi::NUMPAD_LINUX_OUTPUT) => self.output.configure_keypad(player, true),
                Some(name) => Err(format!("Unsupported Linux keypad MIDI output '{name}'")),
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
        if self.numpad_names[player].as_deref() == destination { return Ok(()); }
        let Some(destination) = destination else {
            self.numpad_connections[player] = None;
            self.numpad_names[player] = None;
            return Ok(());
        };
        let connection = {
            if self.current_port_name.as_deref() == Some(destination)
                || self.player_names.iter().any(|name| name.as_deref() == Some(destination))
                || self.numpad_names[1 - player].as_deref() == Some(destination)
                || self.drum_names.iter().any(|name| name.as_deref() == Some(destination))
            {
                return Err("Choose a MIDI port not used by a keyboard or the other numpad; use Keyboard to share its output".into());
            }
            let ports = Self::enumerate_ports().map_err(|error| error.to_string())?;
            let mut matching = ports.iter().filter(|(_, name)| name == destination);
            let (port, _) = matching.next().ok_or_else(|| format!("MIDI output '{destination}' was not found"))?;
            if matching.next().is_some() { return Err(format!("MIDI output name '{destination}' is ambiguous")); }
            MidiOutput::new("Computharp keypad").map_err(|error| error.to_string())?
                .connect(port, "Computharp keypad")
                .map_err(|error| format!("Could not connect numpad MIDI output '{destination}': {error}"))?
        };
        self.numpad_connections[player] = Some(connection);
        self.numpad_names[player] = Some(destination.into());
        Ok(())
        }
    }

    fn send_numpad_message(&mut self, player: usize, dedicated: bool, message: [u8; 3]) {
        self.send_numpad_bytes(player, dedicated, &message);
    }

    fn numpad_program_change(&mut self, player: usize, dedicated: bool, channel: u8, program: u8) {
        self.send_numpad_bytes(player, dedicated, &[0xC0 | (channel - 1), program]);
    }

    fn set_control_source(&mut self, source: ControlSource) { self.source = source; }

    fn separate_control_outputs(&self) -> bool {
        cfg!(target_os = "linux") || self.multiplayer_output_enabled
    }

    fn set_multiplayer_outputs(&mut self, enabled: bool) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        {
            self.multiplayer_output_enabled = enabled;
            return Ok(());
        }
        #[cfg(not(target_os = "linux"))]
        {
        if enabled == self.multiplayer_output_enabled { return Ok(()); }
        if enabled && self.player_connections.is_none() {
            self.refresh_ports().map_err(|error| error.to_string())?;
            let (connections, names) = self.create_player_outputs()?;
            if names.iter().flatten().any(|name| self.numpad_names.iter().flatten().any(|pad| pad == name)) {
                return Err("A multiplayer output is already used by a numpad".into());
            }
            self.player_connections = Some(connections);
            self.player_names = names;
        }
        self.multiplayer_output_enabled = enabled;
        Ok(())
        }
    }
    fn set_output_channel(&mut self, channel: u8) -> Result<(), String> {
        if !(1..=16).contains(&channel) {
            return Err("MIDI output channel must be between 1 and 16".into());
        }
        self.channel = channel;
        Ok(())
    }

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

    fn set_control_change(&mut self, controller: u8, value: u8) {
        self.send(&[self.cc_status(), controller, value]);
    }

    fn set_pitch_bend(&mut self, value: i16) {
        let bent = (i32::from(value) + 8192).clamp(0, 16383) as u16;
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
        self.get_device_name_for_source(self.source)
    }

    fn get_device_name_for_source(&self, source: ControlSource) -> Option<String> {
        #[cfg(target_os = "linux")]
        {
            if self.current_port_name.as_deref() == Some(SHARED_VIRTUAL_NAME) {
                Some(format!("Computharp:KB{}", source.index() + 1))
            } else {
                self.current_port_name.clone()
            }
        }
        #[cfg(not(target_os = "linux"))]
        if self.multiplayer_output_enabled { self.player_names[source.index()].clone() }
        else { self.current_port_name.clone() }
    }

    fn output_selections(&self) -> Result<MidiOutputSelections, String> {
        #[cfg(target_os = "linux")]
        let players = None;
        #[cfg(not(target_os = "linux"))]
        let players = match (&self.player_names[0], &self.player_names[1]) {
            (Some(first), Some(second)) => Some([first.clone(), second.clone()]),
            (None, None) => None,
            _ => return Err("Incomplete multiplayer MIDI destinations".into()),
        };
        Ok(MidiOutputSelections { shared: self.current_port_name.clone(), players })
    }

    fn restore_output_selections(&mut self, selections: &MidiOutputSelections) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        {
            if selections.players.is_some() {
                return Err("Linux player outputs are fixed virtual sources; use a MIDI patchbay".into());
            }
            if selections.shared.as_deref() == Some(SHARED_VIRTUAL_NAME) {
                return self.connect_virtual_fallback();
            }
            let ports = self.output.destinations()?;
            let destination = alsa_output::resolve_destination(&ports, selections.shared.as_deref())?;
            self.output.set_destination(destination)?;
            self.current_port_name = selections.shared.clone();
            self.ports = ports;
            return Ok(());
        }
        #[cfg(not(target_os = "linux"))]
        {
        #[cfg(not(target_os = "linux"))]
        if selections.shared.iter().chain(selections.players.iter().flatten())
            .any(|name| self.numpad_names.iter().flatten().chain(self.drum_names.iter().flatten())
                .any(|other| other == name))
        {
            return Err("A keyboard output is already used by a numpad or drums".into());
        }
        #[cfg(not(target_os = "linux"))]
        validate_player_selections(self.multiplayer_output_enabled, &selections.players)?;

        let shared_changed = self.current_port_name != selections.shared;
        #[cfg(not(target_os = "linux"))]
        let swap = selections.players.as_ref().is_some_and(|players| {
            self.player_connections.is_some()
                && self.player_names[0].as_ref() == Some(&players[1])
                && self.player_names[1].as_ref() == Some(&players[0])
        });
        #[cfg(not(target_os = "linux"))]
        let player_changed = selections.players.as_ref().map(|players| [
            !swap && self.player_names[0].as_ref() != Some(&players[0]),
            !swap && self.player_names[1].as_ref() != Some(&players[1]),
        ]).unwrap_or([false; 2]);

        // Resolve against one fresh enumeration, and keep old connections until every
        // replacement has connected successfully.
        let ports = Self::enumerate_ports().map_err(|error| error.to_string())?;
        let connect = |name: &str| -> Result<MidiOutputConnection, String> {
            let mut matches = ports.iter().filter(|(_, port_name)| port_name == name);
            let (port, _) = matches.next().ok_or_else(|| format!("MIDI output '{name}' was not found"))?;
            if matches.next().is_some() {
                return Err(format!("MIDI output name '{name}' is ambiguous"));
            }
            MidiOutput::new("Computharp").map_err(|error| error.to_string())?
                .connect(port, "Computharp").map_err(|error| format!("Could not connect MIDI output '{name}': {error}"))
        };
        let shared = if shared_changed {
            selections.shared.as_deref().map(&connect).transpose()?
        } else { None };
        #[cfg(not(target_os = "linux"))]
        let mut replacements = [None, None];
        #[cfg(not(target_os = "linux"))]
        if let Some(players) = &selections.players {
            for index in 0..2 {
                if player_changed[index] { replacements[index] = Some(connect(&players[index])?); }
            }
        }

        if shared_changed {
            self.connection = shared;
            self.current_port_name = selections.shared.clone();
        }
        #[cfg(not(target_os = "linux"))]
        if let Some(names) = &selections.players {
            if swap {
                self.player_connections.as_mut().expect("swap requires connections").swap(0, 1);
            } else if let Some(players) = &mut self.player_connections {
                for index in 0..2 {
                    if let Some(connection) = replacements[index].take() { players[index] = connection; }
                }
            } else {
                self.player_connections = Some([
                    replacements[0].take().expect("first player was connected"),
                    replacements[1].take().expect("second player was connected"),
                ]);
            }
            self.player_names = [Some(names[0].clone()), Some(names[1].clone())];
        } else {
            self.player_connections = None;
            self.player_names = [None, None];
        }
        self.ports = ports;
        Ok(())
        }
    }

    fn set_output_device(&mut self, index: usize) -> bool {
        if index >= self.ports.len() {
            eprintln!("MIDI output index {index} is out of range");
            return false;
        }
        #[cfg(target_os = "linux")]
        {
            let (destination, name) = &self.ports[index];
            match self.output.set_destination(Some(*destination)) {
                Ok(()) => { self.current_port_name = Some(name.clone()); return true; }
                Err(error) => { eprintln!("Could not connect to MIDI output '{name}': {error}"); return false; }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
        #[cfg(not(target_os = "linux"))]
        if self.numpad_names.iter().flatten().chain(self.drum_names.iter().flatten())
            .any(|name| name == &self.ports[index].1)
        {
            eprintln!("MIDI output is already used by a numpad or drums");
            return false;
        }
        if self.multiplayer_output_enabled {
            #[cfg(target_os = "linux")]
            {
                eprintln!("Route the two Computharp virtual outputs in your MIDI patchbay");
                return false;
            }
            #[cfg(not(target_os = "linux"))]
            {
                let player = self.source.index();
                if self.player_names[1 - player].as_ref() == Some(&self.ports[index].1) {
                    if let Some(players) = &mut self.player_connections { players.swap(0, 1); }
                    self.player_names.swap(0, 1);
                    return true;
                }
                let result = MidiOutput::new("Computharp")
                    .map_err(|error| error.to_string())
                    .and_then(|output| output.connect(&self.ports[index].0, "Computharp")
                        .map_err(|error| error.to_string()));
                match result {
                    Ok(connection) => {
                        if let Some(players) = &mut self.player_connections { players[player] = connection; }
                        self.player_names[player] = Some(self.ports[index].1.clone());
                        return true;
                    }
                    Err(error) => {
                        eprintln!("Could not connect to MIDI output '{}': {error}", self.ports[index].1);
                        return false;
                    }
                }
            }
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
}

impl MidirPort {
    pub fn port_count(&self) -> usize {
        self.ports.len()
    }

    pub fn refresh_ports(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        #[cfg(target_os = "linux")]
        { self.ports = self.output.destinations()?; }
        #[cfg(not(target_os = "linux"))]
        { self.ports = Self::enumerate_ports()?; }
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
        for note in 0..128 {
            self.send(&[status, note, 0]);
        }
    }
}

impl Drop for MidirPort {
    fn drop(&mut self) {
        #[cfg(not(target_os = "linux"))]
        { self.connection = None; }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use computharp_core::{Instrument, keyboard::KeyPressState, view_model::BowModeView};
    use midir::os::unix::{VirtualInput, VirtualOutput};
    use midir::{MidiInput, MidiOutput};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[test]
    fn selectable_player_snapshot_cannot_clear_active_routes() {
        let error = validate_player_selections(true, &None).unwrap_err();
        assert!(error.contains("disable multiplayer"));
        assert!(validate_player_selections(false, &None).is_ok());
        assert!(validate_player_selections(true, &Some(["one".into(), "two".into()])).is_ok());
        assert!(validate_player_selections(true, &Some(["one".into(), "one".into()])).is_err());
    }

    #[test]
    #[ignore = "requires an ALSA sequencer"]
    fn permanent_virtual_outputs_route_independently_across_mode_and_restore() {
        use alsa::seq::{ClientIter, PortCap, PortIter};
        use alsa::{Direction, Seq};
        let mut output = MidirPort::new().unwrap();
        let scan = Seq::open(None, Some(Direction::Capture), false).unwrap();
        let client_id = output.output.client_id();
        let client = ClientIter::new(&scan).find(|client| client.get_client() == client_id).unwrap();
        assert_eq!(client.get_name().unwrap(), "Computharp");
        let names: Vec<_> = PortIter::new(&scan, client_id)
            .filter(|port| port.get_capability().contains(PortCap::READ | PortCap::SUBS_READ))
            .map(|port| port.get_name().unwrap().to_string()).collect();
        assert_eq!(names, ["KB1", "KB2"]);
        let connect = |client: &str, name: &str| {
            let input = MidiInput::new(client).unwrap();
            let port = input.ports().into_iter()
                .find(|port| input.port_name(port).unwrap() == name)
                .expect("virtual player output is visible");
            let (sender, receiver) = mpsc::channel();
            let connection = input.connect(&port, client, move |_, message, _| {
                sender.send(message.to_vec()).unwrap();
            }, ()).unwrap();
            (connection, receiver)
        };
        let (_first, first) = connect("Computharp test KB1", &format!("Computharp:KB1 {client_id}:0"));
        let (_second, second) = connect("Computharp test KB2", &format!("Computharp:KB2 {client_id}:1"));
        let snapshot = output.output_selections().unwrap();
        assert!(output.configure_numpad_output(0, Some("unsupported output")).is_err());
        for enabled in [false, true, false] {
            output.set_multiplayer_outputs(enabled).unwrap();
            output.restore_output_selections(&snapshot).unwrap();
            output.set_control_source(ControlSource::Touchpad);
            output.note_on(60, 127);
            output.set_control_source(ControlSource::Pmp);
            output.note_on(61, 127);
            output.send_numpad_message(0, false, [0xB0, 7, 42]);
            assert_eq!(first.recv_timeout(Duration::from_secs(3)).unwrap(), [0x90, 60, 127]);
            assert_eq!(first.recv_timeout(Duration::from_secs(3)).unwrap(), [0xB0, 7, 42]);
            assert_eq!(second.recv_timeout(Duration::from_secs(3)).unwrap(), [0x90, 61, 127]);
            assert!(first.try_recv().is_err() && second.try_recv().is_err());
        }
        let (sender, receiver) = mpsc::channel();
        let sink_name = format!("Computharp test direct {}", std::process::id());
        let _sink = MidiInput::new(&sink_name).unwrap()
            .create_virtual("sink", move |_, message, _| { sender.send(message.to_vec()).unwrap(); }, ()).unwrap();
        output.refresh_interfaces().unwrap();
        let sink = output.get_interfaces().into_iter().find(|name| name.starts_with(&sink_name)).unwrap();
        assert!(output.set_output_device_by_name(&sink));
        let direct = output.output_selections().unwrap();
        let invalid = MidiOutputSelections { shared: Some("missing MIDI destination".into()), players: None };
        assert!(output.restore_output_selections(&invalid).is_err());
        assert_eq!(output.output_selections().unwrap(), direct);
        output.set_control_source(ControlSource::Pmp);
        output.note_on(62, 100);
        assert_eq!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(), [0x90, 62, 100]);
        assert_eq!(second.recv_timeout(Duration::from_secs(3)).unwrap(), [0x90, 62, 100]);
        for player in 0..2 {
            output.configure_numpad_output(player, Some(computharp_core::midi::NUMPAD_LINUX_OUTPUT)).unwrap();
        }
        let port_name = |name: &str| {
            let port = PortIter::new(&scan, client_id)
                .find(|port| port.get_name().unwrap() == name).unwrap();
            format!("Computharp:{name} {client_id}:{}", port.get_port())
        };
        let (_pad1, pad1) = connect("Computharp test pad1", &port_name("KB1 keypad"));
        let (_pad2, pad2) = connect("Computharp test pad2", &port_name("KB2 keypad"));
        output.send_numpad_message(0, true, [0x90, 64, 101]);
        output.send_numpad_message(1, true, [0xB1, 21, 100]);
        output.numpad_program_change(0, true, 5, 37);
        assert_eq!(pad1.recv_timeout(Duration::from_secs(3)).unwrap(), [0x90, 64, 101]);
        assert_eq!(pad1.recv_timeout(Duration::from_secs(3)).unwrap(), [0xC4, 37]);
        assert_eq!(pad2.recv_timeout(Duration::from_secs(3)).unwrap(), [0xB1, 21, 100]);
        assert!(first.try_recv().is_err() && second.try_recv().is_err());
        assert!(receiver.recv_timeout(Duration::from_millis(50)).is_err(), "Dedicated outputs must not reach the direct keyboard destination");
        for player in 0..2 { output.configure_numpad_output(player, None).unwrap(); }
        output.restore_output_selections(&snapshot).unwrap();
        assert_eq!(output.output.client_id(), client_id);
        output.note_on(63, 100);
        assert_eq!(second.recv_timeout(Duration::from_secs(3)).unwrap(), [0x90, 63, 100]);
        assert!(receiver.recv_timeout(Duration::from_millis(50)).is_err());
        let names: Vec<_> = PortIter::new(&scan, client_id)
            .filter(|port| port.get_capability().contains(PortCap::READ | PortCap::SUBS_READ))
            .map(|port| port.get_name().unwrap().to_string()).collect();
        assert_eq!(names, ["KB1", "KB2"]);
    }

    #[test]
    #[ignore = "requires an ALSA sequencer"]
    fn guarded_touchpad_motion_emits_cc11_not_aftertouch_or_modulation() {
        use computharp_core::input::TouchpadFrame;
        use computharp_core::output_guard::OutputGuard;

        let name = format!("Computharp-touchpad-output-test-{}", std::process::id());
        let (sender, receiver) = mpsc::channel();
        let _sink = MidiInput::new(&name).unwrap()
            .create_virtual("synth", move |_, message, _| {
                sender.send(message.to_vec()).unwrap();
            }, ()).unwrap();
        let mut output = MidirPort::new().unwrap();
        let sink_name = output.get_interfaces().into_iter()
            .find(|port| port.contains(&name)).unwrap();
        assert!(output.set_output_device_by_name(&sink_name));
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(output))));
        instrument.set_primary_device("keyboard".into());
        instrument.set_bow_mode(BowModeView::Bow);
        instrument.process_key_event("keyboard", 0x5A, KeyPressState::Down);
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: Some((0.2, 0.5)), contacts: Vec::new(), at: Duration::ZERO,
        }).unwrap();
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: Some((0.22, 0.5)), contacts: Vec::new(), at: Duration::from_millis(20),
        }).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut messages = Vec::new();
        loop {
            instrument.midi_port.flush_expression();
            messages.extend(receiver.try_iter());
            if messages.iter().any(|message| message == &[0xB0, 11, 127]) { break; }
            assert!(Instant::now() < deadline, "Expected CC11 B0 0B 7F; got {messages:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: None, contacts: Vec::new(), at: Duration::from_millis(21),
        }).unwrap();
        loop {
            let message = receiver.recv_timeout(Duration::from_secs(3)).unwrap();
            let released = message == [0xB0, 11, 0];
            messages.push(message);
            if released { break; }
        }
        assert!(messages.iter().any(|message| message == &[0x90, 60, 64]));
        assert!(messages.iter().any(|message| message == &[0x90, 60, 0]));
        assert!(!messages.iter().any(|message| {
            matches!(message.as_slice(), [0xB0, 1, value] if *value > 0)
        }), "Touchpad motion must not emit modulation: {messages:?}");
        assert!(!messages.iter().any(|message| message[0] & 0xF0 == 0xD0),
            "Touchpad motion must not emit aftertouch: {messages:?}");
    }

    #[test]
    #[ignore = "requires an ALSA sequencer"]
    fn mapped_pressure_and_bipolar_bend_are_delivered_as_real_midi_messages() {
        use computharp_core::input::TouchpadFrame;
        use computharp_core::midi::{OutputDestination, OutputMapping};
        use computharp_core::output_guard::OutputGuard;

        let known_ports = MidirPort::new().unwrap().get_interfaces();
        let mut sink = MidirInput::create_virtual(Instant::now()).unwrap();
        let mut output = MidirPort::new().unwrap();
        let destination = output.get_interfaces().into_iter()
            .find(|name| name.contains("Computharp:PMP input") && !known_ports.contains(name)).unwrap();
        assert!(output.set_output_device_by_name(&destination));
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(output))));
        instrument.configure_output_mapping(BowModeView::Pad, OutputMapping {
            expression: OutputDestination::ChannelPressure, modulation: OutputDestination::PitchBend,
            ..Default::default()
        }).unwrap();
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.set_primary_device("keyboard".into());
        instrument.process_key_event("keyboard", 0x5A, KeyPressState::Down);
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: Some((1.0, 0.25)), contacts: Vec::new(), at: Duration::ZERO,
        }).unwrap();
        let mut messages = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !messages.contains(&vec![0xD0, 95]) || !messages.contains(&vec![0xE0, 127, 127]) {
            instrument.midi_port.flush_expression();
            messages.extend(sink.poll_events().unwrap().iter().map(|event| event.message().to_vec()));
            assert!(Instant::now() < deadline, "Mapped output was not delivered: {messages:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: Some((0.0, 0.25)), contacts: Vec::new(), at: Duration::from_millis(20),
        }).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !messages.contains(&vec![0xE0, 0, 0]) {
            instrument.midi_port.flush_expression();
            messages.extend(sink.poll_events().unwrap().iter().map(|event| event.message().to_vec()));
            assert!(Instant::now() < deadline, "Full negative bend was not delivered: {messages:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
        let before_release = messages.len();
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(), position: None, contacts: Vec::new(), at: Duration::from_millis(21) }).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !messages[before_release..].contains(&vec![0xD0, 0])
            || !messages[before_release..].contains(&vec![0xE0, 0, 64])
        {
            messages.extend(sink.poll_events().unwrap().iter().map(|event| event.message().to_vec()));
            assert!(Instant::now() < deadline, "Neutral resets were not delivered: {messages:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(messages.contains(&vec![0x90, 60, 95]));
        assert!(messages.contains(&vec![0x90, 60, 0]));
        assert!(!messages.iter().any(|message| matches!(message.as_slice(), [0xB0, 1, value] if *value > 0)));
    }

    #[test]
    #[ignore = "requires an ALSA sequencer"]
    fn pfp_virtual_midi_round_trip() {
        let prefix = format!("Computharp-pfp-test-{}", std::process::id());
        let mut source = MidiOutput::new(&format!("{prefix}-source")).unwrap()
            .create_virtual("touch").unwrap();
        let (sender, receiver) = mpsc::channel();
        let _sink = MidiInput::new(&format!("{prefix}-sink")).unwrap()
            .create_virtual("synth", move |_, message, _| {
                sender.send(message.to_vec()).unwrap();
            }, ()).unwrap();
        let source_name = MidirInput::port_names().unwrap().into_iter()
            .find(|name| name.contains(&format!("{prefix}-source"))).unwrap();
        let clock = Instant::now();
        let mut input = MidirInput::connect(&source_name, clock).unwrap();
        let mut output = MidirPort::new().unwrap();
        let sink_name = output.get_interfaces().into_iter()
            .find(|name| name.contains(&format!("{prefix}-sink"))).unwrap();
        assert!(output.set_output_device_by_name(&sink_name));
        let mut instrument = Instrument::new(Box::new(output));
        instrument.set_primary_device("keyboard".into());
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.process_key_event("keyboard", 0x5A, KeyPressState::Down);

        source.send(&[0x90, 36, 100]).unwrap();
        source.send(&[0xB0, 40, 64]).unwrap();
        source.send(&[0xB0, 41, 95]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while instrument.notes_on.is_empty() {
            assert!(Instant::now() < deadline, "PMP MIDI onset was not delivered");
            for event in input.poll_events().unwrap() {
                assert!(event.at <= clock.elapsed());
                instrument.process_pfp_midi(event.message(), event.at);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        for expected in [
            vec![0xB0, 11, 0], vec![0xB0, 1, 0], vec![0xB0, 1, 0],
            vec![0xB0, 1, 64], vec![0xB0, 11, 95], vec![0x90, 60, 95],
        ] {
            assert_eq!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(), expected);
        }
        source.send(&[0xB0, 41, 30]).unwrap();
        source.send(&[0xB0, 40, 127]).unwrap();
        source.send(&[0x90, 36, 0]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !instrument.notes_on.is_empty() {
            assert!(Instant::now() < deadline, "PMP MIDI release was not delivered");
            for event in input.poll_events().unwrap() {
                instrument.process_pfp_midi(event.message(), event.at);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        for expected in [
            vec![0xB0, 11, 30], vec![0xB0, 1, 127], vec![0x90, 60, 0],
            vec![0xB0, 11, 0], vec![0xB0, 1, 0],
        ] {
            assert_eq!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(), expected);
        }
        let received_before = instrument.view_model().pfp_input.received_count;
        source.send(&[0xD2, 99]).unwrap();
        source.send(&[0xF8]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while instrument.view_model().pfp_input.received_count < received_before + 2 {
            assert!(Instant::now() < deadline, "Short MIDI messages were not delivered to the monitor");
            for event in input.poll_events().unwrap() {
                instrument.process_pfp_midi(event.message(), event.at);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let monitor = instrument.view_model().pfp_input;
        assert_eq!(monitor.last_message, Some([0xF8, 0, 0]));
        assert_eq!(monitor.last_message_len, 1);
        assert!(instrument.notes_on.is_empty());
        assert!(receiver.try_recv().is_err());
        drop(source);
        assert!(!MidirInput::port_names().unwrap().contains(&source_name));
    }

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
