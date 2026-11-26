use crate::color::RgbaColor;
use crate::keyboard::{KeyboardId, KeyPressState};
use crate::layout::LayoutType;
use crate::music::{AbsNotes, MidiNotes, ScaleCodes};

/// Read-only view of instrument state for GUI rendering.
/// This is the deep module seam: the GUI depends on this, the core knows nothing about GUI.
#[derive(Debug, Clone)]
pub struct ViewModel {
    pub primary_keyboard: KeyboardView,
    pub secondary_keyboard: KeyboardView,
    pub layout_type: LayoutType,
    pub layout_name: String,
    pub scale: Option<ScaleView>,
    pub bow_mode: BowModeView,
    pub pressure: u8,
    pub midi_output: Option<String>,
    pub master_pitch: i32,
    pub h_rule: i32,
    pub v_rule: i32,
}

#[derive(Debug, Clone)]
pub struct KeyboardView {
    pub id: KeyboardId,
    pub octave: i32,
    pub transp: i32,
    pub is_active: bool,
    pub device_name: Option<String>,
    pub rows: Vec<Vec<KeyView>>,
    pub fun_keys: Vec<KeyView>,
}

#[derive(Debug, Clone)]
pub struct KeyView {
    pub text: String,
    pub key_code: u16,
    pub state: KeyPressState,
    pub midi_note: Option<MidiNotes>,
    pub key_type: crate::keyboard::KKeyType,
    pub background: RgbaColor,
    pub is_active_key: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScaleView {
    pub root: AbsNotes,
    pub code: ScaleCodes,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BowModeView {
    Off,
    Mouse,
    Phone,
}

impl ViewModel {
    pub fn empty() -> Self {
        Self {
            primary_keyboard: KeyboardView {
                id: KeyboardId::Primary,
                octave: 0,
                transp: 0,
                is_active: true,
                device_name: None,
                rows: Vec::new(),
                fun_keys: Vec::new(),
            },
            secondary_keyboard: KeyboardView {
                id: KeyboardId::Secondary,
                octave: 0,
                transp: 0,
                is_active: false,
                device_name: None,
                rows: Vec::new(),
                fun_keys: Vec::new(),
            },
            layout_type: LayoutType::Strings,
            layout_name: "Strings".to_string(),
            scale: None,
            bow_mode: BowModeView::Off,
            pressure: 127,
            midi_output: None,
            master_pitch: 60,
            h_rule: 1,
            v_rule: 3,
        }
    }
}
