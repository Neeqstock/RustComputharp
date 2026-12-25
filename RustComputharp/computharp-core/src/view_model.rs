use crate::color::RgbaColor;
use crate::keyboard::{KeyboardId, KeyPressState};
use crate::layout::LayoutPreset;
use crate::music::{AbsNotes, MidiNotes, ScaleCodes};
use crate::pfp::PfpInputMonitor;
use crate::midi::OutputMapping;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArpeggiatorEditorView {
    pub player: usize,
    pub name: String,
    pub offset: usize,
    pub length: usize,
    pub hidden_left: bool,
    pub hidden_right: bool,
    pub subdivision: u16,
    pub meter: crate::clock_view::ClockMeter,
}

impl Default for ArpeggiatorEditorView {
    fn default() -> Self {
        Self { player: 0, name: String::new(), offset: 0, length: 0, hidden_left: false,
            hidden_right: false, subdivision: 16, meter: Default::default() }
    }
}

#[derive(Debug, Clone)]
pub struct MappingEditorView {
    pub page: usize,
    pub slots: Vec<MappingSlotView>,
}

#[derive(Debug, Clone)]
pub struct MappingSlotView {
    pub key_code: u16,
    pub name: String,
    pub automatic_label: Option<[String; 2]>,
    pub enabled: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaybackView {
    Normal,
    Arpeggiator { pattern: String },
    Quantizer { subdivision: u16 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceOutputView {
    pub label: String,
    pub value: Option<u8>,
}

/// Read-only view of instrument state for GUI rendering.
/// This is the deep module seam: the GUI depends on this, the core knows nothing about GUI.
#[derive(Debug, Clone)]
pub struct ViewModel {
    pub surface_sources_swapped: bool,
    pub clock: crate::clock_view::ClockView,
    pub arpeggiator_editor: Option<ArpeggiatorEditorView>,
    pub mapping_editor: Option<MappingEditorView>,
    pub primary_keyboard: KeyboardView,
    pub secondary_keyboard: KeyboardView,
    pub keyboard_display: KeyboardDisplay,
    pub layout_preset: LayoutPreset,
    pub layout_name: String,
    pub scale: Option<ScaleView>,
    pub last_note: Option<MidiNotes>,
    pub bow_mode: BowModeView,
    pub mapping_bank: Option<String>,
    pub surface_outputs: [Vec<SurfaceOutputView>; 2],
    pub playback: PlaybackView,
    pub players: Option<[(BowModeView, u8); 2]>,
    pub guitar_voicing: GuitarVoicing,
    pub console: crate::console::ConsoleView,
    pub pressure: u8,
    pub output_source: ControlSource,
    pub output_held: bool,
    pub touchpad_held_position: Option<(f64, f64)>,
    pub modulation: u8,
    pub multitouch_distance: Option<u8>,
    pub multitouch_area: Option<u8>,
    pub output_mapping: OutputMapping,
    pub touchpad_output_mapping: OutputMapping,
    pub pfp_input: PfpInputMonitor,
    pub midi_output: Option<String>,
    pub player_outputs: Option<[Option<String>; 2]>,
    pub master_pitch: i32,
    pub numpad_banks: [u8; 2],
    pub numpad_programs: [u8; 2],
    pub h_rule: i32,
    pub v_rule: i32,
}

#[derive(Debug, Clone)]
pub struct KeyboardView {
    pub id: KeyboardId,
    pub selector_active: bool,
    pub mapping_banks_active: bool,
    pub octave: i32,
    pub transp: i32,
    pub is_active: bool,
    pub device_name: Option<String>,
    pub rows: Vec<Vec<KeyView>>,
    pub fun_keys: Vec<KeyView>,
    pub numpad: crate::numpad::NumpadConfig,
    pub numpad_appearance: [crate::numpad::PadAppearance; crate::numpad::NUMPAD_KEYS],
}

#[derive(Debug, Clone)]
pub struct KeyView {
    pub text: String,
    pub key_code: u16,
    pub state: KeyPressState,
    pub midi_note: Option<MidiNotes>,
    pub effective_note: Option<MidiNotes>,
    pub scale_degree: Option<&'static str>,
    pub key_type: crate::keyboard::KKeyType,
    pub background: RgbaColor,
    pub is_active_key: bool,
    pub is_drone: bool,
    pub arp_cell: Option<ArpeggiatorCell>,
    pub drum_label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArpeggiatorCell {
    pub enabled: bool,
    pub muted: bool,
    pub current: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyboardDisplay {
    pub labels: KeyLabels,
    pub centered: bool,
    /// Color intensity; the historical field name preserves settings compatibility.
    pub color_saturation: u8,
    pub color_scheme: KeyColorScheme,
    pub profile: KeyboardProfile,
    pub legends: KeyboardLegends,
    pub background_transparency: u8,
    pub screen_transparency: u8,
    pub key_transparency: u8,
    pub colored_key_transparency: u8,
    pub transparency_enabled: bool,
    pub wood_border: bool,
    /// None preserves the legacy background-linked opacity; Some overrides it.
    pub wood_plank: Option<bool>,
}

impl Default for KeyboardDisplay {
    fn default() -> Self {
        Self {
            labels: KeyLabels::Physical,
            centered: false,
            color_saturation: 70,
            color_scheme: KeyColorScheme::Colored,
            profile: KeyboardProfile::FullSizeIso,
            legends: KeyboardLegends::Italian,
            background_transparency: 0,
            screen_transparency: 0,
            key_transparency: 0,
            colored_key_transparency: 0,
            transparency_enabled: true,
            wood_border: false,
            wood_plank: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyLabels {
    #[default]
    Physical,
    Notes,
    Degrees,
}

impl KeyLabels {
    pub const ALL: [Self; 3] = [Self::Physical, Self::Notes, Self::Degrees];

    pub fn label(self) -> &'static str {
        match self { Self::Physical => "Physical keys", Self::Notes => "Note names", Self::Degrees => "Scale degrees" }
    }

    pub fn key(self) -> &'static str {
        match self { Self::Physical => "physical", Self::Notes => "notes", Self::Degrees => "degrees" }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key { "physical" => Some(Self::Physical), "notes" => Some(Self::Notes), "degrees" => Some(Self::Degrees), _ => None }
    }

    pub fn from_legacy(note_labels: bool) -> Self {
        if note_labels { Self::Notes } else { Self::Physical }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyColorScheme {
    #[default]
    Colored,
    Neutral,
}

impl KeyColorScheme {
    pub const ALL: [Self; 2] = [Self::Colored, Self::Neutral];

    pub fn name(self) -> &'static str {
        match self { Self::Colored => "Colored", Self::Neutral => "Neutral" }
    }

    pub fn key(self) -> &'static str {
        match self { Self::Colored => "colored", Self::Neutral => "neutral" }
    }

    pub fn from_key(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scheme| scheme.key() == value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyboardProfile {
    #[default]
    FullSizeIso,
    FullSizeAnsi,
    FullSizeJis,
    Tkl,
    Compact96,
    LaptopNumpadNav,
    Compact75,
    LaptopIntegratedIso,
}

impl KeyboardProfile {
    pub const ALL: [Self; 8] = [
        Self::FullSizeIso, Self::FullSizeAnsi, Self::FullSizeJis, Self::Tkl,
        Self::Compact96, Self::LaptopNumpadNav, Self::Compact75,
        Self::LaptopIntegratedIso,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::FullSizeIso => "Full ISO (105)",
            Self::FullSizeAnsi => "Full ANSI (104)",
            Self::FullSizeJis => "Full JIS (109)",
            Self::Tkl => "TKL (no numpad)",
            Self::Compact96 => "96% / 1800",
            Self::LaptopNumpadNav => "Laptop nav above numpad",
            Self::Compact75 => "75% compact",
            Self::LaptopIntegratedIso => "Laptop ISO integrated numpad",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::FullSizeIso => "full_iso",
            Self::FullSizeAnsi => "full_ansi",
            Self::FullSizeJis => "full_jis",
            Self::Tkl => "tkl",
            Self::Compact96 => "compact_96",
            Self::LaptopNumpadNav => "laptop_numpad_nav",
            Self::Compact75 => "compact_75",
            Self::LaptopIntegratedIso => "laptop_integrated_iso",
        }
    }

    pub fn has_numpad(self) -> bool {
        !matches!(self, Self::Tkl | Self::Compact75)
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|profile| profile.key() == key)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyboardLegends {
    #[default]
    Italian,
    Us,
    Uk,
    German,
    French,
    Spanish,
    Nordic,
    Japanese,
}

impl KeyboardLegends {
    pub const ALL: [Self; 8] = [
        Self::Italian, Self::Us, Self::Uk, Self::German,
        Self::French, Self::Spanish, Self::Nordic, Self::Japanese,
    ];

    pub fn shortcut_key(self, letter: u16) -> u16 {
        match (self, letter) {
            (Self::French, 0x41) => 0x51,
            (Self::French, 0x4D) => 0xC0,
            (Self::French, 0x51) => 0x41,
            (Self::French, 0x57) => 0x5A,
            _ => letter,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Italian => "Italian QWERTY",
            Self::Us => "US QWERTY",
            Self::Uk => "UK QWERTY",
            Self::German => "German QWERTZ",
            Self::French => "French AZERTY",
            Self::Spanish => "Spanish QWERTY",
            Self::Nordic => "Nordic",
            Self::Japanese => "Japanese JIS",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Italian => "it",
            Self::Us => "us",
            Self::Uk => "uk",
            Self::German => "de",
            Self::French => "fr",
            Self::Spanish => "es",
            Self::Nordic => "nordic",
            Self::Japanese => "jp",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|legends| legends.key() == key)
    }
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
    Bow,
    Pad,
    Guitar,
    PadHold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlSource {
    #[default]
    Touchpad,
    Pmp,
}

impl ControlSource {
    pub const ALL: [Self; 2] = [Self::Touchpad, Self::Pmp];

    pub fn index(self) -> usize {
        match self { Self::Touchpad => 0, Self::Pmp => 1 }
    }
}

impl std::fmt::Display for ControlSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self { Self::Touchpad => "Touchpad", Self::Pmp => "PMP" })
    }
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
    pub const ALL: [Self; 5] = [Self::Off, Self::Bow, Self::Pad, Self::Guitar, Self::PadHold];
    pub fn key(self) -> &'static str {
        match self { Self::Off => "keyboard", Self::Bow => "bow", Self::Pad => "pad", Self::Guitar => "guitar", Self::PadHold => "pad_hold" }
    }

    pub fn from_key(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.key() == value)
    }
    // Keep the persisted pre-merge bank order.
    pub const MAPPING_SLOTS: [(Self, ControlSource); 8] = [
        (Self::Bow, ControlSource::Pmp), (Self::Pad, ControlSource::Pmp),
        (Self::Guitar, ControlSource::Pmp), (Self::Bow, ControlSource::Touchpad),
        (Self::Pad, ControlSource::Touchpad), (Self::Guitar, ControlSource::Touchpad),
        (Self::PadHold, ControlSource::Pmp), (Self::PadHold, ControlSource::Touchpad),
    ];

    pub fn output_mapping_index(self) -> Option<usize> {
        Self::ALL.iter().position(|mode| *mode == self).and_then(|index| index.checked_sub(1))
    }

    pub fn is_touch_gated(self) -> bool {
        self != Self::Off
    }

    pub fn notes_require_touch(self) -> bool {
        self.is_touch_gated() && self != Self::PadHold
    }

    pub fn is_guitar(self) -> bool {
        self == Self::Guitar
    }

    pub fn is_speed_bow(self) -> bool {
        self == Self::Bow
    }
}

impl std::fmt::Display for BowModeView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Off => "Keyboard",
            Self::Bow => "Bow",
            Self::Pad => "Pad",
            Self::Guitar => "Guitar",
            Self::PadHold => "Pad Hold",
        })
    }
}

