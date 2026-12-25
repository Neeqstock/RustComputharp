use crate::midi::{MidiOutputSelections, MidiPort, OutputMapping};
use crate::view_model::ControlSource;
use std::time::Duration;

pub(crate) struct OwnedMidi {
    inner: Box<dyn MidiPort>,
    source: ControlSource,
    channels: [u8; 2],
    notes: [[[u64; 128]; 16]; 5],
    multiplayer: bool,
}

impl OwnedMidi {
    pub(crate) fn new(inner: Box<dyn MidiPort>) -> Self {
        Self { inner, source: ControlSource::Touchpad, channels: [1, 1], notes: [[[0; 128]; 16]; 5], multiplayer: false }
    }

    pub(crate) fn source(&self) -> ControlSource { self.source }

    fn on(&mut self, owner: u64, note: u8, velocity: u8) {
        let channel = usize::from(self.channels[self.source.index()] - 1);
        let bank = if self.multiplayer || cfg!(target_os = "linux") { self.source.index() + 1 } else { 0 };
        let mask = &mut self.notes[bank][channel][usize::from(note)];
        if *mask == 0 { self.inner.note_on(note, velocity); }
        *mask |= owner;
    }

    fn off(&mut self, owner: u64, note: u8) {
        let channel = usize::from(self.channels[self.source.index()] - 1);
        let bank = if self.multiplayer || cfg!(target_os = "linux") { self.source.index() + 1 } else { 0 };
        let mask = &mut self.notes[bank][channel][usize::from(note)];
        if *mask & owner == 0 { return; }
        *mask &= !owner;
        if *mask == 0 { self.inner.note_off(note); }
    }

    pub(crate) fn arpeggiator_events(&mut self, player: usize, events: &[crate::arpeggiator::NoteEvent])
        -> Result<(), &'static str>
    {
        let Some(source) = ControlSource::ALL.get(player).copied() else { return Err("Invalid arpeggiator player") };
        if events.iter().any(|event| match event {
            crate::arpeggiator::NoteEvent::On { pitch, velocity } => *pitch > 127 || *velocity == 0 || *velocity > 127,
            crate::arpeggiator::NoteEvent::Off { pitch } => *pitch > 127,
        }) {
            return Err("Invalid arpeggiator MIDI note");
        }
        if events.is_empty() { return Ok(()); }
        let previous = self.source;
        self.set_control_source(source);
        let owner = 1u64 << (2 * crate::numpad::NUMPAD_KEYS + 1 + player);
        for event in events {
            match *event {
                crate::arpeggiator::NoteEvent::On { pitch, velocity } => self.on(owner, pitch, velocity),
                crate::arpeggiator::NoteEvent::Off { pitch } => self.off(owner, pitch),
            }
        }
        self.set_control_source(previous);
        Ok(())
    }
}

