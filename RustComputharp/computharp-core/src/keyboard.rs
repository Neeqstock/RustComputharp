use crate::color::RgbaColor;
use crate::music::MidiNotes;

/// Which physical keyboard a key event belongs to.
/// Converted from Computharp.Modules.Keyboards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardId {
    Primary,
    Secondary,
    NaK, // Not a Keyboard
}

/// Type of a key: note or functional.
/// Converted from Computharp.Modules.KKeyTypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KKeyType {
    Note,
    Functional,
}

/// A single key mapping: physical key code -> MIDI note.
/// Converted from Computharp.Modules.KKey.
#[derive(Debug, Clone)]
pub struct KKey {
    pub text: String,
    pub key_code: u16,
    pub key_press_state: KeyPressState,
    pub midi_note: MidiNotes,
    pub key_type: KKeyType,
    pub base_background: RgbaColor,
}

impl KKey {
    pub fn new(text: String, key_code: u16, midi_note: MidiNotes, key_type: KKeyType) -> Self {
        Self {
            text,
            key_code,
            key_press_state: KeyPressState::Up,
            midi_note,
            key_type,
            base_background: RgbaColor::from_gray(0),
        }
    }
}

/// Key press state.
/// Converted from NITHemulation.Keyboard.LKeyPressStates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyPressState {
    Up,
    Down,
}

/// A keyboard with octave, transpose, and raw device association.
/// Converted from Computharp.Modules.Keyboard.
#[derive(Debug, Clone)]
pub struct Keyboard {
    pub octave: i32,
    pub transp: i32,
    pub raw_device_name: Option<String>,
    pub note_keys: Vec<Vec<KKey>>, // rows of keys
    pub fun_keys: Vec<KKey>,
}

impl Keyboard {
    pub fn new() -> Self {
        Self {
            octave: 0,
            transp: 0,
            raw_device_name: None,
            note_keys: Vec::new(),
            fun_keys: Vec::new(),
        }
    }

    /// Compute the effective MIDI note for a key, applying octave and transpose.
    pub fn effective_note(&self, base_note: MidiNotes) -> Option<MidiNotes> {
        if base_note == MidiNotes::NAN {
            return None;
        }
        let value = base_note.pitch_value() + self.transp + 12 * self.octave;
        MidiNotes::from_pitch_value(value)
    }
}
