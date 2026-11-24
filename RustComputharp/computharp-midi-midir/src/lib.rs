//! MIDI output adapter using midir for Computharp.
//! Implements the MidiPort trait for sending MIDI note on/off, pressure, modulation, etc.

use computharp_core::midi::MidiPort;
use midir::{MidiOutput, MidiOutputConnection};

/// MIDI output using the midir crate.
/// Implements the `MidiPort` trait from `computharp-core`.
///
/// Note: midir's `MidiOutput::connect(self, ...)` consumes the `MidiOutput`,
/// so we create a fresh `MidiOutput` each time we (re)connect to a port.
pub struct MidirPort {
    connection: Option<MidiOutputConnection>,
    port_names: Vec<String>,
    current_port_index: usize,
    channel: u8,
}

impl MidirPort {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let mut this = Self {
            connection: None,
            port_names: Vec::new(),
            current_port_index: 0,
            channel: 1,
        };
        this.refresh_ports()?;
        Ok(this)
    }

    pub fn with_port_name(name: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let mut this = Self::new()?;
        this.set_output_device_by_name(name);
        Ok(this)
    }

    fn note_status(&self) -> u8 {
        0x90 | (self.channel - 1)
    }

    fn cc_status(&self) -> u8 {
        0xB0 | (self.channel - 1)
    }

    /// Enumerate available MIDI output ports and cache their names.
    fn enumerate_ports() -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let midi_output = MidiOutput::new("Computharp")?;
        let ports = midi_output.ports();
        let names: Vec<String> = ports
            .iter()
            .filter_map(|p| midi_output.port_name(p).ok())
            .collect();
        drop(midi_output);
        Ok(names)
    }

    /// Connect to the port at the given index.
    fn connect_port(&mut self, index: usize) -> Result<(), Box<dyn std::error::Error>> {
        self.connection = None;
        let midi_output = MidiOutput::new("Computharp")?;
        let ports = midi_output.ports();
        let port = ports.get(index).ok_or("Port index out of range")?;
        let conn = midi_output.connect(port, "Computharp")?;
        self.connection = Some(conn);
        self.current_port_index = index;
        Ok(())
    }
}

impl MidiPort for MidirPort {
    fn note_on(&mut self, note: u8, velocity: u8) {
        let status = self.note_status();
        if let Some(conn) = &mut self.connection {
            let _ = conn.send(&[status, note, velocity]);
        }
    }

    fn note_off(&mut self, note: u8) {
        let status = self.note_status();
        if let Some(conn) = &mut self.connection {
            let _ = conn.send(&[status, note, 0]);
        }
    }

    fn set_pressure(&mut self, pressure: u8) {
        if let Some(conn) = &mut self.connection {
            // Channel pressure (aftertouch) is a 2-byte MIDI message
            let _ = conn.send(&[0xD0 | (self.channel - 1), pressure]);
        }
    }

    fn set_modulation(&mut self, modulation: u8) {
        let status = self.cc_status();
        if let Some(conn) = &mut self.connection {
            let _ = conn.send(&[status, 1, modulation]);
        }
    }

    fn set_pitch_bend(&mut self, value: i16) {
        if let Some(conn) = &mut self.connection {
            let bent = ((value as i32 + 8192) as u16).clamp(0, 16383);
            let lsb = (bent & 0x7F) as u8;
            let msb = ((bent >> 7) & 0x7F) as u8;
            let _ = conn.send(&[0xE0 | (self.channel - 1), lsb, msb]);
        }
    }

    fn set_pitch_no_bend(&mut self) {
        self.set_pitch_bend(0);
    }

    fn send_message(&mut self, byte1: u8, byte2: u8, byte3: u8) {
        if let Some(conn) = &mut self.connection {
            let _ = conn.send(&[byte1, byte2, byte3]);
        }
    }

    fn set_expression(&mut self, expression: u8) {
        let status = self.cc_status();
        if let Some(conn) = &mut self.connection {
            let _ = conn.send(&[status, 11, expression]);
        }
    }

    fn get_interfaces(&self) -> Vec<String> {
        self.port_names.clone()
    }

    fn get_current_device_name(&self) -> Option<String> {
        self.port_names.get(self.current_port_index).cloned()
    }

    fn set_output_device(&mut self, index: usize) -> bool {
        if index >= self.port_names.len() {
            return false;
        }
        self.connect_port(index).is_ok()
    }
}

impl MidirPort {
    pub fn port_count(&self) -> usize {
        self.port_names.len()
    }

    pub fn refresh_ports(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.port_names = Self::enumerate_ports()?;
        if self.current_port_index >= self.port_names.len() && !self.port_names.is_empty() {
            self.current_port_index = self.port_names.len() - 1;
        }
        Ok(())
    }

    pub fn set_output_device_by_name(&mut self, name: &str) -> bool {
        for (i, port_name) in self.port_names.iter().enumerate() {
            if port_name == name {
                return self.connect_port(i).is_ok();
            }
        }
        false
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
