use crate::midi::{MidiOutputSelections, MidiPort, OutputMapping};
use crate::view_model::ControlSource;
use std::time::Duration;

pub(crate) struct OwnedMidi {
    inner: Box<dyn MidiPort>,
    source: ControlSource,
    channels: [u8; 2],
    notes: [[u32; 128]; 16],
}

impl OwnedMidi {
    pub(crate) fn new(inner: Box<dyn MidiPort>) -> Self {
        Self { inner, source: ControlSource::Touchpad, channels: [1, 1], notes: [[0; 128]; 16] }
    }

    fn on(&mut self, owner: u32, note: u8, velocity: u8) {
        let channel = usize::from(self.channels[self.source.index()] - 1);
        let mask = &mut self.notes[channel][usize::from(note)];
        if *mask == 0 { self.inner.note_on(note, velocity); }
        *mask |= owner;
    }

    fn off(&mut self, owner: u32, note: u8) {
        let channel = usize::from(self.channels[self.source.index()] - 1);
        let mask = &mut self.notes[channel][usize::from(note)];
        if *mask & owner == 0 { return; }
        *mask &= !owner;
        if *mask == 0 { self.inner.note_off(note); }
    }
}

impl MidiPort for OwnedMidi {
    fn set_control_source(&mut self, source: ControlSource) {
        self.source = source;
        self.inner.set_control_source(source);
    }
    fn set_multiplayer_outputs(&mut self, enabled: bool) -> Result<(), String> {
        self.inner.set_multiplayer_outputs(enabled)
    }
    fn set_control_touch(&mut self, started_at: Option<Duration>) { self.inner.set_control_touch(started_at); }
    fn set_output_channel(&mut self, channel: u8) -> Result<(), String> {
        self.inner.set_output_channel(channel)?;
        self.channels[self.source.index()] = channel;
        Ok(())
    }
    fn restore_keyboard_controls(&mut self) { self.inner.restore_keyboard_controls(); }
    fn set_output_mapping(&mut self, mapping: OutputMapping) -> Result<(), String> { self.inner.set_output_mapping(mapping) }
    fn reset_expression(&mut self) { self.inner.reset_expression(); }
    fn reset_modulation(&mut self) { self.inner.reset_modulation(); }
    fn set_multitouch_distance(&mut self, value: u8) { self.inner.set_multitouch_distance(value); }
    fn reset_multitouch_distance(&mut self) { self.inner.reset_multitouch_distance(); }
    fn set_multitouch_area(&mut self, value: u8) { self.inner.set_multitouch_area(value); }
    fn reset_multitouch_area(&mut self) { self.inner.reset_multitouch_area(); }
    fn set_control_change(&mut self, controller: u8, value: u8) { self.inner.set_control_change(controller, value); }
    fn set_numpad_cc_live(&mut self, owner: u8, controller: u8, value: u8) {
        self.inner.set_numpad_cc_live(owner, controller, value);
    }
    fn cancel_numpad_cc_live(&mut self, owner: u8) { self.inner.cancel_numpad_cc_live(owner); }
    fn flush_expression(&mut self) { self.inner.flush_expression(); }
    fn set_expression_rate(&mut self, hz: u16) -> Result<(), String> { self.inner.set_expression_rate(hz) }
    fn note_on(&mut self, note: u8, velocity: u8) { self.on(1, note, velocity); }
    fn note_off(&mut self, note: u8) { self.off(1, note); }
    fn note_on_key(&mut self, owner: u8, note: u8, velocity: u8) {
        assert!(usize::from(owner) < 2 * crate::numpad::NUMPAD_KEYS && note < 128);
        self.on(1u32 << (owner + 1), note, velocity);
    }
    fn note_off_key(&mut self, owner: u8, note: u8) {
        assert!(usize::from(owner) < 2 * crate::numpad::NUMPAD_KEYS && note < 128);
        self.off(1u32 << (owner + 1), note);
    }
    fn set_pressure(&mut self, value: u8) { self.inner.set_pressure(value); }
    fn set_modulation(&mut self, value: u8) { self.inner.set_modulation(value); }
    fn set_pitch_bend(&mut self, value: i16) { self.inner.set_pitch_bend(value); }
    fn set_pitch_no_bend(&mut self) { self.inner.set_pitch_no_bend(); }
    fn send_message(&mut self, a: u8, b: u8, c: u8) { self.inner.send_message(a, b, c); }
    fn set_expression(&mut self, value: u8) { self.inner.set_expression(value); }
    fn get_interfaces(&self) -> Vec<String> { self.inner.get_interfaces() }
    fn refresh_interfaces(&mut self) -> Result<(), String> { self.inner.refresh_interfaces() }
    fn get_current_device_name(&self) -> Option<String> { self.inner.get_current_device_name() }
    fn get_device_name_for_source(&self, source: ControlSource) -> Option<String> {
        self.inner.get_device_name_for_source(source)
    }
    fn output_selections(&self) -> Result<MidiOutputSelections, String> { self.inner.output_selections() }
    fn restore_output_selections(&mut self, selections: &MidiOutputSelections) -> Result<(), String> {
        self.inner.restore_output_selections(selections)?;
        self.notes = [[0; 128]; 16];
        Ok(())
    }
    fn set_output_device(&mut self, index: usize) -> bool {
        if !self.inner.set_output_device(index) { return false; }
        self.notes = [[0; 128]; 16];
        true
    }
}
