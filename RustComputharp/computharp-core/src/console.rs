//! Keyboard-driven console menu: a headless navigation model the GUI only draws.

use crate::input::NUMPAD_ENTER;
use crate::layout::{LayoutPreset, MAX_H_RULE, MAX_V_RULE, MAX_ROW_OFFSET, ROW_COUNT, step_rule};
use crate::midi::{OutputDestination, OutputMapping, OUTPUT_CHOICES};
use crate::numpad::{MidiSelection, NumpadBinding, PadSources};
use crate::music::{AbsNotes, ScaleCodes};
use crate::pfp::{PfpConfig, PfpInputMonitor};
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
        screen: ConsoleScreen::MidiIn, label: "MIDI input / PMP", path: "midi in",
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
    Sound,
    Surface,
    MidiOut,
    MultitouchRelease,
    MidiIn,
    Music,
    RowOffsets,
    Mappings,
    Keyboard,
    Appearance,
    Multiplayer,
    Numpad,
    NumpadCcBehavior,
    NumpadRouting,
    NumpadSwap,
    NumpadCards,
    ResetConfirm,
}

impl ConsoleScreen {
    fn parent(self) -> Option<(Self, usize)> {
        match self {
            Self::Root => None,
            Self::Multiplayer => Some((Self::Keyboard, 6)),
            Self::Numpad => Some((Self::Keyboard, 7)),
            Self::NumpadCcBehavior => Some((Self::Numpad, 6)),
            Self::NumpadRouting => Some((Self::Keyboard, 8)),
            Self::NumpadSwap => Some((Self::NumpadRouting, 8)),
            Self::NumpadCards => Some((Self::Keyboard, 9)),
            Self::RowOffsets => Some((Self::Music, 5)),
            Self::MultitouchRelease => Some((Self::MidiOut, 8)),
            _ => ROOT_ENTRIES.iter().position(|entry| entry.screen == self)
                .map(|cursor| (Self::Root, cursor)),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Root => "computharp",
            Self::Multiplayer => "Multiplayer",
            Self::Numpad => "Numpad MIDI",
            Self::NumpadCcBehavior => "CC behavior",
            Self::NumpadRouting => "Numpad routing & look",
            Self::NumpadSwap => "Swap card keys",
            Self::NumpadCards => "Keypad cards",
            Self::RowOffsets => "Row offsets",
            Self::MultitouchRelease => "Multitouch release",
            _ => ROOT_ENTRIES.iter().find(|entry| entry.screen == self)
                .expect("root menu screen").label,
        }
    }

    fn breadcrumb(self) -> String {
        let segment = match self {
            Self::Root => "computharp",
            Self::Multiplayer => "multiplayer",
            Self::Numpad => "numpad",
            Self::NumpadCcBehavior => "CC behavior",
            Self::NumpadRouting => "numpad routing & look",
            Self::NumpadSwap => "swap card keys",
            Self::NumpadCards => "keypad cards",
            Self::RowOffsets => "row offsets",
            Self::MultitouchRelease => "multitouch release",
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
    OutputMappingChanged,
    OutputSourceChanged,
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
    LayoutSave,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Expression,
    Modulation,
    MultitouchDistance,
    MultitouchArea,
    MultitouchReleaseMenu,
    DistanceRelease,
    DistanceDefault,
    AreaRelease,
    AreaDefault,
    MappingSource,
    InvertX,
    InvertY,
    Guard,
    Apply,
    Reset,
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
    ApplyInput,
    ResetInput,
    LearnX,
    LearnY,
    ScaleRoot,
    ScaleType,
    Layout,
    LayoutSave,
    HRule,
    VRule,
    RowOffsetsMenu,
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
}

#[derive(Debug, Clone, Default)]
pub struct ConsoleState {
    pub(crate) mapping_source: ControlSource,
    pub(crate) active: bool,
    pub(crate) show_scale_types: bool,
    pub(crate) preview_numpad_player: Option<usize>,
    temporary_preview: Option<(std::time::Instant, ConsolePreview)>,
    pub(crate) screen: ConsoleScreen,
    pub(crate) cursor: usize,
    /// Unapplied MIDI OUT edits for the current play mode.
    pending: Option<OutputMapping>,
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
    swap_target: usize,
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
    /// Text being typed: prompt and current value.
    pub edit: Option<(String, String)>,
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
        if matches!(self.console.screen, ConsoleScreen::MidiOut | ConsoleScreen::MultitouchRelease) {
            self.console.pending = self.editor_mode().is_touch_gated().then(|| self.output_mapping(self.editor_mode()));
            self.console.cursor = self.console.cursor.min(self.rows().len() - 1);
        }
        self.console.events.push(ConsoleEvent::OutputSourceChanged);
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
        }
    }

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