impl ViewModel {
    pub fn empty() -> Self {
        Self {
            surface_sources_swapped: false,
            arpeggiator_editor: None,
            mapping_editor: None,
            clock: crate::clock_view::ClockView {
                source: crate::arpeggiator::ClockSource::Internal,
                phase: None,
                meter: Default::default(),
                state: crate::clock_view::ClockViewState::Waiting,
            },
            primary_keyboard: KeyboardView {
                mapping_banks_active: false,
                selector_active: false,
                id: KeyboardId::Primary,
                octave: 0,
                transp: 0,
                is_active: true,
                device_name: None,
                rows: Vec::new(),
                fun_keys: Vec::new(),
                numpad: Default::default(),
                numpad_appearance: Default::default(),
            },
            secondary_keyboard: KeyboardView {
                mapping_banks_active: false,
                selector_active: false,
                id: KeyboardId::Secondary,
                octave: 0,
                transp: 0,
                is_active: false,
                device_name: None,
                rows: Vec::new(),
                fun_keys: Vec::new(),
                numpad: Default::default(),
                numpad_appearance: Default::default(),
            },
            keyboard_display: KeyboardDisplay::default(),
            layout_preset: LayoutPreset::Computharp,
            layout_name: "Computharp".to_string(),
            scale: None,
            last_note: None,
            bow_mode: BowModeView::Off,
            mapping_bank: None,
            surface_outputs: Default::default(),
            playback: PlaybackView::Normal,
            players: None,
            guitar_voicing: GuitarVoicing::default(),
            console: crate::console::ConsoleView {
                preview: crate::console::ConsolePreview::play_modes(BowModeView::Off),
                ..Default::default()
            },
            pressure: 127,
            output_source: ControlSource::Touchpad,
            output_held: false,
            touchpad_held_position: None,
            modulation: 0,
            multitouch_distance: None,
            multitouch_area: None,
            output_mapping: OutputMapping::default(),
            touchpad_output_mapping: OutputMapping::default(),
            pfp_input: PfpInputMonitor::default(),
            midi_output: None,
            player_outputs: None,
            master_pitch: 60,
            numpad_banks: [0; 2],
            numpad_programs: [0; 2],
            h_rule: 1,
            v_rule: 3,
        }
    }
}