impl MidiPort for OwnedMidi {
    fn drum_output_choices(&self) -> Vec<String> { self.inner.drum_output_choices() }
    fn configure_drum_output(&mut self, player: usize, destination: Option<&str>) -> Result<(), String> {
        self.inner.configure_drum_output(player, destination)
    }
    fn send_drum_message(&mut self, player: usize, message: [u8; 3]) -> Result<(), String> {
        self.inner.send_drum_message(player, message)
    }
    fn set_surface_mapping_enabled(&mut self, enabled: bool) { self.inner.set_surface_mapping_enabled(enabled); }
    fn set_surface_controls(&mut self, controls: &[crate::midi::SurfaceControl]) {
        self.inner.set_surface_controls(controls);
    }
    fn clear_surface_controls(&mut self) { self.inner.clear_surface_controls(); }
    fn numpad_output_choices(&self) -> Vec<String> { self.inner.numpad_output_choices() }
    fn configure_numpad_output(&mut self, player: usize, destination: Option<&str>) -> Result<(), String> {
        self.inner.configure_numpad_output(player, destination)
    }
    fn send_numpad_message(&mut self, player: usize, dedicated: bool, message: [u8; 3]) {
        self.inner.send_numpad_message(player, dedicated, message);
    }
    fn numpad_program_change(&mut self, player: usize, dedicated: bool, channel: u8, program: u8) {
        self.inner.numpad_program_change(player, dedicated, channel, program);
    }
    fn numpad_note_on(&mut self, owner: u8, note: u8, velocity: u8, channel: u8, dedicated: bool) {
        let player = usize::from(owner) / crate::numpad::NUMPAD_KEYS;
        let bank = if dedicated { player + 3 } else if self.multiplayer || cfg!(target_os = "linux") { player + 1 } else { 0 };
        let mask = &mut self.notes[bank][usize::from(channel - 1)][usize::from(note)];
        if *mask == 0 { self.inner.numpad_note_on(owner, note, velocity, channel, dedicated); }
        *mask |= 1u64 << (owner + 1);
    }
    fn numpad_note_off(&mut self, owner: u8, note: u8, channel: u8, dedicated: bool) {
        let player = usize::from(owner) / crate::numpad::NUMPAD_KEYS;
        let bank = if dedicated { player + 3 } else if self.multiplayer || cfg!(target_os = "linux") { player + 1 } else { 0 };
        let mask = &mut self.notes[bank][usize::from(channel - 1)][usize::from(note)];
        let owner = 1u64 << (owner + 1);
        if *mask & owner == 0 { return; }
        *mask &= !owner;
        if *mask == 0 {
            self.inner.send_numpad_message(player, dedicated, [0x90 | (channel - 1), note, 0]);
        }
    }
    fn numpad_cc_live(&mut self, owner: u8, controller: u8, value: u8, channel: u8, dedicated: bool) {
        self.inner.numpad_cc_live(owner, controller, value, channel, dedicated);
    }
    fn set_control_source(&mut self, source: ControlSource) {
        self.source = source;
        self.inner.set_control_source(source);
    }
    fn separate_control_outputs(&self) -> bool { self.inner.separate_control_outputs() }
    fn set_multiplayer_outputs(&mut self, enabled: bool) -> Result<(), String> {
        self.inner.set_multiplayer_outputs(enabled)?;
        self.multiplayer = enabled;
        Ok(())
    }
    fn set_control_touch(&mut self, started_at: Option<Duration>) { self.inner.set_control_touch(started_at); }
    fn end_control_touch_hold(&mut self) { self.inner.end_control_touch_hold(); }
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
    fn release_multitouch_distance(&mut self, value: u8) { self.inner.release_multitouch_distance(value); }
    fn release_multitouch_area(&mut self, value: u8) { self.inner.release_multitouch_area(value); }
    fn set_control_change(&mut self, controller: u8, value: u8) { self.inner.set_control_change(controller, value); }
    fn set_numpad_cc_live(&mut self, owner: u8, controller: u8, value: u8) {
        self.inner.set_numpad_cc_live(owner, controller, value);
    }
    fn cancel_numpad_cc_live(&mut self, owner: u8) { self.inner.cancel_numpad_cc_live(owner); }
    fn flush_expression(&mut self) { self.inner.flush_expression(); }
    fn set_expression_rate(&mut self, hz: u16) -> Result<(), String> { self.inner.set_expression_rate(hz) }
    fn note_on(&mut self, note: u8, velocity: u8) { self.on(1, note, velocity); }
    fn note_off(&mut self, note: u8) { self.off(1, note); }
    fn retrigger_note(&mut self, note: u8, velocity: u8) {
        let channel = usize::from(self.channels[self.source.index()] - 1);
        let bank = if self.multiplayer || cfg!(target_os = "linux") { self.source.index() + 1 } else { 0 };
        if self.notes[bank][channel][usize::from(note)] == 1 {
            self.inner.note_off(note);
            self.inner.note_on(note, velocity);
        }
    }
    fn note_on_key(&mut self, owner: u8, note: u8, velocity: u8) {
        assert!(usize::from(owner) < 2 * crate::numpad::NUMPAD_KEYS && note < 128);
        self.on(1u64 << (owner + 1), note, velocity);
    }
    fn note_off_key(&mut self, owner: u8, note: u8) {
        assert!(usize::from(owner) < 2 * crate::numpad::NUMPAD_KEYS && note < 128);
        self.off(1u64 << (owner + 1), note);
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
        self.notes = [[[0; 128]; 16]; 5];
        Ok(())
    }
    fn set_output_device(&mut self, index: usize) -> bool {
        if !self.inner.set_output_device(index) { return false; }
        self.notes = [[[0; 128]; 16]; 5];
        true
    }
}
