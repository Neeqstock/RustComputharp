use crate::color::RgbaColor;
use crate::keyboard::{KeyboardId, KeyPressState};
use crate::layout::LayoutType;
use crate::music::{AbsNotes, MidiNotes, ScaleCodes};
use crate::pfp::PfpInputMonitor;
use crate::midi::OutputMapping;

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
    pub guitar_voicing: GuitarVoicing,
    pub pressure: u8,
    pub output_mapping: OutputMapping,
    pub pfp_input: PfpInputMonitor,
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
    PfpBow,
    PfpPad,
    PfpGuitar,
    Touchpad,
    TouchpadPad,
    TouchpadGuitar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuitarVoicing {
    FullPolyphony,
    #[default]
    RowMonophony,
}

impl GuitarVoicing {
    pub const ALL: [Self; 2] = [Self::FullPolyphony, Self::RowMonophony];
}

impl std::fmt::Display for GuitarVoicing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::FullPolyphony => "Full polyphony",
            Self::RowMonophony => "One note per row",
        })
    }
}

impl BowModeView {
    pub const ALL: [Self; 7] = [
        Self::Off, Self::PfpBow, Self::PfpPad, Self::PfpGuitar,
        Self::Touchpad, Self::TouchpadPad, Self::TouchpadGuitar,
    ];

    pub fn is_pfp(self) -> bool {
        matches!(self, Self::PfpBow | Self::PfpPad | Self::PfpGuitar)
    }

    pub fn output_mapping_index(self) -> Option<usize> {
        Self::ALL.iter().position(|mode| *mode == self).and_then(|index| index.checked_sub(1))
    }

    pub fn is_touch_gated(self) -> bool {
        self.is_pfp() || self.is_touchpad()
    }

    pub fn is_touchpad(self) -> bool {
        matches!(self, Self::Touchpad | Self::TouchpadPad | Self::TouchpadGuitar)
    }

    pub fn is_guitar(self) -> bool {
        matches!(self, Self::PfpGuitar | Self::TouchpadGuitar)
    }

    pub fn is_speed_bow(self) -> bool {
        matches!(self, Self::PfpBow | Self::Touchpad)
    }
}

impl std::fmt::Display for BowModeView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Off => "Off",
            Self::PfpBow => "PFP bow",
            Self::PfpPad => "PFP pad",
            Self::PfpGuitar => "PFP guitar",
            Self::Touchpad => "Touchpad bow",
            Self::TouchpadPad => "Touchpad pad",
            Self::TouchpadGuitar => "Touchpad guitar",
        })
    }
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
            guitar_voicing: GuitarVoicing::default(),
            pressure: 127,
            output_mapping: OutputMapping::default(),
            pfp_input: PfpInputMonitor::default(),
            midi_output: None,
            master_pitch: 60,
            h_rule: 1,
            v_rule: 3,
        }
    }
}
