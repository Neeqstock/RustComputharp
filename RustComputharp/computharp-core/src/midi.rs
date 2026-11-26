/// Trait for MIDI output ports.
/// Converted from NITHdmis.Modules.MIDI.IMidiModule.
pub trait MidiPort: Send + 'static {
    fn note_on(&mut self, note: u8, velocity: u8);
    fn note_off(&mut self, note: u8);
    fn set_pressure(&mut self, pressure: u8);
    fn set_modulation(&mut self, modulation: u8);
    fn set_pitch_bend(&mut self, value: i16);
    fn set_pitch_no_bend(&mut self);
    fn send_message(&mut self, byte1: u8, byte2: u8, byte3: u8);
    fn set_expression(&mut self, expression: u8);
    fn get_interfaces(&self) -> Vec<String>;
    fn refresh_interfaces(&mut self) -> Result<(), String>;
    fn get_current_device_name(&self) -> Option<String>;
    fn set_output_device(&mut self, index: usize) -> bool;
}
