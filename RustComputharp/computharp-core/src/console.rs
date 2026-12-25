//! Keyboard-driven console menu: a headless navigation model the GUI only draws.

use crate::input::NUMPAD_ENTER;
use crate::layout::{LayoutPreset, MAX_H_RULE, MAX_V_RULE, MAX_ROW_OFFSET, ROW_COUNT, step_rule};
use crate::numpad::{MidiSelection, NumpadBinding, PadSources};
use crate::music::{AbsNotes, ScaleCodes};
use crate::pfp::{PfpConfig, PfpInputMonitor};
use crate::surface_mapping::{self, MappingCard};
use crate::view_model::{BowModeView, ControlSource, KeyboardDisplay, KeyboardLegends, KeyboardProfile};
use crate::Instrument;

struct RootEntry {
    screen: ConsoleScreen,
    label: &'static str,
    path: &'static str,
    help: &'static str,
}

// Keep numbered shortcuts stable; navigation and presentation share this order.
const ROOT_ENTRIES: [RootEntry; 10] = [
    RootEntry {
        screen: ConsoleScreen::PlayMode, label: "Play mode", path: "play mode",
        help: "Performance: Keyboard, Bow, Pad, Guitar or Pad Hold.",
    },
    RootEntry {
        screen: ConsoleScreen::Sound, label: "Sound controls", path: "sound",
        help: "Performance: enable or disable Pad/Guitar X output.",
    },
    RootEntry {
        screen: ConsoleScreen::Surface, label: "Surface response", path: "surface",
        help: "Controllers: Bow response, border deadzone and per-source axis inversions.",
    },
    RootEntry {
        screen: ConsoleScreen::MidiOut, label: "MIDI output", path: "midi out",
        help: "Routing: controller destinations per source/mode and shared output rate.",
    },
    RootEntry {
        screen: ConsoleScreen::MidiIn, label: "PMP input", path: "pmp input",
        help: "Routing: PMP connection, channel, X/Y CCs and MIDI learn.",
    },
    RootEntry {
        screen: ConsoleScreen::Music, label: "Music: scale & layout", path: "music",
        help: "Music: shared scale, note layout and horizontal/vertical intervals.",
    },
    RootEntry {
        screen: ConsoleScreen::Mappings, label: "Configurations/Presets", path: "configurations/presets",
        help: "Presets: load, save, organize, import or export saved configurations.",
    },
    RootEntry {
        screen: ConsoleScreen::Keyboard, label: "Keyboard & players", path: "keyboard",
        help: "Keyboard: display options, multiplayer and per-keyboard numpad MIDI.",
    },
    RootEntry {
        screen: ConsoleScreen::ResetConfirm, label: "General reset", path: "general reset",
        help: "Maintenance: reset active settings after confirmation; saved presets are kept.",
    },
    RootEntry {
        screen: ConsoleScreen::Appearance, label: "Transparency", path: "transparency",
        help: "Adjust background, screen and keyboard transparency.",
    },
];
const MAX_NAME_CHARS: usize = 40;
const MAX_PATH_CHARS: usize = 1024;
const GUARD_STEP: i32 = 5;
const GUARD_RANGE: std::ops::RangeInclusive<u16> = 10..=100;
const FAST_STEP: i32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleKey {
    Digit(u8),
    Enter,
    Back,
    Up,
    Down,
    Left,
    Right,
    Plus,
    Minus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConsoleScreen {
    #[default]
    Root,
    PlayMode,
    MappingBanks,
    Sound,
    Surface,
    MidiOut,
    SurfaceCards,
    SurfaceCardEdit,
    MidiIn,
    MidiInExtra,
    Music,
    RowOffsets,
    Arpeggiator,
    ArpeggiatorSettings,
    Quantizer,
    Clock,
    Mappings,
    Keyboard,
    Appearance,
    Multiplayer,
    Numpad,
    NumpadCcBehavior,
    NumpadRouting,
    NumpadSwap,
    NumpadCards,
    Drums,
    ResetConfirm,
}

impl ConsoleScreen {
    fn parent(self) -> Option<(Self, usize)> {
        match self {
            Self::Root => None,
            Self::Multiplayer => Some((Self::Keyboard, 6)),
            Self::MappingBanks => Some((Self::Root, 0)),
            Self::Numpad => Some((Self::Keyboard, 7)),
            Self::NumpadCcBehavior => Some((Self::Numpad, 6)),
            Self::NumpadRouting => Some((Self::Keyboard, 8)),
            Self::NumpadSwap => Some((Self::NumpadRouting, 8)),
            Self::NumpadCards => Some((Self::Keyboard, 9)),
            Self::Drums => Some((Self::Keyboard, 10)),
            Self::RowOffsets => Some((Self::Music, 5)),
            Self::Arpeggiator => Some((Self::Music, 7)),
            Self::ArpeggiatorSettings => Some((Self::Arpeggiator, 8)),
            Self::Quantizer => Some((Self::Music, 8)),
            Self::Clock => Some((Self::Music, 9)),
            Self::SurfaceCards => Some((Self::MidiOut, 1)),
            Self::SurfaceCardEdit => Some((Self::SurfaceCards, 7)),
            Self::MidiInExtra => Some((Self::MidiIn, 8)),
            _ => ROOT_ENTRIES.iter().position(|entry| entry.screen == self)
                .map(|cursor| (Self::Root, cursor)),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Root => "computharp",
            Self::Multiplayer => "Multiplayer",
            Self::MappingBanks => "Mapping banks",
            Self::Numpad => "Numpad MIDI",
            Self::NumpadCcBehavior => "CC behavior",
            Self::NumpadRouting => "Numpad routing & look",
            Self::NumpadSwap => "Swap card keys",
            Self::NumpadCards => "Keypad cards",
            Self::Drums => "Drum layouts",
            Self::RowOffsets => "Row offsets",
            Self::Arpeggiator => "Arpeggiator",
            Self::ArpeggiatorSettings => "Gate and notes",
            Self::Quantizer => "Live quantizer",
            Self::Clock => "Clock",
            Self::SurfaceCards => "Surface mapping cards",
            Self::SurfaceCardEdit => "Edit surface card",
            Self::MidiInExtra => "PMP multitouch",
            _ => ROOT_ENTRIES.iter().find(|entry| entry.screen == self)
                .expect("root menu screen").label,
        }
    }

    fn breadcrumb(self) -> String {
        let segment = match self {
            Self::Root => "computharp",
            Self::Multiplayer => "multiplayer",
            Self::MappingBanks => "mapping banks",
            Self::Numpad => "numpad",
            Self::NumpadCcBehavior => "CC behavior",
            Self::NumpadRouting => "numpad routing & look",
            Self::NumpadSwap => "swap card keys",
            Self::NumpadCards => "keypad cards",
            Self::Drums => "drum layouts",
            Self::RowOffsets => "row offsets",
            Self::Arpeggiator => "arpeggiator",
            Self::ArpeggiatorSettings => "gate and notes",
            Self::Quantizer => "live quantizer",
            Self::Clock => "clock",
            Self::SurfaceCards => "surface cards",
            Self::SurfaceCardEdit => "edit card",
            Self::MidiInExtra => "multitouch",
            _ => ROOT_ENTRIES.iter().find(|entry| entry.screen == self)
                .expect("root menu screen").path,
        };
        match self.parent() {
            Some((parent, _)) => format!("{} > {segment}", parent.breadcrumb()),
            None => segment.to_string(),
        }
    }
}

/// Something the application must persist or mirror after a console action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleEvent {
    ExpressionRateChanged(u16),
    /// Surface response, guitar voicing or X output changed.
    SettingsChanged,
    /// Connect to the app's port at this index, or disconnect with `None`.
    InputRequested(Option<usize>),
    RefreshInputs,
    /// Apply this channel/X/Y mapping to the current PMP mode.
    InputConfigRequested(PfpConfig),
    LearnRequested(LearnAxis),
    /// The Configurations/Presets screen opened; refresh the preset list.
    MappingsOpened,
    MappingLoad(String),
    MappingSave(String),
    MappingDelete(String),
    MappingRename { from: String, to: String },
    MappingDuplicate { from: String, to: String },
    MappingImportFile(String),
    MappingExportFile { name: String, path: String },
    SaveArpeggiator { resolve_transition: bool },
    ArpeggiatorClockRequested(crate::arpeggiator::ClockSource),
    ArpeggiatorClockInputRequested(usize),
    ClockOutputRequested(bool),
    ResetSettings,
}

/// Text typed into the console, forwarded by the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKey {
    Char(char),
    Backspace,
    Left,
    Right,
    Enter,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditPurpose {
    MidiBank { player: usize, origin_active: bool },
    DrumNote { player: usize, key: u16, origin_active: bool },
    DrumLabel { player: usize, key: u16, note: Option<u8>, origin_active: bool },
    DrumCreate,
    DrumDuplicate,
    DrumRename,
    LayoutSave,
    ArpCreate,
    ArpRename,
    SaveAs,
    Duplicate,
    Rename,
    ImportFile,
    ExportFile,
    NumpadName,
    NumpadRgb,
    CardCreate,
    CardDuplicate,
    CardRename,
    SurfaceCardRename,
    MappingBankCreate,
    MappingBankRename,
}

