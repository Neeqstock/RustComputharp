//! Per-key drum layouts, independent of melodic pitch and keyboard legends.

use std::collections::BTreeSet;

const MAX_LAYOUT_NAME: usize = 40;
const MAX_KEY_LABEL: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrumKey {
    pub key_code: u16,
    pub note: Option<u8>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrumLayout {
    pub id: u64,
    pub name: String,
    pub keys: Vec<DrumKey>,
}

impl DrumLayout {
    pub fn validate(&self) -> Result<(), String> {
        if self.id == 0 { return Err("Drum layout ID must be nonzero".into()); }
        if self.name.trim().is_empty() || self.name.trim() != self.name
            || self.name.chars().count() > MAX_LAYOUT_NAME || self.name.chars().any(char::is_control)
        {
            return Err(format!("Drum layout name must be 1-{MAX_LAYOUT_NAME} printable characters"));
        }
        let mut keys = BTreeSet::new();
        for key in &self.keys {
            if !crate::ROW_KEY_CODES.iter().any(|row| row.contains(&key.key_code)) {
                return Err(format!("Invalid drum key code: {}", key.key_code));
            }
            if !keys.insert(key.key_code) { return Err(format!("Duplicate drum key code: {}", key.key_code)); }
            if key.note.is_some_and(|note| note > 127) { return Err("Drum note must be 0-127".into()); }
            if key.label.chars().count() > MAX_KEY_LABEL || key.label.chars().any(char::is_control) {
                return Err(format!("Drum labels must be at most {MAX_KEY_LABEL} printable characters"));
            }
        }
        Ok(())
    }

    pub fn key(&self, code: u16) -> Option<&DrumKey> {
        self.keys.iter().find(|key| key.key_code == code)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrumLibrary {
    pub layouts: Vec<DrumLayout>,
    pub selected: [u64; 2],
}

impl DrumLibrary {
    pub fn validate(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        for layout in &self.layouts {
            layout.validate()?;
            if !ids.insert(layout.id) { return Err(format!("Duplicate drum layout ID: {}", layout.id)); }
            if !names.insert(layout.name.to_lowercase()) {
                return Err(format!("Duplicate drum layout name: {}", layout.name));
            }
        }
        if self.selected.iter().any(|id| !ids.contains(id)) {
            return Err("Selected drum layout does not exist".into());
        }
        Ok(())
    }

    pub fn layout(&self, id: u64) -> Option<&DrumLayout> {
        self.layouts.iter().find(|layout| layout.id == id)
    }
}

impl Default for DrumLibrary {
    fn default() -> Self {
        let cymbals = [42, 44, 46, 49, 51, 52, 53, 55, 57, 59, 54, 56];
        let middle = [41, 43, 45, 47, 48, 50, 37, 39, 60, 61, 62, 63];
        let bottom = [38, 40, 35, 75, 36];
        let mut keys = Vec::new();
        for (row, notes) in [(4, &cymbals[..]), (3, &cymbals[..]),
            (2, &middle[..]), (1, &middle[..])]
        {
            for (&key_code, &note) in crate::ROW_KEY_CODES[row].iter().zip(notes) {
                keys.push(DrumKey { key_code, note: Some(note), label: String::new() });
            }
        }
        for (index, &key_code) in crate::ROW_KEY_CODES[0].iter().enumerate() {
            keys.push(DrumKey { key_code, note: Some(bottom[index / 2]), label: String::new() });
        }
        Self { layouts: vec![DrumLayout { id: 1, name: "General MIDI".into(), keys }], selected: [1, 1] }
    }
}

impl crate::Instrument {
    pub fn drum_library(&self) -> &DrumLibrary { &self.drum_library }
    pub fn drum_outputs(&self) -> [Option<String>; 2] { self.drum_outputs.clone() }
    pub fn drum_output_choices(&self) -> Vec<String> { self.midi_port.drum_output_choices() }

    pub fn set_drum_output(&mut self, player: usize, destination: Option<String>) -> Result<(), String> {
        if player >= 2 { return Err("Invalid drum player".into()); }
        if self.drum_outputs[player] == destination { return Ok(()); }
        self.clear_drum_voices(player)?;
        self.midi_port.configure_drum_output(player, destination.as_deref())?;
        self.drum_outputs[player] = destination;
        self.sync_drums();
        Ok(())
    }

    pub fn configure_drum_library(&mut self, library: DrumLibrary) -> Result<(), String> {
        library.validate()?;
        if self.drum_library == library { return Ok(()); }
        for player in 0..2 {
            let old = self.drum_library.layout(self.drum_library.selected[player])
                .expect("validated drum library");
            let new = library.layout(library.selected[player]).expect("validated drum library");
            if crate::ROW_KEY_CODES.iter().flat_map(|row| row.iter()).any(|key| {
                old.key(*key).and_then(|binding| binding.note)
                    != new.key(*key).and_then(|binding| binding.note)
            }) {
                self.clear_drum_voices(player)?;
            }
        }
        self.drum_library = library;
        self.sync_drums();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::KeyPressState::{Down, Up};
    use crate::midi::MidiPort;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Output(Arc<Mutex<Vec<(usize, [u8; 3])>>>);

    impl MidiPort for Output {
        fn send_drum_message(&mut self, player: usize, message: [u8; 3]) -> Result<(), String> {
            self.0.lock().unwrap().push((player, message));
            Ok(())
        }
        fn note_on(&mut self, _: u8, _: u8) {}
        fn note_off(&mut self, _: u8) {}
        fn set_pressure(&mut self, _: u8) {}
        fn set_modulation(&mut self, _: u8) {}
        fn set_pitch_bend(&mut self, _: i16) {}
        fn set_pitch_no_bend(&mut self) {}
        fn send_message(&mut self, _: u8, _: u8, _: u8) {}
        fn set_expression(&mut self, _: u8) {}
        fn get_interfaces(&self) -> Vec<String> { Vec::new() }
        fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
        fn get_current_device_name(&self) -> Option<String> { None }
        fn set_output_device(&mut self, _: usize) -> bool { false }
    }

    fn setup() -> (crate::Instrument, Output) {
        let output = Output::default();
        let mut instrument = crate::Instrument::new(Box::new(output.clone()));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        (instrument, output)
    }

    #[test]
    fn shortcut_and_duplicate_note_ownership_are_per_keyboard() {
        let (mut instrument, output) = setup();
        for (code, state) in [(0x5D, Down), (0x44, Down), (0x44, Up), (0x5D, Up)] {
            instrument.process_key_event("first", code, state);
        }
        assert_eq!(instrument.drums_enabled(), [true, false]);
        instrument.process_key_event("first", 0x5A, Down);
        instrument.process_key_event("first", 0x58, Down);
        instrument.process_key_event("first", 0x5A, Up);
        instrument.process_key_event("first", 0x58, Up);
        assert_eq!(*output.0.lock().unwrap(), vec![
            (0, [0x90, 38, 127]), (0, [0x90, 38, 0]),
            (0, [0x90, 38, 127]), (0, [0x90, 38, 0]),
        ]);
        instrument.set_drums_enabled(1, true).unwrap();
        instrument.process_key_event("second", 0x5A, Down);
        instrument.midi_panic();
        assert_eq!(&output.0.lock().unwrap()[4..], &[(1, [0x90, 38, 127]), (1, [0x90, 38, 0])]);
    }

    #[test]
    fn touch_gate_and_velocity_apply_to_drums() {
        use crate::view_model::BowModeView;
        use std::time::Duration;
        let (mut instrument, output) = setup();
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.set_drums_enabled(0, true).unwrap();
        instrument.process_key_event("first", 0x5A, Down);
        assert!(output.0.lock().unwrap().is_empty());
        for (message, ms) in [([0x90, 36, 100], 0), ([0xB0, 40, 0], 1), ([0xB0, 41, 70], 2)] {
            instrument.process_pfp_midi(&message, Duration::from_millis(ms));
        }
        instrument.process_pfp_midi(&[0x80, 36, 0], Duration::from_millis(3));
        assert_eq!(*output.0.lock().unwrap(), vec![(0, [0x90, 38, 70]), (0, [0x90, 38, 0])]);
    }

    #[test]
    fn held_drum_is_restored_when_quantizer_changes_with_arp_active() {
        use crate::arpeggiator::{ArpeggiatorConfig, ClockSource};
        let (mut instrument, output) = setup();
        instrument.configure_arpeggiator(ArpeggiatorConfig {
            clock: ClockSource::Midi, ..Default::default()
        }).unwrap();
        let mut quantizer = instrument.quantizer_config();
        quantizer.enabled = true;
        instrument.configure_quantizer(quantizer).unwrap();
        instrument.set_arpeggiator_player_enabled(0, true).unwrap();
        instrument.set_drums_enabled(1, true).unwrap();
        instrument.process_key_event("second", 0x5A, Down);
        quantizer.enabled = false;
        instrument.configure_quantizer(quantizer).unwrap();
        instrument.process_key_event("second", 0x5A, Up);
        assert_eq!(*output.0.lock().unwrap(), vec![
            (1, [0x90, 38, 127]), (1, [0x90, 38, 0]),
            (1, [0x90, 38, 127]), (1, [0x90, 38, 0]),
        ]);
    }

    #[test]
    fn selector_edits_a_drum_binding_without_changing_the_other_keyboard_selection() {
        use crate::console::EditKey;
        use crate::music::{AbsNotes, ScaleCodes};
        let (mut instrument, _) = setup();
        instrument.set_scale_selection(Some(AbsNotes::D), ScaleCodes::Dorian);
        instrument.set_drums_enabled(0, true).unwrap();
        instrument.process_key_event("first", 0xA3, Down);
        instrument.process_key_event("first", 0x5A, Down);
        assert!(instrument.transient_prompt_open());
        assert_eq!(instrument.scale_selection(), (Some(AbsNotes::D), ScaleCodes::Dorian));
        for _ in 0..2 { instrument.console_edit_key(EditKey::Backspace); }
        for c in "41".chars() { instrument.console_edit_key(EditKey::Char(c)); }
        instrument.console_edit_key(EditKey::Enter);
        for c in "Floor".chars() { instrument.console_edit_key(EditKey::Char(c)); }
        instrument.console_edit_key(EditKey::Enter);
        assert!(!instrument.console_editing());
        let binding = instrument.drum_library().layouts[0].key(0x5A).unwrap();
        assert_eq!((binding.note, binding.label.as_str()), (Some(41), "Floor"));
        assert_eq!(instrument.drum_library().selected, [1, 1]);
    }

    #[test]
    fn editing_one_selected_layout_does_not_interrupt_the_other() {
        let (mut instrument, output) = setup();
        let mut library = instrument.drum_library().clone();
        let mut copy = library.layouts[0].clone();
        copy.id = 2;
        copy.name = "Other".into();
        library.layouts.push(copy);
        library.selected[1] = 2;
        instrument.configure_drum_library(library.clone()).unwrap();
        instrument.set_drums_enabled(0, true).unwrap();
        instrument.set_drums_enabled(1, true).unwrap();
        instrument.process_key_event("first", 0x5A, Down);
        instrument.process_key_event("second", 0x5A, Down);
        output.0.lock().unwrap().clear();
        library.layouts[0].keys.iter_mut().find(|key| key.key_code == 0x5A).unwrap().label = "Snare".into();
        instrument.configure_drum_library(library.clone()).unwrap();
        assert!(output.0.lock().unwrap().is_empty());
        library.layouts[0].keys.iter_mut().find(|key| key.key_code == 0x5A).unwrap().note = Some(41);
        instrument.configure_drum_library(library).unwrap();
        assert_eq!(*output.0.lock().unwrap(), vec![(0, [0x90, 38, 0]), (0, [0x90, 41, 127])]);
        instrument.process_key_event("second", 0x5A, Up);
        assert_eq!(output.0.lock().unwrap().last(), Some(&(1, [0x90, 38, 0])));
    }

    #[test]
    fn drum_keys_remain_playable_outside_melodic_pitch_range() {
        let (mut instrument, output) = setup();
        instrument.set_layout(7, 7, [0; 5]).unwrap();
        let key = crate::ROW_KEY_CODES[4][11];
        assert_eq!(instrument.primary_keyboard.note_keys[4][11].midi_note, crate::music::MidiNotes::NAN);
        instrument.set_drums_enabled(0, true).unwrap();
        instrument.process_key_event("first", key, Down);
        instrument.process_key_event("first", key, Up);
        assert_eq!(*output.0.lock().unwrap(), vec![(0, [0x90, 56, 127]), (0, [0x90, 56, 0])]);
    }

    #[test]
    fn default_pairs_cover_every_note_key() {
        let library = DrumLibrary::default();
        library.validate().unwrap();
        let layout = &library.layouts[0];
        assert_eq!(layout.keys.len(), crate::ROW_KEY_CODES.iter().map(|row| row.len()).sum::<usize>());
        for row in [1, 3] {
            for (key, other) in crate::ROW_KEY_CODES[row].iter().zip(crate::ROW_KEY_CODES[row + 1]) {
                assert_eq!(layout.key(*key).unwrap().note, layout.key(*other).unwrap().note);
            }
        }
        for pair in crate::ROW_KEY_CODES[0].chunks_exact(2) {
            assert_eq!(layout.key(pair[0]).unwrap().note, layout.key(pair[1]).unwrap().note);
        }
        assert_eq!(layout.key(0xBE).unwrap().note, Some(36));
        assert_eq!(layout.key(0xBD).unwrap().note, Some(36));
        assert_eq!(layout.key(0x5A).unwrap().note, Some(38));
        assert_eq!(layout.key(0x58).unwrap().note, Some(38));
    }

    #[test]
    fn layouts_reject_invalid_bindings_and_selections_but_allow_duplicate_notes() {
        let mut library = DrumLibrary::default();
        library.layouts[0].keys[0].note = Some(128);
        assert!(library.validate().is_err());
        library.layouts[0].keys[0].note = Some(42);
        library.layouts[0].keys[1].key_code = library.layouts[0].keys[0].key_code;
        assert!(library.validate().is_err());
        library = DrumLibrary::default();
        library.selected[1] = 2;
        assert!(library.validate().is_err());
    }
}