    /// Feeds typed text to the open prompt; ignored when no prompt is open.
    pub fn console_edit_key(&mut self, key: EditKey) {
        let Some(edit) = &mut self.console.edit else { return };
        match key {
            EditKey::Char(c) => {
                let is_path = matches!(edit.purpose, EditPurpose::ImportFile | EditPurpose::ExportFile);
                let allowed = if edit.purpose == EditPurpose::NumpadRgb {
                    c.is_ascii_hexdigit()
                } else if is_path || matches!(edit.purpose, EditPurpose::NumpadName | EditPurpose::CardCreate | EditPurpose::CardDuplicate | EditPurpose::CardRename) {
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
            EditKey::Cancel => self.console.edit = None,
            EditKey::Enter => {
                let TextEdit { purpose, source, value, .. } = edit.clone();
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
            ConsoleScreen::Sound => vec![Row::XOutput],
            ConsoleScreen::Music => vec![Row::ScaleRoot, Row::ScaleType, Row::Layout, Row::HRule, Row::VRule,
                Row::RowOffsetsMenu, Row::LayoutSave],
            ConsoleScreen::RowOffsets => vec![Row::RowOffset(0), Row::RowOffset(1), Row::RowOffset(2),
                Row::RowOffset(3), Row::RowOffset(4), Row::ResetRowOffsets],
            ConsoleScreen::Keyboard => vec![
                Row::KeyLabels, Row::KeyAlignment, Row::KeyProfile, Row::KeyLegends, Row::KeySaturation, Row::KeyColors,
                Row::MultiplayerMenu,
                Row::NumpadMenu,
                Row::NumpadRoutingMenu,
                Row::NumpadCardsMenu,
            ],
            ConsoleScreen::Appearance => vec![Row::BackgroundTransparency, Row::ScreenTransparency,
                Row::KeyTransparency, Row::ColoredKeyTransparency, Row::TransparencyEnabled, Row::WoodBorder],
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
                Row::NumpadSwapMenu],
            ConsoleScreen::NumpadSwap => vec![Row::NumpadSwapTarget, Row::NumpadSwapConfirm],
            ConsoleScreen::NumpadCards => vec![Row::CardPick, Row::CardActivate, Row::CardCreate,
                Row::CardDuplicate, Row::CardRename, Row::CardDelete, Row::CardMoveUp,
                Row::CardMoveDown, Row::CardAssign],
            ConsoleScreen::Mappings => vec![
                Row::MappingPick, Row::MappingLoad, Row::MappingSaveAs, Row::MappingDuplicate,
                Row::MappingRename, Row::MappingDelete, Row::MappingImport, Row::MappingExport,
            ],
            ConsoleScreen::Surface => vec![
                Row::Sensitivity, Row::Smoothing, Row::Deadzone, Row::MappingSource, Row::InvertX, Row::InvertY,
                Row::MultitouchGuard, Row::MultitouchEnabled(0), Row::MultitouchEnabled(1),
            ],
            ConsoleScreen::MidiOut if self.console.pending.is_some() => {
                let mut rows = vec![Row::Expression, Row::Modulation, Row::Guard, Row::Apply, Row::Reset];
                if self.console.mapping_source == ControlSource::Touchpad {
                    rows.push(Row::MultitouchDistance);
                    rows.push(Row::MultitouchArea);
                }
                rows.push(Row::MappingSource);
                if self.console.mapping_source == ControlSource::Touchpad {
                    rows.push(Row::MultitouchReleaseMenu);
                }
                rows
            }
            ConsoleScreen::MidiOut => vec![Row::Guard],
            ConsoleScreen::MultitouchRelease => vec![
                Row::DistanceRelease, Row::DistanceDefault, Row::AreaRelease, Row::AreaDefault, Row::Apply,
            ],
            ConsoleScreen::MidiIn if self.mode_for_source(ControlSource::Pmp).is_touch_gated() => vec![
                Row::Input, Row::Refresh, Row::Disconnect, Row::Channel, Row::XCc, Row::YCc,
                Row::ApplyInput, Row::ResetInput, Row::LearnX, Row::LearnY,
            ],
            ConsoleScreen::MidiIn => vec![Row::Input, Row::Refresh, Row::Disconnect],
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

    fn console_go(&mut self, screen: ConsoleScreen, cursor: usize) {
        let pending_output = self.console.pending.filter(|_| matches!((self.console.screen, screen),
            (ConsoleScreen::MidiOut, ConsoleScreen::MultitouchRelease)
            | (ConsoleScreen::MultitouchRelease, ConsoleScreen::MidiOut)));
        self.console.screen = screen;
        self.console.cursor = cursor;
        self.console.message = None;
        self.console.pending = (matches!(screen, ConsoleScreen::MidiOut | ConsoleScreen::MultitouchRelease)
            && self.editor_mode().is_touch_gated())
            .then(|| pending_output.unwrap_or_else(|| self.output_mapping(self.editor_mode())));
        self.console.pending_port = None;
        self.console.pending_input = None;
        self.console.confirm_delete = false;
        if screen == ConsoleScreen::Mappings {
            self.console.events.push(ConsoleEvent::MappingsOpened);
        }
    }

    fn console_back(&mut self) {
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

    fn apply_pending_output(&mut self, mapping: OutputMapping) {
        match self.configure_output_mapping(self.editor_mode(), mapping) {
            Ok(()) => {
                self.console.pending = Some(mapping);
                self.console.message = None;
                self.console.events.push(ConsoleEvent::OutputMappingChanged);
            }
            Err(error) => self.console.message = Some(error),
        }
    }

    fn console_activate(&mut self) {
        match (self.console.screen, self.console.cursor) {
            (ConsoleScreen::Root, index) => {
                let Some(entry) = ROOT_ENTRIES.get(index) else { return };
                let screen = entry.screen;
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
                Some(Row::LayoutSave) => {
                    self.console.edit = Some(TextEdit::new(EditPurpose::LayoutSave, None, String::new()));
                }
                Some(Row::MultitouchReleaseMenu) => self.console_go(ConsoleScreen::MultitouchRelease, 0),
                Some(Row::Expression | Row::Modulation | Row::MultitouchDistance | Row::MultitouchArea
                    | Row::DistanceRelease | Row::DistanceDefault | Row::AreaRelease | Row::AreaDefault | Row::Apply) => {
                    if let Some(mapping) = self.console.pending {
                        self.apply_pending_output(mapping);
                    }
                }
                Some(Row::Reset) => self.apply_pending_output(OutputMapping::default()),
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
                Some(Row::CardPick | Row::NumpadSwapTarget | Row::NumpadScope | Row::NumpadPlayer | Row::NumpadDigit | Row::NumpadKind
                    | Row::NumpadToggle | Row::NumpadOnSource | Row::NumpadOffSource
                    | Row::NumpadSendOn | Row::NumpadSendOff
                    | Row::NumpadChannel | Row::NumpadOutput) => { self.console_adjust(1); }
                Some(Row::NumpadColor) => { self.console_adjust(1); }
                Some(Row::MultiplayerEnabled | Row::PlayerOneMode | Row::PlayerTwoMode) => {
                    self.console_adjust(1);
                }
                Some(Row::XOutput | Row::MappingSource | Row::InvertX | Row::InvertY | Row::Layout | Row::KeyLabels | Row::KeyAlignment
                    | Row::KeyProfile | Row::KeyLegends | Row::KeySaturation | Row::KeyColors | Row::TransparencyEnabled
                    | Row::WoodBorder | Row::MultitouchEnabled(_)) => {
                    self.console_adjust(1);
                }
                Some(Row::Input) => {
                    let wanted = self.console.pending_port.take().unwrap_or(self.console.port_selected);
                    self.console.events.push(ConsoleEvent::InputRequested(wanted));
                }
                Some(Row::Refresh) => self.console.events.push(ConsoleEvent::RefreshInputs),
                Some(Row::Disconnect) => self.console.events.push(ConsoleEvent::InputRequested(None)),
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
                Some(Row::Guard | Row::Sensitivity | Row::Smoothing | Row::Deadzone | Row::MultitouchGuard | Row::ScaleRoot
                    | Row::ScaleType | Row::HRule | Row::VRule | Row::PlayerOneChannel
                    | Row::PlayerTwoChannel | Row::NumpadNumber | Row::NumpadOn | Row::NumpadOff | Row::RowOffset(_)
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
                            NumpadBinding::Program { .. } => 4 };
                        let kind = (current + sign).rem_euclid(5);
                        *binding = match kind {
                            1 => NumpadBinding::Note { note: 60, velocity: 127, toggle: false },
                            2 => NumpadBinding::Cc { controller: 20, on: 127, off: 0, toggle: false },
                            3 => NumpadBinding::Bank { selection: MidiSelection::Next },
                            4 => NumpadBinding::Program { selection: MidiSelection::Next },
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
            Row::Expression | Row::Modulation | Row::MultitouchDistance | Row::MultitouchArea => {
                if let Some(mapping) = &mut self.console.pending {
                    let target = match row {
                        Row::Expression => &mut mapping.expression,
                        Row::Modulation => &mut mapping.modulation,
                        Row::MultitouchDistance => &mut mapping.multitouch_distance,
                        _ => &mut mapping.multitouch_area,
                    };
                    *target = target.stepped(delta);
                    self.console.message = None;
                }
                true
            }
            Row::DistanceRelease | Row::DistanceDefault | Row::AreaRelease | Row::AreaDefault => {
                if let Some(mapping) = &mut self.console.pending {
                    let release = if matches!(row, Row::DistanceRelease | Row::DistanceDefault) {
                        &mut mapping.distance_release
                    } else { &mut mapping.area_release };
                    if matches!(row, Row::DistanceRelease | Row::AreaRelease) {
                        release.send_default = !release.send_default;
                    } else {
                        release.default_value = (i32::from(release.default_value) + delta).clamp(0, 127) as u8;
                    }
                    self.console.message = None;
                }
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
            Row::MultitouchReleaseMenu | Row::RowOffsetsMenu | Row::ResetRowOffsets | Row::NumpadMenu | Row::NumpadCcBehaviorMenu | Row::NumpadRoutingMenu | Row::NumpadSwapMenu | Row::NumpadSwapConfirm | Row::NumpadCardsMenu | Row::CardActivate | Row::CardCreate | Row::CardDuplicate | Row::CardRename | Row::CardDelete | Row::CardMoveUp | Row::CardMoveDown | Row::CardAssign | Row::NumpadName | Row::NumpadRgb | Row::MultiplayerMenu | Row::MappingLoad | Row::MappingSaveAs | Row::MappingDuplicate | Row::MappingRename
            | Row::MappingDelete | Row::MappingImport | Row::MappingExport => false,
            Row::LayoutSave | Row::Apply | Row::Reset | Row::Refresh | Row::Disconnect | Row::ApplyInput
            | Row::ResetInput | Row::LearnX | Row::LearnY => false,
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
                .map(|item| entry(item.label, (item.screen == ConsoleScreen::PlayMode)
                    .then(|| self.editor_mode().to_string()), false, false))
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
                let applied = self.output_mapping(self.editor_mode());
                let pending = self.console.pending.unwrap_or(applied);
                let source = if self.editor_mode().is_touch_gated() { "Y" } else { "Expression" };
                let dirty = |pending: OutputDestination, applied: OutputDestination| {
                    if pending == applied { pending.label() } else { format!("{} *", pending.label()) }
                };
                let settings = self.touchpad_settings();
                let input = self.pending_input_config();
                let applied_input = self.pfp.input.config;
                let port_name = |selected: Option<usize>| selected
                    .and_then(|index| self.console.ports.get(index).cloned())
                    .unwrap_or_else(|| "Disconnected".into());
                let wanted_port = self.console.pending_port.unwrap_or(self.console.port_selected);
                let number = |value: u8, applied: u8| if value == applied { value.to_string() } else { format!("{value} *") };
                self.rows().iter().map(|row| match row {
                    Row::MappingSource => entry("Controller mapping",
                        Some(self.console.mapping_source.to_string()), true, false),
                    Row::InvertX | Row::InvertY => {
                        let inversion = self.axis_inversion(self.console.mapping_source);
                        let enabled = if *row == Row::InvertX { inversion.invert_x } else { inversion.invert_y };
                        entry(if *row == Row::InvertX { "Invert X" } else { "Invert Y" },
                            Some(if enabled { "on" } else { "off" }.into()), true, false)
                    }
                    Row::Expression => entry(source, Some(dirty(pending.expression, applied.expression)), true, false),
                    Row::Modulation => entry("X / mod", Some(dirty(pending.modulation, applied.modulation)), true, false),
                    Row::MultitouchDistance => entry("Multitouch distance",
                        Some(dirty(pending.multitouch_distance, applied.multitouch_distance)), true, false),
                    Row::MultitouchArea => entry("Multitouch area",
                        Some(dirty(pending.multitouch_area, applied.multitouch_area)), true, false),
                    Row::MultitouchReleaseMenu => entry("Multitouch release", None, false, false),
                    Row::DistanceRelease | Row::AreaRelease => {
                        let (name, value, old) = if *row == Row::DistanceRelease {
                            ("Distance on release", pending.distance_release, applied.distance_release)
                        } else { ("Area on release", pending.area_release, applied.area_release) };
                        let label = if value.send_default { "Send default" } else { "Hold last value" };
                        entry(name, Some(format!("{label}{}", if value.send_default != old.send_default { " *" } else { "" })), true, false)
                    }
                    Row::DistanceDefault | Row::AreaDefault => {
                        let (name, value, old) = if *row == Row::DistanceDefault {
                            ("Distance default", pending.distance_release, applied.distance_release)
                        } else { ("Area default", pending.area_release, applied.area_release) };
                        entry(name, Some(number(value.default_value, old.default_value)), true, false)
                    }
                    Row::Guard => entry("Guard", Some(format!("{} msg/s", self.expression_hz)), true, false),
                    Row::Apply => entry("Apply", None, false, false),
                    Row::Reset => entry("Reset", None, false, false),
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
                    Row::ApplyInput => entry("Apply", None, false, false),
                    Row::ResetInput => entry("Reset (ch1 X40 Y41)", None, false, false),
                    Row::LearnX => entry("Learn X", None, false, false),
                    Row::LearnY => entry("Learn Y", None, false, false),
                    Row::ScaleRoot => entry("Scale root", Some(self.scale.map_or_else(
                        || "off".to_string(), |scale| scale.root.to_standard_string())), true, false),
                    Row::ScaleType => entry("Scale / mode",
                        Some(self.scale.map_or(self.scale_memory, |scale| scale.code).name().to_string()), true, false),
                    Row::Layout => entry("Layout preset", Some(self.layout_name()), true, false),
                    Row::LayoutSave => entry("Save H/V layout", None, false, false),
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
                    Row::BackgroundTransparency => entry("Background", Some(format!("{}%", self.keyboard_display.background_transparency)), true, false),
                    Row::ScreenTransparency => entry("Screens", Some(format!("{}%", self.keyboard_display.screen_transparency)), true, false),
                    Row::KeyTransparency => entry("Black keys", Some(format!("{}%", self.keyboard_display.key_transparency)), true, false),
                    Row::ColoredKeyTransparency => entry("Colored keys", Some(format!("{}%", self.keyboard_display.colored_key_transparency)), true, false),
                    Row::TransparencyEnabled => entry("Transparency", Some(if self.keyboard_display.transparency_enabled { "on" } else { "off" }.into()), true, false),
                    Row::WoodBorder => entry("Wood border", Some(if self.keyboard_display.wood_border { "on" } else { "off" }.into()), true, false),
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
                            }.into()),
                            (Row::NumpadNumber, NumpadBinding::Note { note, .. }) => ("Note number", note.to_string()),
                            (Row::NumpadNumber, NumpadBinding::Cc { controller, .. }) => ("CC number", controller.to_string()),
                            (Row::NumpadNumber, NumpadBinding::Bank { selection }) => ("Bank selection", selection.label()),
                            (Row::NumpadNumber, NumpadBinding::Program { selection }) => ("Program selection", selection.label()),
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
            ConsoleScreen::MidiOut if self.console.pending.is_none() =>
                Some("Select Bow, Pad, Guitar or Pad Hold to map output".to_string()),
            ConsoleScreen::MidiIn if !self.mode_for_source(ControlSource::Pmp).is_touch_gated() =>
                Some("Select Bow, Pad, Guitar or Pad Hold to map PMP input".to_string()),
            _ => None,
        });
        let mut footer = match self.console.screen {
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
            ConsoleScreen::Surface => vec![
                "1-3 Bow response / borders; 4-6 controller source / axis inversions.".into(),
                "7 Multitouch guard; 8-9 multitouch for KB1 / KB2.".into(),
            ],
            ConsoleScreen::MidiOut if self.console.pending.is_some() => vec![
                format!("Editing {} / {}. * = pending; Enter applies the selected destination.",
                    self.console.mapping_source, self.editor_mode()),
            ],
            ConsoleScreen::MultitouchRelease => vec![
                format!("Editing {} / {}. * = pending; Enter applies release settings.",
                    self.console.mapping_source, self.editor_mode()),
                "1-2 Distance; 3-4 Area; Left/Right edits; 5 applies; Backspace returns.".into(),
            ],
            ConsoleScreen::Mappings => vec![
                "1-3 Select / load / save; 4-6 organize; 7-8 import / export.".into(),
            ],
            _ => Vec::new(),
        };
        if self.console.screen == ConsoleScreen::MidiIn {
            let input = &self.pfp.input;
            let level = |value: Option<u8>| value.map_or_else(|| "-".to_string(), |value| value.to_string());
            footer.extend([
                format!("messages {}", input.received_count),
                midi_message_text(input),
                format!("ch{} X {} Y {} vel {}", input.config.channel, level(input.x), level(input.y), level(input.velocity)),
                input.note.map_or_else(|| "touch off".to_string(), |note| format!("touch on ({note})")),
            ]);
        }
        ConsoleView {
            active: self.console.active, breadcrumb: self.console.screen.breadcrumb(),
            entries, cursor: self.console.cursor, message, footer,
            edit: self.console.edit.as_ref().map(|edit| (match edit.purpose {
                EditPurpose::SaveAs => "save as",
                EditPurpose::LayoutSave => "save H/V layout as",
                EditPurpose::Duplicate => "duplicate as",
                EditPurpose::Rename => "rename to",
                EditPurpose::ImportFile => "import path",
                EditPurpose::ExportFile => "export path",
                EditPurpose::NumpadName => "key name (blank = automatic)",
                EditPurpose::NumpadRgb => "RGB hex RRGGBB (blank = default)",
                EditPurpose::CardCreate => "new card name",
                EditPurpose::CardDuplicate => "duplicate card name",
                EditPurpose::CardRename => "rename card",
            }.to_string(), edit.value.clone())),
            edit_cursor: self.console.edit.as_ref().map(|edit| edit.cursor),
            preview: self.console_preview(),
            numpad_card_names: self.numpad_deck().selected.map(|id| self.numpad_deck().cards.iter()
                .find(|card| card.id == id).map_or_else(String::new, |card| card.name.clone())),
        }
    }

    fn console_preview(&self) -> ConsolePreview {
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
            } else {
                ConsolePreview::play_modes(self.editor_mode())
            };
        }
        let rows = self.rows();
        let selected_row = rows.get(self.console.cursor).copied();
        let (title, entries, selected) = match self.console.screen {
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
            _ if selected_row == Some(Row::MappingSource) => (
                "CONTROLLER MAPPING", ControlSource::ALL.iter().map(ToString::to_string).collect(),
                self.console.mapping_source.index(),
            ),
            ConsoleScreen::Root => ("MENU", ROOT_ENTRIES.iter().map(|entry| entry.label.to_string()).collect(), self.console.cursor),
            ConsoleScreen::PlayMode => ("PLAY MODE", BowModeView::ALL.iter().map(ToString::to_string).collect(),
                BowModeView::ALL.iter().position(|mode| *mode == self.editor_mode()).unwrap_or(0)),
            ConsoleScreen::ResetConfirm => ("GENERAL RESET", vec![
                "Cancel".into(), "Reset active settings".into(),
            ], self.console.cursor),
            ConsoleScreen::MultitouchRelease if matches!(selected_row, Some(Row::DistanceRelease | Row::AreaRelease)) => {
                let Some(mapping) = self.console.pending else { return ConsolePreview::default() };
                let release = if selected_row == Some(Row::DistanceRelease) {
                    mapping.distance_release
                } else { mapping.area_release };
                ("ON RELEASE", vec!["Hold last value".into(), "Send default".into()], usize::from(release.send_default))
            }
            ConsoleScreen::MidiOut if matches!(selected_row, Some(Row::Expression | Row::Modulation | Row::MultitouchDistance | Row::MultitouchArea)) => {
                let Some(mapping) = self.console.pending else { return ConsolePreview::default() };
                let destination = match selected_row {
                    Some(Row::Expression) => mapping.expression,
                    Some(Row::Modulation) => mapping.modulation,
                    Some(Row::MultitouchDistance) => mapping.multitouch_distance,
                    _ => mapping.multitouch_area,
                };
                ("MIDI DESTINATION", (0..OUTPUT_CHOICES)
                    .map(|index| OutputDestination::from_choice_index(index).label()).collect(),
                    destination.choice_index())
            }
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
            Self::MappingSource => "Controller mapping",
            Self::InvertX => "Invert X", Self::InvertY => "Invert Y",
            Self::Expression => "Expression destination", Self::Modulation => "X / mod destination",
            Self::MultitouchDistance => "Multitouch distance",
            Self::MultitouchArea => "Multitouch area",
            Self::MultitouchReleaseMenu => "Multitouch release",
            Self::DistanceRelease => "Distance on release",
            Self::DistanceDefault => "Distance default",
            Self::AreaRelease => "Area on release",
            Self::AreaDefault => "Area default",
            Self::Guard => "Guard", Self::Apply => "Apply", Self::Reset => "Reset",
            Self::XOutput => "Pad/guitar X out",
            Self::Sensitivity => "Bow sensitivity", Self::Smoothing => "Bow smoothing",
            Self::Deadzone => "Border deadzone", Self::MultitouchGuard => "Multitouch guard",
            Self::MultitouchEnabled(_) => "Multitouch", Self::Input => "Input",
            Self::Refresh => "Refresh ports", Self::Disconnect => "Disconnect",
            Self::Channel => "Channel", Self::XCc => "X CC", Self::YCc => "Y CC",
            Self::ApplyInput => "Apply", Self::ResetInput => "Reset input",
            Self::LearnX => "Learn X", Self::LearnY => "Learn Y",
            Self::ScaleRoot => "Scale root", Self::ScaleType => "Scale / mode",
            Self::Layout => "Layout preset", Self::HRule => "H rule", Self::VRule => "V rule",
            Self::LayoutSave => "Save H/V layout",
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
            Self::NumpadName => "Key name", Self::NumpadColor => "Key color", Self::NumpadRgb => "Custom RGB",
            Self::NumpadCardsMenu => "Keypad cards", Self::NumpadScope => "Editor",
            Self::CardPick => "Card", Self::CardActivate => "Activate / edit card",
            Self::CardCreate => "New card", Self::CardDuplicate => "Duplicate card",
            Self::CardRename => "Rename card", Self::CardDelete => "Delete card",
            Self::CardMoveUp => "Move card up", Self::CardMoveDown => "Move card down",
            Self::CardAssign => "Transfer card",
            Self::PlayerOneMode => "KB1 / Touchpad mode",
            Self::PlayerTwoMode => "KB2 / PMP mode",
            Self::PlayerOneChannel => "KB1 channel",
            Self::PlayerTwoChannel => "KB2 channel",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi::{MidiPort, OUTPUT_CHOICES};
    use crate::music::AbsNotes;
    use crate::Instrument;

    struct SilentMidi;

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
    }

    #[test]
    fn terminal_focus_preserves_submenu_cursor_and_unapplied_mapping() {
        use crate::output_guard::OutputGuard;
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(SilentMidi))));
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.set_console_active(true);
        instrument.console_go(ConsoleScreen::MidiOut, 0);
        instrument.console_input(ConsoleKey::Right);
        let pending = instrument.console.pending;
        assert_ne!(pending, Some(instrument.output_mapping(BowModeView::Pad)));
        let before = instrument.console_view();
        instrument.toggle_console();
        assert!(!instrument.console_active());
        instrument.console_input(ConsoleKey::Back);
        instrument.toggle_console();
        assert_eq!(instrument.console_view(), before);
        assert_eq!(instrument.console.pending, pending);
        instrument.console_input(ConsoleKey::Enter);
        assert_eq!(instrument.output_mapping(BowModeView::Pad), pending.unwrap());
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
    fn selector_altgr_toggles_only_originating_player_once() {
        let mut instrument = Instrument::new(Box::new(SilentMidi));
        instrument.primary_keyboard.raw_device_name = Some("keyboard".into());
        instrument.secondary_keyboard.raw_device_name = Some("keyboard2".into());
        use crate::KeyPressState::{Down, Up};
        instrument.process_key_event("keyboard2", 0xA3, Down);
        instrument.process_key_event("keyboard2", 0xA5, Down);
        instrument.process_key_event("keyboard2", 0xA5, Down);
        assert_eq!(instrument.multitouch_enabled(), [true, false]);
        assert_eq!(instrument.console_view().preview.title, "KB2 MULTITOUCH");
        instrument.process_key_event("keyboard2", 0xA5, Up);
        instrument.process_key_event("keyboard2", 0xA3, Up);
        instrument.process_key_event("keyboard", 0xA3, Down);
        instrument.process_key_event("keyboard", 0xA5, Down);
        instrument.process_key_event("keyboard", 0xA5, Up);
        instrument.process_key_event("keyboard", 0xA3, Up);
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
        instrument.process_key_event("keyboard", 0xA3, Down);
        instrument.process_key_event("keyboard", 0xA5, Down);
        instrument.process_key_event("keyboard", 0xA5, Up);
        instrument.process_key_event("keyboard", 0xA3, Up);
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
    fn touchpad_multitouch_rows_use_the_shared_picker_validate_and_keep_modes_independent() {
        use crate::output_guard::OutputGuard;
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(SilentMidi))));
        let mode = BowModeView::Bow;
        instrument.set_bow_mode(mode);
        instrument.toggle_console();
        instrument.console_input(ConsoleKey::Digit(4));
        let view = instrument.console_view();
        assert_eq!(view.entries[5].label, "Multitouch distance");
        assert_eq!(view.entries[6].label, "Multitouch area");
        instrument.console_input(ConsoleKey::Digit(6));
        instrument.console_input(ConsoleKey::Right);
        instrument.console_input(ConsoleKey::Enter);
        assert_eq!(instrument.output_mapping(mode).multitouch_distance, OutputDestination::PitchBend);
        assert!(instrument.take_console_events().contains(&ConsoleEvent::OutputMappingChanged));
        instrument.console_input(ConsoleKey::Digit(7));
        instrument.console_input(ConsoleKey::Right);
        instrument.console_input(ConsoleKey::Enter);
        assert!(instrument.console_view().message.unwrap().contains("Multitouch area"));
        instrument.console_input(ConsoleKey::Right);
        instrument.console_input(ConsoleKey::Enter);
        assert_eq!(instrument.output_mapping(mode).multitouch_area, OutputDestination::ChannelPressure);
        let preview = instrument.console_view().preview;
        assert_eq!(preview.entries.len(), OUTPUT_CHOICES);
        assert_eq!(preview.entries[preview.selected], OutputDestination::ChannelPressure.label());
        instrument.set_bow_mode(BowModeView::Pad);
        assert_eq!(instrument.output_mapping(BowModeView::Pad), OutputMapping::default());
        assert_eq!(instrument.output_mapping(mode).multitouch_distance, OutputDestination::PitchBend);
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.toggle_console();
        instrument.toggle_console();
        instrument.console_input(ConsoleKey::Back);
        instrument.console_input(ConsoleKey::Digit(4));
        instrument.console_input(ConsoleKey::Digit(8));
        assert!(instrument.console_view().entries.iter().all(|entry| !entry.label.starts_with("Multitouch")));
        assert!(instrument.configure_output_mapping(BowModeView::Pad, OutputMapping {
            multitouch_area: OutputDestination::Cc(74), ..Default::default()
        }).unwrap_err().contains("touchpad"));
    }

    #[test]
    fn multitouch_release_editor_applies_actions_and_defaults_independently() {
        use crate::output_guard::OutputGuard;
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(SilentMidi))));
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.toggle_console();
        instrument.console_input(ConsoleKey::Digit(4));
        assert!(instrument.console_view().entries.len() <= 10);
        instrument.console_input(ConsoleKey::Digit(9));
        assert_eq!(instrument.console.screen, ConsoleScreen::MultitouchRelease);
        assert!(instrument.console_view().entries.len() <= 10);
        instrument.console_input(ConsoleKey::Digit(3));
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.console_view().preview.entries, ["Hold last value", "Send default"]);
        assert_eq!(instrument.console_view().preview.selected, 1);
        instrument.console_input(ConsoleKey::Enter);
        instrument.console_input(ConsoleKey::Digit(4));
        instrument.console_input(ConsoleKey::Plus);
        instrument.console_input(ConsoleKey::Enter);
        let mapping = instrument.output_mapping(BowModeView::Pad);
        assert!(mapping.area_release.send_default);
        assert_eq!(mapping.area_release.default_value, 10);
        assert_eq!(mapping.distance_release, Default::default());
        instrument.console_input(ConsoleKey::Digit(1));
        instrument.console_input(ConsoleKey::Right);
        instrument.console_input(ConsoleKey::Enter);
        instrument.console_input(ConsoleKey::Digit(2));
        instrument.console_input(ConsoleKey::Right);
        instrument.console_input(ConsoleKey::Digit(5));
        let mapping = instrument.output_mapping(BowModeView::Pad);
        assert!(mapping.distance_release.send_default);
        assert_eq!(mapping.distance_release.default_value, 1);
        assert!(mapping.area_release.send_default);
        assert_eq!(mapping.area_release.default_value, 10);
        assert_eq!(instrument.source_output_mapping(BowModeView::Bow, ControlSource::Touchpad), OutputMapping::default());
        assert_eq!(instrument.source_output_mapping(BowModeView::Pad, ControlSource::Pmp), OutputMapping::default());
        instrument.console_input(ConsoleKey::Back);
        assert_eq!(instrument.console.screen, ConsoleScreen::MidiOut);
        assert_eq!(instrument.console_view().cursor, 8);
        instrument.console_input(ConsoleKey::Digit(8));
        assert_eq!(instrument.output_source(), ControlSource::Pmp);
        assert!(instrument.console_view().entries.iter().all(|entry| entry.label != "Multitouch release"));
    }

    #[test]
    fn multitouch_release_submenu_preserves_pending_output_edits_on_enter_and_back() {
        use crate::output_guard::OutputGuard;
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(SilentMidi))));
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.toggle_console();
        instrument.console_input(ConsoleKey::Digit(4));
        instrument.console_input(ConsoleKey::Right);
        let pending_expression = instrument.console.pending.unwrap().expression;
        instrument.console_input(ConsoleKey::Digit(9));
        assert_eq!(instrument.console.pending.unwrap().expression, pending_expression);
        instrument.console_input(ConsoleKey::Digit(4));
        instrument.console_input(ConsoleKey::Plus);
        instrument.console_input(ConsoleKey::Back);
        let pending = instrument.console.pending.unwrap();
        assert_eq!(pending.expression, pending_expression);
        assert_eq!(pending.area_release.default_value, 10);
        assert_eq!(instrument.output_mapping(BowModeView::Pad).area_release.default_value, 0);
        instrument.console_input(ConsoleKey::Digit(4));
        assert_eq!(instrument.output_mapping(BowModeView::Pad), pending);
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