const PAD_COLORS: [(&str, Option<[u8; 3]>); 10] = [
    ("Default", None), ("Red", Some([220, 65, 65])), ("Orange", Some([230, 135, 55])),
    ("Yellow", Some([225, 200, 65])), ("Green", Some([75, 180, 95])),
    ("Cyan", Some([65, 180, 190])), ("Blue", Some([75, 125, 220])),
    ("Purple", Some([155, 95, 205])), ("Pink", Some([225, 110, 165])),
    ("White", Some([225, 225, 225])),
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct TextEdit {
    purpose: EditPurpose,
    source: Option<String>,
    value: String,
    cursor: usize,
}

impl TextEdit {
    fn new(purpose: EditPurpose, source: Option<String>, value: String) -> Self {
        let cursor = value.len();
        Self { purpose, source, value, cursor }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LearnAxis {
    X,
    Y,
    Fingers,
    Distance,
    Area,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    BankPick,
    BankActivate,
    BankCreate,
    BankRename,
    BankMode,
    MappingSource,
    InvertX,
    InvertY,
    Guard,
    XOutput,
    Sensitivity,
    Smoothing,
    Deadzone,
    MultitouchGuard,
    MultitouchEnabled(usize),
    Input,
    Refresh,
    Disconnect,
    Channel,
    XCc,
    YCc,
    MultitouchInputMenu,
    FingersCc,
    DistanceCc,
    AreaCc,
    ApplyInput,
    ResetInput,
    LearnX,
    LearnY,
    LearnFingers,
    LearnDistance,
    LearnArea,
    ScaleRoot,
    ScaleType,
    Layout,
    LayoutSave,
    HRule,
    VRule,
    RowOffsetsMenu,
    ArpMenu,
    ArpEnabled,
    ArpScope,
    ArpTempo,
    ArpSubdivision,
    ArpGate,
    ArpPlayer,
    ArpPattern,
    ArpEdit,
    ArpCreate,
    ArpRename,
    ArpGateSource,
    ArpNoteMode,
    ArpSettingsMenu,
    ArpClockSource,
    ArpClockInput,
    ArpClockRefresh,
    ClockOutput,
    ClockMenu,
    ClockNumerator,
    ClockDenominator,
    QuantizerMenu,
    QuantizerEnabled,
    QuantizerSubdivision,
    QuantizerRelease,
    RowOffset(usize),
    ResetRowOffsets,
    MappingPick,
    MappingLoad,
    MappingSaveAs,
    MappingDuplicate,
    MappingRename,
    MappingDelete,
    MappingImport,
    MappingExport,
    KeyLabels,
    KeyAlignment,
    KeyProfile,
    KeyLegends,
    KeySaturation,
    KeyColors,
    BackgroundTransparency,
    ScreenTransparency,
    KeyTransparency,
    ColoredKeyTransparency,
    TransparencyEnabled,
    WoodBorder,
    WoodPlank,
    SwapSurfaceSources,
    MultiplayerMenu,
    MultiplayerEnabled,
    PlayerOneMode,
    PlayerTwoMode,
    PlayerOneChannel,
    PlayerTwoChannel,
    NumpadMenu,
    NumpadRoutingMenu,
    NumpadPlayer,
    NumpadDigit,
    NumpadKind,
    NumpadNumber,
    NumpadOn,
    NumpadOff,
    NumpadToggle,
    NumpadCcBehaviorMenu,
    NumpadSendOn,
    NumpadSendOff,
    NumpadOnSource,
    NumpadOffSource,
    NumpadChannel,
    NumpadOutput,
    DrumOutput,
    DrumMenu,
    DrumPick,
    DrumActivate,
    DrumCreate,
    DrumDuplicate,
    DrumRename,
    DrumDelete,
    NumpadName,
    NumpadColor,
    NumpadRgb,
    NumpadCardsMenu,
    NumpadScope,
    CardPick,
    CardActivate,
    CardCreate,
    CardDuplicate,
    CardRename,
    CardDelete,
    CardMoveUp,
    CardMoveDown,
    NumpadSwapMenu,
    NumpadSwapTarget,
    NumpadSwapConfirm,
    CardAssign,
    SurfaceCardsMenu,
    SurfacePick,
    SurfaceCreate,
    SurfaceDuplicate,
    SurfaceRename,
    SurfaceDelete,
    SurfaceMoveUp,
    SurfaceMoveDown,
    SurfaceEdit,
    SurfaceCardSource,
    SurfaceCardTarget,
    SurfaceCardEnabled,
    SurfaceCardInvert,
    SurfaceCardRelease,
    SurfaceCardDefault,
    SurfaceCardAssign,
}

#[derive(Debug, Clone)]
struct MappingEditorState {
    page: usize,
    selected: Option<usize>,
    mode: BowModeView,
    origin_screen: ConsoleScreen,
    origin_cursor: usize,
    origin_active: bool,
    origin_source: ControlSource,
}

#[derive(Debug, Clone, Default)]
pub struct ConsoleState {
    pub(crate) mapping_source: ControlSource,
    pub(crate) active: bool,
    pub(crate) show_scale_types: bool,
    pub(crate) preview_numpad_player: Option<usize>,
    temporary_preview: Option<(std::time::Instant, ConsolePreview)>,
    scale_shortcut_preview: Option<std::time::Instant>,
    pub(crate) screen: ConsoleScreen,
    pub(crate) cursor: usize,
    message: Option<String>,
    pub(crate) events: Vec<ConsoleEvent>,
    /// Ports owned by the application, mirrored here so the menu can cycle them.
    ports: Vec<String>,
    port_selected: Option<usize>,
    pending_port: Option<Option<usize>>,
    pending_input: Option<PfpConfig>,
    mapping_names: Vec<String>,
    mapping_selected: usize,
    edit: Option<TextEdit>,
    confirm_delete: bool,
    numpad_player: usize,
    numpad_digit: usize,
    numpad_fixed: bool,
    card_index: usize,
    drum_index: usize,
    surface_card_index: usize,
    bank_index: usize,
    mapping_editor: Option<MappingEditorState>,
    swap_target: usize,
    pub(crate) arp_player: usize,
    pub(crate) arp_pattern_cursor: usize,
    arp_clock_port: Option<usize>,
    arp_clock_pending_port: Option<usize>,
    clock_output_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleEntry {
    pub label: String,
    pub value: Option<String>,
    /// Left/Right and +/- change this entry's value.
    pub editable: bool,
    pub current: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConsoleView {
    pub active: bool,
    pub breadcrumb: String,
    pub entries: Vec<ConsoleEntry>,
    pub cursor: usize,
    pub message: Option<String>,
    /// Read-only status lines drawn under the entries.
    pub footer: Vec<String>,
    /// Conflicts requiring prominent presentation.
    pub warnings: Vec<String>,
    /// Text being typed: prompt and current value.
    pub edit: Option<(String, String)>,
    pub edit_digits_only: bool,
    /// Byte offset at a UTF-8 character boundary in the edit value.
    pub edit_cursor: Option<usize>,
    pub preview: ConsolePreview,
    pub numpad_card_names: [String; 2],
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConsolePreview {
    pub title: String,
    pub entries: Vec<String>,
    pub selected: usize,
}

impl ConsolePreview {
    pub(crate) fn play_modes(current: BowModeView) -> Self {
        Self {
            title: "PLAY MODE".into(),
            entries: BowModeView::ALL.iter().map(ToString::to_string).collect(),
            selected: BowModeView::ALL.iter().position(|mode| *mode == current).unwrap_or(0),
        }
    }
}

/// Maps a raw key to a console key. Every numpad key is reserved while the
/// console is open so the scale selectors cannot fire underneath it.
pub(crate) fn console_key(code: u16) -> Option<Option<ConsoleKey>> {
    match code {
        0x60..=0x69 => Some(Some(ConsoleKey::Digit((code - 0x60) as u8))),
        NUMPAD_ENTER | 0x0D => Some(Some(ConsoleKey::Enter)),
        0x08 => Some(Some(ConsoleKey::Back)),
        0x6B => Some(Some(ConsoleKey::Plus)),
        0x6D => Some(Some(ConsoleKey::Minus)),
        0x6A | 0x6C | 0x6E | 0x6F => Some(None),
        0x25 => Some(Some(ConsoleKey::Left)),
        0x26 => Some(Some(ConsoleKey::Up)),
        0x27 => Some(Some(ConsoleKey::Right)),
        0x28 => Some(Some(ConsoleKey::Down)),
        _ => None,
    }
}

impl Instrument {
    pub fn output_source(&self) -> ControlSource { self.console.mapping_source }

    pub fn set_output_source(&mut self, source: ControlSource) {
        self.console.mapping_source = source;
        self.console.message = None;
    }
    pub fn keyboard_display(&self) -> KeyboardDisplay {
        self.keyboard_display
    }

    pub fn set_keyboard_display(&mut self, display: KeyboardDisplay) {
        self.keyboard_display = display;
    }
    pub fn console_active(&self) -> bool {
        self.console.active
    }

    pub fn set_console_active(&mut self, active: bool) {
        if self.console.active == active {
            return;
        }
        if active { self.reset_numpad(); }
        if active && (self.multiplayer.enabled || self.bow_mode == BowModeView::PadHold) { self.suspend_midi_for_console(); }
        self.console.active = active;
        self.console.show_scale_types = false;
        self.console.preview_numpad_player = None;
        // A held Return or selector must not leak across the two modes.
        self.alt_selector = false;
        if active && !self.multiplayer.enabled { self.selector_keys.clear(); }
        if !self.multiplayer.enabled && self.bow_mode.is_touch_gated() {
            self.suspend_pfp_touch();
        }
    }

    pub fn toggle_console(&mut self) {
        if self.console.mapping_editor.is_some() && !self.console.active {
            self.close_mapping_editor();
            return;
        }
        self.set_console_active(!self.console.active);
    }

    /// Actions to persist since the last call.
    pub fn take_console_events(&mut self) -> Vec<ConsoleEvent> {
        std::mem::take(&mut self.console.events)
    }

    /// Mirrors the application's MIDI input list; `selected` indexes `ports`.
    pub fn set_console_ports(&mut self, ports: Vec<String>, selected: Option<usize>) {
        if self.console.ports != ports || self.console.port_selected != selected {
            self.console.ports = ports;
            self.console.port_selected = selected;
            self.console.pending_port = None;
            self.console.arp_clock_pending_port = None;
        }
    }

    pub fn set_console_clock_port(&mut self, selected: Option<usize>) {
        if self.console.arp_clock_port != selected {
            self.console.arp_clock_port = selected;
            self.console.arp_clock_pending_port = None;
        }
    }

    pub fn set_console_clock_output(&mut self, enabled: bool) {
        self.console.clock_output_enabled = enabled;
    }

    pub fn clear_pending_clock_port(&mut self) { self.console.arp_clock_pending_port = None; }

    /// Mirrors the saved mapping presets; `selected` keeps the cursor on that name.
    pub fn set_console_mappings(&mut self, names: Vec<String>, selected: Option<&str>) {
        let previous = self.console.mapping_names.get(self.console.mapping_selected).cloned();
        let wanted = selected.map(str::to_string).or(previous);
        self.console.mapping_selected = wanted
            .and_then(|name| names.iter().position(|candidate| *candidate == name))
            .unwrap_or(0);
        self.console.mapping_names = names;
        self.console.confirm_delete = false;
    }

    /// Shows the result of an application action under the current menu.
    pub fn set_console_message(&mut self, message: Option<String>) {
        self.console.message = message;
    }

    pub(crate) fn preview_multitouch(&mut self, player: usize, enabled: bool) {
        self.console.temporary_preview = Some((std::time::Instant::now(), ConsolePreview {
            title: format!("KB{} MULTITOUCH", player + 1),
            entries: vec!["OFF".into(), "ON".into()],
            selected: usize::from(enabled),
        }));
    }

    pub(crate) fn preview_quantizer(&mut self, enabled: bool) {
        self.console.temporary_preview = Some((std::time::Instant::now(), ConsolePreview {
            title: "QUANTIZER".into(),
            entries: vec!["OFF".into(), "ON".into()],
            selected: usize::from(enabled),
        }));
    }

    pub(crate) fn preview_scale_shortcut(&mut self) {
        self.console.scale_shortcut_preview = Some(std::time::Instant::now());
    }

    pub fn toggle_transparency(&mut self) {
        self.keyboard_display.transparency_enabled = !self.keyboard_display.transparency_enabled;
        self.console.events.push(ConsoleEvent::SettingsChanged);
    }

    pub(crate) fn follow_numpad_card(&mut self, player: usize) {
        let selected = self.numpad_deck().selected[player];
        if let Some(index) = self.numpad_deck().cards.iter().position(|card| card.id == selected) {
            self.console.numpad_player = player;
            self.console.card_index = index;
            self.console.confirm_delete = false;
            self.console.message = None;
            if self.console.active {
                self.console.temporary_preview = Some((std::time::Instant::now(),
                    self.numpad_cards_preview(Some(player), selected)));
            }
        }
    }

    pub fn console_editing(&self) -> bool {
        self.console.edit.is_some()
    }

    pub fn transient_prompt_open(&self) -> bool {
        self.console.edit.as_ref().is_some_and(|edit| matches!(edit.purpose,
            EditPurpose::MidiBank { .. } | EditPurpose::DrumNote { .. } | EditPurpose::DrumLabel { .. }))
    }

    pub(crate) fn open_midi_bank_prompt(&mut self, player: usize) {
        let origin_active = self.console.active;
        self.set_console_active(true);
        self.console.message = None;
        self.console.edit = Some(TextEdit::new(EditPurpose::MidiBank { player, origin_active }, None, String::new()));
    }

    pub(crate) fn open_drum_key_prompt(&mut self, player: usize, key: u16) {
        let origin_active = self.console.active;
        let binding = self.drum_library.layout(self.drum_library.selected[player])
            .and_then(|layout| layout.key(key));
        let value = binding.and_then(|binding| binding.note).map_or_else(String::new, |note| note.to_string());
        self.set_console_active(true);
        self.console.message = None;
        self.console.edit = Some(TextEdit::new(EditPurpose::DrumNote { player, key, origin_active }, None, value));
    }

    /// Feeds typed text to the open prompt; ignored when no prompt is open.
    pub fn console_edit_key(&mut self, key: EditKey) {
        let Some(edit) = &mut self.console.edit else { return };
        match key {
            EditKey::Char(c) => {
                let is_path = matches!(edit.purpose, EditPurpose::ImportFile | EditPurpose::ExportFile);
                let allowed = if matches!(edit.purpose, EditPurpose::MidiBank { .. } | EditPurpose::DrumNote { .. }) {
                    c.is_ascii_digit()
                } else if edit.purpose == EditPurpose::NumpadRgb {
                    c.is_ascii_hexdigit()
                } else if is_path || matches!(edit.purpose, EditPurpose::ArpRename | EditPurpose::NumpadName | EditPurpose::CardCreate | EditPurpose::CardDuplicate | EditPurpose::CardRename | EditPurpose::SurfaceCardRename | EditPurpose::MappingBankCreate | EditPurpose::MappingBankRename | EditPurpose::DrumLabel { .. }) {
                    !c.is_control()
                } else {
                    c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')
                };
                let limit = if is_path { MAX_PATH_CHARS } else if matches!(edit.purpose, EditPurpose::NumpadName | EditPurpose::CardCreate | EditPurpose::CardDuplicate | EditPurpose::CardRename) {
                    crate::numpad::MAX_PAD_NAME_CHARS
                } else if edit.purpose == EditPurpose::NumpadRgb { 6 } else { MAX_NAME_CHARS };
                if allowed && edit.value.chars().count() < limit {
                    edit.value.insert(edit.cursor, c);
                    edit.cursor += c.len_utf8();
                }
            }
            EditKey::Backspace => {
                if let Some((previous, _)) = edit.value[..edit.cursor].char_indices().next_back() {
                    edit.value.drain(previous..edit.cursor);
                    edit.cursor = previous;
                }
            }
            EditKey::Left => {
                if let Some((previous, _)) = edit.value[..edit.cursor].char_indices().next_back() {
                    edit.cursor = previous;
                }
            }
            EditKey::Right => {
                if let Some(c) = edit.value[edit.cursor..].chars().next() {
                    edit.cursor += c.len_utf8();
                }
            }
            EditKey::Cancel => {
                let origin = match edit.purpose {
                    EditPurpose::MidiBank { origin_active, .. } | EditPurpose::DrumNote { origin_active, .. }
                    | EditPurpose::DrumLabel { origin_active, .. } => Some(origin_active),
                    _ => None,
                };
                self.console.edit = None;
                if let Some(active) = origin {
                    self.console.message = None;
                    self.set_console_active(active);
                }
            }
            EditKey::Enter => {
                let TextEdit { purpose, source, value, .. } = edit.clone();
                if let EditPurpose::MidiBank { player, origin_active } = purpose {
                    match value.parse::<u8>().ok().filter(|bank| *bank <= 127) {
                        Some(bank) => {
                            self.select_midi_bank(player, bank);
                            self.console.edit = None;
                            self.console.message = None;
                            self.set_console_active(origin_active);
                        }
                        None => self.console.message = Some("Enter a MIDI bank number from 0 to 127".into()),
                    }
                    return;
                }
                if let EditPurpose::DrumNote { player, key, origin_active } = purpose {
                    let note = if value.is_empty() { None } else {
                        match value.parse::<u8>().ok().filter(|note| *note <= 127) {
                            Some(note) => Some(note),
                            None => {
                                self.console.message = Some("Enter a MIDI note from 0 to 127, or leave blank to disable".into());
                                return;
                            }
                        }
                    };
                    let label = self.drum_library.layout(self.drum_library.selected[player])
                        .and_then(|layout| layout.key(key)).map_or_else(String::new, |binding| binding.label.clone());
                    self.console.message = None;
                    self.console.edit = Some(TextEdit::new(EditPurpose::DrumLabel { player, key, note, origin_active }, None, label));
                    return;
                }
                if let EditPurpose::DrumLabel { player, key, note, origin_active } = purpose {
                    let mut library = self.drum_library.clone();
                    let id = library.selected[player];
                    let layout = library.layouts.iter_mut().find(|layout| layout.id == id).expect("validated drum layout");
                    if let Some(binding) = layout.keys.iter_mut().find(|binding| binding.key_code == key) {
                        binding.note = note;
                        binding.label = value;
                    } else {
                        layout.keys.push(crate::drums::DrumKey { key_code: key, note, label: value });
                    }
                    match self.configure_drum_library(library) {
                        Ok(()) => {
                            self.console.edit = None;
                            self.console.message = None;
                            self.console.events.push(ConsoleEvent::SettingsChanged);
                            self.set_console_active(origin_active);
                        }
                        Err(error) => self.console.message = Some(error),
                    }
                    return;
                }
                if matches!(purpose, EditPurpose::DrumCreate | EditPurpose::DrumDuplicate | EditPurpose::DrumRename) {
                    let mut library = self.drum_library.clone();
                    let name = value.trim().to_string();
                    let index = self.console.drum_index;
                    let result = if purpose == EditPurpose::DrumRename {
                        match library.layouts.get_mut(index) {
                            Some(layout) => { layout.name = name; Ok(index) }
                            None => Err("No drum layout selected".into()),
                        }
                    } else {
                        let next = library.layouts.iter().map(|layout| layout.id).max().unwrap_or(0).checked_add(1)
                            .ok_or_else(|| "No drum layout IDs available".to_string());
                        next.and_then(|id| {
                            let keys = if purpose == EditPurpose::DrumDuplicate {
                                library.layouts.get(index).ok_or("No drum layout selected")?.keys.clone()
                            } else { Vec::new() };
                            library.layouts.push(crate::drums::DrumLayout { id, name, keys });
                            Ok(library.layouts.len() - 1)
                        })
                    };
                    match result.and_then(|index| self.configure_drum_library(library).map(|()| index)) {
                        Ok(index) => {
                            self.console.drum_index = index;
                            self.console.edit = None;
                            self.console.message = None;
                            self.console.events.push(ConsoleEvent::SettingsChanged);
                        }
                        Err(error) => self.console.message = Some(error),
                    }
                    return;
                }
                if purpose == EditPurpose::LayoutSave {
                    match self.save_layout(value.trim().into()) {
                        Ok(()) => {
                            self.console.edit = None;
                            self.console.message = None;
                            self.console.events.push(ConsoleEvent::SettingsChanged);
                        }
                        Err(error) => self.console.message = Some(error),
                    }
                    return;
                }
                if purpose == EditPurpose::ArpCreate {
                    match self.create_arpeggiator_pattern(self.console.arp_player, value.trim().into()) {
                        Ok(()) => {
                            self.console.edit = None;
                            self.console.message = None;
                            self.set_console_active(false);
                        }
                        Err(error) => self.console.message = Some(error),
                    }
                    return;
                }
                if purpose == EditPurpose::ArpRename {
                    let player = self.arpeggiator_editor_view().map_or(self.console.arp_player, |editor| editor.player);
                    match self.rename_arpeggiator_pattern(player, value.trim().into()) {
                        Ok(()) => { self.console.edit = None; self.console.message = None; }
                        Err(error) => self.console.message = Some(error),
                    }
                    return;
                }
                if purpose == EditPurpose::SurfaceCardRename {
                    let mut cards = self.current_surface_cards();
                    if let Some(card) = cards.get_mut(self.console.surface_card_index) {
                        card.name = value.trim().into();
                        if self.save_surface_cards(cards) { self.console.edit = None; }
                    }
                    return;
                }
                if matches!(purpose, EditPurpose::MappingBankCreate | EditPurpose::MappingBankRename) {
                    let mut library = self.mapping_library().clone();
                    let result = if purpose == EditPurpose::MappingBankCreate {
                        library.create(value.trim().into(), BowModeView::Pad)
                    } else {
                        library.banks.get(self.console.bank_index).map(|bank| bank.id)
                            .ok_or_else(|| "No bank selected".to_string())
                            .and_then(|id| library.rename(id, value.trim().into()).map(|()| id))
                    }.and_then(|id| self.configure_mapping_library(library).map(|()| id));
                    match result {
                        Ok(id) => {
                            self.console.bank_index = self.mapping_library().banks.iter()
                                .position(|bank| bank.id == id).expect("created bank");
                            self.console.edit = None;
                            self.console.message = None;
                            self.console.events.push(ConsoleEvent::SettingsChanged);
                        }
                        Err(error) => self.console.message = Some(error),
                    }
                    return;
                }
                if matches!(purpose, EditPurpose::CardCreate | EditPurpose::CardDuplicate | EditPurpose::CardRename) {
                    let id = self.numpad_deck().cards.get(self.console.card_index).map(|card| card.id);
                    let result = match purpose {
                        EditPurpose::CardCreate => self.create_numpad_card(value.trim().into(), self.console.numpad_player, None),
                        EditPurpose::CardDuplicate => self.create_numpad_card(value.trim().into(), self.console.numpad_player, id),
                        _ => id.ok_or_else(|| "No card selected".to_string())
                            .and_then(|id| self.rename_numpad_card(id, value.trim().into()).map(|()| id)),
                    };
                    match result {
                        Ok(id) => {
                            self.console.card_index = self.numpad_deck().cards.iter().position(|card| card.id == id).unwrap_or(0);
                            self.console.edit = None;
                            self.console.message = None;
                            self.console.events.push(ConsoleEvent::SettingsChanged);
                        }
                        Err(error) => self.console.message = Some(error),
                    }
                    return;
                }
                if matches!(purpose, EditPurpose::NumpadName | EditPurpose::NumpadRgb) {
                    let mut appearance = self.numpad_appearance();
                    let pad = &mut appearance[self.console.numpad_player][self.console.numpad_digit];
                    if purpose == EditPurpose::NumpadName {
                        pad.name = value.trim().to_string();
                    } else if value.is_empty() {
                        pad.color = None;
                    } else {
                        if value.len() != 6 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                            self.console.message = Some("Enter six hexadecimal digits (RRGGBB), or leave blank for default".into());
                            return;
                        }
                        let number = u32::from_str_radix(&value, 16).expect("validated hexadecimal color");
                        pad.color = Some([(number >> 16) as u8, (number >> 8) as u8, number as u8]);
                    }
                    match self.set_numpad_appearance(appearance) {
                        Ok(()) => {
                            self.console.edit = None;
                            self.console.message = None;
                            self.console.events.push(ConsoleEvent::SettingsChanged);
                        }
                        Err(error) => self.console.message = Some(error),
                    }
                    return;
                }
                if value.trim().is_empty() {
                    self.console.message = Some(if matches!(purpose, EditPurpose::ImportFile | EditPurpose::ExportFile) {
                        "Type a file path first".into()
                    } else {
                        "Type a name first".into()
                    });
                    return;
                }
                let value = if matches!(purpose, EditPurpose::ImportFile | EditPurpose::ExportFile) {
                    value
                } else {
                    value.trim().to_string()
                };
                self.console.edit = None;
                self.console.message = None;
                self.console.events.push(match (purpose, source) {
                    (EditPurpose::SaveAs, _) => ConsoleEvent::MappingSave(value),
                    (EditPurpose::Duplicate, Some(from)) => ConsoleEvent::MappingDuplicate { from, to: value },
                    (EditPurpose::Rename, Some(from)) => ConsoleEvent::MappingRename { from, to: value },
                    (EditPurpose::ImportFile, _) => ConsoleEvent::MappingImportFile(value),
                    (EditPurpose::ExportFile, Some(name)) => ConsoleEvent::MappingExportFile { name, path: value },
                    _ => return,
                });
            }
        }
    }

    fn selected_mapping(&self) -> Option<String> {
        self.console.mapping_names.get(self.console.mapping_selected).cloned()
    }

    pub(crate) fn open_clock_menu(&mut self) {
        if self.arpeggiator_editor_open() {
            self.console.message = Some("Close the arpeggiator editor before opening Clock".into());
            return;
        }
        self.set_console_active(true);
        self.console_go(ConsoleScreen::Clock, 0);
    }

    pub fn expression_rate(&self) -> u16 {
        self.expression_hz
    }

    pub fn set_expression_rate(&mut self, hz: u16) -> Result<(), String> {
        self.midi_port.set_expression_rate(hz)?;
        self.expression_hz = hz;
        Ok(())
    }

    fn rows(&self) -> Vec<Row> {
        match self.console.screen {
            ConsoleScreen::MappingBanks => {
                let mut rows = vec![Row::BankPick, Row::BankActivate, Row::BankCreate, Row::BankRename, Row::BankMode];
                if self.multiplayer_enabled() { rows.insert(0, Row::MappingSource); }
                rows
            }
            ConsoleScreen::Sound => vec![Row::XOutput],
            ConsoleScreen::Music => vec![Row::ScaleRoot, Row::ScaleType, Row::Layout, Row::HRule, Row::VRule,
                Row::RowOffsetsMenu, Row::LayoutSave, Row::ArpMenu, Row::QuantizerMenu, Row::ClockMenu],
            ConsoleScreen::RowOffsets => vec![Row::RowOffset(0), Row::RowOffset(1), Row::RowOffset(2),
                Row::RowOffset(3), Row::RowOffset(4), Row::ResetRowOffsets],
            ConsoleScreen::Arpeggiator => vec![Row::ArpEnabled, Row::ClockMenu, Row::ArpSubdivision,
                Row::ArpGate, Row::ArpPlayer, Row::ArpPattern, Row::ArpEdit, Row::ArpCreate, Row::ArpSettingsMenu,
                Row::ArpRename],
            ConsoleScreen::ArpeggiatorSettings => vec![Row::ArpPlayer, Row::ArpGateSource, Row::ArpNoteMode, Row::ArpScope],
            ConsoleScreen::Clock => vec![Row::ArpClockSource, Row::ArpTempo, Row::ClockNumerator,
                Row::ClockDenominator, Row::ArpClockInput, Row::ArpClockRefresh, Row::ClockOutput],
            ConsoleScreen::Quantizer => vec![Row::QuantizerEnabled, Row::QuantizerSubdivision, Row::QuantizerRelease],
            ConsoleScreen::Keyboard => vec![
                Row::KeyLabels, Row::KeyAlignment, Row::KeyProfile, Row::KeyLegends, Row::KeySaturation, Row::KeyColors,
                Row::MultiplayerMenu,
                Row::NumpadMenu,
                Row::NumpadRoutingMenu,
                Row::NumpadCardsMenu,
                Row::DrumMenu,
            ],
            ConsoleScreen::Appearance => vec![Row::BackgroundTransparency, Row::ScreenTransparency,
                Row::KeyTransparency, Row::ColoredKeyTransparency, Row::TransparencyEnabled, Row::WoodBorder, Row::WoodPlank],
            ConsoleScreen::Multiplayer => vec![
                Row::MultiplayerEnabled, Row::PlayerOneMode, Row::PlayerOneChannel,
                Row::PlayerTwoMode, Row::PlayerTwoChannel,
            ],
            ConsoleScreen::Numpad => vec![Row::NumpadPlayer, Row::NumpadDigit,
                Row::NumpadKind, Row::NumpadNumber, Row::NumpadOn, Row::NumpadOff,
                if matches!(self.numpad_configs()[self.console.numpad_player].keys[self.console.numpad_digit],
                    NumpadBinding::Cc { .. }) { Row::NumpadCcBehaviorMenu } else { Row::NumpadToggle },
                Row::NumpadOnSource, Row::NumpadOffSource, Row::NumpadScope],
            ConsoleScreen::NumpadCcBehavior => vec![Row::NumpadToggle, Row::NumpadSendOn, Row::NumpadSendOff],
            ConsoleScreen::NumpadRouting => vec![Row::NumpadPlayer, Row::NumpadChannel, Row::NumpadOutput,
                Row::NumpadDigit, Row::NumpadName, Row::NumpadColor, Row::NumpadRgb, Row::NumpadScope,
                Row::NumpadSwapMenu, Row::DrumOutput],
            ConsoleScreen::NumpadSwap => vec![Row::NumpadSwapTarget, Row::NumpadSwapConfirm],
            ConsoleScreen::NumpadCards => vec![Row::CardPick, Row::CardActivate, Row::CardCreate,
                Row::CardDuplicate, Row::CardRename, Row::CardDelete, Row::CardMoveUp,
                Row::CardMoveDown, Row::CardAssign],
            ConsoleScreen::Drums => vec![Row::NumpadPlayer, Row::DrumPick, Row::DrumActivate,
                Row::DrumCreate, Row::DrumDuplicate, Row::DrumRename, Row::DrumDelete, Row::DrumOutput],
            ConsoleScreen::SurfaceCards => vec![Row::SurfacePick, Row::SurfaceCreate, Row::SurfaceDuplicate,
                Row::SurfaceRename, Row::SurfaceDelete, Row::SurfaceMoveUp, Row::SurfaceMoveDown,
                Row::SurfaceEdit, Row::MappingSource],
            ConsoleScreen::SurfaceCardEdit => {
                let mut rows = vec![Row::SurfaceCardSource, Row::SurfaceCardTarget,
                    Row::SurfaceCardEnabled, Row::SurfaceCardInvert, Row::SurfaceCardRelease, Row::SurfaceCardDefault];
                if self.console.mapping_editor.is_some() {
                    rows.push(Row::SurfaceRename);
                    if !self.mapping_library_active { rows.push(Row::SurfaceCardAssign); }
                    rows.push(Row::SurfaceDelete);
                }
                rows
            }
            ConsoleScreen::Mappings => vec![
                Row::MappingPick, Row::MappingLoad, Row::MappingSaveAs, Row::MappingDuplicate,
                Row::MappingRename, Row::MappingDelete, Row::MappingImport, Row::MappingExport,
            ],
            ConsoleScreen::Surface => vec![
                Row::Sensitivity, Row::Smoothing, Row::Deadzone, Row::MappingSource, Row::InvertX, Row::InvertY,
                Row::MultitouchGuard, Row::MultitouchEnabled(0), Row::MultitouchEnabled(1),
                Row::SwapSurfaceSources,
            ],
            ConsoleScreen::MidiOut => vec![Row::Guard, Row::SurfaceCardsMenu],
            ConsoleScreen::MidiIn if self.mapping_library_active || self.mode_for_source(ControlSource::Pmp).is_touch_gated() => vec![
                Row::Input, Row::Refresh, Row::Disconnect, Row::Channel, Row::XCc, Row::YCc,
                Row::ApplyInput, Row::ResetInput, Row::MultitouchInputMenu,
            ],
            ConsoleScreen::MidiIn => vec![Row::Input, Row::Refresh, Row::Disconnect],
            ConsoleScreen::MidiInExtra => vec![Row::FingersCc, Row::DistanceCc, Row::AreaCc,
                Row::LearnX, Row::LearnY, Row::LearnFingers, Row::LearnDistance, Row::LearnArea, Row::ApplyInput],
            ConsoleScreen::Root | ConsoleScreen::PlayMode | ConsoleScreen::ResetConfirm => Vec::new(),
        }
    }

    fn console_len(&self) -> usize {
        match self.console.screen {
            ConsoleScreen::Root => ROOT_ENTRIES.len(),
            ConsoleScreen::PlayMode => BowModeView::ALL.len(),
            ConsoleScreen::ResetConfirm => 2,
            _ => self.rows().len(),
        }
    }

    fn arp_context_blocks(&mut self, screen: ConsoleScreen) -> bool {
        let blocked = self.arpeggiator_editor_open()
            && !matches!(screen, ConsoleScreen::Arpeggiator | ConsoleScreen::ArpeggiatorSettings);
        if blocked {
            self.console.message = Some("Close the arpeggiator editor (MENU+I) to leave the arpeggiator menu".into());
        }
        blocked
    }

    fn console_go(&mut self, screen: ConsoleScreen, cursor: usize) {
        if self.arp_context_blocks(screen) { return; }
        self.console.screen = screen;
        self.console.cursor = cursor;
        self.console.message = None;
        self.console.pending_port = None;
        self.console.pending_input = None;
        self.console.arp_clock_pending_port = None;
        self.console.confirm_delete = false;
        if screen == ConsoleScreen::Mappings {
            self.console.events.push(ConsoleEvent::MappingsOpened);
        }
    }

    fn console_back(&mut self) {
        if self.console.mapping_editor.is_some() && self.console.screen == ConsoleScreen::SurfaceCardEdit {
            self.set_console_active(false);
            return;
        }
        if self.console.screen == ConsoleScreen::SurfaceCards {
            self.console_go(ConsoleScreen::MidiOut, 0);
            self.console.cursor = self.rows().iter().position(|row| *row == Row::SurfaceCardsMenu).unwrap_or(0);
            return;
        }
        if let Some((parent, cursor)) = self.console.screen.parent() {
            self.console_go(parent, cursor);
        }
    }

    fn pending_input_config(&self) -> PfpConfig {
        self.console.pending_input.unwrap_or(self.pfp.input.config)
    }

    fn current_row(&self) -> Option<Row> {
        self.rows().get(self.console.cursor).copied()
    }

    fn current_surface_cards(&self) -> Vec<MappingCard> {
        let mode = self.surface_editor_mode();
        if self.mapping_library_active || mode.is_touch_gated() {
            let mut cards = self.mapping_cards(mode, self.output_source());
            if self.console.mapping_editor.is_some() { surface_mapping::assign_legacy_slots(&mut cards); }
            cards
        } else {
            Vec::new()
        }
    }

    fn save_surface_cards(&mut self, cards: Vec<MappingCard>) -> bool {
        if self.mapping_library_active {
            return match self.update_selected_bank_cards(self.output_source(), cards) {
                Ok(()) => {
                    self.console.message = None;
                    self.console.events.push(ConsoleEvent::SettingsChanged);
                    true
                }
                Err(error) => { self.console.message = Some(error); false }
            };
        }
        let mode = self.surface_editor_mode();
        let old = self.current_surface_cards();
        let linked = old.iter().any(|card| card.link.is_some());
        let result = if linked {
            let other = if self.output_source() == ControlSource::Touchpad { ControlSource::Pmp } else { ControlSource::Touchpad };
            let mut other_cards = self.mapping_cards(mode, other);
            surface_mapping::assign_legacy_slots(&mut other_cards);
            for previous in old.iter().filter(|card| card.link.is_some()) {
                if let Some(position) = other_cards.iter().position(|card| card.link == previous.link) {
                    if let Some(updated) = cards.iter().find(|card| card.link == previous.link) {
                        other_cards[position] = updated.clone();
                    } else { other_cards.remove(position); }
                } else {
                    self.console.message = Some("Linked mapping is missing from the other bank".into());
                    return false;
                }
            }
            if self.output_source() == ControlSource::Touchpad {
                self.configure_mapping_pair(mode, cards, other_cards)
            } else {
                self.configure_mapping_pair(mode, other_cards, cards)
            }
        } else {
            self.configure_mapping_cards(mode, self.output_source(), Some(cards))
        };
        match result {
            Ok(()) => {
                self.console.message = None;
                self.console.events.push(ConsoleEvent::SettingsChanged);
                true
            }
            Err(error) => { self.console.message = Some(error); false }
        }
    }

    fn surface_editor_mode(&self) -> BowModeView {
        self.console.mapping_editor.as_ref().map_or_else(|| self.editor_mode(), |editor| editor.mode)
    }

    pub fn mapping_editor_open(&self) -> bool { self.console.mapping_editor.is_some() }

    pub(crate) fn mapping_selection_changed(&mut self, selection: usize) {
        let current = if self.multiplayer_enabled() { self.output_source().index() + 1 } else { 0 };
        if selection != current { return; }
        let id = self.mapping_library().selected[selection];
        let mode = self.mapping_library().bank(id).expect("validated bank selection").note_mode;
        if self.console.screen == ConsoleScreen::MappingBanks {
            self.console.bank_index = self.mapping_library().banks.iter()
                .position(|bank| bank.id == id).expect("validated bank selection");
        }
        if let Some(editor) = &mut self.console.mapping_editor {
            editor.mode = mode;
            editor.page = 0;
            editor.selected = None;
            self.console.surface_card_index = 0;
            self.set_console_active(false);
        }
    }

    pub(crate) fn open_mapping_editor(&mut self) -> Result<(), String> {
        if self.arpeggiator_editor_open() { return Err("Close the arpeggiator editor first".into()); }
        let mode = self.editor_mode();
        if !self.mapping_library_active && !mode.is_touch_gated() { return Err("Select a touch play mode first".into()); }
        self.midi_panic();
        self.console.mapping_editor = Some(MappingEditorState {
            page: 0, selected: None, mode,
            origin_screen: self.console.screen, origin_cursor: self.console.cursor,
            origin_active: self.console.active, origin_source: self.console.mapping_source,
        });
        self.console.screen = ConsoleScreen::SurfaceCardEdit;
        self.console.cursor = 0;
        self.console.message = None;
        self.set_console_active(false);
        Ok(())
    }

    pub(crate) fn close_mapping_editor(&mut self) {
        if let Some(editor) = self.console.mapping_editor.take() {
            self.midi_panic();
            self.console.screen = editor.origin_screen;
            self.console.cursor = editor.origin_cursor;
            self.console.mapping_source = editor.origin_source;
            self.set_console_active(editor.origin_active);
        }
    }

    pub fn mapping_editor_view(&self) -> Option<crate::view_model::MappingEditorView> {
        let editor = self.console.mapping_editor.as_ref()?;
        let start = editor.page.checked_mul(surface_mapping::MAPPING_PAGE_SIZE)?;
        let slots = self.current_surface_cards().iter().filter_map(|card| {
            let slot = card.slot?;
            let offset = slot.checked_sub(start)?;
            let key_code = surface_mapping::mapping_index_key(offset)?;
            Some(crate::view_model::MappingSlotView {
                key_code, name: card.name.clone(),
                automatic_label: card.name.trim().is_empty().then(|| [
                    card.source.key_label_for(self.output_source()), card.target.key_label(),
                ]),
                enabled: card.enabled,
                selected: editor.selected == Some(slot),
            })
        }).collect();
        Some(crate::view_model::MappingEditorView { page: editor.page, slots })
    }

    pub(crate) fn process_mapping_editor_key(&mut self, id: crate::keyboard::KeyboardId,
        code: u16, state: crate::keyboard::KeyPressState, selector: bool) -> bool
    {
        use crate::keyboard::{KeyboardId, KeyPressState};
        if self.console.mapping_editor.is_none() || self.console.active || id == KeyboardId::NaK { return false; }
        if code == 0x6A || code == 0x1B { return false; }
        if code == 0xA3 {
            self.set_key_state(id, code, state);
            return true;
        }
        let position = surface_mapping::mapping_key_index(code);
        if position.is_some() || matches!(code, 0x21 | 0x22 | 0x25 | 0x27) {
            let held = self.selector_keys.contains(&(id, code))
                || self.find_key(id, code).is_some_and(|(_, _, old)| old == KeyPressState::Down);
            if state == KeyPressState::Down && !held {
                self.selector_keys.push((id, code));
                self.shortcut_keys.push((id, code));
                if matches!(code, 0x21 | 0x22) {
                    let editor = self.console.mapping_editor.as_mut().unwrap();
                    if code == 0x21 { editor.page = editor.page.saturating_sub(1); }
                    else if editor.page < usize::MAX / surface_mapping::MAPPING_PAGE_SIZE - 1 { editor.page += 1; }
                } else if matches!(code, 0x25 | 0x27) {
                    if !self.mapping_library_active || self.multiplayer_enabled() {
                        self.console.mapping_source = if code == 0x25 { ControlSource::Touchpad } else { ControlSource::Pmp };
                        let mode = self.editor_mode();
                        let editor = self.console.mapping_editor.as_mut().unwrap();
                        editor.mode = mode;
                        editor.selected = None;
                        self.console.message = None;
                    }
                } else {
                    let slot = self.console.mapping_editor.as_ref().unwrap().page
                        * surface_mapping::MAPPING_PAGE_SIZE + position.unwrap();
                    let mut cards = self.current_surface_cards();
                    if let Some(index) = cards.iter().position(|card| card.slot == Some(slot)) {
                        self.console.surface_card_index = index;
                        self.console.mapping_editor.as_mut().unwrap().selected = Some(slot);
                        if selector {
                            self.console.cursor = 0;
                            self.set_console_active(true);
                        } else {
                            cards[index].enabled = !cards[index].enabled;
                            self.save_surface_cards(cards);
                        }
                    } else {
                        cards.push(MappingCard { name: String::new(), slot: Some(slot),
                            source: if self.mapping_library_active { surface_mapping::MappingSource::TouchpadY }
                                else { surface_mapping::MappingSource::Y },
                            ..MappingCard::default() });
                        let index = cards.len() - 1;
                        if self.save_surface_cards(cards) {
                            self.console.surface_card_index = index;
                            self.console.mapping_editor.as_mut().unwrap().selected = Some(slot);
                            self.console.cursor = 0;
                            self.set_console_active(true);
                        }
                    }
                }
            } else if state == KeyPressState::Up {
                self.selector_keys.retain(|key| *key != (id, code));
            }
            self.set_key_state(id, code, state);
            return true;
        }
        // In the keyboard editor, no non-menu key may sound a note.
        if matches!(code, 0x08 | 0x0D | 0x20 | 0x25..=0x28 | 0x60..=0x69 | 0x6B..=0x6F | 0xA2 | 0xA5)
            || crate::numpad::numpad_index(code).is_some()
            || code == crate::input::NUMPAD_ENTER
        {
            self.set_key_state(id, code, state);
            return true;
        }
        false
    }

    fn assign_mapping_card(&mut self) {
        let mode = self.surface_editor_mode();
        let source = self.output_source();
        let mut current = self.current_surface_cards();
        let Some(card) = current.get(self.console.surface_card_index).cloned() else { return };
        let other_source = if source == ControlSource::Touchpad { ControlSource::Pmp } else { ControlSource::Touchpad };
        let mut other = self.mapping_cards(mode, other_source);
        surface_mapping::assign_legacy_slots(&mut other);
        let new_source;
        if let Some(link) = card.link {
            let Some(other_index) = other.iter().position(|candidate| candidate.link == Some(link)) else {
                self.console.message = Some("Linked mapping is missing from the other bank".into());
                return;
            };
            if source == ControlSource::Touchpad {
                other.remove(other_index);
                current[self.console.surface_card_index].link = None;
                new_source = source;
            } else {
                current.remove(self.console.surface_card_index);
                other[other_index].link = None;
                new_source = other_source;
            }
        } else {
            if other.iter().any(|candidate| candidate.slot == card.slot) {
                self.console.message = Some("That key is occupied in the other bank; choose another key".into());
                return;
            }
            if source == ControlSource::Touchpad {
                current.remove(self.console.surface_card_index);
                other.push(card);
                new_source = other_source;
            } else {
                let id = self.mapping_card_banks().iter().flatten().flatten().filter_map(|card| card.link)
                    .max().unwrap_or(0).checked_add(1);
                let Some(id) = id else { self.console.message = Some("No mapping link IDs remain".into()); return };
                current[self.console.surface_card_index].link = Some(id);
                let mut copy = card;
                copy.link = Some(id);
                other.push(copy);
                new_source = source;
            }
        }
        let slot = self.console.mapping_editor.as_ref().and_then(|editor| editor.selected);
        let result = if source == ControlSource::Touchpad {
            self.configure_mapping_pair(mode, current, other)
        } else {
            self.configure_mapping_pair(mode, other, current)
        };
        match result {
            Ok(()) => {
                self.console.mapping_source = new_source;
                self.console.surface_card_index = self.current_surface_cards().iter()
                    .position(|card| card.slot == slot).unwrap_or(0);
                self.console.message = None;
                self.console.events.push(ConsoleEvent::SettingsChanged);
            }
            Err(error) => self.console.message = Some(error),
        }
    }

    fn console_activate(&mut self) {
        match (self.console.screen, self.console.cursor) {
            (ConsoleScreen::Root, index) => {
                let Some(entry) = ROOT_ENTRIES.get(index) else { return };
                let screen = if entry.screen == ConsoleScreen::PlayMode && self.mapping_library_active {
                    ConsoleScreen::MappingBanks
                } else { entry.screen };
                if screen == ConsoleScreen::MappingBanks {
                    if let Some(bank) = self.selected_mapping_bank(self.output_source()) {
                        self.console.bank_index = self.mapping_library().banks.iter()
                            .position(|candidate| candidate.id == bank.id).expect("selected bank");
                    }
                }
                let cursor = if screen == ConsoleScreen::PlayMode {
                    BowModeView::ALL.iter().position(|mode| *mode == self.editor_mode()).unwrap_or(0)
                } else { 0 };
                self.console_go(screen, cursor);
                if screen == ConsoleScreen::ResetConfirm {
                    self.console.message = Some("Reset active settings? Saved configurations/presets will be kept.".into());
                }
            }
            (ConsoleScreen::ResetConfirm, 0) => self.console_back(),
            (ConsoleScreen::ResetConfirm, _) => {
                self.console_back();
                self.console.events.push(ConsoleEvent::ResetSettings);
            }
            (ConsoleScreen::PlayMode, index) => {
                if let Some(mode) = BowModeView::ALL.get(index) {
                    if self.multiplayer_enabled() {
                        if let Err(error) = self.set_player_mode(self.output_source().index(), *mode) {
                            self.console.message = Some(error);
                        } else {
                            self.console.events.push(ConsoleEvent::SettingsChanged);
                        }
                    } else { self.set_bow_mode(*mode); }
                }
            }
            (_, _) => match self.current_row() {
                Some(Row::BankActivate) => {
                    if let Some(bank) = self.mapping_library().banks.get(self.console.bank_index) {
                        let selection = if self.multiplayer_enabled() { self.output_source().index() + 1 } else { 0 };
                        match self.select_mapping_bank(selection, bank.id) {
                            Ok(()) => {
                                self.console.message = None;
                                self.console.events.push(ConsoleEvent::SettingsChanged);
                            }
                            Err(error) => self.console.message = Some(error),
                        }
                    }
                }
                Some(Row::BankCreate) => {
                    self.console.edit = Some(TextEdit::new(EditPurpose::MappingBankCreate, None, String::new()));
                }
                Some(Row::BankRename) => {
                    if let Some(bank) = self.mapping_library().banks.get(self.console.bank_index) {
                        self.console.edit = Some(TextEdit::new(EditPurpose::MappingBankRename, None, bank.name.clone()));
                    }
                }
                Some(Row::LayoutSave) => {
                    self.console.edit = Some(TextEdit::new(EditPurpose::LayoutSave, None, String::new()));
                }
                Some(Row::ArpMenu) => self.console_go(ConsoleScreen::Arpeggiator, 0),
                Some(Row::QuantizerMenu) => self.console_go(ConsoleScreen::Quantizer, 0),
                Some(Row::ClockMenu) if self.arpeggiator_editor_open() => {
                    self.console.message = Some("Close the arpeggiator editor before opening Clock".into());
                }
                Some(Row::ClockMenu) => self.console_go(ConsoleScreen::Clock, 0),
                Some(Row::ArpSettingsMenu) => self.console_go(ConsoleScreen::ArpeggiatorSettings, 0),
                Some(Row::ArpClockRefresh) => self.console.events.push(ConsoleEvent::RefreshInputs),
                Some(Row::ClockOutput) => self.console.events.push(ConsoleEvent::ClockOutputRequested(!self.console.clock_output_enabled)),
                Some(Row::ArpClockInput) => {
                    if let Some(index) = self.console.arp_clock_pending_port.or(self.console.arp_clock_port) {
                        self.console.events.push(ConsoleEvent::ArpeggiatorClockInputRequested(index));
                    } else { self.console.message = Some("No MIDI Clock input is available".into()); }
                }
                Some(Row::ArpEdit) => {
                    let result = if self.arpeggiator_editor_open() { Ok(()) }
                        else { self.open_arpeggiator_editor(self.console.arp_player) };
                    match result {
                        Ok(()) => self.set_console_active(false),
                        Err(error) => self.console.message = Some(error),
                    }
                }
                Some(Row::ArpCreate) => {
                    self.console.edit = Some(TextEdit::new(EditPurpose::ArpCreate, None, String::new()));
                }
                Some(Row::ArpRename) => {
                    let player = self.arpeggiator_editor_view().map_or(self.console.arp_player, |editor| editor.player);
                    if let Some(name) = self.arpeggiator_pattern_id(player).and_then(|id|
                        self.saved_patterns().iter().find(|pattern| pattern.id == id)).map(|pattern| pattern.name.clone())
                    {
                        self.console.edit = Some(TextEdit::new(EditPurpose::ArpRename, None, name));
                    } else { self.console.message = Some("No saved pattern selected".into()); }
                }
                Some(Row::ArpPattern) => {
                    if let Some(id) = self.saved_patterns().get(self.console.arp_pattern_cursor).map(|pattern| pattern.id) {
                        match self.select_arpeggiator_pattern(self.console.arp_player, id) {
                            Ok(false) => self.set_console_active(false),
                            Ok(true) => self.console.message = None,
                            Err(error) => self.console.message = Some(error),
                        }
                    } else {
                        self.console.message = Some("No saved patterns".into());
                    }
                }
                Some(Row::SurfaceCardsMenu) => {
                    if let Err(error) = self.open_mapping_editor() {
                        self.console.message = Some(error);
                    }
                }
                Some(Row::SurfaceEdit) => {
                    if self.current_surface_cards().is_empty() {
                        self.console.message = Some("Add a card first".into());
                    } else { self.console_go(ConsoleScreen::SurfaceCardEdit, 0); }
                }
                Some(Row::SurfaceRename) => {
                    if let Some(card) = self.current_surface_cards().get(self.console.surface_card_index) {
                        self.console.edit = Some(TextEdit::new(EditPurpose::SurfaceCardRename, None, card.name.clone()));
                    }
                }
                Some(Row::SurfaceCardAssign) => self.assign_mapping_card(),
                Some(row @ (Row::SurfaceCreate | Row::SurfaceDuplicate | Row::SurfaceDelete
                    | Row::SurfaceMoveUp | Row::SurfaceMoveDown)) => {
                    let mut cards = self.current_surface_cards();
                    let index = self.console.surface_card_index;
                    match row {
                        Row::SurfaceCreate => {
                            cards.push(MappingCard {
                                source: if self.mapping_library_active { surface_mapping::MappingSource::TouchpadY }
                                    else { surface_mapping::MappingSource::Y },
                                ..MappingCard::default()
                            });
                            if self.mapping_library_active { surface_mapping::assign_legacy_slots(&mut cards); }
                            let next = cards.len() - 1;
                            if self.save_surface_cards(cards) { self.console.surface_card_index = next; }
                        }
                        Row::SurfaceDuplicate => {
                            if let Some(mut card) = cards.get(index).cloned() {
                                if self.mapping_library_active { card.slot = None; }
                                cards.insert(index + 1, card);
                                if self.mapping_library_active { surface_mapping::assign_legacy_slots(&mut cards); }
                                if self.save_surface_cards(cards) { self.console.surface_card_index = index + 1; }
                            }
                        }
                        Row::SurfaceDelete => {
                            if let Some(card) = cards.get(index) {
                                if !self.console.confirm_delete {
                                    self.console.confirm_delete = true;
                                    self.console.message = Some(format!("Press Enter again to delete '{}'",
                                        card.display_name_for(self.output_source())));
                                    return;
                                }
                                cards.remove(index);
                                let next = index.min(cards.len().saturating_sub(1));
                                if self.save_surface_cards(cards) {
                                    self.console.surface_card_index = next;
                                    if self.console.mapping_editor.is_some() {
                                        self.console.mapping_editor.as_mut().unwrap().selected = None;
                                        self.set_console_active(false);
                                    }
                                }
                                self.console.confirm_delete = false;
                            }
                        }
                        Row::SurfaceMoveUp if index > 0 && index < cards.len() => {
                            cards.swap(index, index - 1);
                            if self.save_surface_cards(cards) { self.console.surface_card_index = index - 1; }
                        }
                        Row::SurfaceMoveDown if index + 1 < cards.len() => {
                            cards.swap(index, index + 1);
                            if self.save_surface_cards(cards) { self.console.surface_card_index = index + 1; }
                        }
                        _ => {}
                    }
                }
                Some(Row::MappingLoad) => match self.selected_mapping() {
                    Some(name) => self.console.events.push(ConsoleEvent::MappingLoad(name)),
                    None => self.console.message = Some("No saved configurations/presets yet".into()),
                },
                Some(row @ (Row::MappingSaveAs | Row::MappingDuplicate | Row::MappingRename)) => {
                    let source = self.selected_mapping();
                    if row != Row::MappingSaveAs && source.is_none() {
                        self.console.message = Some("No saved configurations/presets yet".into());
                    } else {
                        let (purpose, value) = match row {
                            Row::MappingSaveAs => (EditPurpose::SaveAs, source.clone().unwrap_or_default()),
                            Row::MappingDuplicate => (EditPurpose::Duplicate,
                                format!("{} copy", source.clone().unwrap_or_default())),
                            _ => (EditPurpose::Rename, source.clone().unwrap_or_default()),
                        };
                        self.console.message = None;
                        self.console.edit = Some(TextEdit::new(purpose, source, value));
                    }
                }
                Some(Row::MappingDelete) => match self.selected_mapping() {
                    None => self.console.message = Some("No saved configurations/presets yet".into()),
                    Some(name) if self.console.confirm_delete => {
                        self.console.confirm_delete = false;
                        self.console.events.push(ConsoleEvent::MappingDelete(name));
                    }
                    Some(name) => {
                        self.console.confirm_delete = true;
                        self.console.message = Some(format!("Press Enter again to delete '{name}'"));
                    }
                },
                Some(Row::MappingImport) => {
                    self.console.edit = Some(TextEdit::new(EditPurpose::ImportFile, None, String::new()));
                    self.console.message = None;
                }
                Some(Row::MappingExport) => match self.selected_mapping() {
                    Some(name) => {
                        self.console.edit = Some(TextEdit::new(EditPurpose::ExportFile, Some(name), String::new()));
                        self.console.message = None;
                    }
                    None => self.console.message = Some("Select a saved configuration/preset to export".into()),
                },
                Some(Row::MappingPick) => {}
                Some(Row::MultiplayerMenu) => self.console_go(ConsoleScreen::Multiplayer, 0),
                Some(Row::NumpadMenu) => self.console_go(ConsoleScreen::Numpad, 0),
                Some(Row::NumpadCardsMenu) => self.console_go(ConsoleScreen::NumpadCards, 0),
                Some(Row::DrumMenu) => self.console_go(ConsoleScreen::Drums, 0),
                Some(Row::DrumActivate) => {
                    if let Some(layout) = self.drum_library.layouts.get(self.console.drum_index) {
                        let mut library = self.drum_library.clone();
                        library.selected[self.console.numpad_player] = layout.id;
                        match self.configure_drum_library(library) {
                            Ok(()) => { self.console.message = None; self.console.events.push(ConsoleEvent::SettingsChanged); }
                            Err(error) => self.console.message = Some(error),
                        }
                    }
                }
                Some(row @ (Row::DrumCreate | Row::DrumDuplicate | Row::DrumRename)) => {
                    let layout = self.drum_library.layouts.get(self.console.drum_index);
                    let purpose = match row {
                        Row::DrumCreate => EditPurpose::DrumCreate,
                        Row::DrumDuplicate => EditPurpose::DrumDuplicate,
                        _ => EditPurpose::DrumRename,
                    };
                    let value = match row {
                        Row::DrumCreate => String::new(),
                        Row::DrumDuplicate => layout.map_or_else(String::new, |layout| format!("{} copy", layout.name)),
                        _ => layout.map_or_else(String::new, |layout| layout.name.clone()),
                    };
                    self.console.edit = Some(TextEdit::new(purpose, None, value));
                }
                Some(Row::DrumDelete) => {
                    if let Some(layout) = self.drum_library.layouts.get(self.console.drum_index) {
                        if self.drum_library.selected.contains(&layout.id) {
                            self.console.message = Some("Cannot delete a layout selected by a keyboard".into());
                        } else if !self.console.confirm_delete {
                            self.console.confirm_delete = true;
                            self.console.message = Some(format!("Press Enter again to delete '{}'", layout.name));
                        } else {
                            let mut library = self.drum_library.clone();
                            library.layouts.remove(self.console.drum_index);
                            match self.configure_drum_library(library) {
                                Ok(()) => {
                                    self.console.drum_index = self.console.drum_index.min(self.drum_library.layouts.len() - 1);
                                    self.console.confirm_delete = false;
                                    self.console.message = None;
                                    self.console.events.push(ConsoleEvent::SettingsChanged);
                                }
                                Err(error) => self.console.message = Some(error),
                            }
                        }
                    }
                }
                Some(Row::NumpadCcBehaviorMenu) => self.console_go(ConsoleScreen::NumpadCcBehavior, 0),
                Some(Row::NumpadRoutingMenu) => self.console_go(ConsoleScreen::NumpadRouting, 0),
                Some(Row::NumpadSwapMenu) => {
                    if self.console.numpad_fixed {
                        self.console.message = Some("Select active card keys before swapping".into());
                    } else {
                        self.console.swap_target = (self.console.numpad_digit + 1) % crate::numpad::CARD_KEYS;
                        self.console_go(ConsoleScreen::NumpadSwap, 0);
                    }
                }
                Some(Row::NumpadSwapConfirm) => {
                    match self.swap_numpad_card_keys(self.console.numpad_player, self.console.numpad_digit, self.console.swap_target) {
                        Ok(()) => {
                            self.console.events.push(ConsoleEvent::SettingsChanged);
                            self.console_go(ConsoleScreen::NumpadRouting, 8);
                            self.console.message = Some("Card keys swapped".into());
                        }
                        Err(error) => self.console.message = Some(error),
                    }
                }
                Some(row @ (Row::CardCreate | Row::CardDuplicate | Row::CardRename)) => {
                    let card = self.numpad_deck().cards.get(self.console.card_index);
                    let (purpose, value) = match row {
                        Row::CardCreate => (EditPurpose::CardCreate, String::new()),
                        Row::CardDuplicate => (EditPurpose::CardDuplicate, card.map_or(String::new(), |card| card.name.clone())),
                        _ => (EditPurpose::CardRename, card.map_or(String::new(), |card| card.name.clone())),
                    };
                    self.console.edit = Some(TextEdit::new(purpose, None, value));
                    self.console.message = None;
                }
                Some(row @ (Row::CardActivate | Row::CardDelete | Row::CardMoveUp | Row::CardMoveDown | Row::CardAssign)) => {
                    if let Some(card) = self.numpad_deck().cards.get(self.console.card_index).cloned() {
                        if row == Row::CardDelete && !self.console.confirm_delete {
                            self.console.confirm_delete = true;
                            self.console.message = Some(format!("Press Enter again to delete '{}'", card.name));
                            return;
                        }
                        self.console.confirm_delete = false;
                        let result = match row {
                            Row::CardActivate => self.select_numpad_card(card.id),
                            Row::CardDelete => self.delete_numpad_card(card.id),
                            Row::CardMoveUp => self.move_numpad_card(card.id, false),
                            Row::CardMoveDown => self.move_numpad_card(card.id, true),
                            _ => self.assign_numpad_card(card.id, 1 - card.player),
                        };
                        match result {
                            Ok(()) => {
                                self.console.card_index = self.numpad_deck().cards.iter().position(|c| c.id == card.id)
                                    .unwrap_or_else(|| self.console.card_index.min(self.numpad_deck().cards.len() - 1));
                                if row == Row::CardActivate { self.console.numpad_player = card.player; }
                                self.console.message = None;
                                self.console.events.push(ConsoleEvent::SettingsChanged);
                            }
                            Err(error) => self.console.message = Some(error),
                        }
                    }
                }
                Some(row @ (Row::NumpadName | Row::NumpadRgb)) => {
                    let appearance = self.numpad_appearance();
                    let pad = &appearance[self.console.numpad_player][self.console.numpad_digit];
                    let (purpose, value) = if row == Row::NumpadName {
                        (EditPurpose::NumpadName, pad.name.clone())
                    } else {
                        (EditPurpose::NumpadRgb, pad.color.map_or_else(String::new, |[r, g, b]| format!("{r:02X}{g:02X}{b:02X}")))
                    };
                    self.console.message = None;
                    self.console.edit = Some(TextEdit::new(purpose, None, value));
                }
                Some(Row::RowOffsetsMenu) => self.console_go(ConsoleScreen::RowOffsets, 0),
                Some(Row::ResetRowOffsets) => match self.set_layout(self.h_rule, self.v_rule, [0; ROW_COUNT]) {
                    Ok(()) => self.console.events.push(ConsoleEvent::SettingsChanged),
                    Err(error) => self.console.message = Some(error),
                },
                Some(Row::SurfacePick | Row::SurfaceCardSource | Row::SurfaceCardTarget | Row::SurfaceCardEnabled
                    | Row::SurfaceCardInvert | Row::SurfaceCardRelease | Row::SurfaceCardDefault
                    | Row::CardPick | Row::NumpadSwapTarget | Row::NumpadScope | Row::NumpadPlayer | Row::NumpadDigit | Row::NumpadKind
                    | Row::NumpadToggle | Row::NumpadOnSource | Row::NumpadOffSource
                    | Row::NumpadSendOn | Row::NumpadSendOff
                    | Row::NumpadChannel | Row::NumpadOutput | Row::DrumOutput | Row::DrumPick) => { self.console_adjust(1); }
                Some(Row::NumpadColor) => { self.console_adjust(1); }
                Some(Row::MultiplayerEnabled | Row::PlayerOneMode | Row::PlayerTwoMode) => {
                    self.console_adjust(1);
                }
                Some(Row::ArpEnabled | Row::ArpPlayer | Row::ArpGateSource | Row::ArpNoteMode | Row::ArpScope | Row::ArpClockSource
                    | Row::ClockNumerator | Row::ClockDenominator) => { self.console_adjust(1); }
                Some(Row::QuantizerEnabled | Row::QuantizerRelease) => { self.console_adjust(1); }
                Some(Row::XOutput | Row::MappingSource | Row::InvertX | Row::InvertY | Row::Layout | Row::KeyLabels | Row::KeyAlignment
                    | Row::KeyProfile | Row::KeyLegends | Row::KeySaturation | Row::KeyColors | Row::TransparencyEnabled
                    | Row::WoodBorder | Row::WoodPlank | Row::MultitouchEnabled(_) | Row::SwapSurfaceSources) => {
                    self.console_adjust(1);
                }
                Some(Row::Input) => {
                    let wanted = self.console.pending_port.take().unwrap_or(self.console.port_selected);
                    self.console.events.push(ConsoleEvent::InputRequested(wanted));
                }
                Some(Row::Refresh) => self.console.events.push(ConsoleEvent::RefreshInputs),
                Some(Row::Disconnect) => self.console.events.push(ConsoleEvent::InputRequested(None)),
                Some(Row::MultitouchInputMenu) => self.console_go(ConsoleScreen::MidiInExtra, 0),
                Some(Row::FingersCc | Row::DistanceCc | Row::AreaCc) => { self.console_adjust(1); }
                Some(Row::Channel | Row::XCc | Row::YCc | Row::ApplyInput) => {
                    let config = self.pending_input_config();
                    match config.validate() {
                        Ok(()) => {
                            self.console.pending_input = None;
                            self.console.message = None;
                            self.console.events.push(ConsoleEvent::InputConfigRequested(config));
                        }
                        Err(error) => self.console.message = Some(error),
                    }
                }
                Some(Row::ResetInput) => {
                    self.console.pending_input = None;
                    self.console.message = None;
                    self.console.events.push(ConsoleEvent::InputConfigRequested(PfpConfig::default()));
                }
                Some(Row::LearnX) => self.console.events.push(ConsoleEvent::LearnRequested(LearnAxis::X)),
                Some(Row::LearnY) => self.console.events.push(ConsoleEvent::LearnRequested(LearnAxis::Y)),
                Some(Row::LearnFingers) => self.console.events.push(ConsoleEvent::LearnRequested(LearnAxis::Fingers)),
                Some(Row::LearnDistance) => self.console.events.push(ConsoleEvent::LearnRequested(LearnAxis::Distance)),
                Some(Row::LearnArea) => self.console.events.push(ConsoleEvent::LearnRequested(LearnAxis::Area)),
                Some(Row::BankPick | Row::BankMode | Row::Guard | Row::Sensitivity | Row::Smoothing | Row::Deadzone | Row::MultitouchGuard | Row::ScaleRoot
                    | Row::ScaleType | Row::HRule | Row::VRule | Row::PlayerOneChannel
                    | Row::PlayerTwoChannel | Row::NumpadNumber | Row::NumpadOn | Row::NumpadOff | Row::RowOffset(_)
                    | Row::ArpTempo | Row::ArpSubdivision | Row::ArpGate
                    | Row::QuantizerSubdivision
                    | Row::BackgroundTransparency | Row::ScreenTransparency | Row::KeyTransparency
                    | Row::ColoredKeyTransparency) | None => {}
            },
        }
    }

    /// Changes the value of an editable row; returns false for navigation rows.
    fn console_adjust(&mut self, delta: i32) -> bool {
        let Some(row) = self.current_row() else { return false };
        let big = delta.abs() >= FAST_STEP;
        let sign = delta.signum();
        match row {
            Row::QuantizerEnabled | Row::QuantizerSubdivision | Row::QuantizerRelease => {
                let mut config = self.quantizer_config();
                match row {
                    Row::QuantizerEnabled => config.enabled = !config.enabled,
                    Row::QuantizerRelease => config.quantize_release = !config.quantize_release,
                    _ => {
                        let values = [4, 8, 16, 32, 64];
                        let current = values.iter().position(|value| *value == config.subdivision).unwrap_or(2);
                        let next = (current as i32 + sign).clamp(0, values.len() as i32 - 1) as usize;
                        if next == current { return true; }
                        config.subdivision = values[next];
                    }
                }
                match self.configure_quantizer(config) {
                    Ok(()) => {
                        self.console.message = None;
                        self.console.events.push(ConsoleEvent::SettingsChanged);
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::ArpEnabled => {
                let player = self.console.arp_player;
                let enabled = if self.arpeggiator_shared() { self.arpeggiator_shared_owner().is_none() }
                    else { !self.arpeggiator_players()[player] };
                if let Err(error) = self.set_arpeggiator_player_enabled(player, enabled) {
                    self.console.message = Some(error);
                } else {
                    self.console.message = None;
                    self.console.events.push(ConsoleEvent::SettingsChanged);
                }
                true
            }
            Row::ArpScope => {
                match self.set_arpeggiator_shared(!self.arpeggiator_shared()) {
                    Ok(()) => { self.console.message = None; self.console.events.push(ConsoleEvent::SettingsChanged); }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::ArpPlayer => {
                self.console.arp_player = 1 - self.console.arp_player;
                if let Some(id) = self.arpeggiator_pattern_id(self.console.arp_player) {
                    self.console.arp_pattern_cursor = self.saved_patterns().iter()
                        .position(|pattern| pattern.id == id).unwrap_or(0);
                }
                true
            }
            Row::ArpGateSource => {
                let player = self.console.arp_player;
                let source = self.arpeggiator_gate_sources()[player].stepped(sign);
                match self.set_arpeggiator_gate_source(player, source) {
                    Ok(()) => {
                        self.console.message = None;
                        self.console.events.push(ConsoleEvent::SettingsChanged);
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::ArpNoteMode => {
                let player = self.console.arp_player;
                let mode = self.arpeggiator_note_modes()[player].toggled();
                match self.set_arpeggiator_note_mode(player, mode) {
                    Ok(()) => {
                        self.console.message = None;
                        self.console.events.push(ConsoleEvent::SettingsChanged);
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::ArpClockSource => {
                use crate::arpeggiator::ClockSource;
                let values = if cfg!(target_os = "linux") {
                    &[ClockSource::Internal, ClockSource::Midi, ClockSource::Jack][..]
                } else { &[ClockSource::Internal, ClockSource::Midi][..] };
                let current = values.iter().position(|source| *source == self.arpeggiator_config().clock).unwrap_or(0);
                let next = (current as i32 + sign).rem_euclid(values.len() as i32) as usize;
                self.console.events.push(ConsoleEvent::ArpeggiatorClockRequested(values[next]));
                true
            }
            Row::ArpClockInput => {
                let count = self.console.ports.len();
                if count != 0 {
                    let current = self.console.arp_clock_pending_port.or(self.console.arp_clock_port).unwrap_or(0);
                    self.console.arp_clock_pending_port = Some((current as i32 + sign).rem_euclid(count as i32) as usize);
                }
                true
            }
            Row::ClockNumerator | Row::ClockDenominator => {
                if self.arpeggiator_config().clock == crate::arpeggiator::ClockSource::Jack {
                    self.console.message = Some("JACK supplies the time signature".into());
                    return true;
                }
                let mut meter = self.clock_meter();
                if row == Row::ClockNumerator {
                    meter.numerator = (i32::from(meter.numerator) + delta).clamp(1, 255) as u8;
                } else {
                    let values = [1, 2, 4, 8, 16, 32, 64, 128];
                    let index = values.iter().position(|value| *value == meter.denominator).expect("validated meter");
                    meter.denominator = values[(index as i32 + sign).clamp(0, values.len() as i32 - 1) as usize];
                }
                match self.set_clock_meter(meter) {
                    Ok(()) => {
                        self.console.message = None;
                        self.console.events.push(ConsoleEvent::SettingsChanged);
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::ArpPattern => {
                let count = self.saved_patterns().len();
                if count > 0 {
                    self.console.arp_pattern_cursor =
                        (self.console.arp_pattern_cursor as i32 + sign).rem_euclid(count as i32) as usize;
                }
                true
            }
            Row::ArpTempo | Row::ArpSubdivision | Row::ArpGate => {
                let mut config = self.arpeggiator_config();
                if row == Row::ArpTempo && config.clock != crate::arpeggiator::ClockSource::Internal {
                    self.console.message = Some("Tempo follows the external clock".into());
                    return true;
                }
                match row {
                    Row::ArpTempo => config.bpm = (i32::from(config.bpm) + delta).clamp(20, 300) as u16,
                    Row::ArpGate => config.gate = (i32::from(config.gate) + delta).clamp(1, 100) as u8,
                    _ => {
                        let values = [4, 8, 16, 32, 64];
                        let current = values.iter().position(|value| *value == config.subdivision).unwrap_or(2);
                        let next = (current as i32 + sign).clamp(0, values.len() as i32 - 1) as usize;
                        config.subdivision = values[next];
                    }
                }
                if let Err(error) = self.configure_arpeggiator(config) {
                    self.console.message = Some(error);
                } else {
                    self.console.message = None;
                    self.console.events.push(ConsoleEvent::SettingsChanged);
                }
                true
            }
            Row::NumpadSwapTarget => {
                self.console.swap_target = (self.console.swap_target as i32 + sign)
                    .rem_euclid(crate::numpad::CARD_KEYS as i32) as usize;
                self.console.message = None;
                true
            }
            Row::CardPick => {
                let len = self.numpad_deck().cards.len();
                self.console.card_index = (self.console.card_index as i32 + sign).rem_euclid(len as i32) as usize;
                self.console.message = None;
                true
            }
            Row::NumpadScope => {
                self.console.numpad_fixed = !self.console.numpad_fixed;
                self.console.numpad_digit = if self.console.numpad_fixed { crate::numpad::CARD_KEYS } else { 0 };
                true
            }
            Row::NumpadPlayer => {
                self.console.numpad_player = 1 - self.console.numpad_player;
                true
            }
            Row::NumpadDigit => {
                let start = if self.console.numpad_fixed { crate::numpad::CARD_KEYS } else { 0 };
                let end = if self.console.numpad_fixed { crate::numpad::NUMPAD_KEYS } else { crate::numpad::CARD_KEYS };
                self.console.numpad_digit = start + (self.console.numpad_digit as i32 - start as i32 + sign)
                    .rem_euclid((end - start) as i32) as usize;
                true
            }
            Row::NumpadChannel | Row::NumpadOutput => {
                let player = self.console.numpad_player;
                let mut route = self.numpad_routes()[player].clone();
                if row == Row::NumpadChannel {
                    let current = route.channel.map_or(0, i32::from);
                    let next = (current + sign).rem_euclid(17);
                    route.channel = (next != 0).then_some(next as u8);
                } else {
                    let choices = self.numpad_output_choices();
                    let current = route.destination.as_ref()
                        .and_then(|name| choices.iter().position(|choice| choice == name))
                        .map_or(0, |index| index + 1);
                    let next = (current as i32 + sign).rem_euclid((choices.len() + 1) as i32) as usize;
                    route.destination = if next == 0 { None } else { Some(choices[next - 1].clone()) };
                }
                match self.set_numpad_route(player, route) {
                    Ok(()) => {
                        self.console.message = None;
                        self.console.events.push(ConsoleEvent::SettingsChanged);
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::DrumOutput => {
                let player = self.console.numpad_player;
                let choices = self.drum_output_choices();
                let outputs = self.drum_outputs();
                let current = outputs[player].as_ref()
                    .and_then(|name| choices.iter().position(|choice| choice == name))
                    .map_or(0, |index| index + 1);
                let next = (current as i32 + sign).rem_euclid((choices.len() + 1) as i32) as usize;
                let destination = (next != 0).then(|| choices[next - 1].clone());
                match self.set_drum_output(player, destination) {
                    Ok(()) => {
                        self.console.message = None;
                        self.console.events.push(ConsoleEvent::SettingsChanged);
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::DrumPick => {
                self.console.drum_index = (self.console.drum_index as i32 + sign)
                    .rem_euclid(self.drum_library.layouts.len() as i32) as usize;
                true
            }
            Row::NumpadColor => {
                let mut appearance = self.numpad_appearance();
                let pad = &mut appearance[self.console.numpad_player][self.console.numpad_digit];
                let current = PAD_COLORS.iter().position(|(_, color)| *color == pad.color);
                let next = match current {
                    Some(index) => (index as i32 + sign).rem_euclid(PAD_COLORS.len() as i32) as usize,
                    None if sign < 0 => PAD_COLORS.len() - 1,
                    None => 0,
                };
                pad.color = PAD_COLORS[next].1;
                match self.set_numpad_appearance(appearance) {
                    Ok(()) => {
                        self.console.message = None;
                        self.console.events.push(ConsoleEvent::SettingsChanged);
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::NumpadKind | Row::NumpadNumber | Row::NumpadOn
            | Row::NumpadOff | Row::NumpadToggle | Row::NumpadOnSource | Row::NumpadOffSource
            | Row::NumpadSendOn | Row::NumpadSendOff => {
                let player = self.console.numpad_player;
                let digit = self.console.numpad_digit;
                let mut configs = self.numpad_configs();
                let binding = &mut configs[player].keys[digit];
                match row {
                    Row::NumpadKind => {
                        let current = match *binding { NumpadBinding::Disabled => 0, NumpadBinding::Note { .. } => 1,
                            NumpadBinding::Cc { .. } => 2, NumpadBinding::Bank { .. } => 3,
                            NumpadBinding::Program { .. } => 4, NumpadBinding::Pattern { .. } => 5 };
                        let kind = (current + sign).rem_euclid(6);
                        *binding = match kind {
                            1 => NumpadBinding::Note { note: 60, velocity: 127, toggle: false },
                            2 => NumpadBinding::Cc { controller: 20, on: 127, off: 0, toggle: false },
                            3 => NumpadBinding::Bank { selection: MidiSelection::Next },
                            4 => NumpadBinding::Program { selection: MidiSelection::Next },
                            5 => match self.saved_patterns().first() {
                                Some(pattern) => NumpadBinding::Pattern { id: pattern.id },
                                None => {
                                    self.console.message = Some("Save an arpeggiator pattern first".into());
                                    return true;
                                }
                            },
                            _ => NumpadBinding::Disabled,
                        };
                        configs[player].sources[digit] = PadSources::default();
                        configs[player].cc_events[digit] = Default::default();
                        if kind == 2 {
                            let available = (20..=127).chain(0..20).find(|cc| {
                                let mut candidate = configs;
                                candidate[player].keys[digit] = NumpadBinding::Cc {
                                    controller: *cc, on: 127, off: 0, toggle: false,
                                };
                                self.validate_numpad_routing(
                                    candidate, self.output_mappings(), self.multiplayer_enabled(),
                                ).is_ok()
                            });
                            match available {
                                Some(cc) => configs[player].keys[digit] = NumpadBinding::Cc {
                                    controller: cc, on: 127, off: 0, toggle: false,
                                },
                                None => {
                                    self.console.message = Some("No available CC for this channel".into());
                                    return true;
                                }
                            }
                        }
                    }
                    Row::NumpadNumber => match binding {
                        NumpadBinding::Note { note, .. } => *note = (i32::from(*note) + delta).clamp(0, 127) as u8,
                        NumpadBinding::Bank { selection } | NumpadBinding::Program { selection } =>
                            *selection = selection.stepped(delta),
                        NumpadBinding::Pattern { id } => {
                            let patterns = self.saved_patterns();
                            if let Some(index) = patterns.iter().position(|pattern| pattern.id == *id) {
                                let next = (index as i32 + delta).clamp(0, patterns.len() as i32 - 1) as usize;
                                *id = patterns[next].id;
                            } else {
                                self.console.message = Some("The assigned arpeggiator pattern is missing".into());
                                return true;
                            }
                        }
                        NumpadBinding::Cc { controller, .. } => {
                            let current = i32::from(*controller);
                            let target = (current + delta).clamp(0, 127);
                            if target == current { return true; }
                            let mut candidate = configs;
                            let mut value = target;
                            let available = loop {
                                if let NumpadBinding::Cc { controller, .. } = &mut candidate[player].keys[digit] {
                                    *controller = value as u8;
                                }
                                if self.validate_numpad_routing(
                                    candidate, self.output_mappings(), self.multiplayer_enabled(),
                                ).is_ok() {
                                    break Some(value as u8);
                                }
                                value += sign;
                                if !(0..=127).contains(&value) { break None; }
                            };
                            match available {
                                Some(value) => {
                                    if let NumpadBinding::Cc { controller, .. } = &mut configs[player].keys[digit] {
                                        *controller = value;
                                    }
                                }
                                None => {
                                    self.console.message = Some("No available CC in this direction".into());
                                    return true;
                                }
                            }
                        }
                        _ => {}
                    },
                    Row::NumpadOn => match binding {
                        NumpadBinding::Note { velocity, .. } => *velocity = (i32::from(*velocity) + delta).clamp(1, 127) as u8,
                        NumpadBinding::Cc { on, .. } => *on = (i32::from(*on) + delta).clamp(0, 127) as u8,
                        _ => {}
                    },
                    Row::NumpadOff => if let NumpadBinding::Cc { off, .. } = binding {
                        *off = (i32::from(*off) + delta).clamp(0, 127) as u8;
                    },
                    Row::NumpadToggle => match binding {
                        NumpadBinding::Note { toggle, .. } | NumpadBinding::Cc { toggle, .. } => *toggle = !*toggle,
                        _ => {}
                    },
                    Row::NumpadSendOn => configs[player].cc_events[digit].on = !configs[player].cc_events[digit].on,
                    Row::NumpadSendOff => configs[player].cc_events[digit].off = !configs[player].cc_events[digit].off,
                    Row::NumpadOnSource if matches!(binding, NumpadBinding::Note { .. } | NumpadBinding::Cc { .. }) => {
                        let source = &mut configs[player].sources[digit].on;
                        *source = source.stepped(sign);
                    }
                    Row::NumpadOffSource if matches!(binding, NumpadBinding::Cc { .. }) => {
                        let source = &mut configs[player].sources[digit].off;
                        *source = source.stepped(sign);
                    }
                    Row::NumpadOnSource | Row::NumpadOffSource => {}
                    _ => unreachable!(),
                }
                match self.set_numpad_configs(configs) {
                    Ok(()) => {
                        self.console.message = if matches!(configs[player].keys[digit], NumpadBinding::Cc { controller: 120..=127, .. }) {
                            Some("Warning: CC120-127 are MIDI channel-mode commands".into())
                        } else { None };
                        self.console.events.push(ConsoleEvent::SettingsChanged);
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::MultiplayerEnabled => {
                match self.set_multiplayer_enabled(!self.multiplayer_enabled()) {
                    Ok(()) => {
                        self.console.message = None;
                        self.console.events.push(ConsoleEvent::SettingsChanged);
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::PlayerOneMode | Row::PlayerTwoMode => {
                let player = usize::from(row == Row::PlayerTwoMode);
                let current = self.player_mode(player).expect("player exists");
                let index = BowModeView::ALL.iter().position(|mode| *mode == current).unwrap_or(0);
                let next = (index as i32 + sign).rem_euclid(BowModeView::ALL.len() as i32) as usize;
                match self.set_player_mode(player, BowModeView::ALL[next]) {
                    Ok(()) => {
                        self.console.message = None;
                        self.console.events.push(ConsoleEvent::SettingsChanged);
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::PlayerOneChannel | Row::PlayerTwoChannel => {
                let player = usize::from(row == Row::PlayerTwoChannel);
                let mut channels = [self.player_channel(0).expect("player exists"),
                    self.player_channel(1).expect("player exists")];
                channels[player] = (i32::from(channels[player]) + delta).clamp(1, 16) as u8;
                match self.set_player_channels(channels) {
                    Ok(()) => {
                        self.console.message = None;
                        self.console.events.push(ConsoleEvent::SettingsChanged);
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::MappingSource => {
                let source = match self.console.mapping_source {
                    ControlSource::Touchpad => ControlSource::Pmp,
                    ControlSource::Pmp => ControlSource::Touchpad,
                };
                self.set_output_source(source);
                self.console.surface_card_index = 0;
                if self.console.screen == ConsoleScreen::MappingBanks {
                    if let Some(bank) = self.selected_mapping_bank(source) {
                        self.console.bank_index = self.mapping_library().banks.iter()
                            .position(|candidate| candidate.id == bank.id).expect("selected bank");
                    }
                }
                true
            }
            Row::SwapSurfaceSources => {
                self.set_surface_sources_swapped(!self.surface_sources_swapped());
                self.console.events.push(ConsoleEvent::SettingsChanged);
                true
            }
            Row::BankPick => {
                let count = self.mapping_library().banks.len();
                self.console.bank_index = (self.console.bank_index as i32 + delta).rem_euclid(count as i32) as usize;
                true
            }
            Row::BankMode => {
                const MODES: [BowModeView; 4] = [BowModeView::Off, BowModeView::Guitar, BowModeView::Pad, BowModeView::PadHold];
                if let Some(bank) = self.mapping_library().banks.get(self.console.bank_index) {
                    let id = bank.id;
                    let index = MODES.iter().position(|mode| *mode == bank.note_mode).expect("validated note mode");
                    let mode = MODES[(index as i32 + delta).rem_euclid(MODES.len() as i32) as usize];
                    match self.set_mapping_bank_mode(id, mode) {
                        Ok(()) => {
                            self.console.message = None;
                            self.console.events.push(ConsoleEvent::SettingsChanged);
                        }
                        Err(error) => self.console.message = Some(error),
                    }
                }
                true
            }
            Row::SurfacePick => {
                let count = self.current_surface_cards().len();
                if count > 0 {
                    self.console.surface_card_index =
                        (self.console.surface_card_index as i32 + delta).rem_euclid(count as i32) as usize;
                }
                true
            }
            Row::SurfaceCardSource | Row::SurfaceCardTarget | Row::SurfaceCardEnabled
            | Row::SurfaceCardInvert | Row::SurfaceCardRelease | Row::SurfaceCardDefault => {
                let mut cards = self.current_surface_cards();
                if let Some(card) = cards.get_mut(self.console.surface_card_index) {
                    let old = card.clone();
                    match row {
                        Row::SurfaceCardSource => card.source = if self.mapping_library_active {
                            card.source.stepped_physical(delta)
                        } else { card.source.stepped(delta) },
                        Row::SurfaceCardTarget => card.target = card.target.stepped(delta),
                        Row::SurfaceCardEnabled => card.enabled = !card.enabled,
                        Row::SurfaceCardInvert => card.inverted = !card.inverted,
                        Row::SurfaceCardRelease => card.release.send_default = !card.release.send_default,
                        _ => card.release.default_value = (i32::from(card.release.default_value) + delta).clamp(0, 127) as u8,
                    }
                    if *card != old { self.save_surface_cards(cards); }
                }
                true
            }
            Row::InvertX | Row::InvertY => {
                let source = self.console.mapping_source;
                let mut inversion = self.axis_inversion(source);
                if row == Row::InvertX { inversion.invert_x = !inversion.invert_x; }
                else { inversion.invert_y = !inversion.invert_y; }
                self.set_axis_inversion(source, inversion);
                self.console.events.push(ConsoleEvent::SettingsChanged);
                true
            }
            Row::Guard => {
                let step = delta.signum() * if delta.abs() >= FAST_STEP { FAST_STEP } else { GUARD_STEP };
                let hz = (i32::from(self.expression_hz) + step)
                    .clamp(*GUARD_RANGE.start() as i32, *GUARD_RANGE.end() as i32) as u16;
                if hz != self.expression_hz {
                    match self.set_expression_rate(hz) {
                        Ok(()) => {
                            self.console.message = None;
                            self.console.events.push(ConsoleEvent::ExpressionRateChanged(hz));
                        }
                        Err(error) => self.console.message = Some(error),
                    }
                }
                true
            }
            Row::KeyProfile => {
                let profiles = KeyboardProfile::ALL;
                let current = profiles.iter().position(|profile| *profile == self.keyboard_display.profile).unwrap_or(0);
                self.keyboard_display.profile = profiles[(current as i32 + sign)
                    .rem_euclid(profiles.len() as i32) as usize];
                self.console.events.push(ConsoleEvent::SettingsChanged);
                true
            }
            Row::KeyLegends => {
                let layouts = KeyboardLegends::ALL;
                let current = layouts.iter().position(|layout| *layout == self.keyboard_display.legends).unwrap_or(0);
                self.keyboard_display.legends = layouts[(current as i32 + sign)
                    .rem_euclid(layouts.len() as i32) as usize];
                self.console.events.push(ConsoleEvent::SettingsChanged);
                true
            }
            Row::KeySaturation => {
                let step = if big { 10 } else { 5 };
                let saturation = (i32::from(self.keyboard_display.color_saturation) + sign * step)
                    .clamp(0, 100) as u8;
                if saturation != self.keyboard_display.color_saturation {
                    self.keyboard_display.color_saturation = saturation;
                    self.console.events.push(ConsoleEvent::SettingsChanged);
                }
                true
            }
            Row::BackgroundTransparency | Row::ScreenTransparency | Row::KeyTransparency | Row::ColoredKeyTransparency => {
                let value = match row {
                    Row::BackgroundTransparency => &mut self.keyboard_display.background_transparency,
                    Row::ScreenTransparency => &mut self.keyboard_display.screen_transparency,
                    Row::KeyTransparency => &mut self.keyboard_display.key_transparency,
                    _ => &mut self.keyboard_display.colored_key_transparency,
                };
                let next = (i32::from(*value) + sign * if big { 10 } else { 5 }).clamp(0, 100) as u8;
                if *value != next {
                    *value = next;
                    self.console.events.push(ConsoleEvent::SettingsChanged);
                }
                true
            }
            Row::TransparencyEnabled => {
                self.toggle_transparency();
                true
            }
            Row::WoodBorder => {
                self.keyboard_display.wood_border = !self.keyboard_display.wood_border;
                self.console.events.push(ConsoleEvent::SettingsChanged);
                true
            }
            Row::WoodPlank => {
                let choices = [None, Some(true), Some(false)];
                let current = choices.iter().position(|choice| *choice == self.keyboard_display.wood_plank).unwrap();
                self.keyboard_display.wood_plank = choices[(current as i32 + sign).rem_euclid(choices.len() as i32) as usize];
                self.console.events.push(ConsoleEvent::SettingsChanged);
                true
            }
            Row::KeyColors => {
                let schemes = crate::view_model::KeyColorScheme::ALL;
                let current = schemes.iter().position(|scheme| *scheme == self.keyboard_display.color_scheme).unwrap_or(0);
                self.keyboard_display.color_scheme = schemes[(current as i32 + sign)
                    .rem_euclid(schemes.len() as i32) as usize];
                self.console.events.push(ConsoleEvent::SettingsChanged);
                true
            }
            Row::XOutput => {
                self.set_pfp_vibrato(!self.pfp_vibrato());
                self.console.events.push(ConsoleEvent::SettingsChanged);
                true
            }
            Row::KeyLabels | Row::KeyAlignment => {
                if row == Row::KeyLabels {
                    let choices = crate::view_model::KeyLabels::ALL;
                    let current = choices.iter().position(|labels| *labels == self.keyboard_display.labels).expect("key labels");
                    self.keyboard_display.labels = choices[(current as i32 + sign).rem_euclid(choices.len() as i32) as usize];
                } else {
                    self.keyboard_display.centered = !self.keyboard_display.centered;
                }
                self.console.events.push(ConsoleEvent::SettingsChanged);
                true
            }
            Row::MultitouchEnabled(player) => {
                let enabled = !self.multitouch_enabled()[player];
                match self.set_multitouch_enabled(player, enabled) {
                    Ok(()) => {
                        self.console.message = None;
                        self.console.events.push(ConsoleEvent::SettingsChanged);
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::Sensitivity | Row::Smoothing | Row::Deadzone | Row::MultitouchGuard => {
                let settings = self.touchpad_settings();
                let result = match row {
                    Row::Sensitivity => {
                        let tenths = (settings.sensitivity * 10.0).round() as i32
                            + sign * if big { 5 } else { 1 };
                        self.set_touchpad_sensitivity(f64::from(tenths.clamp(1, 50)) / 10.0)
                    }
                    Row::Smoothing => {
                        let ms = i32::from(settings.smoothing_ms) + sign * if big { 50 } else { 10 };
                        self.set_touchpad_smoothing(ms.clamp(10, 500) as u16)
                    }
                    Row::MultitouchGuard => {
                        let ms = i32::from(settings.multitouch_guard_ms) + sign * if big { 50 } else { 10 };
                        self.set_multitouch_guard(ms.clamp(0, 500) as u16)
                    }
                    _ => {
                        let percent = i32::from(settings.border_deadzone_percent)
                            + sign * if big { 5 } else { 1 };
                        self.set_touchpad_border_deadzone(percent.clamp(0, 25) as u16)
                    }
                };
                match result {
                    Ok(()) => {
                        if self.touchpad_settings() != settings {
                            self.console.events.push(ConsoleEvent::SettingsChanged);
                        }
                        self.console.message = None;
                    }
                    Err(error) => self.console.message = Some(error),
                }
                true
            }
            Row::Input => {
                // Option 0 is "disconnected"; port i is option i + 1.
                let count = self.console.ports.len() as i32 + 1;
                let current = self.console.pending_port.unwrap_or(self.console.port_selected)
                    .map_or(0, |index| index as i32 + 1);
                let next = (current + sign).rem_euclid(count);
                self.console.pending_port = Some((next > 0).then(|| next as usize - 1));
                true
            }
            Row::Channel | Row::XCc | Row::YCc => {
                let mut config = self.pending_input_config();
                let step = sign * if big { if row == Row::Channel { 4 } else { 10 } } else { 1 };
                match row {
                    Row::Channel => config.channel = (i32::from(config.channel) + step).clamp(1, 16) as u8,
                    Row::XCc => config.x_cc = (i32::from(config.x_cc) + step).clamp(0, 127) as u8,
                    _ => config.y_cc = (i32::from(config.y_cc) + step).clamp(0, 127) as u8,
                }
                self.console.pending_input = Some(config);
                self.console.message = None;
                true
            }
            Row::FingersCc | Row::DistanceCc | Row::AreaCc => {
                let mut config = self.pending_input_config();
                let cc = match row {
                    Row::FingersCc => &mut config.fingers_cc,
                    Row::DistanceCc => &mut config.distance_cc,
                    _ => &mut config.area_cc,
                };
                let next = (cc.map_or(-1, i32::from) + sign * if big { 10 } else { 1 }).clamp(-1, 127);
                *cc = (next >= 0).then_some(next as u8);
                self.console.pending_input = Some(config);
                self.console.message = None;
                true
            }
            Row::ScaleRoot => {
                // Option 0 is "off"; root r is option r + 1.
                let current = self.scale.map_or(0, |scale| scale.root as i32 + 1);
                let next = (current + sign).rem_euclid(AbsNotes::COUNT as i32 + 1);
                let root = (next > 0).then(|| AbsNotes::from_index(next as u8 - 1));
                self.set_scale_selection(root, self.scale_selection().1);
                self.console.events.push(ConsoleEvent::SettingsChanged);
                true
            }
            Row::ScaleType => {
                self.cycle_scale_type(sign);
                self.console.events.push(ConsoleEvent::SettingsChanged);
                true
            }
            Row::Layout => {
                let selected = self.next_layout(sign);
                if let Err(error) = self.set_layout(selected.h_rule, selected.v_rule, [0; ROW_COUNT]) {
                    self.console.message = Some(error);
                } else {
                    self.console.events.push(ConsoleEvent::SettingsChanged);
                }
                true
            }
            Row::HRule => {
                if let Err(error) = self.set_rules(step_rule(self.h_rule, sign, MAX_H_RULE), self.v_rule) {
                    self.console.message = Some(error);
                } else {
                    self.console.events.push(ConsoleEvent::SettingsChanged);
                }
                true
            }
            Row::VRule => {
                if let Err(error) = self.set_rules(self.h_rule, step_rule(self.v_rule, sign, MAX_V_RULE)) {
                    self.console.message = Some(error);
                } else {
                    self.console.events.push(ConsoleEvent::SettingsChanged);
                }
                true
            }
            Row::RowOffset(index) => {
                let mut offsets = self.row_offsets;
                offsets[index] = (offsets[index] + sign).clamp(-MAX_ROW_OFFSET, MAX_ROW_OFFSET);
                if let Err(error) = self.set_layout(self.h_rule, self.v_rule, offsets) {
                    self.console.message = Some(error);
                } else {
                    self.console.events.push(ConsoleEvent::SettingsChanged);
                }
                true
            }
            Row::MappingPick => {
                let count = self.console.mapping_names.len() as i32;
                if count > 0 {
                    self.console.mapping_selected =
                        (self.console.mapping_selected as i32 + sign).rem_euclid(count) as usize;
                }
                true
            }
            Row::SurfaceCardAssign => { self.assign_mapping_card(); true }
            Row::BankActivate | Row::BankCreate | Row::BankRename | Row::MultitouchInputMenu | Row::SurfaceCardsMenu | Row::SurfaceCreate | Row::SurfaceDuplicate | Row::SurfaceRename | Row::SurfaceDelete
            | Row::SurfaceMoveUp | Row::SurfaceMoveDown | Row::SurfaceEdit
            | Row::ArpMenu | Row::QuantizerMenu | Row::ClockMenu | Row::ArpEdit | Row::ArpCreate | Row::ArpRename | Row::ArpSettingsMenu | Row::ArpClockRefresh | Row::RowOffsetsMenu | Row::ResetRowOffsets | Row::NumpadMenu | Row::NumpadCcBehaviorMenu | Row::NumpadRoutingMenu | Row::NumpadSwapMenu | Row::NumpadSwapConfirm | Row::NumpadCardsMenu | Row::CardActivate | Row::CardCreate | Row::CardDuplicate | Row::CardRename | Row::CardDelete | Row::CardMoveUp | Row::CardMoveDown | Row::CardAssign | Row::NumpadName | Row::NumpadRgb | Row::MultiplayerMenu | Row::MappingLoad | Row::MappingSaveAs | Row::MappingDuplicate | Row::MappingRename
            | Row::MappingDelete | Row::MappingImport | Row::MappingExport
            | Row::DrumMenu | Row::DrumActivate | Row::DrumCreate | Row::DrumDuplicate
            | Row::DrumRename | Row::DrumDelete => false,
            Row::ClockOutput | Row::LayoutSave | Row::Refresh | Row::Disconnect | Row::ApplyInput
            | Row::ResetInput | Row::LearnX | Row::LearnY | Row::LearnFingers | Row::LearnDistance | Row::LearnArea => false,
        }
    }

    pub fn console_input(&mut self, key: ConsoleKey) {
        if !self.console.active || self.console_editing() {
            return;
        }
        let len = self.console_len();
        if key != ConsoleKey::Enter {
            if self.console.confirm_delete {
                self.console.message = None;
            }
            self.console.confirm_delete = false;
        }
        match key {
            ConsoleKey::Back => self.console_back(),
            ConsoleKey::Left => { self.console_adjust(-1); }
            ConsoleKey::Right => { self.console_adjust(1); }
            ConsoleKey::Plus => {
                self.console_adjust(FAST_STEP);
            }
            ConsoleKey::Minus => {
                self.console_adjust(-FAST_STEP);
            }
            ConsoleKey::Digit(digit) => {
                let index = if digit == 0 { 9 } else { usize::from(digit) - 1 };
                if index < len {
                    self.console.cursor = index;
                    self.console_activate();
                }
            }
            ConsoleKey::Up => self.console.cursor = (self.console.cursor + len - 1) % len,
            ConsoleKey::Down => self.console.cursor = (self.console.cursor + 1) % len,
            ConsoleKey::Enter => self.console_activate(),
        }
    }

    pub fn console_view(&self) -> ConsoleView {
        let entry = |label: &str, value: Option<String>, editable: bool, current: bool| ConsoleEntry {
            label: label.into(), value, editable, current,
        };
        let entries = match self.console.screen {
            ConsoleScreen::Root => ROOT_ENTRIES.iter()
                .map(|item| entry(if self.mapping_library_active && item.screen == ConsoleScreen::PlayMode {
                        "Mapping banks"
                    } else { item.label }, (item.screen == ConsoleScreen::PlayMode)
                    .then(|| self.selected_mapping_bank(self.output_source())
                        .map_or_else(|| self.editor_mode().to_string(), |bank| bank.name.clone())), false, false))
                .collect(),
            ConsoleScreen::PlayMode =>
                BowModeView::ALL.iter()
                    .map(|mode| entry(&mode.to_string(), None, false, *mode == self.editor_mode()))
                    .collect(),
            ConsoleScreen::ResetConfirm => vec![
                entry("Cancel", None, false, false),
                entry("Reset active settings", None, false, false),
            ],
            _ => {
                let settings = self.touchpad_settings();
                let input = self.pending_input_config();
                let applied_input = self.pfp.input.config;
                let port_name = |selected: Option<usize>| selected
                    .and_then(|index| self.console.ports.get(index).cloned())
                    .unwrap_or_else(|| "Disconnected".into());
                let wanted_port = self.console.pending_port.unwrap_or(self.console.port_selected);
                let number = |value: u8, applied: u8| if value == applied { value.to_string() } else { format!("{value} *") };
                let surface_cards = if matches!(self.console.screen, ConsoleScreen::SurfaceCards | ConsoleScreen::SurfaceCardEdit) {
                    self.current_surface_cards()
                } else { Vec::new() };
                let surface_card = surface_cards.get(self.console.surface_card_index);
                self.rows().iter().map(|row| match row {
                    Row::BankPick => {
                        let selection = if self.multiplayer_enabled() { self.output_source().index() + 1 } else { 0 };
                        let selected = self.mapping_library().selected[selection];
                        let bank = self.mapping_library().banks.get(self.console.bank_index);
                        entry("Bank", bank.map(|bank| bank.name.clone()), true,
                            bank.is_some_and(|bank| bank.id == selected))
                    }
                    Row::BankActivate => entry("Select bank", None, false, false),
                    Row::BankCreate => entry("New bank", None, false, false),
                    Row::BankRename => entry("Rename bank", None, false, false),
                    Row::BankMode => entry("Note mode", self.mapping_library().banks.get(self.console.bank_index)
                        .map(|bank| bank.note_mode.to_string()), true, false),
                    Row::SurfaceCardsMenu => entry("Surface mapping cards", None, false, false),
                    Row::SurfacePick => entry("Card", Some(surface_card.map_or_else(|| "(none)".into(),
                        |card| format!("{} / {}: {}", self.console.surface_card_index + 1, surface_cards.len(),
                            card.display_name_for(self.output_source())))), true, false),
                    Row::SurfaceCreate | Row::SurfaceDuplicate | Row::SurfaceRename | Row::SurfaceDelete
                    | Row::SurfaceMoveUp | Row::SurfaceMoveDown | Row::SurfaceEdit =>
                        entry(row.preview_label(), None, false, false),
                    Row::SurfaceCardSource => entry("Source", surface_card.map(|card| card.source.label_for(self.output_source()).into()), true, false),
                    Row::SurfaceCardAssign => entry("Assignment", surface_card.map(|card| {
                        if card.link.is_some() { "KB1 + KB2" }
                        else if self.output_source() == ControlSource::Touchpad { "KB1" } else { "KB2" }.into()
                    }), true, false),
                    Row::SurfaceCardTarget => entry("Target", surface_card.map(|card| card.target.label()), true, false),
                    Row::SurfaceCardEnabled => entry("Enabled", surface_card.map(|card| if card.enabled { "on" } else { "off" }.into()), true, false),
                    Row::SurfaceCardInvert => entry("Invert", surface_card.map(|card| if card.inverted { "on" } else { "off" }.into()), true, false),
                    Row::SurfaceCardRelease => entry("On release", surface_card.map(|card| if card.release.send_default { "Send default" } else { "Hold last value" }.into()), true, false),
                    Row::SurfaceCardDefault => entry("Saved default", surface_card.map(|card| card.release.default_value.to_string()), true, false),
                    Row::MappingSource => {
                        if self.console.screen == ConsoleScreen::MappingBanks {
                            entry("Player", Some(format!("KB{}", self.console.mapping_source.index() + 1)), true, false)
                        } else {
                            entry("Controller mapping", Some(self.console.mapping_source.to_string()), true, false)
                        }
                    }
                    Row::InvertX | Row::InvertY => {
                        let inversion = self.axis_inversion(self.console.mapping_source);
                        let enabled = if *row == Row::InvertX { inversion.invert_x } else { inversion.invert_y };
                        entry(if *row == Row::InvertX { "Invert X" } else { "Invert Y" },
                            Some(if enabled { "on" } else { "off" }.into()), true, false)
                    }
                    Row::Guard => entry("Guard", Some(format!("{} msg/s", self.expression_hz)), true, false),
                    Row::XOutput => entry("Pad/guitar X out",
                        Some(if self.pfp_vibrato() { "on" } else { "off" }.into()), true, false),
                    Row::Sensitivity => entry("Bow sensitivity", Some(format!("{:.1}x", settings.sensitivity)), true, false),
                    Row::Smoothing => entry("Bow smoothing", Some(format!("{} ms", settings.smoothing_ms)), true, false),
                    Row::Deadzone => entry("Border deadzone",
                        Some(format!("{}% per edge", settings.border_deadzone_percent)), true, false),
                    Row::MultitouchGuard => entry("Multitouch guard",
                        Some(format!("{} ms", settings.multitouch_guard_ms)), true, false),
                    Row::MultitouchEnabled(player) => entry(&format!("Multitouch KB{}", player + 1),
                        Some(if self.multitouch_enabled()[*player] { "on" } else { "off" }.into()), true, false),
                    Row::Input => entry("Input", Some(if wanted_port == self.console.port_selected {
                        port_name(wanted_port)
                    } else { format!("{} *", port_name(wanted_port)) }), true, false),
                    Row::Refresh => entry("Refresh ports", None, false, false),
                    Row::Disconnect => entry("Disconnect", None, false, false),
                    Row::Channel => entry("Channel", Some(number(input.channel, applied_input.channel)), true, false),
                    Row::XCc => entry("X CC", Some(number(input.x_cc, applied_input.x_cc)), true, false),
                    Row::YCc => entry("Y CC", Some(number(input.y_cc, applied_input.y_cc)), true, false),
                    Row::MultitouchInputMenu => entry("PMP multitouch", None, false, false),
                    Row::FingersCc | Row::DistanceCc | Row::AreaCc => {
                        let (name, value, applied) = match row {
                            Row::FingersCc => ("Fingers CC", input.fingers_cc, applied_input.fingers_cc),
                            Row::DistanceCc => ("Distance CC", input.distance_cc, applied_input.distance_cc),
                            _ => ("Area CC", input.area_cc, applied_input.area_cc),
                        };
                        let value_text = value.map_or_else(|| "off".into(), |cc| cc.to_string());
                        entry(name, Some(if value == applied { value_text } else { format!("{value_text} *") }), true, false)
                    }
                    Row::ApplyInput => entry("Apply", None, false, false),
                    Row::ResetInput => entry("Reset (ch1 X40 Y41)", None, false, false),
                    Row::LearnX => entry("Learn X", None, false, false),
                    Row::LearnY => entry("Learn Y", None, false, false),
                    Row::LearnFingers => entry("Learn fingers", None, false, false),
                    Row::LearnDistance => entry("Learn distance", None, false, false),
                    Row::LearnArea => entry("Learn area", None, false, false),
                    Row::ScaleRoot => entry("Scale root", Some(self.scale.map_or_else(
                        || "off".to_string(), |scale| scale.root.to_standard_string())), true, false),
                    Row::ScaleType => entry("Scale / mode",
                        Some(self.scale.map_or(self.scale_memory, |scale| scale.code).name().to_string()), true, false),
                    Row::Layout => entry("Layout preset", Some(self.layout_name()), true, false),
                    Row::LayoutSave => entry("Save H/V layout", None, false, false),
                    Row::ArpMenu => entry("Arpeggiator", None, false, false),
                    Row::QuantizerMenu => entry("Live quantizer", None, false, false),
                    Row::ClockMenu => entry("Clock / tempo", None, false, false),
                    Row::ClockNumerator | Row::ClockDenominator => {
                        let clock = self.clock_view_at(std::time::Instant::now());
                        let meter = if clock.source == crate::arpeggiator::ClockSource::Jack { clock.meter } else { self.clock_meter() };
                        let value = if *row == Row::ClockNumerator { meter.numerator } else { meter.denominator };
                        entry(if *row == Row::ClockNumerator { "Beats per bar" } else { "Beat unit" },
                            Some(value.to_string()), clock.source != crate::arpeggiator::ClockSource::Jack, false)
                    }
                    Row::QuantizerEnabled => entry("Quantizer", Some(if self.quantizer_config().enabled { "on" } else { "off" }.into()), true, false),
                    Row::QuantizerSubdivision => entry("Grid", Some(format!("1/{}", self.quantizer_config().subdivision)), true, false),
                    Row::QuantizerRelease => entry("Quantize release", Some(if self.quantizer_config().quantize_release { "on" } else { "off" }.into()), true, false),
                    Row::ArpEnabled => entry("Arpeggiator", Some(if self.arpeggiator_shared() {
                        self.arpeggiator_shared_owner().map_or_else(|| "off".into(), |owner| format!("shared KB{}", owner + 1))
                    } else { format!("KB{} {}", self.console.arp_player + 1,
                        if self.arpeggiator_players()[self.console.arp_player] { "on" } else { "off" }) }), true, false),
                    Row::ArpScope => entry("Arpeggiator scope", Some(if self.arpeggiator_shared() {
                        "Shared".into()
                    } else { "Individual".into() }), true, false),
                    Row::ArpTempo => entry("Internal tempo", Some(format!("{} BPM", self.arpeggiator_config().bpm)),
                        self.arpeggiator_config().clock == crate::arpeggiator::ClockSource::Internal, false),
                    Row::ArpSubdivision => entry("Subdivision", Some(format!("1/{}", self.arpeggiator_config().subdivision)), true, false),
                    Row::ArpGate => entry("Gate", Some(format!("{}%", self.arpeggiator_config().gate)), true, false),
                    Row::ArpPlayer => entry("Editor player", Some(format!("KB{}", self.console.arp_player + 1)), true, false),
                    Row::ArpPattern => entry("Select saved pattern", Some(self.saved_patterns().get(self.console.arp_pattern_cursor)
                        .map_or_else(|| "(none saved)".into(), |pattern| pattern.name.clone())), true, false),
                    Row::ArpEdit => entry("Open editor", None, false, false),
                    Row::ArpCreate => entry("New named pattern", None, false, false),
                    Row::ArpRename => entry("Rename pattern", None, false, false),
                    Row::ArpSettingsMenu => entry("Gate and note mode", None, false, false),
                    Row::ArpClockSource => entry("Clock source", Some(match self.arpeggiator_config().clock {
                        crate::arpeggiator::ClockSource::Internal => "Internal",
                        crate::arpeggiator::ClockSource::Midi => "MIDI Clock",
                        crate::arpeggiator::ClockSource::Jack => "JACK Transport",
                    }.into()), true, false),
                    Row::ArpClockInput => {
                        let index = self.console.arp_clock_pending_port.or(self.console.arp_clock_port);
                        let label = if cfg!(target_os = "linux") && index == Some(0) {
                            "Virtual MIDI Clock input".into()
                        } else {
                            index.and_then(|index| self.console.ports.get(index)).cloned()
                                .unwrap_or_else(|| "Disconnected".into())
                        };
                        entry("MIDI Clock input", Some(label), true, false)
                    }
                    Row::ArpClockRefresh => entry("Refresh MIDI inputs", None, false, false),
                    Row::ClockOutput => entry("MIDI Clock output",
                        Some(if !self.console.clock_output_enabled { "off" }
                            else if self.arpeggiator_config().clock == crate::arpeggiator::ClockSource::Internal { "on" }
                            else { "on (internal only)" }.into()), false, false),
                    Row::ArpGateSource => entry("Gate source", Some(format!("KB{}: {}", self.console.arp_player + 1,
                        self.arpeggiator_gate_sources()[self.console.arp_player].label())), true, false),
                    Row::ArpNoteMode => entry("Note mode", Some(format!("KB{}: {}", self.console.arp_player + 1,
                        self.arpeggiator_note_modes()[self.console.arp_player].label())), true, false),
                    Row::HRule => entry("H rule (semitones)", Some(self.h_rule.to_string()), true, false),
                    Row::VRule => entry("V rule (semitones)", Some(self.v_rule.to_string()), true, false),
                    Row::RowOffsetsMenu => entry("Row offsets", None, false, false),
                    Row::RowOffset(index) => entry(["Z row", "A row", "Q row", "1 row", "F1 row"][*index],
                        Some(format!("{:+} semitones", self.row_offsets[*index])), true, false),
                    Row::ResetRowOffsets => entry("Reset offsets", None, false, false),
                    Row::MappingPick => entry("Configuration/Preset", Some(self.selected_mapping()
                        .unwrap_or_else(|| "(none saved)".into())), true, false),
                    Row::MappingLoad => entry("Load", None, false, false),
                    Row::MappingSaveAs => entry("Save as...", None, false, false),
                    Row::MappingDuplicate => entry("Duplicate...", None, false, false),
                    Row::MappingRename => entry("Rename...", None, false, false),
                    Row::MappingDelete => entry("Delete", None, false, false),
                    Row::MappingImport => entry("Import file...", None, false, false),
                    Row::MappingExport => entry("Export file...", None, false, false),
                    Row::KeyLabels => entry("Key labels", Some(self.keyboard_display.labels.label().into()), true, false),
                    Row::KeyAlignment => entry("Alignment", Some(
                        if self.keyboard_display.centered { "Centered" } else { "Top left" }.into()), true, false),
                    Row::KeyProfile => entry("Keyboard profile", Some(self.keyboard_display.profile.label().into()), true, false),
                    Row::KeyLegends => entry("Key legends", Some(self.keyboard_display.legends.label().into()), true, false),
                    Row::KeySaturation => entry("Color intensity",
                        Some(format!("{}%", self.keyboard_display.color_saturation)), true, false),
                    Row::KeyColors => entry("Color scheme",
                        Some(self.keyboard_display.color_scheme.name().into()), true, false),
                    Row::SwapSurfaceSources => entry("Swap Touchpad / PMP", Some(
                        if self.multiplayer_enabled() {
                            if self.surface_sources_swapped() { "on (solo only)" } else { "off (solo only)" }
                        } else if self.surface_sources_swapped() { "on" } else { "off" }.into()), true, false),
                    Row::BackgroundTransparency => entry("Background", Some(format!("{}%", self.keyboard_display.background_transparency)), true, false),
                    Row::ScreenTransparency => entry("Screens", Some(format!("{}%", self.keyboard_display.screen_transparency)), true, false),
                    Row::KeyTransparency => entry("Black keys", Some(format!("{}%", self.keyboard_display.key_transparency)), true, false),
                    Row::ColoredKeyTransparency => entry("Colored keys", Some(format!("{}%", self.keyboard_display.colored_key_transparency)), true, false),
                    Row::TransparencyEnabled => entry("Transparency", Some(if self.keyboard_display.transparency_enabled { "on" } else { "off" }.into()), true, false),
                    Row::WoodBorder => entry("Wood border", Some(if self.keyboard_display.wood_border { "on" } else { "off" }.into()), true, false),
                    Row::WoodPlank => entry("Wooden plank", Some(match self.keyboard_display.wood_plank {
                        None => "Follow background", Some(true) => "on", Some(false) => "off",
                    }.into()), true, false),
                    Row::MultiplayerMenu => entry("Multiplayer", None, false, false),
                    Row::NumpadMenu => entry("Numpad MIDI", None, false, false),
                    Row::NumpadCardsMenu => entry("Keypad cards", None, false, false),
                    Row::NumpadScope => entry("Editor", Some(if self.console.numpad_fixed { "Fixed keys" } else { "Active card keys" }.into()), true, false),
                    Row::CardPick => entry("Card", self.numpad_deck().cards.get(self.console.card_index)
                        .map(|card| format!("{} (KB{})", card.name, card.player + 1)), true, false),
                    Row::CardActivate => entry("Activate / edit card", None, false, false),
                    Row::CardCreate => entry("New card (current KB)", None, false, false),
                    Row::CardDuplicate => entry("Duplicate to current KB", None, false, false),
                    Row::CardRename => entry("Rename card", None, false, false),
                    Row::CardDelete => entry("Delete card", None, false, false),
                    Row::CardMoveUp => entry("Move card up", None, false, false),
                    Row::CardMoveDown => entry("Move card down", None, false, false),
                    Row::CardAssign => entry("Transfer to other KB", None, false, false),
                    Row::NumpadCcBehaviorMenu => entry("CC behavior", None, false, false),
                    Row::NumpadRoutingMenu => entry("Numpad routing & look", None, false, false),
                    Row::NumpadSwapMenu => entry("Swap card keys", None, false, false),
                    Row::NumpadSwapTarget => entry("Swap with key",
                        Some(crate::numpad::numpad_key_label(self.console.swap_target)), true, false),
                    Row::NumpadSwapConfirm => entry("Confirm swap",
                        Some(format!("{} <-> {}", crate::numpad::numpad_key_label(self.console.numpad_digit),
                            crate::numpad::numpad_key_label(self.console.swap_target))), false, false),
                    Row::NumpadPlayer => entry("Keyboard", Some(format!("KB{}", self.console.numpad_player + 1)), true, false),
                    Row::NumpadDigit => entry("Key", Some(crate::numpad::numpad_key_label(self.console.numpad_digit)), true, false),
                    Row::NumpadChannel => entry("MIDI channel",
                        Some(self.numpad_routes()[self.console.numpad_player].channel
                            .map_or_else(|| "Keyboard".into(), |channel| channel.to_string())), true, false),
                    Row::NumpadOutput => entry("MIDI output",
                        Some(if cfg!(target_os = "linux") { self.numpad_routes()[self.console.numpad_player].destination.clone()
                            .unwrap_or_else(|| format!("Follow KB{}", self.console.numpad_player + 1)) }
                            else { self.numpad_routes()[self.console.numpad_player].destination
                                .clone().unwrap_or_else(|| "Keyboard".into()) }), true, false),
                    Row::DrumOutput => entry("Drums output", Some(self.drum_outputs()[self.console.numpad_player]
                        .clone().unwrap_or_else(|| if cfg!(target_os = "linux") {
                            format!("Drums KB{}", self.console.numpad_player + 1)
                        } else { "Disconnected".into() })), true, false),
                    Row::DrumMenu => entry("Drum layouts", None, false, false),
                    Row::DrumPick => entry("Layout", self.drum_library.layouts.get(self.console.drum_index)
                        .map(|layout| layout.name.clone()), true, false),
                    Row::DrumActivate => entry("Select for keyboard", None, false, false),
                    Row::DrumCreate => entry("New blank layout", None, false, false),
                    Row::DrumDuplicate => entry("Duplicate layout", None, false, false),
                    Row::DrumRename => entry("Rename layout", None, false, false),
                    Row::DrumDelete => entry("Delete layout", None, false, false),
                    Row::NumpadName | Row::NumpadColor | Row::NumpadRgb => {
                        let appearance = self.numpad_appearance();
                        let pad = &appearance[self.console.numpad_player][self.console.numpad_digit];
                        match row {
                            Row::NumpadName => entry("Key name", Some(if pad.name.is_empty() { "(automatic)".into() } else { pad.name.clone() }), false, false),
                            Row::NumpadColor => entry("Key color", Some(PAD_COLORS.iter()
                                .find(|(_, color)| *color == pad.color).map_or("Custom", |(name, _)| *name).into()), true, false),
                            _ => entry("Custom RGB", Some(pad.color.map_or_else(|| "Default".into(), |[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}"))), false, false),
                        }
                    }
                    Row::NumpadSendOn | Row::NumpadSendOff => {
                        let config = self.numpad_configs()[self.console.numpad_player];
                        let digit = self.console.numpad_digit;
                        let toggle = matches!(config.keys[digit], NumpadBinding::Cc { toggle: true, .. });
                        let on = *row == Row::NumpadSendOn;
                        let label = match (toggle, on) {
                            (false, true) => "Send on press",
                            (false, false) => "Send on release",
                            (true, true) => "Send on activate",
                            (true, false) => "Send on deactivate",
                        };
                        let enabled = if on { config.cc_events[digit].on } else { config.cc_events[digit].off };
                        entry(label, Some(if enabled { "on" } else { "off" }.into()), true, false)
                    }
                    Row::NumpadOnSource | Row::NumpadOffSource => {
                        let config = self.numpad_configs()[self.console.numpad_player];
                        let digit = self.console.numpad_digit;
                        let (label, value) = match (*row, config.keys[digit]) {
                            (Row::NumpadOnSource, NumpadBinding::Note { .. }) =>
                                ("Velocity source", config.sources[digit].on.label()),
                            (Row::NumpadOnSource, NumpadBinding::Cc { .. }) =>
                                ("On source", config.sources[digit].on.label()),
                            (Row::NumpadOffSource, NumpadBinding::Cc { .. }) =>
                                ("Off source", config.sources[digit].off.label()),
                            (Row::NumpadOnSource, _) => ("On source", "-"),
                            _ => ("Off source", "-"),
                        };
                        entry(label, Some(value.into()), true, false)
                    }
                    Row::NumpadKind | Row::NumpadNumber | Row::NumpadOn | Row::NumpadOff | Row::NumpadToggle => {
                        let binding = self.numpad_configs()[self.console.numpad_player].keys[self.console.numpad_digit];
                        let (label, value) = match (*row, binding) {
                            (Row::NumpadKind, value) => ("Action", match value {
                                NumpadBinding::Disabled => "Disabled", NumpadBinding::Note { .. } => "Note", NumpadBinding::Cc { .. } => "CC",
                                NumpadBinding::Bank { .. } => "Bank", NumpadBinding::Program { .. } => "Program",
                                NumpadBinding::Pattern { .. } => "Arpeggiator pattern",
                            }.into()),
                            (Row::NumpadNumber, NumpadBinding::Note { note, .. }) => ("Note number", note.to_string()),
                            (Row::NumpadNumber, NumpadBinding::Cc { controller, .. }) => ("CC number", controller.to_string()),
                            (Row::NumpadNumber, NumpadBinding::Bank { selection }) => ("Bank selection", selection.label()),
                            (Row::NumpadNumber, NumpadBinding::Program { selection }) => ("Program selection", selection.label()),
                            (Row::NumpadNumber, NumpadBinding::Pattern { id }) => ("Pattern", self.saved_patterns().iter()
                                .find(|pattern| pattern.id == id).map_or_else(|| format!("Missing #{id}"), |pattern| pattern.name.clone())),
                            (Row::NumpadOn, NumpadBinding::Note { velocity, .. }) => ("Velocity", velocity.to_string()),
                            (Row::NumpadOn, NumpadBinding::Cc { on, .. }) => ("On value", on.to_string()),
                            (Row::NumpadOff, NumpadBinding::Cc { off, .. }) => ("Off value", off.to_string()),
                            (Row::NumpadToggle, NumpadBinding::Note { toggle, .. } | NumpadBinding::Cc { toggle, .. }) =>
                                ("Behavior", if toggle { "Toggle" } else { "Momentary" }.into()),
                            (Row::NumpadNumber, _) => ("Number", "-".into()),
                            (Row::NumpadOn, _) => ("On value", "-".into()),
                            (Row::NumpadOff, _) => ("Off value", "-".into()),
                            _ => ("Behavior", "-".into()),
                        };
                        entry(label, Some(value), true, false)
                    }
                    Row::MultiplayerEnabled => entry("Multiplayer", Some(
                        if self.multiplayer_enabled() { "on" } else { "off" }.into()), true, false),
                    Row::PlayerOneMode | Row::PlayerTwoMode => {
                        let player = usize::from(*row == Row::PlayerTwoMode);
                        entry(if player == 0 { "KB1 / Touchpad mode" } else { "KB2 / PMP mode" },
                            self.player_mode(player).map(|mode| mode.to_string()), true, false)
                    }
                    Row::PlayerOneChannel | Row::PlayerTwoChannel => {
                        let player = usize::from(*row == Row::PlayerTwoChannel);
                        entry(if player == 0 { "KB1 channel" } else { "KB2 channel" },
                            self.player_channel(player).map(|channel| channel.to_string()), true, false)
                    }
                }).collect()
            }
        };
        let message = self.console.message.clone().or_else(|| match self.console.screen {
            ConsoleScreen::MidiOut if !self.editor_mode().is_touch_gated() =>
                Some("Select Bow, Pad, Guitar or Pad Hold to map output".to_string()),
            ConsoleScreen::SurfaceCards | ConsoleScreen::SurfaceCardEdit if !self.mapping_library_active && !self.editor_mode().is_touch_gated() =>
                Some("Select a touch play mode for this controller".to_string()),
            ConsoleScreen::MidiIn if !self.mapping_library_active && !self.mode_for_source(ControlSource::Pmp).is_touch_gated() =>
                Some("Select Bow, Pad, Guitar or Pad Hold to map PMP input".to_string()),
            _ => None,
        });
        let mut footer = match self.console.screen {
            ConsoleScreen::Clock => vec![
                format!("State: {:?}", self.clock_view_at(std::time::Instant::now()).state),
                "One revolution per bar; JACK supplies its meter.".into(),
                "MENU+C opens this shared clock menu.".into(),
            ],
            ConsoleScreen::Root => ROOT_ENTRIES.get(self.console.cursor)
                .map(|entry| vec![entry.help.to_string()]).unwrap_or_default(),
            ConsoleScreen::Keyboard => vec![
                "1-6 Display: labels, alignment, profile, legends and colors.".into(),
                "7-9 Performance: multiplayer, numpad MIDI and routing / look.".into(),
            ],
            ConsoleScreen::NumpadCcBehavior => vec![format!("KB{} / key {}",
                self.console.numpad_player + 1, crate::numpad::numpad_key_label(self.console.numpad_digit))],
            ConsoleScreen::Numpad => vec![
                "0 Editor: choose Fixed keys to map keypad controls, Num Lock and Enter.".into(),
                "Fixed keys do not change between cards.".into(),
            ],
            ConsoleScreen::NumpadRouting => {
                let mut hints = vec![
                    "8 Editor: Fixed keys; 4 Key selects the key to edit.".into(),
                    "5 Name and 6-7 Color edit the selected key, independent of cards.".into(),
                ];
                if cfg!(target_os = "linux") {
                    hints.push(format!("Choose Follow KB{} or an independent keypad output.",
                        self.console.numpad_player + 1));
                }
                hints
            }
            ConsoleScreen::NumpadSwap => vec![format!("Source: KB{} key {} in active card. Backspace cancels.",
                self.console.numpad_player + 1, crate::numpad::numpad_key_label(self.console.numpad_digit))],
            ConsoleScreen::NumpadCards => vec![format!("New / duplicate target: KB{} (change in Numpad MIDI).", self.console.numpad_player + 1)],
            ConsoleScreen::SurfaceCards | ConsoleScreen::SurfaceCardEdit => vec![
                format!("{} / {}. Changes save immediately.", self.output_source(), self.editor_mode()),
                "First available card wins; release applies only without a live card.".into(),
                "Touch sends position; velocity is sampled at note onset.".into(),
            ],
            ConsoleScreen::Surface => vec![
                "1-3 Bow response / borders; 4-6 controller source / axis inversions.".into(),
                "7 Multitouch guard; 8-9 multitouch for KB1 / KB2.".into(),
            ],
            ConsoleScreen::MidiOut => vec![
                "Guard limits controller output; surface mapping cards edit routes.".into(),
            ],
            ConsoleScreen::Mappings => vec![
                "1-3 Select / load / save; 4-6 organize; 7-8 import / export.".into(),
            ],
            _ => Vec::new(),
        };
        if let Some(status) = self.quantizer_status() {
            footer.push(status);
        }
        if self.console.screen == ConsoleScreen::MidiIn {
            let input = &self.pfp.input;
            let level = |value: Option<u8>| value.map_or_else(|| "-".to_string(), |value| value.to_string());
            footer.extend([
                format!("messages {}", input.received_count),
                midi_message_text(input),
                format!("ch{} X {} Y {} vel {}", input.config.channel, level(input.x), level(input.y), level(input.velocity)),
                if self.multiplayer_enabled() {
                    format!("fingers {} distance {} area {}", input.fingers, level(input.distance), level(input.area))
                } else {
                    input.note.map_or_else(|| "touch off".to_string(), |note| format!("touch on ({note})"))
                },
            ]);
        }
        ConsoleView {
            active: self.console.active, breadcrumb: self.console.screen.breadcrumb(),
            entries, cursor: self.console.cursor, message, footer,
            warnings: if matches!(self.console.screen, ConsoleScreen::SurfaceCards | ConsoleScreen::SurfaceCardEdit | ConsoleScreen::MidiOut)
                && (self.mapping_library_active || self.surface_editor_mode().is_touch_gated()) {
                surface_mapping::conflicts(&self.current_surface_cards())
            } else { Vec::new() },
            edit: self.console.edit.as_ref().map(|edit| (match edit.purpose {
                EditPurpose::MidiBank { player: 0, .. } => "KB1 MIDI bank (0-127)",
                EditPurpose::MidiBank { .. } => "KB2 MIDI bank (0-127)",
                EditPurpose::DrumNote { .. } => "Drum note 0-127 (blank = disabled)",
                EditPurpose::DrumLabel { .. } => "Drum label (blank = note number)",
                EditPurpose::DrumCreate => "new drum layout name",
                EditPurpose::DrumDuplicate => "duplicate drum layout as",
                EditPurpose::DrumRename => "rename drum layout",
                EditPurpose::SaveAs => "save as",
                EditPurpose::LayoutSave => "save H/V layout as",
                EditPurpose::ArpCreate => "new pattern name",
                EditPurpose::ArpRename => "rename pattern",
                EditPurpose::Duplicate => "duplicate as",
                EditPurpose::Rename => "rename to",
                EditPurpose::ImportFile => "import path",
                EditPurpose::ExportFile => "export path",
                EditPurpose::NumpadName => "key name (blank = automatic)",
                EditPurpose::NumpadRgb => "RGB hex RRGGBB (blank = default)",
                EditPurpose::CardCreate => "new card name",
                EditPurpose::MappingBankCreate => "new bank name",
                EditPurpose::MappingBankRename => "rename bank",
                EditPurpose::CardDuplicate => "duplicate card name",
                EditPurpose::CardRename => "rename card",
                EditPurpose::SurfaceCardRename => "rename surface card",
            }.to_string(), edit.value.clone())),
            edit_digits_only: self.console.edit.as_ref().is_some_and(|edit| matches!(edit.purpose,
                EditPurpose::MidiBank { .. } | EditPurpose::DrumNote { .. })),
            edit_cursor: self.console.edit.as_ref().map(|edit| edit.cursor),
            preview: self.console_preview(),
            numpad_card_names: self.numpad_deck().selected.map(|id| self.numpad_deck().cards.iter()
                .find(|card| card.id == id).map_or_else(String::new, |card| card.name.clone())),
        }
    }

    fn console_preview(&self) -> ConsolePreview {
        if !self.console_editing() && self.console.scale_shortcut_preview.is_some_and(|started|
            started.elapsed() < std::time::Duration::from_secs(2))
        {
            return self.scale_type_preview();
        }
        if let Some(editor) = &self.console.mapping_editor {
            let title = if self.mapping_library_active {
                let bank = self.selected_mapping_bank(self.output_source()).expect("validated bank selection");
                if self.multiplayer_enabled() {
                    format!("KB{} / {} MAPPINGS", self.output_source().index() + 1, bank.name)
                } else {
                    format!("{} MAPPINGS", bank.name)
                }
            } else {
                format!("{} / {} MAPPINGS", self.output_source(), editor.mode)
            };
            let mut entries = vec![
                format!("Page {}", editor.page + 1),
                "Key: toggle / create".into(),
                "SEL + key: edit".into(),
                "PgUp / PgDn: pages".into(),
                "SEL + +/-: bank".into(),
            ];
            if !self.mapping_library_active || self.multiplayer_enabled() {
                entries.push("Left / Right: KB1 / KB2".into());
            }
            entries.push("Esc: return".into());
            return ConsolePreview {
                title,
                entries,
                selected: 0,
            };
        }
        if let Some(preview) = self.arpeggiator_preview() {
            return preview;
        }
        if let Some((started, preview)) = &self.console.temporary_preview {
            if started.elapsed() < std::time::Duration::from_secs(2) {
                return preview.clone();
            }
        }
        if !self.console.active {
            return if let Some(player) = self.console.preview_numpad_player {
                self.numpad_cards_preview(Some(player), self.numpad_deck().selected[player])
            } else if self.console.show_scale_types {
                self.scale_type_preview()
            } else if self.mapping_library_active {
                let selection = if self.multiplayer_enabled() { self.output_source().index() + 1 } else { 0 };
                let selected = self.mapping_library().selected[selection];
                ConsolePreview {
                    title: "MAPPING BANKS".into(),
                    entries: self.mapping_library().banks.iter().map(|bank| bank.name.clone()).collect(),
                    selected: self.mapping_library().banks.iter().position(|bank| bank.id == selected)
                        .expect("validated bank selection"),
                }
            } else {
                ConsolePreview::play_modes(self.editor_mode())
            };
        }
        let rows = self.rows();
        let selected_row = rows.get(self.console.cursor).copied();
        let (title, entries, selected) = match self.console.screen {
            ConsoleScreen::SurfaceCards | ConsoleScreen::SurfaceCardEdit => {
                let cards = self.current_surface_cards();
                return ConsolePreview {
                    title: format!("{} / {} CARDS", self.output_source(), self.editor_mode()),
                    entries: cards.iter().map(|card| format!("{}{}: {} > {}", if card.enabled { "" } else { "[off] " },
                        card.display_name_for(self.output_source()), card.source.label_for(self.output_source()), card.target.label())).collect(),
                    selected: self.console.surface_card_index.min(cards.len().saturating_sub(1)),
                };
            }
            ConsoleScreen::NumpadCards => {
                let card = &self.numpad_deck().cards[self.console.card_index.min(self.numpad_deck().cards.len() - 1)];
                return self.numpad_cards_preview(None, card.id);
            }
            ConsoleScreen::NumpadRouting if selected_row == Some(Row::NumpadColor) => {
                let color = self.numpad_appearance()[self.console.numpad_player][self.console.numpad_digit].color;
                let mut colors: Vec<String> = PAD_COLORS.iter().map(|(name, _)| (*name).into()).collect();
                let selected = PAD_COLORS.iter().position(|(_, value)| *value == color)
                    .unwrap_or_else(|| {
                        if let Some([r, g, b]) = color {
                            colors.push(format!("Custom #{r:02X}{g:02X}{b:02X}"));
                        }
                        colors.len() - 1
                    });
                ("KEY COLOR", colors, selected)
            }
            ConsoleScreen::MappingBanks => ("MAPPING BANKS",
                self.mapping_library().banks.iter().map(|bank| bank.name.clone()).collect(),
                self.console.bank_index),
            _ if selected_row == Some(Row::MappingSource) => (
                "CONTROLLER MAPPING", ControlSource::ALL.iter().map(ToString::to_string).collect(),
                self.console.mapping_source.index(),
            ),
            ConsoleScreen::Root => ("MENU", ROOT_ENTRIES.iter().map(|entry|
                if self.mapping_library_active && entry.screen == ConsoleScreen::PlayMode {
                    "Mapping banks".into()
                } else { entry.label.to_string() }).collect(), self.console.cursor),
            ConsoleScreen::PlayMode => ("PLAY MODE", BowModeView::ALL.iter().map(ToString::to_string).collect(),
                BowModeView::ALL.iter().position(|mode| *mode == self.editor_mode()).unwrap_or(0)),
            ConsoleScreen::ResetConfirm => ("GENERAL RESET", vec![
                "Cancel".into(), "Reset active settings".into(),
            ], self.console.cursor),
            ConsoleScreen::Music if selected_row == Some(Row::ScaleType) => {
                return self.scale_type_preview();
            }
            ConsoleScreen::Music if selected_row == Some(Row::ScaleRoot) => {
                let mut roots = vec!["Off".to_string()];
                roots.extend((0..AbsNotes::COUNT).map(|index| AbsNotes::from_index(index as u8).to_standard_string()));
                let selected = self.scale.map_or(0, |scale| scale.root as usize + 1);
                ("SCALE ROOT", roots, selected)
            }
            ConsoleScreen::Music if selected_row == Some(Row::Layout) => {
                let available = self.layouts();
                let selected = available.iter().position(|layout| (layout.h_rule, layout.v_rule) == (self.h_rule, self.v_rule))
                    .unwrap_or(available.len());
                let mut layouts: Vec<_> = available.into_iter().map(|layout| layout.name).collect();
                if selected == layouts.len() { layouts.push(LayoutPreset::Customized.name().into()); }
                ("LAYOUT PRESET", layouts, selected)
            }
            ConsoleScreen::MidiIn if selected_row == Some(Row::Input) => {
                let mut ports = vec!["Disconnected".to_string()];
                ports.extend(self.console.ports.iter().cloned());
                let selected = self.console.pending_port.unwrap_or(self.console.port_selected).map_or(0, |index| index + 1);
                ("MIDI INPUT", ports, selected)
            }
            ConsoleScreen::Mappings if selected_row == Some(Row::MappingPick) => {
                let entries = if self.console.mapping_names.is_empty() {
                    vec!["(none saved)".to_string()]
                } else {
                    self.console.mapping_names.clone()
                };
                ("SAVED CONFIGURATIONS/PRESETS", entries, self.console.mapping_selected)
            }
            ConsoleScreen::Keyboard if selected_row == Some(Row::KeyLabels) => {
                let labels = crate::view_model::KeyLabels::ALL;
                ("KEY LABELS", labels.iter().map(|label| label.label().into()).collect(),
                    labels.iter().position(|label| *label == self.keyboard_display.labels).expect("key labels"))
            }
            ConsoleScreen::Keyboard if selected_row == Some(Row::KeyColors) => {
                let schemes = crate::view_model::KeyColorScheme::ALL;
                ("KEY COLORS", schemes.iter().map(|scheme| scheme.name().into()).collect(),
                    schemes.iter().position(|scheme| *scheme == self.keyboard_display.color_scheme).unwrap_or(0))
            }
            ConsoleScreen::Keyboard if selected_row == Some(Row::KeyAlignment) => {
                ("LABEL ALIGNMENT", vec!["Top left".into(), "Centered".into()],
                    usize::from(self.keyboard_display.centered))
            }
            ConsoleScreen::Keyboard if selected_row == Some(Row::KeyProfile) => {
                ("KEYBOARD PROFILE", KeyboardProfile::ALL.iter()
                    .map(|profile| profile.label().to_string()).collect(),
                    KeyboardProfile::ALL.iter().position(|profile| *profile == self.keyboard_display.profile).unwrap_or(0))
            }
            ConsoleScreen::Keyboard if selected_row == Some(Row::KeyLegends) => {
                ("KEY LEGENDS", KeyboardLegends::ALL.iter()
                    .map(|layout| layout.label().to_string()).collect(),
                    KeyboardLegends::ALL.iter().position(|layout| *layout == self.keyboard_display.legends).unwrap_or(0))
            }
            ConsoleScreen::Sound if selected_row == Some(Row::XOutput) => {
                ("X OUTPUT", vec!["Off".into(), "On".into()], usize::from(self.pfp_vibrato()))
            }
            _ => {
                return ConsolePreview {
                    title: self.console.screen.label().to_ascii_uppercase(),
                    entries: rows.iter().map(|row| row.preview_label().to_string()).collect(),
                    selected: self.console.cursor,
                };
            }
        };
        ConsolePreview { title: title.into(), entries, selected }
    }

    fn numpad_cards_preview(&self, player: Option<usize>, selected_id: u64) -> ConsolePreview {
        let cards: Vec<_> = self.numpad_deck().cards.iter()
            .filter(|card| player.is_none_or(|player| card.player == player)).collect();
        ConsolePreview {
            title: player.map_or_else(|| "KEYPAD CARDS".into(), |player| format!("KB{} KEYPAD CARDS", player + 1)),
            entries: cards.iter().map(|card| format!("KB{}: {}", card.player + 1, card.name)).collect(),
            selected: cards.iter().position(|card| card.id == selected_id).unwrap_or(0),
        }
    }

    fn scale_type_preview(&self) -> ConsolePreview {
        let active = self.scale_selection().1;
        ConsolePreview {
            title: "SCALE / MODE".into(),
            entries: ScaleCodes::ALL.iter().map(|code| code.name().to_string()).collect(),
            selected: ScaleCodes::ALL.iter().position(|code| *code == active).unwrap_or(0),
        }
    }
}

impl Row {
    fn preview_label(self) -> &'static str {
        match self {
            Self::BankPick => "Bank", Self::BankActivate => "Select bank", Self::BankCreate => "New bank",
            Self::BankRename => "Rename bank", Self::BankMode => "Note mode",
            Self::MappingSource => "Controller mapping",
            Self::InvertX => "Invert X", Self::InvertY => "Invert Y",
            Self::Guard => "Guard",
            Self::XOutput => "Pad/guitar X out",
            Self::Sensitivity => "Bow sensitivity", Self::Smoothing => "Bow smoothing",
            Self::Deadzone => "Border deadzone", Self::MultitouchGuard => "Multitouch guard",
            Self::MultitouchEnabled(_) => "Multitouch", Self::Input => "Input",
            Self::Refresh => "Refresh ports", Self::Disconnect => "Disconnect",
            Self::Channel => "Channel", Self::XCc => "X CC", Self::YCc => "Y CC",
            Self::MultitouchInputMenu => "PMP multitouch",
            Self::FingersCc => "Fingers CC", Self::DistanceCc => "Distance CC", Self::AreaCc => "Area CC",
            Self::ApplyInput => "Apply", Self::ResetInput => "Reset input",
            Self::LearnX => "Learn X", Self::LearnY => "Learn Y",
            Self::LearnFingers => "Learn fingers", Self::LearnDistance => "Learn distance", Self::LearnArea => "Learn area",
            Self::ScaleRoot => "Scale root", Self::ScaleType => "Scale / mode",
            Self::Layout => "Layout preset", Self::HRule => "H rule", Self::VRule => "V rule",
            Self::LayoutSave => "Save H/V layout",
            Self::ArpMenu | Self::ArpEnabled => "Arpeggiator",
            Self::ArpScope => "Arpeggiator scope",
            Self::ArpTempo => "Tempo", Self::ArpSubdivision => "Subdivision",
            Self::ArpGate => "Gate", Self::ArpPlayer => "Editor player",
            Self::ArpPattern => "Select saved pattern", Self::ArpEdit => "Open editor",
            Self::ArpCreate => "New named pattern", Self::ArpRename => "Rename pattern",
            Self::ArpGateSource => "Gate source", Self::ArpNoteMode => "Note mode",
            Self::ArpSettingsMenu => "Gate and note mode", Self::ArpClockSource => "Clock source",
            Self::ClockMenu => "Clock", Self::ClockNumerator => "Beats per bar", Self::ClockDenominator => "Beat unit",
            Self::ArpClockInput => "MIDI Clock input", Self::ArpClockRefresh => "Refresh MIDI inputs",
            Self::ClockOutput => "MIDI Clock output",
            Self::QuantizerMenu | Self::QuantizerEnabled => "Live quantizer",
            Self::QuantizerSubdivision => "Grid", Self::QuantizerRelease => "Quantize release",
            Self::RowOffsetsMenu => "Row offsets", Self::RowOffset(_) => "Row offset",
            Self::ResetRowOffsets => "Reset offsets",
            Self::MappingPick => "Configuration/Preset", Self::MappingLoad => "Load",
            Self::MappingSaveAs => "Save as", Self::MappingDuplicate => "Duplicate",
            Self::MappingRename => "Rename", Self::MappingDelete => "Delete",
            Self::MappingImport => "Import file", Self::MappingExport => "Export file",
            Self::KeyLabels => "Key labels", Self::KeyAlignment => "Alignment",
            Self::KeyProfile => "Keyboard profile", Self::KeyLegends => "Key legends",
            Self::KeySaturation => "Color intensity",
            Self::KeyColors => "Color scheme",
            Self::BackgroundTransparency => "Background transparency",
            Self::ScreenTransparency => "Screen transparency",
            Self::KeyTransparency => "Key transparency",
            Self::ColoredKeyTransparency => "Colored key transparency",
            Self::TransparencyEnabled => "Transparency",
            Self::WoodBorder => "Wood border",
            Self::WoodPlank => "Wooden plank",
            Self::MultiplayerMenu | Self::MultiplayerEnabled => "Multiplayer",
            Self::NumpadMenu => "Numpad MIDI", Self::NumpadPlayer => "Keyboard",
            Self::NumpadRoutingMenu => "Numpad routing & look",
            Self::NumpadSwapMenu => "Swap card keys", Self::NumpadSwapTarget => "Swap with key",
            Self::NumpadSwapConfirm => "Confirm swap",
            Self::NumpadDigit => "Key",
            Self::NumpadKind => "Action", Self::NumpadNumber => "Number",
            Self::NumpadOn => "On value", Self::NumpadOff => "Off value",
            Self::NumpadToggle => "Behavior",
            Self::NumpadCcBehaviorMenu => "CC behavior",
            Self::NumpadSendOn => "Send on press", Self::NumpadSendOff => "Send on release",
            Self::NumpadOnSource => "On source", Self::NumpadOffSource => "Off source",
            Self::NumpadChannel => "MIDI channel", Self::NumpadOutput => "MIDI output",
            Self::DrumOutput => "Drums output",
            Self::DrumMenu => "Drum layouts", Self::DrumPick => "Layout",
            Self::DrumActivate => "Select for keyboard", Self::DrumCreate => "New blank layout",
            Self::DrumDuplicate => "Duplicate layout", Self::DrumRename => "Rename layout",
            Self::DrumDelete => "Delete layout",
            Self::NumpadName => "Key name", Self::NumpadColor => "Key color", Self::NumpadRgb => "Custom RGB",
            Self::NumpadCardsMenu => "Keypad cards", Self::NumpadScope => "Editor",
            Self::CardPick => "Card", Self::CardActivate => "Activate / edit card",
            Self::CardCreate => "New card", Self::CardDuplicate => "Duplicate card",
            Self::CardRename => "Rename card", Self::CardDelete => "Delete card",
            Self::CardMoveUp => "Move card up", Self::CardMoveDown => "Move card down",
            Self::CardAssign => "Transfer card",
            Self::SurfaceCardAssign => "Assignment",
            Self::SurfaceCardsMenu => "Surface mapping cards",
            Self::SurfacePick => "Card", Self::SurfaceCreate => "Add card",
            Self::SurfaceDuplicate => "Duplicate card", Self::SurfaceRename => "Rename card",
            Self::SurfaceDelete => "Remove card", Self::SurfaceMoveUp => "Move card up",
            Self::SurfaceMoveDown => "Move card down", Self::SurfaceEdit => "Edit selected card",
            Self::SurfaceCardSource => "Source", Self::SurfaceCardTarget => "Target",
            Self::SurfaceCardEnabled => "Enabled", Self::SurfaceCardInvert => "Invert",
            Self::SurfaceCardRelease => "On release", Self::SurfaceCardDefault => "Saved default",
            Self::PlayerOneMode => "KB1 / Touchpad mode",
            Self::PlayerTwoMode => "KB2 / PMP mode",
            Self::PlayerOneChannel => "KB1 channel",
            Self::PlayerTwoChannel => "KB2 channel",
            Self::SwapSurfaceSources => "Swap Touchpad / PMP",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi::{MidiPort, OutputDestination, OutputMapping, OUTPUT_CHOICES};
    use crate::music::AbsNotes;
    use crate::Instrument;

    #[test]
    fn bank_preview_and_shortcut_follow_the_selected_bank() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.activate_mapping_library().unwrap();
        let preview = instrument.console_view().preview;
        assert_eq!(preview.title, "MAPPING BANKS");
        assert_eq!(preview.entries, ["Piano", "Guitar", "Pad", "Pad Hold", "Bow"]);
        assert_eq!(preview.selected, 0);
        assert_eq!(instrument.console_view().entries[0].label, "Mapping banks");
        for expected in [2, 3, 4, 5, 1] {
            instrument.cycle_bow_mode();
            assert_eq!(instrument.mapping_library().selected[0], expected);
            assert_eq!(instrument.console_view().preview.selected, (expected - 1) as usize);
            assert_eq!(instrument.bow_mode, instrument.mapping_library().bank(expected).unwrap().note_mode);
        }
    }

    #[test]
    fn bank_shortcut_changes_only_the_active_multiplayer_selection() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.activate_mapping_library().unwrap();
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.with_player(1, |instrument| instrument.cycle_bow_mode());
        assert_eq!(instrument.mapping_library().selected, [1, 1, 2]);
        assert_eq!(instrument.player_mode(0), Some(BowModeView::Off));
        assert_eq!(instrument.player_mode(1), Some(BowModeView::Guitar));
        assert_eq!(instrument.console_view().preview.selected, 1);
    }

    #[test]
    fn selector_plus_minus_cycles_banks_in_instrument_and_editors() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.primary_keyboard.raw_device_name = Some("keyboard".into());
        instrument.activate_mapping_library().unwrap();
        editor_key(&mut instrument, 0xA3, Down);
        editor_key(&mut instrument, 0x6B, Down);
        editor_key(&mut instrument, 0x6B, Down);
        editor_key(&mut instrument, 0x6B, Up);
        assert_eq!(instrument.mapping_library().selected[0], 2);
        editor_key(&mut instrument, 0xA3, Up);
        instrument.open_mapping_editor().unwrap();
        assert_eq!(instrument.console_view().preview.title, "Guitar MAPPINGS");
        editor_key(&mut instrument, 0xA3, Down);
        tap_editor_key(&mut instrument, 0x6B);
        assert_eq!(instrument.mapping_library().selected[0], 3);
        assert_eq!(instrument.console_view().preview.title, "Pad MAPPINGS");
        assert_eq!(instrument.console.mapping_editor.as_ref().unwrap().mode, BowModeView::Pad);
        tap_editor_key(&mut instrument, 0x6D);
        assert_eq!(instrument.mapping_library().selected[0], 2);
        editor_key(&mut instrument, 0xA3, Up);
        instrument.close_mapping_editor();
        instrument.open_arpeggiator_editor(0).unwrap();
        editor_key(&mut instrument, 0xA3, Down);
        tap_editor_key(&mut instrument, 0x6D);
        assert_eq!(instrument.mapping_library().selected[0], 1);
        editor_key(&mut instrument, 0xA3, Up);
    }

    #[test]
    fn menu_plus_minus_cycles_scale_and_shows_preview_in_editors() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.primary_keyboard.raw_device_name = Some("keyboard".into());
        instrument.secondary_keyboard.raw_device_name = Some("keyboard2".into());
        instrument.activate_mapping_library().unwrap();
        instrument.set_scale_selection(Some(AbsNotes::D), ScaleCodes::ALL[0]);
        instrument.take_console_events();
        let banks = instrument.mapping_library().selected;
        editor_key(&mut instrument, 0x5D, Down);
        editor_key(&mut instrument, 0x6B, Down);
        editor_key(&mut instrument, 0x6B, Down);
        assert_eq!(instrument.scale_selection(), (Some(AbsNotes::D), ScaleCodes::ALL[1]));
        assert_eq!(instrument.mapping_library().selected, banks);
        assert_eq!(instrument.console_view().preview.title, "SCALE / MODE");
        assert_eq!(instrument.console_view().preview.selected, 1);
        assert_eq!(instrument.take_console_events(), [ConsoleEvent::SettingsChanged]);
        editor_key(&mut instrument, 0x5D, Up);
        editor_key(&mut instrument, 0x6B, Up);
        editor_key(&mut instrument, 0x5D, Down);
        tap_editor_key(&mut instrument, 0x6D);
        assert_eq!(instrument.scale_selection(), (Some(AbsNotes::D), ScaleCodes::ALL[0]));
        editor_key(&mut instrument, 0x5D, Up);
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.open_mapping_editor().unwrap();
        editor_key(&mut instrument, 0x5D, Down);
        tap_editor_key(&mut instrument, 0x6D);
        assert_eq!(instrument.scale_selection().1, *ScaleCodes::ALL.last().unwrap());
        assert_eq!(instrument.console_view().preview.title, "SCALE / MODE");
        editor_key(&mut instrument, 0x5D, Up);
        instrument.console.scale_shortcut_preview = Some(std::time::Instant::now() - std::time::Duration::from_secs(3));
        assert_ne!(instrument.console_view().preview.title, "SCALE / MODE");
        instrument.close_mapping_editor();
        instrument.open_arpeggiator_editor(0).unwrap();
        instrument.process_key_event("keyboard2", 0x5D, Down);
        instrument.process_key_event("keyboard2", 0x6B, Down);
        instrument.process_key_event("keyboard2", 0x6B, Up);
        instrument.process_key_event("keyboard2", 0x5D, Up);
        assert_eq!(instrument.scale_selection().1, ScaleCodes::ALL[0]);
        assert_eq!(instrument.console_view().preview.title, "SCALE / MODE");
    }

    #[test]
    fn menu_scale_shortcut_requires_the_same_keyboard_and_skips_text_prompts() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.primary_keyboard.raw_device_name = Some("keyboard".into());
        instrument.secondary_keyboard.raw_device_name = Some("keyboard2".into());
        let initial = instrument.scale_selection();
        editor_key(&mut instrument, 0x5D, Down);
        instrument.process_key_event("keyboard2", 0x6B, Down);
        instrument.process_key_event("keyboard2", 0x6B, Up);
        assert_eq!(instrument.scale_selection(), initial);
        editor_key(&mut instrument, 0x5D, Up);
        instrument.console.active = true;
        instrument.console_go(ConsoleScreen::NumpadCards, 2);
        instrument.console_input(ConsoleKey::Enter);
        assert!(instrument.console_editing());
        editor_key(&mut instrument, 0x5D, Down);
        tap_editor_key(&mut instrument, 0x6B);
        editor_key(&mut instrument, 0x5D, Up);
        assert_eq!(instrument.scale_selection(), initial);
    }

    #[test]
    fn creating_pattern_in_editor_rejects_duplicate_name_without_losing_edit() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.create_arpeggiator_pattern(0, "Original".into()).unwrap();
        instrument.arpeggiator_editor_key(0, 0x58, true).unwrap();
        instrument.arpeggiator_editor_key(0, 0x58, false).unwrap();
        assert!(instrument.create_arpeggiator_pattern(0, "original".into()).is_err());
        assert_eq!(instrument.arpeggiator_editor_view().unwrap().name, "Original");
        assert_eq!(instrument.arpeggiator_pattern(0).unwrap().get(0, 1), Some(true));
        assert!(instrument.arpeggiator_editor_pending().is_none());
    }

    #[test]
    fn selector_bank_shortcut_follows_the_originating_multiplayer_keyboard() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.primary_keyboard.raw_device_name = Some("one".into());
        instrument.secondary_keyboard.raw_device_name = Some("two".into());
        instrument.activate_mapping_library().unwrap();
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.open_mapping_editor().unwrap();
        instrument.process_key_event("two", 0xA3, Down);
        instrument.process_key_event("two", 0x6B, Down);
        instrument.process_key_event("two", 0x6B, Up);
        instrument.process_key_event("two", 0xA3, Up);
        assert_eq!(instrument.mapping_library().selected, [1, 1, 2]);
        assert_eq!(instrument.console_view().preview.title, "KB2 / Guitar MAPPINGS");
        assert_eq!(instrument.player_mode(0), Some(BowModeView::Off));
        assert_eq!(instrument.player_mode(1), Some(BowModeView::Guitar));
    }

    #[test]
    fn midi_bank_prompt_validates_input_and_restores_console_and_editors() {
        use crate::keyboard::KeyPressState::{Down, Up};
        for context in 0..3 {
            let mut instrument = Instrument::new(Box::new(SilentMidi));
            instrument.set_primary_device("keyboard".into());
            match context {
                0 => {},
                1 => { instrument.set_console_active(true); instrument.console_go(ConsoleScreen::Music, 2); },
                _ => { instrument.set_bow_mode(BowModeView::Pad); instrument.open_mapping_editor().unwrap(); },
            }
            let before = instrument.console_view();
            let editor_page = instrument.mapping_editor_view().map(|editor| editor.page);
            instrument.process_key_event("keyboard", 0x5D, Down);
            instrument.process_key_event("keyboard", 0x53, Down);
            instrument.process_key_event("keyboard", 0x53, Up);
            instrument.process_key_event("keyboard", 0x5D, Up);
            assert!(instrument.console_editing());
            instrument.console_edit_key(EditKey::Enter);
            assert!(instrument.console_view().message.is_some());
            for character in "1289x".chars() { instrument.console_edit_key(EditKey::Char(character)); }
            assert_eq!(instrument.console_view().edit.as_ref().unwrap().1, "1289");
            instrument.console_edit_key(EditKey::Enter);
            assert!(instrument.console_editing());
            instrument.console_edit_key(EditKey::Cancel);
            let after = instrument.console_view();
            assert_eq!((after.active, after.breadcrumb, after.cursor), (before.active, before.breadcrumb, before.cursor));
            assert!(after.message.is_none());
            assert_eq!(instrument.mapping_editor_view().map(|editor| editor.page), editor_page);
        }
    }

    #[test]
    fn midi_bank_shortcut_does_not_replace_an_existing_prompt() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_primary_device("keyboard".into());
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::NumpadCards, 2);
        instrument.console_input(ConsoleKey::Enter);
        let edit = instrument.console_view().edit;
        assert!(edit.is_some());
        for (code, state) in [(0x5D, Down), (0x53, Down), (0x53, Up), (0x5D, Up)] {
            instrument.process_key_event("keyboard", code, state);
        }
        assert_eq!(instrument.console_view().edit, edit);
    }

    #[test]
    fn bank_menu_creates_selects_and_edits_shared_bank() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.select_mapping_bank(0, 3).unwrap();
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(1));
        assert_eq!(instrument.console.screen, ConsoleScreen::MappingBanks);
        instrument.console_input(ConsoleKey::Digit(3));
        for character in "Custom".chars() { instrument.console_edit_key(EditKey::Char(character)); }
        instrument.console_edit_key(EditKey::Enter);
        assert_eq!(instrument.mapping_library().banks.last().unwrap().name, "Custom");
        instrument.console_input(ConsoleKey::Digit(2));
        let id = instrument.mapping_library().banks.last().unwrap().id;
        assert_eq!(instrument.mapping_library().selected[0], id);
        instrument.open_mapping_editor().unwrap();
        let mut cards = instrument.current_surface_cards();
        cards.push(MappingCard { source: surface_mapping::MappingSource::PmpX,
            slot: Some(0), ..MappingCard::default() });
        assert!(instrument.save_surface_cards(cards.clone()));
        assert_eq!(instrument.mapping_library().bank(id).unwrap().cards, cards);
        assert!(!instrument.rows().contains(&Row::SurfaceCardAssign));
    }

    struct SilentMidi;
    struct NoteRecorder(std::sync::Arc<std::sync::Mutex<Vec<(u8, u8)>>>);

    impl MidiPort for NoteRecorder {
        fn note_on(&mut self, note: u8, velocity: u8) { self.0.lock().unwrap().push((note, velocity)); }
        fn note_off(&mut self, _: u8) {}
        fn set_pressure(&mut self, _: u8) {}
        fn set_modulation(&mut self, _: u8) {}
        fn set_pitch_bend(&mut self, _: i16) {}
        fn set_pitch_no_bend(&mut self) {}
        fn send_message(&mut self, status: u8, note: u8, velocity: u8) {
            if status & 0xF0 == 0x90 && velocity != 0 { self.note_on(note, velocity); }
        }
        fn set_expression(&mut self, _: u8) {}
        fn get_interfaces(&self) -> Vec<String> { Vec::new() }
        fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
        fn get_current_device_name(&self) -> Option<String> { None }
        fn set_output_device(&mut self, _: usize) -> bool { true }
    }

    fn editor_key(instrument: &mut Instrument, code: u16, state: crate::keyboard::KeyPressState) {
        instrument.process_key_event("keyboard", code, state);
    }

    fn tap_editor_key(instrument: &mut Instrument, code: u16) {
        use crate::keyboard::KeyPressState::{Down, Up};
        editor_key(instrument, code, Down);
        editor_key(instrument, code, Up);
    }

    fn mapping_editor_fixture() -> Instrument {
        mapping_editor_fixture_with_port(Box::new(SilentMidi))
    }

    fn mapping_editor_fixture_with_port(port: Box<dyn MidiPort>) -> Instrument {
        let mut instrument = Instrument::new(port);
        instrument.primary_keyboard.raw_device_name = Some("keyboard".into());
        instrument.set_bow_mode(BowModeView::Pad);
        for source in ControlSource::ALL {
            instrument.configure_mapping_cards(BowModeView::Pad, source, Some(Vec::new())).unwrap();
        }
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::MidiOut, 0);
        instrument.console.cursor = instrument.rows().iter().position(|row| *row == Row::SurfaceCardsMenu).unwrap();
        instrument.console_input(ConsoleKey::Enter);
        assert!(instrument.mapping_editor_open());
        instrument
    }

    #[test]
    fn mapping_keyboard_pages_preserve_slots_and_restore_context() {
        let mut instrument = mapping_editor_fixture();
        assert!(crate::surface_mapping::mapping_editor_key(0x7B));
        tap_editor_key(&mut instrument, 0x7B);
        assert!(instrument.console_active());
        assert_eq!(instrument.current_surface_cards()[0].slot, Some(57));
        instrument.console_input(ConsoleKey::Back);
        tap_editor_key(&mut instrument, 0x22);
        tap_editor_key(&mut instrument, 0x5A);
        assert_eq!(instrument.current_surface_cards()[1].slot, Some(58));
        instrument.console_input(ConsoleKey::Back);
        tap_editor_key(&mut instrument, 0x21);
        assert_eq!(instrument.mapping_editor_view().unwrap().slots[0].key_code, 0x7B);
        instrument.console.surface_card_index = 0;
        instrument.console.mapping_editor.as_mut().unwrap().selected = Some(57);
        instrument.console.screen = ConsoleScreen::SurfaceCardEdit;
        instrument.set_console_active(true);
        instrument.console.cursor = 8;
        instrument.console_input(ConsoleKey::Enter);
        instrument.console_input(ConsoleKey::Enter);
        assert_eq!(instrument.current_surface_cards()[0].slot, Some(58));
        tap_editor_key(&mut instrument, 0x22);
        assert_eq!(instrument.mapping_editor_view().unwrap().slots[0].key_code, 0x5A);
        instrument.toggle_console();
        assert!(!instrument.mapping_editor_open());
        assert!(instrument.console_active());
        assert_eq!(instrument.console.screen, ConsoleScreen::MidiOut);
    }

    #[test]
    fn mapping_editor_reports_selector_only_while_it_is_held() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let mut instrument = mapping_editor_fixture();
        assert!(!instrument.view_model().primary_keyboard.selector_active);
        editor_key(&mut instrument, 0xA3, Down);
        assert!(instrument.view_model().primary_keyboard.selector_active);
        editor_key(&mut instrument, 0xA3, Up);
        assert!(!instrument.view_model().primary_keyboard.selector_active);
    }

    #[test]
    fn mapping_assignment_is_transactional_and_linked_across_banks() {
        let mut instrument = mapping_editor_fixture();
        tap_editor_key(&mut instrument, 0x7B);
        instrument.assign_mapping_card();
        assert_eq!(instrument.output_source(), ControlSource::Pmp);
        instrument.assign_mapping_card();
        let touch = instrument.mapping_cards(BowModeView::Pad, ControlSource::Touchpad);
        let pmp = instrument.mapping_cards(BowModeView::Pad, ControlSource::Pmp);
        assert_eq!(touch, pmp);
        assert!(touch[0].link.is_some());
        let mut edited = instrument.current_surface_cards();
        edited[0].name = "Linked name".into();
        assert!(instrument.save_surface_cards(edited));
        assert_eq!(instrument.mapping_cards(BowModeView::Pad, ControlSource::Touchpad)[0].name, "Linked name");
        instrument.console_input(ConsoleKey::Back);
        tap_editor_key(&mut instrument, 0x25);
        tap_editor_key(&mut instrument, 0x7B);
        assert!(!instrument.mapping_cards(BowModeView::Pad, ControlSource::Touchpad)[0].enabled);
        assert!(!instrument.mapping_cards(BowModeView::Pad, ControlSource::Pmp)[0].enabled);
        let before = instrument.mapping_card_banks();
        let mut invalid = before.clone();
        invalid[1].as_mut().unwrap()[0].source = surface_mapping::MappingSource::Area;
        assert!(instrument.configure_mapping_card_banks(invalid).is_err());
        assert_eq!(instrument.mapping_card_banks(), before);
        editor_key(&mut instrument, 0xA3, crate::keyboard::KeyPressState::Down);
        tap_editor_key(&mut instrument, 0x7B);
        editor_key(&mut instrument, 0xA3, crate::keyboard::KeyPressState::Up);
        instrument.console.cursor = 8;
        instrument.console_input(ConsoleKey::Enter);
        instrument.console_input(ConsoleKey::Enter);
        assert!(instrument.mapping_cards(BowModeView::Pad, ControlSource::Touchpad).is_empty());
        assert!(instrument.mapping_cards(BowModeView::Pad, ControlSource::Pmp).is_empty());
    }

    #[test]
    fn mapping_assignment_rejects_occupied_slots_without_changes() {
        let mut instrument = mapping_editor_fixture();
        tap_editor_key(&mut instrument, 0x7B);
        let mut cards = instrument.current_surface_cards();
        cards[0].source = surface_mapping::MappingSource::Area;
        assert!(instrument.save_surface_cards(cards));
        let mut cards = instrument.current_surface_cards();
        cards[0].source = surface_mapping::MappingSource::X;
        assert!(instrument.save_surface_cards(cards));
        instrument.configure_mapping_cards(BowModeView::Pad, ControlSource::Pmp, Some(vec![
            MappingCard { name: "Unrelated".into(), slot: Some(57), ..Default::default() },
        ])).unwrap();
        let before = instrument.mapping_card_banks();
        instrument.assign_mapping_card();
        assert_eq!(instrument.mapping_card_banks(), before);
        assert!(instrument.console.message.as_deref().unwrap().contains("occupied"));
    }

    #[test]
    fn mapping_editor_intercepts_shortcuts_and_held_release() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let notes = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut instrument = mapping_editor_fixture_with_port(Box::new(NoteRecorder(notes.clone())));
        editor_key(&mut instrument, 0xA5, Down);
        editor_key(&mut instrument, 0x7A, Down);
        assert!(instrument.console_active());
        assert!(!instrument.arpeggiator_editor_open());
        editor_key(&mut instrument, 0x7A, Up);
        editor_key(&mut instrument, 0xA5, Up);
        instrument.console_input(ConsoleKey::Back);
        editor_key(&mut instrument, 0xA3, Down);
        editor_key(&mut instrument, 0xA2, Down);
        editor_key(&mut instrument, 0xA2, Up);
        assert!(!instrument.arpeggiator_enabled());
        editor_key(&mut instrument, 0x7A, Down);
        assert!(instrument.console_active(), "SEL + mapping key opens its edit menu");
        editor_key(&mut instrument, 0x7A, Up);
        editor_key(&mut instrument, 0xA3, Up);
        instrument.console_input(ConsoleKey::Back);
        editor_key(&mut instrument, 0x7A, Down);
        instrument.toggle_console();
        editor_key(&mut instrument, 0x7A, Up);
        assert!(notes.lock().unwrap().is_empty(), "editor keys must never emit notes");
        assert!(instrument.notes_on.is_empty());
        assert!(!instrument.mapping_editor_open());
    }

    #[test]
    fn arpeggiator_editor_locks_panel_and_restores_exact_context() {
        use crate::arpeggiator::EditorTransition;
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_saved_patterns(vec![crate::arpeggiator::SavedPattern {
            id: 1, name: "One".into(), pattern: Default::default(),
        }, crate::arpeggiator::SavedPattern {
            id: 2, name: "Two".into(), pattern: Default::default(),
        }]).unwrap();
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::Music, 3);
        assert!(instrument.view_model().arpeggiator_editor.is_none());
        instrument.open_arpeggiator_editor(1).unwrap();
        assert_eq!(instrument.view_model().arpeggiator_editor,
            Some(crate::view_model::ArpeggiatorEditorView {
                player: 1, name: "One".into(), ..Default::default()
            }));
        assert_eq!((instrument.console.screen, instrument.console.active), (ConsoleScreen::Arpeggiator, true));
        instrument.console_input(ConsoleKey::Back);
        assert_eq!(instrument.console.screen, ConsoleScreen::Arpeggiator);
        instrument.console.cursor = 1;
        instrument.console_input(ConsoleKey::Enter);
        assert_eq!(instrument.console.screen, ConsoleScreen::Arpeggiator);
        assert!(instrument.console_view().message.unwrap().contains("Clock"));
        instrument.console_go(ConsoleScreen::ArpeggiatorSettings, 0);
        instrument.console_input(ConsoleKey::Back);
        assert_eq!(instrument.console.screen, ConsoleScreen::Arpeggiator);
        instrument.open_clock_menu();
        assert_eq!(instrument.console.screen, ConsoleScreen::Arpeggiator);
        assert!(instrument.request_arpeggiator_transition(
            EditorTransition::Select { player: 0, pattern_id: 2 }).unwrap());
        assert_eq!(instrument.console.screen, ConsoleScreen::Arpeggiator);
        instrument.set_console_active(false);
        assert!(instrument.request_arpeggiator_transition(EditorTransition::Close).unwrap());
        assert_eq!((instrument.console.screen, instrument.console.cursor, instrument.console.active),
            (ConsoleScreen::Music, 3, true));
        assert!(instrument.view_model().arpeggiator_editor.is_none());
    }

    #[test]
    fn menu_function_keys_select_saved_patterns_and_switch_dirty_editor_safely() {
        use crate::arpeggiator::{EditorTransition, Pattern, SavedPattern, UnsavedDecision};
        use crate::keyboard::KeyPressState::{Down, Up};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_primary_device("keyboard".into());
        instrument.set_secondary_device("keyboard2".into());
        instrument.set_saved_patterns((1..=12).map(|id| SavedPattern {
            id, name: format!("Pattern {id}"), pattern: Pattern::from_rows([id, 0, 0, 0, 0]),
        }).collect()).unwrap();
        for (key, state) in [(0x5D, Down), (0x7B, Down), (0x7B, Up), (0x5D, Up)] {
            instrument.process_key_event("keyboard2", key, state);
        }
        assert_eq!(instrument.arpeggiator_pattern_id(1), Some(12));
        instrument.open_arpeggiator_editor(0).unwrap();
        instrument.arpeggiator_editor_key(0, crate::ROW_KEY_CODES[0][0], true).unwrap();
        for (key, state) in [(0x5D, Down), (0x71, Down), (0x71, Up), (0x5D, Up)] {
            instrument.process_key_event("keyboard", key, state);
        }
        assert_eq!(instrument.arpeggiator_editor_pending(),
            Some(EditorTransition::Select { player: 0, pattern_id: 2 }));
        assert_eq!(instrument.arpeggiator_pattern_id(0), Some(1));
        assert!(instrument.resolve_arpeggiator_transition(UnsavedDecision::Save,
            |edit, _| edit.persist(|_| Ok(()))).unwrap());
        let view = instrument.arpeggiator_editor_view().unwrap();
        assert_eq!((view.player, view.name.as_str()), (0, "Pattern 2"));
        assert_eq!(instrument.arpeggiator_pattern_id(0), Some(2));
        for (key, state) in [(0x5D, Down), (0x7A, Down), (0x7A, Up), (0x5D, Up)] {
            instrument.process_key_event("keyboard2", key, state);
        }
        let view = instrument.arpeggiator_editor_view().unwrap();
        assert_eq!((view.player, view.name.as_str()), (1, "Pattern 11"));
        assert_eq!((instrument.arpeggiator_pattern_id(0), instrument.arpeggiator_pattern_id(1)),
            (Some(2), Some(11)));
    }

    #[test]
    fn arpeggiator_editor_reports_hidden_steps_and_renames_selected_pattern() {
        use crate::arpeggiator::{Pattern, SavedPattern};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_saved_patterns(vec![
            SavedPattern { id: 1, name: "One".into(), pattern: Pattern::from_rows([1 | (1 << 20), 0, 0, 0, 0]) },
            SavedPattern { id: 2, name: "Two".into(), pattern: Pattern::default() },
        ]).unwrap();
        instrument.open_arpeggiator_editor(0).unwrap();
        let view = instrument.arpeggiator_editor_view().unwrap();
        assert_eq!((view.length, view.hidden_left, view.hidden_right), (21, false, true));
        instrument.scroll_arpeggiator_editor(12).unwrap();
        let view = instrument.arpeggiator_editor_view().unwrap();
        assert_eq!((view.offset, view.hidden_left, view.hidden_right), (12, true, false));
        assert!(instrument.rename_arpeggiator_pattern(0, "Two".into()).is_err());
        instrument.rename_arpeggiator_pattern(0, "Renamed".into()).unwrap();
        assert_eq!(instrument.arpeggiator_editor_view().unwrap().name, "Renamed");
        let mut editor = instrument.take_arpeggiator_editor().unwrap();
        assert!(editor.session_mut().is_dirty());
        editor.session_mut().save(|edit, _| edit.persist(|pattern| {
            assert_eq!(pattern.name, "Renamed");
            Ok(())
        })).unwrap();
    }

    #[test]
    fn arpeggiator_rename_is_available_in_menu_and_checks_duplicates() {
        use crate::arpeggiator::{Pattern, SavedPattern};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_saved_patterns(vec![
            SavedPattern { id: 1, name: "One".into(), pattern: Pattern::default() },
            SavedPattern { id: 2, name: "Two".into(), pattern: Pattern::default() },
        ]).unwrap();
        instrument.select_arpeggiator_pattern(0, 1).unwrap();
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::Arpeggiator, 0);
        instrument.console_input(ConsoleKey::Digit(0));
        assert!(instrument.console_editing());
        instrument.console_edit_key(EditKey::Char('!'));
        instrument.console_edit_key(EditKey::Enter);
        assert!(!instrument.console_editing());
        assert_eq!(instrument.saved_patterns()[0].name, "One!");
        assert!(instrument.rename_arpeggiator_pattern(0, "two".into()).is_err());
    }

    #[test]
    fn arpeggiator_editor_failed_save_allows_close_or_quit_and_restores_context() {
        use crate::arpeggiator::{EditorTransition, UnsavedDecision};
        for (active, retry, decision) in [
            (true, EditorTransition::Close, UnsavedDecision::Discard),
            (false, EditorTransition::Quit, UnsavedDecision::Save),
        ] {
            let mut instrument = Instrument::new(Box::new(SilentMidi));
            instrument.set_saved_patterns(vec![crate::arpeggiator::SavedPattern {
                id: 1, name: "One".into(), pattern: Default::default(),
            }]).unwrap();
            instrument.console_go(ConsoleScreen::Music, 4);
            instrument.set_console_active(active);
            instrument.open_arpeggiator_editor(0).unwrap();
            let key = crate::ROW_KEY_CODES[0][0];
            instrument.arpeggiator_editor_key(0, key, true).unwrap();
            instrument.arpeggiator_editor_key(0, key, false).unwrap();
            assert!(!instrument.request_arpeggiator_transition(EditorTransition::Close).unwrap());

            // The application temporarily takes the editor while saving and clears
            // the failed transition before returning it to the instrument.
            let mut editor = instrument.take_arpeggiator_editor().unwrap();
            let error = editor.session_mut().resolve(UnsavedDecision::Save,
                |_, _| Err("write failed".into())).unwrap_err();
            assert_eq!(error, "write failed");
            assert!(editor.session_mut().is_dirty());
            assert_eq!(editor.session_mut().pending(), Some(EditorTransition::Close));
            editor.session_mut().resolve(UnsavedDecision::Cancel, |_, _| unreachable!()).unwrap();
            instrument.restore_arpeggiator_editor(editor).unwrap();
            assert_eq!(instrument.arpeggiator_pattern(0).unwrap().get(0, 0), Some(true));
            assert!(!instrument.request_arpeggiator_transition(retry).unwrap());
            assert!(instrument.resolve_arpeggiator_transition(decision,
                |edit, _| edit.persist(|_| Ok(()))).unwrap());
            assert_eq!((instrument.console.screen, instrument.console.cursor, instrument.console.active),
                (ConsoleScreen::Music, 4, active));
            assert!(!instrument.arpeggiator_editor_open());
            assert_eq!(instrument.arpeggiator_pattern(0).unwrap().get(0, 0),
                Some(decision == UnsavedDecision::Save));
        }
    }

    #[test]
    fn menu_shortcuts_leave_the_editor_in_instrument_view() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_saved_patterns(vec![crate::arpeggiator::SavedPattern {
            id: 1, name: "One".into(), pattern: Default::default(),
        }]).unwrap();
        instrument.set_primary_device("keyboard".into());
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::Music, 3);
        for code in [0x41, 0x49] {
            instrument.process_key_event("keyboard", 0x5D, Down);
            instrument.process_key_event("keyboard", code, Down);
            instrument.process_key_event("keyboard", code, Up);
            instrument.process_key_event("keyboard", 0x5D, Up);
            if code == 0x41 {
                assert!(instrument.arpeggiator_editor_open());
                assert!(!instrument.console_active());
            }
        }
        assert!(!instrument.arpeggiator_editor_open());
        assert!(!instrument.console.active);
        assert_eq!((instrument.console.screen, instrument.console.cursor), (ConsoleScreen::Music, 3));
    }

    #[test]
    fn view_shortcuts_switch_editors_from_both_keyboards_without_notes() {
        use crate::keyboard::KeyPressState::{Down, Up};
        for keyboard in ["primary", "secondary"] {
            let notes = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let mut instrument = Instrument::new(Box::new(NoteRecorder(notes.clone())));
            instrument.set_primary_device("primary".into());
            instrument.set_secondary_device("secondary".into());
            instrument.set_bow_mode(BowModeView::Pad);
            instrument.set_saved_patterns(vec![crate::arpeggiator::SavedPattern {
                id: 1, name: "One".into(), pattern: Default::default(),
            }]).unwrap();
            let shortcut = |instrument: &mut Instrument, code| {
                instrument.process_key_event(keyboard, 0x5D, Down);
                instrument.process_key_event(keyboard, code, Down);
                instrument.process_key_event(keyboard, code, Down);
                instrument.process_key_event(keyboard, 0x5D, Up);
                instrument.process_key_event(keyboard, code, Up);
            };
            shortcut(&mut instrument, 0x4D);
            assert!(instrument.mapping_editor_open());
            let cards = instrument.mapping_card_banks();
            shortcut(&mut instrument, 0x41);
            assert!(!instrument.mapping_editor_open());
            assert!(instrument.arpeggiator_editor_open());
            assert_eq!(instrument.mapping_card_banks(), cards);
            shortcut(&mut instrument, 0x49);
            assert!(!instrument.arpeggiator_editor_open());
            assert!(!instrument.console_active());
            assert!(notes.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn mapping_shortcut_waits_for_dirty_arp_and_preserves_it_on_save_error() {
        use crate::arpeggiator::{EditorTransition, UnsavedDecision};
        use crate::keyboard::KeyPressState::{Down, Up};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_primary_device("keyboard".into());
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.set_saved_patterns(vec![crate::arpeggiator::SavedPattern {
            id: 1, name: "One".into(), pattern: Default::default(),
        }]).unwrap();
        instrument.open_arpeggiator_editor(0).unwrap();
        instrument.arpeggiator_editor_key(0, crate::ROW_KEY_CODES[0][0], true).unwrap();
        instrument.arpeggiator_editor_key(0, crate::ROW_KEY_CODES[0][0], false).unwrap();
        let shortcut = |instrument: &mut Instrument| {
            for (key, state) in [(0x5D, Down), (0x4D, Down), (0x4D, Up), (0x5D, Up)] {
                instrument.process_key_event("keyboard", key, state);
            }
        };
        shortcut(&mut instrument);
        assert_eq!(instrument.arpeggiator_editor_pending(), Some(EditorTransition::Mapping));
        assert!(instrument.resolve_arpeggiator_transition(UnsavedDecision::Save,
            |_, _| Err("write failed".into())).is_err());
        assert!(instrument.arpeggiator_editor_open());
        assert!(!instrument.mapping_editor_open());
        instrument.resolve_arpeggiator_transition(UnsavedDecision::Cancel, |_, _| unreachable!()).unwrap();
        shortcut(&mut instrument);
        instrument.resolve_arpeggiator_transition(UnsavedDecision::Discard, |_, _| unreachable!()).unwrap();
        assert!(!instrument.arpeggiator_editor_open());
        assert!(instrument.mapping_editor_open());
    }

    #[test]
    fn releasing_a_note_held_before_menu_still_releases_the_note() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_primary_device("keyboard".into());
        instrument.process_key_event("keyboard", 0x49, Down);
        assert!(!instrument.notes_on.is_empty());
        instrument.process_key_event("keyboard", 0x5D, Down);
        instrument.process_key_event("keyboard", 0x49, Up);
        assert!(instrument.notes_on.is_empty());
        instrument.process_key_event("keyboard", 0x5D, Up);
    }

    #[test]
    fn french_view_shortcuts_follow_displayed_letters_and_mapping_requires_touch_mode() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_primary_device("keyboard".into());
        let mut display = instrument.keyboard_display();
        display.legends = crate::view_model::KeyboardLegends::French;
        instrument.set_keyboard_display(display);
        let shortcut = |instrument: &mut Instrument, code| {
            for (key, state) in [(0x5D, Down), (code, Down), (code, Up), (0x5D, Up)] {
                instrument.process_key_event("keyboard", key, state);
            }
        };
        shortcut(&mut instrument, 0xC0);
        assert!(!instrument.mapping_editor_open());
        assert!(instrument.console.message.as_deref().unwrap().contains("touch play mode"));
        shortcut(&mut instrument, 0x51);
        assert!(instrument.arpeggiator_editor_open());
        shortcut(&mut instrument, 0xC0);
        assert!(instrument.arpeggiator_editor_open());
        assert!(!instrument.mapping_editor_open());
    }

    #[test]
    fn surface_card_editor_handles_long_lists_conflicts_and_order() {
        use crate::surface_mapping::{MappingSource, MappingTarget};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.set_console_active(true);
        let cards: Vec<_> = (0..12).map(|index| MappingCard {
            name: format!("Card {index}"),
            source: MappingSource::X,
            target: if index == 0 || index == 11 { MappingTarget::Gate }
                else { MappingTarget::Midi(OutputDestination::Disabled) },
            ..MappingCard::default()
        }).collect();
        instrument.configure_mapping_cards(BowModeView::Pad, ControlSource::Touchpad, Some(cards)).unwrap();
        instrument.console_go(ConsoleScreen::SurfaceCards, 0);
        instrument.console_input(ConsoleKey::Left);
        let view = instrument.console_view();
        assert_eq!(view.preview.entries.len(), 12);
        assert_eq!(view.preview.selected, 11);
        assert!(view.warnings.iter().any(|line| line.contains("Card 0") && line.contains("Card 11")));
        assert!(view.entries.len() <= 10);
        instrument.console_input(ConsoleKey::Digit(6));
        assert_eq!(instrument.console.surface_card_index, 10);
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(4));
        assert!(instrument.mapping_cards(BowModeView::Pad, ControlSource::Touchpad)[10].inverted);
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
        assert!(instrument.console_view().entries.len() <= 10);
    }

    #[test]
    fn midi_out_offers_only_guard_and_card_editor() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        for mode in BowModeView::ALL {
            instrument.set_bow_mode(mode);
            instrument.console_go(ConsoleScreen::MidiOut, 0);
            let labels: Vec<_> = instrument.console_view().entries.into_iter().map(|entry| entry.label).collect();
            assert_eq!(labels, ["Guard", "Surface mapping cards"]);
        }
    }

    #[test]
    fn surface_cards_support_create_rename_duplicate_remove_and_scope() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.set_console_active(true);
        instrument.configure_mapping_cards(BowModeView::Pad, ControlSource::Touchpad, Some(vec![])).unwrap();
        instrument.console_go(ConsoleScreen::SurfaceCards, 0);
        instrument.console_input(ConsoleKey::Digit(2));
        instrument.console_input(ConsoleKey::Digit(4));
        for _ in 0.."Mapping".len() { instrument.console_edit_key(EditKey::Backspace); }
        for ch in "Custom".chars() { instrument.console_edit_key(EditKey::Char(ch)); }
        instrument.console_edit_key(EditKey::Enter);
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!(instrument.current_surface_cards().iter().map(|card| card.name.as_str()).collect::<Vec<_>>(), ["Custom", "Custom"]);
        instrument.console_input(ConsoleKey::Digit(5));
        assert_eq!(instrument.current_surface_cards().len(), 2);
        instrument.console_input(ConsoleKey::Enter);
        assert_eq!(instrument.current_surface_cards().len(), 1);
        instrument.console_input(ConsoleKey::Digit(9));
        assert_eq!(instrument.output_source(), ControlSource::Pmp);
        assert_ne!(instrument.current_surface_cards()[0].name, "Custom");
        instrument.console_input(ConsoleKey::Digit(9));
        assert_eq!(instrument.current_surface_cards()[0].name, "Custom");
    }

    #[test]
    fn quantizer_menu_controls_are_independent_and_saved() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        let arp_subdivision = instrument.arpeggiator_config().subdivision;
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(6));
        assert!(instrument.console_view().entries.len() <= 10);
        instrument.console_input(ConsoleKey::Digit(9));
        assert_eq!(instrument.console.screen, ConsoleScreen::Quantizer);
        assert_eq!(instrument.console_view().entries.len(), 3);
        assert!(!instrument.quantizer_config().enabled);
        instrument.console_input(ConsoleKey::Digit(1));
        assert!(instrument.quantizer_config().enabled);
        assert!(instrument.console_view().footer.contains(&instrument.quantizer_status().unwrap()));
        instrument.console_input(ConsoleKey::Digit(2));
        for _ in 0..10 { instrument.console_input(ConsoleKey::Left); }
        assert_eq!(instrument.quantizer_config().subdivision, 4);
        instrument.take_console_events();
        instrument.console_input(ConsoleKey::Left);
        assert!(instrument.take_console_events().is_empty());
        for _ in 0..10 { instrument.console_input(ConsoleKey::Right); }
        assert_eq!(instrument.quantizer_config().subdivision, 64);
        assert_eq!(instrument.arpeggiator_config().subdivision, arp_subdivision);
        let release = instrument.quantizer_config().quantize_release;
        instrument.console_input(ConsoleKey::Digit(3));
        assert_ne!(instrument.quantizer_config().quantize_release, release);
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
        instrument.console_input(ConsoleKey::Back);
        assert_eq!(instrument.console.screen, ConsoleScreen::Music);
        assert_eq!(instrument.console.cursor, 8);
    }

    #[test]
    fn arpeggiator_clock_and_gate_settings_are_reachable_by_numpad() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_ports(vec!["Virtual".into(), "External".into()], Some(0));
        instrument.set_console_clock_port(Some(0));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(6));
        instrument.console_input(ConsoleKey::Digit(0));
        assert_eq!(instrument.console.screen, ConsoleScreen::Clock);
        assert_eq!(instrument.console_view().entries.len(), 7);
        instrument.console_input(ConsoleKey::Digit(1));
        assert!(instrument.take_console_events().contains(
            &ConsoleEvent::ArpeggiatorClockRequested(crate::arpeggiator::ClockSource::Midi)));
        instrument.console_input(ConsoleKey::Digit(5));
        instrument.console_input(ConsoleKey::Right);
        instrument.console_input(ConsoleKey::Enter);
        assert!(instrument.take_console_events().contains(&ConsoleEvent::ArpeggiatorClockInputRequested(1)));
        instrument.console_input(ConsoleKey::Back);
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(9));
        assert_eq!(instrument.console.screen, ConsoleScreen::ArpeggiatorSettings);
        assert_eq!(instrument.console_view().entries.len(), 4);
        instrument.console_input(ConsoleKey::Digit(1));
        instrument.console_input(ConsoleKey::Digit(2));
        assert_eq!(instrument.arpeggiator_gate_sources()[1], crate::arpeggiator::GateSource::X);
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!(instrument.arpeggiator_note_modes(), [
            crate::arpeggiator::NoteMode::Literal, crate::arpeggiator::NoteMode::Cyclic,
        ]);
    }

    #[test]
    fn clock_output_menu_requests_explicit_enable_and_disable() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(6));
        instrument.console_input(ConsoleKey::Digit(0));
        assert_eq!(instrument.console_view().entries[6].label, "MIDI Clock output");
        instrument.console_input(ConsoleKey::Digit(7));
        assert!(instrument.take_console_events().contains(&ConsoleEvent::ClockOutputRequested(true)));
        instrument.set_console_clock_output(true);
        instrument.console_input(ConsoleKey::Digit(7));
        assert!(instrument.take_console_events().contains(&ConsoleEvent::ClockOutputRequested(false)));
    }

    #[test]
    fn clock_menu_edits_local_meter_and_keeps_external_values_read_only() {
        use crate::arpeggiator::ClockSource;
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(6));
        instrument.console_input(ConsoleKey::Digit(0));
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!(instrument.clock_meter().numerator, 5);
        instrument.console_input(ConsoleKey::Left);
        instrument.console_input(ConsoleKey::Left);
        instrument.console_input(ConsoleKey::Digit(4));
        assert_eq!(instrument.clock_meter(), crate::clock_view::ClockMeter { numerator: 3, denominator: 8 });
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
        let config = instrument.arpeggiator_config();
        instrument.configure_arpeggiator(crate::arpeggiator::ArpeggiatorConfig { clock: ClockSource::Midi, ..config }).unwrap();
        instrument.console_input(ConsoleKey::Digit(2));
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.arpeggiator_config().bpm, config.bpm);
        assert_eq!(instrument.console.message.as_deref(), Some("Tempo follows the external clock"));
        instrument.configure_arpeggiator(crate::arpeggiator::ArpeggiatorConfig { clock: ClockSource::Jack, ..config }).unwrap();
        let meter = instrument.clock_meter();
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!(instrument.clock_meter(), meter);
        assert_eq!(instrument.console.message.as_deref(), Some("JACK supplies the time signature"));
        instrument.console_input(ConsoleKey::Back);
        assert_eq!((instrument.console.screen, instrument.console.cursor), (ConsoleScreen::Music, 9));
    }

    #[test]
    fn zero_activates_tenth_entry_and_arrows_only_adjust_values() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::Numpad, 0);
        assert_eq!(instrument.console_view().entries.len(), 10);
        instrument.console_input(ConsoleKey::Digit(0));
        assert_eq!(instrument.console.screen, ConsoleScreen::Numpad);
        assert_eq!(instrument.console.cursor, 9);
        assert!(instrument.console.numpad_fixed);
        assert_eq!(instrument.console_view().entries[9].value.as_deref(), Some("Fixed keys"));
        instrument.console_input(ConsoleKey::Digit(0));
        assert!(!instrument.console.numpad_fixed);

        instrument.console_go(ConsoleScreen::Keyboard, 0);
        let display = instrument.keyboard_display();
        instrument.console_input(ConsoleKey::Right);
        assert_ne!(instrument.keyboard_display(), display);
        instrument.console_input(ConsoleKey::Left);
        assert_eq!(instrument.keyboard_display(), display);
        instrument.console_input(ConsoleKey::Back);
        assert_eq!(instrument.console.screen, ConsoleScreen::Root);
        instrument.console_input(ConsoleKey::Right);
        instrument.console_input(ConsoleKey::Left);
        assert_eq!(instrument.console.screen, ConsoleScreen::Root);
        instrument.console_input(ConsoleKey::Digit(0));
        assert_eq!(instrument.console.screen, ConsoleScreen::Appearance);
    }

    #[test]
    fn transparency_controls_adjust_independently_and_emit_save_events() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(0));
        for index in 0..4 {
            instrument.console.cursor = index;
            instrument.console_input(ConsoleKey::Right);
        }
        let display = instrument.keyboard_display();
        assert_eq!((display.background_transparency, display.screen_transparency, display.key_transparency,
            display.colored_key_transparency), (5, 5, 5, 5));
        assert_eq!(instrument.take_console_events(), vec![ConsoleEvent::SettingsChanged; 4]);
        for _ in 0..20 { instrument.console_input(ConsoleKey::Plus); }
        assert_eq!(instrument.keyboard_display().colored_key_transparency, 100);
        instrument.take_console_events();
        instrument.console_input(ConsoleKey::Right);
        assert!(instrument.take_console_events().is_empty());
        for _ in 0..20 { instrument.console_input(ConsoleKey::Minus); }
        assert_eq!(instrument.keyboard_display().colored_key_transparency, 0);
        assert_eq!(instrument.keyboard_display().key_transparency, 5);
        assert_eq!(instrument.keyboard_display().screen_transparency, 5);
        instrument.take_console_events();
        instrument.console_input(ConsoleKey::Digit(5));
        assert!(!instrument.keyboard_display().transparency_enabled);
        assert_eq!(instrument.keyboard_display().key_transparency, 5);
        assert_eq!(instrument.take_console_events(), [ConsoleEvent::SettingsChanged]);
        instrument.console_input(ConsoleKey::Enter);
        assert!(instrument.keyboard_display().transparency_enabled);
        instrument.take_console_events();
        instrument.console_input(ConsoleKey::Digit(6));
        assert!(instrument.keyboard_display().wood_border);
        instrument.console_input(ConsoleKey::Digit(5));
        assert!(!instrument.keyboard_display().transparency_enabled);
        assert!(instrument.keyboard_display().wood_border);
        instrument.console_input(ConsoleKey::Digit(6));
        assert!(!instrument.keyboard_display().wood_border);
        assert_eq!(instrument.take_console_events(), vec![ConsoleEvent::SettingsChanged; 3]);
        instrument.console_input(ConsoleKey::Digit(7));
        assert_eq!(instrument.keyboard_display().wood_plank, Some(true));
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.keyboard_display().wood_plank, Some(false));
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.keyboard_display().wood_plank, None);
        assert!(!instrument.keyboard_display().transparency_enabled);
        assert_eq!(instrument.take_console_events(), vec![ConsoleEvent::SettingsChanged; 3]);
    }

    #[test]
    fn terminal_focus_preserves_submenu_cursor() {
        use crate::output_guard::OutputGuard;
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(SilentMidi))));
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::MidiOut, 1);
        let before = instrument.console_view();
        instrument.toggle_console();
        assert!(!instrument.console_active());
        instrument.console_input(ConsoleKey::Back);
        instrument.toggle_console();
        assert_eq!(instrument.console_view(), before);
    }

    #[test]
    fn card_context_tracks_selection_names_keyboard_assignment_and_reordering() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        let mut deck = instrument.numpad_deck().clone();
        deck.cards[0].name = "First".into();
        deck.cards[1].name = "Second".into();
        instrument.set_numpad_deck(deck).unwrap();
        let next = instrument.create_numpad_card("Next".into(), 0, None).unwrap();
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::NumpadCards, 0);
        instrument.console_input(ConsoleKey::Minus);
        for cursor in [0, 1, 4, 6, 7, 8] {
            instrument.console.cursor = cursor;
            let preview = instrument.console_view().preview;
            assert_eq!(preview.title, "KEYPAD CARDS");
            assert_eq!(preview.entries, ["KB1: First", "KB2: Second", "KB1: Next"]);
            assert_eq!(preview.selected, 2);
        }
        instrument.console.cursor = 6;
        instrument.console_input(ConsoleKey::Enter);
        let preview = instrument.console_view().preview;
        assert_eq!(preview.entries, ["KB1: First", "KB1: Next", "KB2: Second"]);
        assert_eq!(preview.selected, 1);
        instrument.rename_numpad_card(next, "Renamed".into()).unwrap();
        instrument.console.cursor = 8;
        instrument.console_input(ConsoleKey::Enter);
        assert_eq!(instrument.console_view().preview.entries[1], "KB2: Renamed");
        instrument.console.cursor = 7;
        instrument.console_input(ConsoleKey::Enter);
        let preview = instrument.console_view().preview;
        assert_eq!(preview.entries, ["KB1: First", "KB2: Second", "KB2: Renamed"]);
        assert_eq!(preview.selected, 2);
    }

    #[test]
    fn page_keys_show_cards_for_the_originating_keyboard_and_highlight_wraparound() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.primary_keyboard.raw_device_name = Some("keyboard".into());
        instrument.secondary_keyboard.raw_device_name = Some("keyboard2".into());
        let mut deck = instrument.numpad_deck().clone();
        deck.cards[0].name = "First".into();
        deck.cards[1].name = "Second".into();
        let first = deck.selected;
        instrument.set_numpad_deck(deck).unwrap();
        instrument.create_numpad_card("Next".into(), 0, None).unwrap();
        instrument.create_numpad_card("Other".into(), 1, None).unwrap();
        instrument.select_numpad_card(first[0]).unwrap();
        instrument.select_numpad_card(first[1]).unwrap();
        for selected in [1, 0] {
            instrument.process_key_event("keyboard", 0x22, crate::KeyPressState::Down);
            instrument.process_key_event("keyboard", 0x22, crate::KeyPressState::Up);
            let preview = instrument.console_view().preview;
            assert_eq!(preview.title, "KB1 KEYPAD CARDS");
            assert_eq!(preview.entries, ["KB1: First", "KB1: Next"]);
            assert_eq!(preview.selected, selected);
        }
        instrument.process_key_event("keyboard2", 0x21, crate::KeyPressState::Down);
        instrument.process_key_event("keyboard2", 0x21, crate::KeyPressState::Up);
        let preview = instrument.console_view().preview;
        assert_eq!(preview.title, "KB2 KEYPAD CARDS");
        assert_eq!(preview.entries, ["KB2: Second", "KB2: Other"]);
        assert_eq!(preview.selected, 1);
        instrument.cycle_scale_type(1);
        assert_eq!(instrument.console_view().preview.title, "SCALE / MODE");
        instrument.set_bow_mode(BowModeView::Pad);
        assert_eq!(instrument.console_view().preview.title, "PLAY MODE");
    }

    #[test]
    fn page_keys_follow_the_selected_card_in_menus_but_not_text_prompts() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.primary_keyboard.raw_device_name = Some("keyboard".into());
        instrument.secondary_keyboard.raw_device_name = Some("keyboard2".into());
        let first = instrument.numpad_deck().selected[1];
        let next = instrument.create_numpad_card("Other".into(), 1, None).unwrap();
        instrument.select_numpad_card(first).unwrap();
        instrument.console.active = true;
        instrument.console_go(ConsoleScreen::NumpadRouting, 0);
        instrument.process_key_event("keyboard2", 0x22, crate::KeyPressState::Down);
        instrument.process_key_event("keyboard2", 0x22, crate::KeyPressState::Up);
        assert_eq!(instrument.numpad_deck().selected[1], next);
        assert_eq!(instrument.console.numpad_player, 1);
        assert_eq!(instrument.numpad_deck().cards[instrument.console.card_index].id, next);
        assert_eq!(instrument.console.screen, ConsoleScreen::NumpadRouting);
        assert_eq!(instrument.console_view().preview.title, "KB2 KEYPAD CARDS");
        instrument.console.temporary_preview.as_mut().unwrap().0 =
            std::time::Instant::now() - std::time::Duration::from_secs(3);
        assert_ne!(instrument.console_view().preview.title, "KB2 KEYPAD CARDS");

        instrument.console_go(ConsoleScreen::NumpadCards, 2);
        instrument.console_input(ConsoleKey::Enter);
        assert!(instrument.console_editing());
        instrument.process_key_event("keyboard2", 0x22, crate::KeyPressState::Down);
        instrument.process_key_event("keyboard2", 0x22, crate::KeyPressState::Up);
        assert_eq!(instrument.numpad_deck().selected[1], next);
    }

    #[test]
    fn removed_view_aliases_and_multitouch_binding_do_not_change_views_or_settings() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_primary_device("keyboard".into());
        for (modifier, letter) in [(0xA5, 0x41), (0xA5, 0x4D), (0x5D, 0x7A), (0x5D, 0x7B), (0xA3, 0xA5)] {
            for (key, state) in [(modifier, Down), (letter, Down), (letter, Up), (modifier, Up)] {
                instrument.process_key_event("keyboard", key, state);
            }
            assert!(!instrument.arpeggiator_editor_open());
            assert!(!instrument.mapping_editor_open());
            assert_eq!(instrument.multitouch_enabled(), [true; 2]);
            assert!(instrument.notes_on.is_empty());
        }
    }

    #[test]
    fn menu_x_toggles_only_originating_player_once() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.primary_keyboard.raw_device_name = Some("keyboard".into());
        instrument.secondary_keyboard.raw_device_name = Some("keyboard2".into());
        use crate::KeyPressState::{Down, Up};
        instrument.process_key_event("keyboard2", 0x5D, Down);
        instrument.process_key_event("keyboard2", 0x58, Down);
        instrument.process_key_event("keyboard2", 0x58, Down);
        assert_eq!(instrument.multitouch_enabled(), [true, false]);
        assert_eq!(instrument.console_view().preview.title, "KB2 MULTITOUCH");
        instrument.process_key_event("keyboard2", 0x58, Up);
        instrument.process_key_event("keyboard2", 0x5D, Up);
        instrument.process_key_event("keyboard", 0x5D, Down);
        instrument.process_key_event("keyboard", 0x58, Down);
        instrument.process_key_event("keyboard", 0x58, Up);
        instrument.process_key_event("keyboard", 0x5D, Up);
        assert_eq!(instrument.multitouch_enabled(), [false, false]);
    }

    #[test]
    fn surface_multitouch_controls_share_state_with_shortcuts() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.primary_keyboard.raw_device_name = Some("keyboard".into());
        instrument.secondary_keyboard.raw_device_name = Some("keyboard2".into());
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::Surface, 0);
        let entries = instrument.console_view().entries;
        assert_eq!((&entries[7].label[..], entries[7].value.as_deref()), ("Multitouch KB1", Some("on")));
        assert_eq!((&entries[8].label[..], entries[8].value.as_deref()), ("Multitouch KB2", Some("on")));

        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(9));
        assert_eq!(instrument.multitouch_enabled(), [false, false]);
        assert_eq!(instrument.take_console_events(), vec![ConsoleEvent::SettingsChanged; 2]);
        instrument.console_input(ConsoleKey::Left);
        assert_eq!(instrument.multitouch_enabled(), [false, true]);
        assert_eq!(instrument.take_console_events(), vec![ConsoleEvent::SettingsChanged]);

        use crate::KeyPressState::{Down, Up};
        instrument.process_key_event("keyboard", 0x5D, Down);
        instrument.process_key_event("keyboard", 0x58, Down);
        instrument.process_key_event("keyboard", 0x58, Up);
        instrument.process_key_event("keyboard", 0x5D, Up);
        assert_eq!(instrument.multitouch_enabled(), [true, true]);
        assert_eq!(instrument.console_view().entries[7].value.as_deref(), Some("on"));
        assert_eq!(instrument.take_console_events(), vec![ConsoleEvent::SettingsChanged]);
        instrument.console_input(ConsoleKey::Digit(8));
        assert_eq!(instrument.multitouch_enabled(), [false, true]);
    }

    #[test]
    fn root_shortcuts_and_back_paths_keep_their_original_destinations() {
        let screens = [
            ConsoleScreen::PlayMode, ConsoleScreen::Sound, ConsoleScreen::Surface,
            ConsoleScreen::MidiOut, ConsoleScreen::MidiIn, ConsoleScreen::Music,
            ConsoleScreen::Mappings, ConsoleScreen::Keyboard, ConsoleScreen::ResetConfirm,
        ];
        for mode in [BowModeView::Off, BowModeView::Bow] {
            let mut instrument = Instrument::new(Box::new(SilentMidi));
            instrument.set_bow_mode(mode);
            instrument.set_console_active(true);
            for back in [ConsoleKey::Back] {
                for (index, screen) in screens.iter().enumerate() {
                    instrument.console_input(ConsoleKey::Digit(index as u8 + 1));
                    assert_eq!(instrument.console.screen, *screen);
                    assert_eq!(instrument.take_console_events(),
                        if *screen == ConsoleScreen::Mappings {
                            vec![ConsoleEvent::MappingsOpened]
                        } else { Vec::new() });
                    if *screen == ConsoleScreen::PlayMode {
                        assert!(instrument.console_view().entries[instrument.console.cursor].current);
                    }
                    instrument.console_input(back);
                    let view = instrument.console_view();
                    assert_eq!(instrument.console.screen, ConsoleScreen::Root);
                    assert_eq!(view.cursor, index);
                    assert_eq!(view.preview.selected, index);
                    assert_eq!(view.entries[index].label, view.preview.entries[index]);
                    assert!(!view.footer.is_empty());
                }
            }
        }
    }

    #[test]
    fn nested_keyboard_menus_return_to_their_entry_and_arrows_still_edit() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        for (digit, screen) in [(7, ConsoleScreen::Multiplayer), (8, ConsoleScreen::Numpad),
            (9, ConsoleScreen::NumpadRouting)] {
            instrument.console_input(ConsoleKey::Digit(8));
            instrument.console_input(ConsoleKey::Digit(digit));
            assert_eq!(instrument.console.screen, screen);
            instrument.console_input(ConsoleKey::Back);
            assert_eq!(instrument.console.screen, ConsoleScreen::Keyboard);
            assert_eq!(instrument.console.cursor, usize::from(digit - 1));
            instrument.console_input(ConsoleKey::Back);
            assert_eq!(instrument.console.screen, ConsoleScreen::Root);
            assert_eq!(instrument.console.cursor, 7);
        }
        instrument.console_input(ConsoleKey::Enter);
        let original = instrument.keyboard_display().profile;
        instrument.console_input(ConsoleKey::Down);
        instrument.console_input(ConsoleKey::Down);
        instrument.console_input(ConsoleKey::Right);
        assert_ne!(instrument.keyboard_display().profile, original);
        instrument.console_input(ConsoleKey::Minus);
        assert_eq!(instrument.keyboard_display().profile, original);
        assert_eq!(instrument.console.screen, ConsoleScreen::Keyboard);
    }

    #[test]
    fn prompt_cursor_edits_unicode_at_character_boundaries_for_every_purpose() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        for purpose in [
            EditPurpose::SaveAs, EditPurpose::Duplicate, EditPurpose::Rename,
            EditPurpose::ImportFile, EditPurpose::ExportFile, EditPurpose::NumpadName,
            EditPurpose::NumpadRgb, EditPurpose::CardCreate, EditPurpose::CardDuplicate,
            EditPurpose::CardRename,
        ] {
            let value = if purpose == EditPurpose::NumpadRgb { "A1B" } else { "aé🦀b" };
            instrument.console.edit = Some(TextEdit::new(purpose, None, value.into()));
            assert_eq!(instrument.console_view().edit_cursor, Some(value.len()));
            instrument.console_edit_key(EditKey::Left);
            instrument.console_edit_key(EditKey::Backspace);
            instrument.console_edit_key(EditKey::Char('2'));
            let expected = if purpose == EditPurpose::NumpadRgb { "A2B" } else { "aé2b" };
            let view = instrument.console_view();
            assert_eq!(view.edit.unwrap().1, expected);
            assert_eq!(view.edit_cursor, Some(expected.len() - 1));
            instrument.console_edit_key(EditKey::Right);
            instrument.console_edit_key(EditKey::Right);
            assert_eq!(instrument.console_view().edit_cursor, Some(expected.len()));
            for _ in 0..10 { instrument.console_edit_key(EditKey::Left); }
            instrument.console_edit_key(EditKey::Backspace);
            assert_eq!(instrument.console_view().edit_cursor, Some(0));
            assert_eq!(instrument.console_view().edit.unwrap().1, expected);
            instrument.console_edit_key(EditKey::Cancel);
        }
    }

    #[test]
    fn prompt_cursor_preserves_limits_and_rgb_validation() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.console.edit = Some(TextEdit::new(EditPurpose::NumpadRgb, None, "AABBCC".into()));
        instrument.console_edit_key(EditKey::Left);
        instrument.console_edit_key(EditKey::Char('F'));
        instrument.console_edit_key(EditKey::Char('z'));
        assert_eq!(instrument.console_view().edit.unwrap().1, "AABBCC");
        instrument.console_edit_key(EditKey::Backspace);
        instrument.console_edit_key(EditKey::Enter);
        assert!(instrument.console_editing());
        assert!(instrument.console_view().message.is_some());
        instrument.console_edit_key(EditKey::Char('F'));
        instrument.console_edit_key(EditKey::Enter);
        assert!(!instrument.console_editing());
        assert_eq!(instrument.numpad_appearance()[0][0].color, Some([0xAA, 0xBB, 0xFC]));
    }

    #[test]
    fn configurations_presets_keep_selection_prompts_and_application_events() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_mappings(vec!["Alpha".into(), "Beta".into()], Some("Beta"));
        instrument.set_console_active(true);
        assert_eq!(instrument.console_view().entries[6].label, "Configurations/Presets");
        instrument.console_input(ConsoleKey::Digit(7));
        assert_eq!(instrument.take_console_events(), vec![ConsoleEvent::MappingsOpened]);
        let view = instrument.console_view();
        assert_eq!(view.breadcrumb, "computharp > configurations/presets");
        assert_eq!(view.entries[0].label, "Configuration/Preset");
        assert_eq!(view.preview.title, "SAVED CONFIGURATIONS/PRESETS");
        assert_eq!(view.preview.entries[view.preview.selected], "Beta");
        instrument.set_console_mappings(vec!["Beta".into(), "Alpha".into()], None);
        instrument.console_input(ConsoleKey::Digit(2));
        assert_eq!(instrument.take_console_events(), vec![ConsoleEvent::MappingLoad("Beta".into())]);

        for (digit, value, event) in [
            (3, "Beta!", ConsoleEvent::MappingSave("Beta".into())),
            (4, "Beta copy", ConsoleEvent::MappingDuplicate { from: "Beta".into(), to: "Beta copy".into() }),
            (5, "Beta", ConsoleEvent::MappingRename { from: "Beta".into(), to: "Beta".into() }),
            (7, "preset.json", ConsoleEvent::MappingImportFile("preset.json".into())),
            (8, "preset.json", ConsoleEvent::MappingExportFile { name: "Beta".into(), path: "preset.json".into() }),
        ] {
            instrument.console_input(ConsoleKey::Digit(digit));
            assert!(instrument.console_editing());
            while !instrument.console.edit.as_ref().unwrap().value.is_empty() {
                instrument.console_edit_key(EditKey::Backspace);
            }
            for character in value.chars() {
                instrument.console_edit_key(EditKey::Char(character));
            }
            instrument.console_edit_key(EditKey::Enter);
            assert!(!instrument.console_editing());
            assert_eq!(instrument.take_console_events(), vec![event]);
        }
        instrument.console_input(ConsoleKey::Digit(5));
        instrument.console_edit_key(EditKey::Cancel);
        assert!(!instrument.console_editing());
        assert!(instrument.take_console_events().is_empty());

        instrument.console_input(ConsoleKey::Digit(6));
        assert!(instrument.take_console_events().is_empty());
        instrument.console_input(ConsoleKey::Up);
        instrument.console_input(ConsoleKey::Down);
        instrument.console_input(ConsoleKey::Enter);
        assert!(instrument.take_console_events().is_empty(), "Moving must cancel delete confirmation");
        instrument.console_input(ConsoleKey::Enter);
        assert_eq!(instrument.take_console_events(), vec![ConsoleEvent::MappingDelete("Beta".into())]);
    }

    #[test]
    fn numpad_menu_configures_each_keyboard_and_reports_conflicts() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.toggle_console();
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(8));
        assert_eq!(instrument.console_view().breadcrumb, "computharp > keyboard > numpad");
        instrument.console_input(ConsoleKey::Digit(2));
        instrument.console_input(ConsoleKey::Digit(3));
        let config = instrument.numpad_configs()[0];
        assert!(matches!(config.keys[1], NumpadBinding::Note { note: 60, velocity: 127, toggle: false }));
        instrument.console_input(ConsoleKey::Digit(7));
        assert!(matches!(instrument.numpad_configs()[0].keys[1], NumpadBinding::Note { toggle: true, .. }));
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
    }

    #[test]
    fn card_menu_creates_activates_and_confirms_deletion() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::NumpadCards, 2);
        instrument.console_input(ConsoleKey::Enter);
        for ch in "Drums".chars() { instrument.console_edit_key(EditKey::Char(ch)); }
        instrument.console_edit_key(EditKey::Enter);
        let id = instrument.numpad_deck().cards[instrument.console.card_index].id;
        instrument.console.cursor = 1;
        instrument.console_input(ConsoleKey::Enter);
        assert_eq!(instrument.numpad_deck().selected[0], id);
        assert_eq!(instrument.console_view().numpad_card_names[0], "Drums");
        instrument.console.cursor = 5;
        instrument.console_input(ConsoleKey::Enter);
        assert!(instrument.numpad_deck().cards.iter().any(|card| card.id == id));
        instrument.console_input(ConsoleKey::Enter);
        assert!(!instrument.numpad_deck().cards.iter().any(|card| card.id == id));
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
    }

    #[test]
    fn keypad_editor_switches_between_card_and_fixed_key_ranges() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::Numpad, 9);
        instrument.console_input(ConsoleKey::Enter);
        assert_eq!(instrument.console.numpad_digit, crate::numpad::CARD_KEYS);
        instrument.console.cursor = 1;
        instrument.console_input(ConsoleKey::Minus);
        assert_eq!(instrument.console.numpad_digit, crate::numpad::NUMPAD_KEYS - 1);
        instrument.console.cursor = 9;
        instrument.console_input(ConsoleKey::Enter);
        assert_eq!(instrument.console.numpad_digit, 0);
    }

    #[test]
    fn numpad_cc_number_allows_other_pads_but_skips_controller_conflicts() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        let mut configs = [crate::numpad::NumpadConfig::default(); 2];
        configs[0].keys[0] = NumpadBinding::Cc { controller: 10, on: 100, off: 0, toggle: false };
        configs[0].keys[1] = NumpadBinding::Cc { controller: 12, on: 90, off: 5, toggle: true };
        configs[0].keys[2] = NumpadBinding::Cc { controller: 12, on: 100, off: 0, toggle: false };
        instrument.set_numpad_configs(configs).unwrap();
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(2));
        instrument.console_input(ConsoleKey::Digit(4));
        instrument.console_input(ConsoleKey::Left);
        assert_eq!(instrument.numpad_configs()[0].keys[1],
            NumpadBinding::Cc { controller: 10, on: 90, off: 5, toggle: true });
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.numpad_configs()[0].keys[1],
            NumpadBinding::Cc { controller: 12, on: 90, off: 5, toggle: true });
    }

    #[test]
    fn numpad_cc_number_reports_when_direction_has_no_available_values() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        let mut configs = [crate::numpad::NumpadConfig::default(); 2];
        instrument.output_mappings[3].expression = OutputDestination::Cc(0);
        configs[0].keys[1] = NumpadBinding::Cc { controller: 2, on: 127, off: 0, toggle: false };
        instrument.set_numpad_configs(configs).unwrap();
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(2));
        instrument.console_input(ConsoleKey::Digit(4));
        instrument.console_input(ConsoleKey::Left);
        assert_eq!(instrument.numpad_configs()[0].keys[1], configs[0].keys[1]);
        assert_eq!(instrument.console.message.as_deref(), Some("No available CC in this direction"));
        instrument.console_input(ConsoleKey::Right);
        assert!(instrument.console.message.is_none());
    }

    #[test]
    fn numpad_menu_edits_sources_and_resets_them_on_kind_change() {
        use crate::numpad::ValueSource;
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(3));
        instrument.console_input(ConsoleKey::Digit(8));
        assert_eq!(instrument.numpad_configs()[0].sources[0].on, ValueSource::X);
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!(instrument.numpad_configs()[0].sources[0], PadSources::default());
        instrument.console_input(ConsoleKey::Digit(9));
        assert_eq!(instrument.numpad_configs()[0].sources[0].off, ValueSource::X);
    }

    #[test]
    fn cc_behavior_menu_edits_edges_and_preserves_note_behavior() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(3));
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!(instrument.console_view().entries[6].label, "CC behavior");
        instrument.console_input(ConsoleKey::Digit(7));
        assert_eq!(instrument.console.screen, ConsoleScreen::NumpadCcBehavior);
        assert_eq!(instrument.console_view().entries[2].label, "Send on release");
        assert!(!instrument.numpad_configs()[0].cc_events[0].off);
        instrument.console_input(ConsoleKey::Digit(3));
        assert!(instrument.numpad_configs()[0].cc_events[0].off);
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
        instrument.console_input(ConsoleKey::Digit(1));
        assert_eq!(instrument.console_view().entries[2].label, "Send on deactivate");
        instrument.console_input(ConsoleKey::Back);
        assert_eq!(instrument.console.cursor, 6);
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!(instrument.numpad_configs()[0].cc_events[0], Default::default());
    }

    #[test]
    fn numpad_routing_menu_edits_each_keyboard_independently() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(9));
        instrument.console_input(ConsoleKey::Digit(2));
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!(instrument.numpad_routes()[0].channel, Some(1));
        assert_eq!(instrument.numpad_routes()[0].destination.as_deref(), Some("Test output"));
        assert_eq!(instrument.console_view().entries[2].value.as_deref(), Some("Test output"));
        instrument.console_input(ConsoleKey::Digit(1));
        assert_eq!(instrument.console_view().entries[2].value.as_deref(),
            Some(if cfg!(target_os = "linux") { "Follow KB2" } else { "Keyboard" }));
        instrument.console_input(ConsoleKey::Digit(2));
        assert_eq!(instrument.numpad_routes()[1].channel, Some(1));
        assert_eq!(instrument.numpad_routes()[1].destination, None);
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!(instrument.numpad_routes()[1].destination.as_deref(), Some("Test output"));
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!(instrument.numpad_routes()[1].destination, None);
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
    }

    #[test]
    fn numpad_appearance_edits_name_palette_and_rgb_per_keyboard() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(9));
        instrument.console_input(ConsoleKey::Digit(4));
        instrument.console_input(ConsoleKey::Digit(5));
        for ch in "Record!".chars() { instrument.console_edit_key(EditKey::Char(ch)); }
        instrument.console_edit_key(EditKey::Enter);
        instrument.console_input(ConsoleKey::Digit(6));
        assert_eq!(instrument.numpad_appearance()[0][1].name, "Record!");
        assert_eq!(instrument.numpad_appearance()[0][1].color, Some([220, 65, 65]));
        instrument.console_input(ConsoleKey::Digit(7));
        for _ in 0..6 { instrument.console_edit_key(EditKey::Backspace); }
        for ch in "0A10FF".chars() { instrument.console_edit_key(EditKey::Char(ch)); }
        instrument.console_edit_key(EditKey::Enter);
        assert_eq!(instrument.numpad_appearance()[0][1].color, Some([10, 16, 255]));
        instrument.console_input(ConsoleKey::Digit(1));
        assert_eq!(instrument.numpad_appearance()[1][1], Default::default());
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
        instrument.console_input(ConsoleKey::Digit(7));
        instrument.console_edit_key(EditKey::Char('A'));
        instrument.console_edit_key(EditKey::Enter);
        assert!(instrument.console_editing());
        assert!(instrument.console.message.as_deref().unwrap().contains("six hexadecimal"));
    }

    #[test]
    fn fixed_key_editor_changes_binding_name_and_color_independently_of_cards() {
        use crate::numpad::{NumpadBinding, CARD_KEYS};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        for digit in [8, 8, 0, 3, 3] { instrument.console_input(ConsoleKey::Digit(digit)); }
        assert!(matches!(instrument.numpad_configs()[0].keys[CARD_KEYS], NumpadBinding::Cc { .. }));
        instrument.console_input(ConsoleKey::Back);
        instrument.console_input(ConsoleKey::Digit(9));
        instrument.console_input(ConsoleKey::Digit(5));
        for ch in "Slash".chars() { instrument.console_edit_key(EditKey::Char(ch)); }
        instrument.console_edit_key(EditKey::Enter);
        instrument.console_input(ConsoleKey::Digit(6));
        let appearance = instrument.numpad_appearance()[0][CARD_KEYS].clone();
        assert_eq!(appearance.name, "Slash");
        assert!(appearance.color.is_some());
        let mut deck = instrument.numpad_deck().clone();
        let mut second = deck.cards[0].clone();
        second.id = 3;
        second.name = "Other".into();
        deck.cards.push(second);
        deck.selected[0] = 3;
        instrument.set_numpad_deck(deck).unwrap();
        assert_eq!(instrument.numpad_appearance()[0][CARD_KEYS], appearance);
        assert!(matches!(instrument.numpad_configs()[0].keys[CARD_KEYS], NumpadBinding::Cc { .. }));
        assert_eq!(instrument.numpad_appearance()[1][CARD_KEYS], Default::default());
    }

    #[test]
    fn keypad_editor_exposes_bank_and_program_actions_and_selections() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::Numpad, 0);
        for _ in 0..3 { instrument.console_input(ConsoleKey::Digit(3)); }
        assert_eq!(instrument.console_view().entries[2].value.as_deref(), Some("Bank"));
        assert_eq!(instrument.console_view().entries[3].value.as_deref(), Some("Next"));
        instrument.console_input(ConsoleKey::Down);
        instrument.console_input(ConsoleKey::Left);
        assert_eq!(instrument.console_view().entries[3].value.as_deref(), Some("Previous"));
        instrument.console_input(ConsoleKey::Right);
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.console_view().entries[3].value.as_deref(), Some("0"));
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!(instrument.console_view().entries[2].value.as_deref(), Some("Program"));
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
    }

    #[test]
    fn keypad_color_preview_tracks_palette_and_custom_colors_for_the_selected_key() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::NumpadRouting, 5);
        let preview = instrument.console_view().preview;
        assert_eq!(preview.title, "KEY COLOR");
        assert_eq!(preview.entries, PAD_COLORS.map(|(name, _)| name.to_string()));
        assert_eq!(preview.selected, 0);
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.console_view().preview.selected, 1);
        let mut appearance = instrument.numpad_appearance();
        appearance[0][0].color = Some([1, 2, 3]);
        instrument.set_numpad_appearance(appearance).unwrap();
        let preview = instrument.console_view().preview;
        assert_eq!(preview.entries[preview.selected], "Custom #010203");
        instrument.console_input(ConsoleKey::Digit(1));
        instrument.console_go(ConsoleScreen::NumpadRouting, 5);
        let preview = instrument.console_view().preview;
        assert_eq!(preview.entries[preview.selected], "Default");
    }

    #[test]
    fn keypad_name_and_rgb_prompts_keep_live_text_and_validation_available_to_the_context_screen() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::NumpadRouting, 4);
        instrument.console_input(ConsoleKey::Enter);
        for ch in "Loop".chars() { instrument.console_edit_key(EditKey::Char(ch)); }
        assert_eq!(instrument.console_view().edit, Some(("key name (blank = automatic)".into(), "Loop".into())));
        instrument.console_edit_key(EditKey::Enter);
        assert_eq!(instrument.numpad_appearance()[0][0].name, "Loop");
        instrument.console_input(ConsoleKey::Digit(7));
        for ch in "123".chars() { instrument.console_edit_key(EditKey::Char(ch)); }
        instrument.console_edit_key(EditKey::Enter);
        let view = instrument.console_view();
        assert_eq!(view.edit, Some(("RGB hex RRGGBB (blank = default)".into(), "123".into())));
        assert!(view.message.is_some());
        instrument.console_edit_key(EditKey::Cancel);
        assert!(!instrument.console_editing());
        assert_eq!(instrument.numpad_appearance()[0][0].color, None);
    }

    #[test]
    fn swapping_card_keys_requires_confirmation_and_preserves_fixed_keys() {
        use crate::numpad::{NumpadBinding, ValueSource, CARD_KEYS};
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        let mut deck = instrument.numpad_deck().clone();
        deck.cards[0].config.keys[0] = NumpadBinding::Cc { controller: 33, on: 100, off: 0, toggle: false };
        deck.cards[0].config.sources[0].on = ValueSource::X;
        deck.cards[0].config.cc_events[0].off = true;
        deck.cards[0].appearance[0].name = "First".into();
        deck.cards[0].appearance[0].color = Some([1, 2, 3]);
        let original = deck.clone();
        instrument.set_numpad_deck(deck).unwrap();
        instrument.set_console_active(true);
        for digit in [8, 9, 9] { instrument.console_input(ConsoleKey::Digit(digit)); }
        assert_eq!(instrument.console.screen, ConsoleScreen::NumpadSwap);
        instrument.console_input(ConsoleKey::Back);
        assert_eq!(instrument.numpad_deck(), &original);
        instrument.console_input(ConsoleKey::Digit(9));
        instrument.console_input(ConsoleKey::Digit(2));
        let swapped = instrument.numpad_deck();
        assert_eq!(swapped.cards[0].config.keys[1], original.cards[0].config.keys[0]);
        assert_eq!(swapped.cards[0].config.sources[1], original.cards[0].config.sources[0]);
        assert_eq!(swapped.cards[0].config.cc_events[1], original.cards[0].config.cc_events[0]);
        assert_eq!(swapped.cards[0].appearance[1], original.cards[0].appearance[0]);
        assert_eq!(swapped.cards[0].appearance[0], original.cards[0].appearance[1]);
        assert_eq!(swapped.cards[1], original.cards[1]);
        assert_eq!(swapped.fixed, original.fixed);
        assert_eq!(swapped.fixed_appearance, original.fixed_appearance);
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
        assert!(instrument.swap_numpad_card_keys(0, 0, 0).is_err());
        assert!(instrument.swap_numpad_card_keys(0, 0, CARD_KEYS).is_err());
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(9));
        assert_eq!(instrument.console.screen, ConsoleScreen::NumpadRouting);
        assert!(instrument.console.message.as_deref().unwrap().contains("active card"));
    }

    impl MidiPort for SilentMidi {
        fn set_multiplayer_outputs(&mut self, _: bool) -> Result<(), String> { Ok(()) }
        fn set_output_channel(&mut self, _: u8) -> Result<(), String> { Ok(()) }
        fn numpad_output_choices(&self) -> Vec<String> { vec!["Test output".into()] }
        fn configure_numpad_output(&mut self, _: usize, _: Option<&str>) -> Result<(), String> { Ok(()) }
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
        fn set_output_device(&mut self, _: usize) -> bool { true }
    }

    #[test]
    fn card_editor_preserves_legacy_routes_and_release_settings() {
        use crate::midi::MultitouchRelease;
        use crate::surface_mapping::{MappingSource, MappingTarget};
        let mut instrument = Instrument::new(Box::new(crate::output_guard::OutputGuard::new(Box::new(SilentMidi))));
        instrument.set_bow_mode(BowModeView::Pad);
        let mapping = OutputMapping {
            expression: OutputDestination::Cc(10),
            multitouch_distance: OutputDestination::Cc(47),
            distance_release: MultitouchRelease { send_default: true, default_value: 23 },
            ..Default::default()
        };
        instrument.configure_output_mapping(BowModeView::Pad, mapping).unwrap();
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(4));
        instrument.console_input(ConsoleKey::Digit(2));
        assert!(instrument.mapping_editor_open());
        let cards = instrument.current_surface_cards();
        assert!(cards.iter().any(|card| card.source == MappingSource::Expression
            && card.target == MappingTarget::Midi(OutputDestination::Cc(10))));
        let distance = cards.iter().find(|card| card.source == MappingSource::Distance).unwrap();
        assert_eq!(distance.target, MappingTarget::Midi(OutputDestination::Cc(47)));
        assert_eq!(distance.release, mapping.distance_release);
        assert!(instrument.save_surface_cards(cards.clone()));
        assert_eq!(instrument.mapping_cards(BowModeView::Pad, ControlSource::Touchpad), cards);
    }

    #[test]
    fn destination_picker_order_round_trips_and_wraps() {
        for index in 0..OUTPUT_CHOICES {
            assert_eq!(OutputDestination::from_choice_index(index).choice_index(), index);
        }
        assert_eq!(OutputDestination::Disabled.stepped(-1), OutputDestination::Cc(127));
        assert_eq!(OutputDestination::Cc(127).stepped(1), OutputDestination::Disabled);
        assert_eq!(OutputDestination::Cc(1).stepped(10), OutputDestination::Cc(11));
        assert_eq!(OutputDestination::Disabled.stepped(2), OutputDestination::ChannelPressure);
        assert_eq!(OutputDestination::Cc(11).label(), "CC11 (Expression)");
    }

    #[test]
    fn music_scale_adjustments_emit_a_persistence_event() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(6));
        instrument.console_input(ConsoleKey::Right);

        assert_eq!(instrument.scale_selection(), (Some(AbsNotes::C), ScaleCodes::Maj));
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
    }

    #[test]
    fn numbered_shortcuts_activate_editable_rows_and_actions() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(8));
        let original = instrument.keyboard_display();
        instrument.console_input(ConsoleKey::Digit(3));
        assert_ne!(instrument.keyboard_display().profile, original.profile);
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));

        instrument.console_input(ConsoleKey::Back);
        instrument.console_input(ConsoleKey::Digit(7));
        instrument.console_input(ConsoleKey::Digit(3));
        assert!(instrument.console_editing(), "Save as must open its prompt immediately");
    }

    #[test]
    fn saving_hv_layouts_from_the_numbered_menu_adds_them_to_the_picker() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_rules(2, 3).unwrap();
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(6));
        assert!(instrument.console_view().entries.len() <= 10);
        instrument.console_input(ConsoleKey::Digit(7));
        for c in "My thirds".chars() { instrument.console_edit_key(EditKey::Char(c)); }
        instrument.console_edit_key(EditKey::Enter);
        assert!(!instrument.console_editing());
        assert_eq!(instrument.saved_layouts()[0].name, "My thirds");
        assert_eq!(instrument.view_model().layout_name, "My thirds");
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!((instrument.h_rule, instrument.v_rule), (1, 3));
        instrument.console_input(ConsoleKey::Left);
        assert_eq!((instrument.h_rule, instrument.v_rule), (2, 3));
        let preview = instrument.console_view().preview;
        assert_eq!(preview.entries[preview.selected], "My thirds");
        instrument.console_input(ConsoleKey::Digit(7));
        for c in "My thirds".chars() { instrument.console_edit_key(EditKey::Char(c)); }
        instrument.console_edit_key(EditKey::Enter);
        assert!(instrument.console_editing());
        assert!(instrument.console_view().message.unwrap().contains("duplicates"));
        assert_eq!(instrument.saved_layouts().len(), 1);
    }

    #[test]
    fn ctrl_shift_keypad_cycles_all_layouts_without_scale_changes_repeat_or_drone() {
        use crate::KeyPressState::{Down, Up};
        for (control, shift) in [(0xA2, 0xA0), (0xA3, 0xA1)] {
            let mut instrument = Instrument::new(Box::new(SilentMidi));
            instrument.set_primary_device("keyboard".into());
            instrument.set_rules(2, 3).unwrap();
            instrument.save_layout("My thirds".into()).unwrap();
            instrument.set_layout(4, -1, [1; ROW_COUNT]).unwrap();
            let scale = instrument.scale_selection();
            for code in [0x5A, control, shift] {
                instrument.process_key_event("keyboard", code, Down);
            }
            instrument.process_key_event("keyboard", 0x6B, Down);
            instrument.process_key_event("keyboard", 0x6B, Down);
            assert_eq!(instrument.layout_name(), "My thirds");
            assert_eq!(instrument.row_offsets, [1; ROW_COUNT]);
            instrument.process_key_event("keyboard", 0x6B, Up);
            instrument.process_key_event("keyboard", 0x6B, Down);
            instrument.process_key_event("keyboard", 0x6B, Up);
            assert_eq!((instrument.h_rule, instrument.v_rule), (1, 3));
            instrument.process_key_event("keyboard", 0x6D, Down);
            instrument.process_key_event("keyboard", 0x6D, Up);
            assert_eq!(instrument.layout_name(), "My thirds");
            for code in [shift, control, 0x5A] {
                instrument.process_key_event("keyboard", code, Up);
            }
            assert_eq!(instrument.scale_selection(), scale);
            assert!(instrument.drone_notes.is_empty());
            assert!(!instrument.alt_selector);
            assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
        }
    }

    #[test]
    fn layout_presets_and_signed_rules_update_the_menu_and_skip_zero() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(6));
        instrument.console_input(ConsoleKey::Digit(3));
        assert_eq!(instrument.layout_preset(), LayoutPreset::AccordionC);
        let preview = instrument.console_view().preview;
        assert_eq!(preview.entries[preview.selected], "Accordion C");
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));

        instrument.console_input(ConsoleKey::Digit(4));
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.layout_preset(), LayoutPreset::Customized);
        instrument.console_input(ConsoleKey::Up);
        let preview = instrument.console_view().preview;
        assert_eq!(preview.entries[preview.selected], "Customized");
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.layout_preset(), LayoutPreset::Computharp);
        instrument.console_input(ConsoleKey::Down);
        instrument.console_input(ConsoleKey::Minus);
        assert_eq!((instrument.h_rule, instrument.v_rule), (-1, 3));
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.h_rule, 1);
        instrument.set_rules(1, 1).unwrap();
        instrument.console_input(ConsoleKey::Down);
        instrument.console_input(ConsoleKey::Minus);
        assert_eq!(instrument.v_rule, -1);
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.v_rule, 1);
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
        for (h, v) in [(0, 1), (1, 0), (8, 1), (1, -13)] {
            assert!(instrument.set_rules(h, v).is_err());
            assert_eq!((instrument.h_rule, instrument.v_rule), (1, 1));
        }

    }

    #[test]
    fn row_offsets_menu_edits_resets_and_returns_to_music() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(6));
        instrument.console_input(ConsoleKey::Digit(6));
        assert_eq!(instrument.console_view().breadcrumb, "computharp > music > row offsets");
        instrument.console_input(ConsoleKey::Digit(2));
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.row_offsets, [0, 1, 0, 0, 0]);
        assert_eq!(instrument.layout_preset(), LayoutPreset::Customized);
        assert!(instrument.take_console_events().contains(&ConsoleEvent::SettingsChanged));
        instrument.console_input(ConsoleKey::Digit(6));
        assert_eq!(instrument.row_offsets, [0; 5]);
        instrument.console_input(ConsoleKey::Back);
        assert_eq!(instrument.console_view().breadcrumb, "computharp > music");
    }

    #[test]
    fn general_reset_requires_confirmation_and_preserves_a_cancel_path() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(9));
        let confirmation = instrument.console_view();
        assert_eq!(confirmation.entries[0].label, "Cancel");
        assert_eq!(confirmation.entries[1].label, "Reset active settings");
        assert!(confirmation.message.as_deref().is_some_and(|message| message.contains("presets will be kept")));
        assert!(!instrument.take_console_events().contains(&ConsoleEvent::ResetSettings));

        instrument.console_input(ConsoleKey::Digit(1));
        assert_eq!(instrument.console_view().breadcrumb, "computharp");
        assert!(!instrument.take_console_events().contains(&ConsoleEvent::ResetSettings));
        instrument.console_input(ConsoleKey::Digit(9));
        instrument.console_input(ConsoleKey::Down);
        assert!(!instrument.take_console_events().contains(&ConsoleEvent::ResetSettings));
        instrument.console_input(ConsoleKey::Digit(2));
        assert!(instrument.take_console_events().contains(&ConsoleEvent::ResetSettings));
    }
}

/// One-line description of the latest incoming MIDI packet.
pub fn midi_message_text(input: &PfpInputMonitor) -> String {
    let Some(bytes) = input.last_message else {
        return "Last: -".into();
    };
    let channel = (bytes[0] & 0x0F) + 1;
    match (bytes[0] & 0xF0, input.last_message_len) {
        (0xB0, 3) => format!("Last: ch {channel} CC{} = {}", bytes[1], bytes[2]),
        (0x90, 3) if bytes[2] > 0 =>
            format!("Last: ch {channel} Note On {} velocity {}", bytes[1], bytes[2]),
        (0x80 | 0x90, 3) => format!("Last: ch {channel} Note Off {}", bytes[1]),
        (_, 1) => format!("Last: {:02X}", bytes[0]),
        (_, 2) => format!("Last: {:02X} {:02X}", bytes[0], bytes[1]),
        _ => format!("Last: {:02X} {:02X} {:02X}{}", bytes[0], bytes[1], bytes[2],
            if bytes[0] == 0xF0 { " ..." } else { "" }),
    }
}
