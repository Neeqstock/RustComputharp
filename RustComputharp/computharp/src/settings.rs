use computharp_core::pfp::{AxisInversion, PfpConfig, TouchpadSettings};
use computharp_core::view_model::BowModeView;
use computharp_core::midi::{NumpadRoute, OutputMapping};
use computharp_core::numpad::{NumpadCard, NumpadConfig, NumpadDeck, PadAppearance, NUMPAD_KEYS, validate_deck_routing};
use computharp_core::view_model::{GuitarVoicing, KeyboardDisplay, KeyboardLegends, KeyboardProfile, KeyColorScheme, KeyLabels};
use computharp_core::output_guard::{DEFAULT_EXPRESSION_HZ, validate_rate};
use computharp_core::music::{AbsNotes, ScaleCodes};
use computharp_core::layout::{validate_rules, validate_row_offsets, ROW_COUNT};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub(crate) const MAPPING_KEYS: [&str; 4] = ["pfp_bow", "pfp_pad", "pfp_guitar", "pfp_pad_hold"];
pub(crate) const OUTPUT_KEYS: [&str; 8] = [
    "output_pfp_bow", "output_pfp_pad", "output_pfp_guitar",
    "output_touchpad_bow", "output_touchpad_pad", "output_touchpad_guitar",
    "output_pfp_pad_hold", "output_touchpad_pad_hold",
];

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(tag = "kind", content = "name", rename_all = "snake_case")]
pub enum MidiInputSetting {
    #[default]
    Keep,
    Disconnected,
    Virtual,
    Port(String),
}
const INVERSION_KEYS: [&str; 4] = [
    "touchpad_invert_x", "touchpad_invert_y", "pmp_invert_x", "pmp_invert_y",
];

#[derive(Debug, Clone)]
pub struct Settings {
    pub window: WindowSettings,
    pub touchpad: TouchpadSettings,
    pub multitouch_enabled: [bool; 2],
    pub expression_hz: u16,
    pub pfp_mappings: [PfpConfig; 4],
    pub output_mappings: [OutputMapping; 8],
    pub axis_inversions: [AxisInversion; 2],
    pub guitar_voicing: GuitarVoicing,
    pub x_output: bool,
    pub keyboard_display: KeyboardDisplay,
    pub scale_root: Option<AbsNotes>,
    pub scale_mode: ScaleCodes,
    pub h_rule: i32,
    pub v_rule: i32,
    pub row_offsets: [i32; ROW_COUNT],
    pub saved_layouts: Vec<SavedLayoutSetting>,
    pub primary_keyboard_device: Option<String>,
    pub secondary_keyboard_device: Option<String>,
    pub multiplayer_enabled: bool,
    pub player_modes: [BowModeView; 2],
    pub player_channels: [u8; 2],
    pub numpads: [NumpadConfig; 2],
    pub numpad_appearance: [[PadAppearanceSetting; NUMPAD_KEYS]; 2],
    pub numpad_deck: Option<NumpadDeck>,
    pub numpad_routes: [NumpadRouteSetting; 2],
    pub solo_mode: BowModeView,
    pub keyboard_octaves: [i32; 2],
    pub keyboard_transposes: [i32; 2],
    pub midi_input: MidiInputSetting,
    pub midi_outputs: Option<MidiOutputs>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedLayoutSetting {
    pub name: String,
    pub h_rule: i32,
    pub v_rule: i32,
}

impl From<computharp_core::layout::SavedLayout> for SavedLayoutSetting {
    fn from(layout: computharp_core::layout::SavedLayout) -> Self {
        Self { name: layout.name, h_rule: layout.h_rule, v_rule: layout.v_rule }
    }
}

impl From<SavedLayoutSetting> for computharp_core::layout::SavedLayout {
    fn from(layout: SavedLayoutSetting) -> Self {
        Self { name: layout.name, h_rule: layout.h_rule, v_rule: layout.v_rule }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WindowSettings {
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    pub minimized: bool,
    pub decorations: bool,
    #[serde(default)]
    pub fullscreen: bool,
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self { width: 1500, height: 725, maximized: false, minimized: false, decorations: true, fullscreen: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MidiOutputs {
    pub shared: Option<String>,
    pub players: Option<[String; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub struct NumpadRouteSetting {
    pub channel: Option<u8>,
    pub destination: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub struct PadAppearanceSetting {
    pub name: String,
    pub color: Option<[u8; 3]>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct DeckSetting {
    cards: Vec<CardSetting>,
    selected: [u64; 2],
    fixed: [String; 2],
    #[serde(deserialize_with = "deserialize_appearance")]
    fixed_appearance: [[PadAppearanceSetting; NUMPAD_KEYS]; 2],
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CardSetting {
    id: u64,
    name: String,
    player: usize,
    config: String,
    #[serde(deserialize_with = "deserialize_appearance_row")]
    appearance: [PadAppearanceSetting; NUMPAD_KEYS],
}

impl From<&NumpadDeck> for DeckSetting {
    fn from(deck: &NumpadDeck) -> Self {
        Self {
            cards: deck.cards.iter().map(|card| CardSetting {
                id: card.id, name: card.name.clone(), player: card.player,
                config: card.config.to_string(),
                appearance: card.appearance.clone().map(Into::into),
            }).collect(),
            selected: deck.selected,
            fixed: deck.fixed.map(|config| config.to_string()),
            fixed_appearance: deck.fixed_appearance.clone().map(|pads| pads.map(Into::into)),
        }
    }
}

impl TryFrom<DeckSetting> for NumpadDeck {
    type Error = String;
    fn try_from(value: DeckSetting) -> Result<Self, String> {
        let deck = Self {
            cards: value.cards.into_iter().map(|card| Ok(NumpadCard {
                id: card.id, name: card.name, player: card.player, config: card.config.parse()?,
                appearance: card.appearance.map(Into::into),
            })).collect::<Result<_, String>>()?,
            selected: value.selected,
            fixed: [value.fixed[0].parse()?, value.fixed[1].parse()?],
            fixed_appearance: value.fixed_appearance.map(|pads| pads.map(Into::into)),
        };
        deck.validate()?;
        Ok(deck)
    }
}

pub(crate) fn deserialize_appearance<'de, D: serde::Deserializer<'de>>(deserializer: D)
    -> Result<[[PadAppearanceSetting; NUMPAD_KEYS]; 2], D::Error>
{
    use serde::Deserialize;
    let rows = <Vec<Vec<PadAppearanceSetting>>>::deserialize(deserializer)?;
    appearance_from_rows(rows).map_err(serde::de::Error::custom)
}

fn appearance_from_rows(rows: Vec<Vec<PadAppearanceSetting>>)
    -> Result<[[PadAppearanceSetting; NUMPAD_KEYS]; 2], String>
{
    if rows.len() != 2 {
        return Err("expected two keypad appearance arrays".into());
    }
    let mut result: [[PadAppearanceSetting; NUMPAD_KEYS]; 2] = Default::default();
    for (target, row) in result.iter_mut().zip(rows) {
        *target = appearance_from_row(row)?;
    }
    Ok(result)
}

fn deserialize_appearance_row<'de, D: serde::Deserializer<'de>>(deserializer: D)
    -> Result<[PadAppearanceSetting; NUMPAD_KEYS], D::Error>
{
    use serde::Deserialize;
    appearance_from_row(Vec::deserialize(deserializer)?).map_err(serde::de::Error::custom)
}

fn appearance_from_row(row: Vec<PadAppearanceSetting>) -> Result<[PadAppearanceSetting; NUMPAD_KEYS], String> {
    if ![12, 17, NUMPAD_KEYS].contains(&row.len()) {
        return Err("expected a keypad appearance array of 12, 17 or 19 keys".into());
    }
    let mut result: [PadAppearanceSetting; NUMPAD_KEYS] = Default::default();
    for (pad, value) in result.iter_mut().zip(row) { *pad = value; }
    Ok(result)
}
impl Settings {
    pub(crate) fn deck(&self) -> NumpadDeck {
        self.numpad_deck.clone().unwrap_or_else(|| NumpadDeck::from_legacy(
            self.numpads, self.numpad_appearance.clone().map(|row| row.map(Into::into))))
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn migrate_linux_outputs(&mut self) -> bool {
        let mut removed = false;
        for route in &mut self.numpad_routes {
            if route.destination.as_deref().is_some_and(|name| name != computharp_core::midi::NUMPAD_LINUX_OUTPUT) {
                route.destination = None;
                removed = true;
            }
        }
        if let Some(outputs) = &mut self.midi_outputs {
            removed |= outputs.players.take().is_some();
        }
        removed
    }
}

impl From<PadAppearance> for PadAppearanceSetting {
    fn from(value: PadAppearance) -> Self { Self { name: value.name, color: value.color } }
}

impl From<PadAppearanceSetting> for PadAppearance {
    fn from(value: PadAppearanceSetting) -> Self { Self { name: value.name, color: value.color } }
}

impl From<NumpadRoute> for NumpadRouteSetting {
    fn from(route: NumpadRoute) -> Self {
        Self { channel: route.channel, destination: route.destination }
    }
}

impl From<NumpadRouteSetting> for NumpadRoute {
    fn from(route: NumpadRouteSetting) -> Self {
        Self { channel: route.channel, destination: route.destination }
    }
}

impl From<computharp_core::midi::MidiOutputSelections> for MidiOutputs {
    fn from(value: computharp_core::midi::MidiOutputSelections) -> Self {
        Self { shared: value.shared, players: value.players }
    }
}

impl From<MidiOutputs> for computharp_core::midi::MidiOutputSelections {
    fn from(value: MidiOutputs) -> Self {
        Self { shared: value.shared, players: value.players }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            window: WindowSettings::default(),
            touchpad: TouchpadSettings::default(),
            multitouch_enabled: [true; 2],
            expression_hz: DEFAULT_EXPRESSION_HZ,
            pfp_mappings: [PfpConfig::default(); 4],
            output_mappings: [OutputMapping::default(); 8],
            axis_inversions: [AxisInversion::default(); 2],
            guitar_voicing: GuitarVoicing::default(),
            x_output: true,
            keyboard_display: KeyboardDisplay::default(),
            scale_root: None,
            scale_mode: ScaleCodes::Maj,
            h_rule: 1,
            v_rule: 3,
            row_offsets: [0; ROW_COUNT],
            saved_layouts: Vec::new(),
            primary_keyboard_device: None,
            secondary_keyboard_device: None,
            multiplayer_enabled: false,
            player_modes: [BowModeView::Off; 2],
            player_channels: [1, 2],
            numpads: [NumpadConfig::default(); 2],
            numpad_appearance: Default::default(),
            numpad_deck: None,
            numpad_routes: Default::default(),
            solo_mode: BowModeView::Off,
            keyboard_octaves: [0; 2],
            keyboard_transposes: [0; 2],
            midi_input: MidiInputSetting::Keep,
            midi_outputs: None,
        }
    }
}

pub fn path() -> Result<PathBuf, String> {
    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty())
        .map(PathBuf::from).filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").filter(|value| !value.is_empty())
            .map(|home| PathBuf::from(home).join(".config")));
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").filter(|value| !value.is_empty()).map(PathBuf::from);
    base.map(|path| path.join("computharp").join("touchpad.conf"))
        .ok_or_else(|| "Cannot locate the user configuration directory for Computharp settings".into())
}

pub fn load(path: &Path) -> Result<Option<Settings>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not read {}: {error}", path.display())),
    };
    let parse = || -> Result<Settings, String> {
        let mut sensitivity = None;
        let mut smoothing_ms = None;
        let mut border_deadzone_percent = None;
        let mut multitouch_guard_ms = None;
        let mut multitouch_enabled = [None; 2];
        let mut expression_hz = None;
        let mut mappings = [None; 4];
        let mut output_mappings = [None; 8];
        let mut axis_inversions = [AxisInversion::default(); 2];
        let mut inversion_seen = [false; 4];
        let mut guitar_voicing = None;
        let mut x_output = None;
        let mut note_labels = None;
        let mut labels = None;
        let mut centered = None;
        let mut color_saturation = None;
        let mut color_scheme = None;
        let mut keyboard_profile = None;
        let mut keyboard_legends = None;
        let mut transparency = [None; 4];
        let mut transparency_enabled = None;
        let mut wood_border = None;
        let mut window = None;
        let mut scale_root = None;
        let mut scale_mode = None;
        let mut h_rule = None;
        let mut v_rule = None;
        let mut row_offsets = None;
        let mut saved_layouts = None;
        let mut primary_keyboard_device = None;
        let mut secondary_keyboard_device = None;
        let mut primary_keyboard_device_seen = false;
        let mut secondary_keyboard_device_seen = false;
        let mut multiplayer_enabled = None;
        let mut player_modes = [None; 2];
        let mut player_channels = [None; 2];
        let mut numpads = [None; 2];
        let mut numpad_routes = None;
        let mut numpad_appearance = None;
        let mut numpad_deck = None;
        let mut solo_mode = None;
        let mut octaves = [None; 2];
        let mut transposes = [None; 2];
        let mut midi_input = None;
        let mut midi_outputs = None;
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let (key, value) = line.split_once('=').ok_or("Expected key=value")?;
            match key.trim() {
                "window" if window.is_none() => {
                    window = Some(serde_json::from_str::<WindowSettings>(value.trim())
                        .map_err(|error| format!("Invalid window settings: {error}"))?);
                }
                "sensitivity" if sensitivity.is_none() => {
                    sensitivity = Some(value.trim().parse().map_err(|_| "Invalid sensitivity")?);
                }
                "smoothing_ms" if smoothing_ms.is_none() => {
                    smoothing_ms = Some(value.trim().parse().map_err(|_| "Invalid smoothing")?);
                }
                "border_deadzone_percent" if border_deadzone_percent.is_none() => {
                    border_deadzone_percent = Some(value.trim().parse().map_err(|_| "Invalid border deadzone")?);
                }
                "multitouch_guard_ms" if multitouch_guard_ms.is_none() => {
                    multitouch_guard_ms = Some(value.trim().parse().map_err(|_| "Invalid multitouch guard")?);
                }
                "multitouch_player1" | "multitouch_player2" => {
                    let index = usize::from(key.trim() == "multitouch_player2");
                    if multitouch_enabled[index].is_some() {
                        return Err(format!("Duplicate setting: {}", key.trim()));
                    }
                    multitouch_enabled[index] = Some(value.trim().parse::<bool>()
                        .map_err(|_| "Invalid multitouch selection")?);
                }
                "expression_hz" if expression_hz.is_none() => {
                    expression_hz = Some(value.trim().parse().map_err(|_| "Invalid expression rate")?);
                }
                "guitar_voicing" if guitar_voicing.is_none() => {
                    guitar_voicing = Some(match value.trim() {
                        "polyphonic" => GuitarVoicing::FullPolyphony,
                        "per_row" => GuitarVoicing::RowMonophony,
                        value => return Err(format!("Invalid guitar voicing: {value}")),
                    });
                }
                "x_output" if x_output.is_none() => {
                    x_output = Some(value.trim().parse::<bool>().map_err(|_| "Invalid X output")?);
                }
                "keyboard_note_labels" if note_labels.is_none() => {
                    note_labels = Some(value.trim().parse::<bool>().map_err(|_| "Invalid keyboard note labels")?);
                }
                "keyboard_labels" if labels.is_none() => {
                    labels = Some(KeyLabels::from_key(value.trim()).ok_or("Invalid keyboard labels")?);
                }
                "keyboard_centered" if centered.is_none() => {
                    centered = Some(value.trim().parse::<bool>().map_err(|_| "Invalid keyboard alignment")?);
                }
                "keyboard_color_saturation" if color_saturation.is_none() => {
                    let saturation = value.trim().parse::<u8>().map_err(|_| "Invalid keyboard color saturation")?;
                    if saturation > 100 {
                        return Err("Invalid keyboard color saturation".into());
                    }
                    color_saturation = Some(saturation);
                }
                "keyboard_profile" if keyboard_profile.is_none() => {
                    keyboard_profile = Some(KeyboardProfile::from_key(value.trim())
                        .ok_or("Invalid keyboard profile")?);
                }
                "keyboard_color_scheme" if color_scheme.is_none() => {
                    color_scheme = Some(KeyColorScheme::from_key(value.trim()).ok_or("Invalid keyboard color scheme")?);
                }
                "keyboard_legends" if keyboard_legends.is_none() => {
                    keyboard_legends = Some(KeyboardLegends::from_key(value.trim())
                        .ok_or("Invalid keyboard legends")?);
                }
                "background_transparency" | "screen_transparency" | "key_transparency" | "colored_key_transparency" => {
                    let index = match key.trim() {
                        "background_transparency" => 0,
                        "screen_transparency" => 1,
                        "key_transparency" => 2,
                        _ => 3,
                    };
                    if transparency[index].is_some() { return Err(format!("Duplicate setting: {key}")); }
                    let value = value.trim().parse::<u8>().map_err(|_| format!("Invalid {key}"))?;
                    if value > 100 { return Err(format!("Invalid {key}")); }
                    transparency[index] = Some(value);
                }
                "transparency_enabled" if transparency_enabled.is_none() => {
                    transparency_enabled = Some(value.trim().parse::<bool>().map_err(|_| "Invalid transparency switch")?);
                }
                "wood_border" if wood_border.is_none() => {
                    wood_border = Some(value.trim().parse::<bool>().map_err(|_| "Invalid wood border")?);
                }
                "scale_root" if scale_root.is_none() => {
                    let value = value.trim();
                    scale_root = Some(if value == "off" {
                        None
                    } else {
                        let index = value.parse::<u8>().map_err(|_| "Invalid scale root")?;
                        if index >= AbsNotes::COUNT as u8 {
                            return Err("Invalid scale root".into());
                        }
                        Some(AbsNotes::from_index(index))
                    });
                }
                "scale_mode" if scale_mode.is_none() => {
                    scale_mode = Some(ScaleCodes::from_key(value.trim()).ok_or("Invalid scale mode")?);
                }
                "h_rule" if h_rule.is_none() => {
                    h_rule = Some(value.trim().parse().map_err(|_| "Invalid H rule")?);
                }
                "v_rule" if v_rule.is_none() => {
                    v_rule = Some(value.trim().parse().map_err(|_| "Invalid V rule")?);
                }
                "row_offsets" if row_offsets.is_none() => {
                    row_offsets = Some(serde_json::from_str::<[i32; ROW_COUNT]>(value.trim())
                        .map_err(|error| format!("Invalid row offsets: {error}"))?);
                }
                "saved_layouts" if saved_layouts.is_none() => {
                    saved_layouts = Some(serde_json::from_str::<Vec<SavedLayoutSetting>>(value.trim())
                        .map_err(|error| format!("Invalid saved layouts: {error}"))?);
                }
                "keyboard_primary_device" if !primary_keyboard_device_seen => {
                    primary_keyboard_device_seen = true;
                    primary_keyboard_device = (!value.trim().is_empty()).then(|| value.trim().to_string());
                }
                "keyboard_secondary_device" if !secondary_keyboard_device_seen => {
                    secondary_keyboard_device_seen = true;
                    secondary_keyboard_device = (!value.trim().is_empty()).then(|| value.trim().to_string());
                }
                "multiplayer_enabled" if multiplayer_enabled.is_none() => {
                    multiplayer_enabled = Some(value.trim().parse::<bool>()
                        .map_err(|_| "Invalid multiplayer setting")?);
                }
                "player1_mode" | "player2_mode" => {
                    let index = usize::from(key == "player2_mode");
                    if player_modes[index].is_some() { return Err(format!("Duplicate setting: {key}")); }
                    player_modes[index] = Some(BowModeView::from_key(value.trim())
                        .ok_or_else(|| format!("Invalid play mode: {key}"))?);
                }
                "player1_channel" | "player2_channel" => {
                    let index = usize::from(key == "player2_channel");
                    if player_channels[index].is_some() { return Err(format!("Duplicate setting: {key}")); }
                    player_channels[index] = Some(value.trim().parse::<u8>()
                        .map_err(|_| format!("Invalid MIDI channel: {key}"))?);
                }
                "numpad1" | "numpad2" => {
                    let index = usize::from(key == "numpad2");
                    if numpads[index].is_some() { return Err(format!("Duplicate setting: {key}")); }
                    numpads[index] = Some(value.trim().parse::<NumpadConfig>()?);
                }
                "numpad_routes" if numpad_routes.is_none() => {
                    numpad_routes = Some(serde_json::from_str::<[NumpadRouteSetting; 2]>(value.trim())
                        .map_err(|error| format!("Invalid numpad routes: {error}"))?);
                }
                "numpad_appearance" if numpad_appearance.is_none() => {
                    let rows = serde_json::from_str(value.trim())
                        .map_err(|error| format!("Invalid numpad appearance: {error}"))?;
                    numpad_appearance = Some(appearance_from_rows(rows)?);
                }
                "numpad_deck" if numpad_deck.is_none() => {
                    let deck: DeckSetting = serde_json::from_str(value.trim())
                        .map_err(|error| format!("Invalid keypad deck: {error}"))?;
                    numpad_deck = Some(deck.try_into()?);
                }
                "solo_mode" if solo_mode.is_none() => {
                    solo_mode = Some(BowModeView::from_key(value.trim()).ok_or("Invalid solo mode")?);
                }
                "midi_input" if midi_input.is_none() => {
                    midi_input = Some(serde_json::from_str::<MidiInputSetting>(value.trim())
                        .map_err(|error| format!("Invalid MIDI input: {error}"))?);
                }
                "midi_outputs" if midi_outputs.is_none() => {
                    midi_outputs = Some(serde_json::from_str::<Option<MidiOutputs>>(value.trim())
                        .map_err(|error| format!("Invalid MIDI outputs: {error}"))?);
                }
                "keyboard1_octave" | "keyboard2_octave" | "keyboard1_transpose" | "keyboard2_transpose" => {
                    let index = usize::from(key.starts_with("keyboard2"));
                    let values = if key.ends_with("octave") { &mut octaves } else { &mut transposes };
                    if values[index].is_some() { return Err(format!("Duplicate setting: {key}")); }
                    values[index] = Some(value.trim().parse::<i32>().map_err(|_| format!("Invalid {key}"))?);
                }
                key => {
                    if let Some(slot) = INVERSION_KEYS.iter().position(|name| *name == key) {
                        if inversion_seen[slot] { return Err(format!("Duplicate setting: {key}")); }
                        inversion_seen[slot] = true;
                        let enabled = value.trim().parse::<bool>()
                            .map_err(|_| format!("Invalid axis inversion: {key}"))?;
                        let inversion = &mut axis_inversions[slot / 2];
                        if slot % 2 == 0 { inversion.invert_x = enabled; }
                        else { inversion.invert_y = enabled; }
                        continue;
                    }
                    if let Some(slot) = OUTPUT_KEYS.iter().position(|name| *name == key) {
                        if output_mappings[slot].is_some() {
                            return Err(format!("Duplicate setting: {key}"));
                        }
                        let fields = value.split(',').map(str::trim).collect::<Vec<_>>();
                        let (expression, modulation, distance, area, distance_release, area_release) = match fields.as_slice() {
                            [expression, modulation] => (*expression, *modulation, "off", "off", "hold:0", "hold:0"),
                            [expression, modulation, distance] => (*expression, *modulation, *distance, "off", "hold:0", "hold:0"),
                            [expression, modulation, distance, area] => (*expression, *modulation, *distance, *area, "hold:0", "hold:0"),
                            [expression, modulation, distance, area, dr, ar] => (*expression, *modulation, *distance, *area, *dr, *ar),
                            _ => return Err(format!("{key} must contain expression,modulation[,multitouch_distance,multitouch_area[,distance_release,area_release]]")),
                        };
                        let mapping = OutputMapping {
                            expression: expression.parse()?,
                            modulation: modulation.parse()?,
                            multitouch_distance: distance.parse()?,
                            multitouch_area: area.parse()?,
                            distance_release: distance_release.parse()?,
                            area_release: area_release.parse()?,
                        };
                        mapping.validate_for_source(BowModeView::MAPPING_SLOTS[slot].1)?;
                        output_mappings[slot] = Some(mapping);
                        continue;
                    }
                    let slot = MAPPING_KEYS.iter().position(|name| *name == key)
                        .ok_or_else(|| format!("Unknown or duplicate setting: {key}"))?;
                    if mappings[slot].is_some() {
                        return Err(format!("Duplicate setting: {key}"));
                    }
                    let values = value.trim().split(',').map(str::trim).collect::<Vec<_>>();
                    let [channel, x_cc, y_cc] = values.as_slice() else {
                        return Err(format!("{key} must contain channel,X CC,Y CC"));
                    };
                    let parse = |value: &str| value.parse::<u8>()
                        .map_err(|_| format!("Invalid MIDI mapping in {key}"));
                    let config = PfpConfig {
                        channel: parse(channel)?, x_cc: parse(x_cc)?, y_cc: parse(y_cc)?,
                    };
                    config.validate()?;
                    mappings[slot] = Some(config);
                }
            }
        }
        let settings = TouchpadSettings {
            sensitivity: sensitivity.ok_or("Missing sensitivity")?,
            smoothing_ms: smoothing_ms.ok_or("Missing smoothing_ms")?,
            border_deadzone_percent: border_deadzone_percent.unwrap_or_default(),
            multitouch_guard_ms: multitouch_guard_ms.unwrap_or(TouchpadSettings::default().multitouch_guard_ms),
        };
        settings.validate()?;
        if primary_keyboard_device.is_some() && primary_keyboard_device == secondary_keyboard_device {
            return Err("Primary and secondary keyboards cannot use the same device".into());
        }
        let hz = expression_hz.unwrap_or(DEFAULT_EXPRESSION_HZ);
        validate_rate(hz)?;
        let (h_rule, v_rule) = (h_rule.unwrap_or(1), v_rule.unwrap_or(3));
        validate_rules(h_rule, v_rule)?;
        let row_offsets = row_offsets.unwrap_or([0; ROW_COUNT]);
        validate_row_offsets(row_offsets)?;
        let channels = [player_channels[0].unwrap_or(1), player_channels[1].unwrap_or(2)];
        if channels.iter().any(|channel| !(1..=16).contains(channel)) || channels[0] == channels[1] {
            return Err("Multiplayer requires two distinct MIDI channels in 1..=16".into());
        }
        let numpads = numpads.map(|config| config.unwrap_or_default());
        output_mappings[6] = output_mappings[6].or(output_mappings[1]);
        output_mappings[7] = output_mappings[7].or(output_mappings[4]);
        mappings[3] = mappings[3].or(mappings[1]);
        let output_mappings = output_mappings.map(|mapping| mapping.unwrap_or_default());
        let result = Settings {
            window: window.unwrap_or_default(),
            touchpad: settings, expression_hz: hz,
            multitouch_enabled: multitouch_enabled.map(|enabled| enabled.unwrap_or(true)),
            pfp_mappings: mappings.map(|mapping| mapping.unwrap_or_default()),
            output_mappings,
            axis_inversions,
            guitar_voicing: guitar_voicing.unwrap_or_default(),
            x_output: x_output.unwrap_or(true),
            keyboard_display: KeyboardDisplay {
                labels: labels.unwrap_or_else(|| KeyLabels::from_legacy(note_labels.unwrap_or_default())),
                centered: centered.unwrap_or_default(),
                color_saturation: color_saturation.unwrap_or(KeyboardDisplay::default().color_saturation),
                color_scheme: color_scheme.unwrap_or_default(),
                profile: keyboard_profile.unwrap_or_default(),
                legends: keyboard_legends.unwrap_or_default(),
                background_transparency: transparency[0].unwrap_or_default(),
                screen_transparency: transparency[1].unwrap_or_default(),
                key_transparency: transparency[2].unwrap_or_default(),
                colored_key_transparency: transparency[3].unwrap_or(transparency[2].unwrap_or_default()),
                transparency_enabled: transparency_enabled.unwrap_or(true),
                wood_border: wood_border.unwrap_or_default(),
            },
            scale_root: scale_root.unwrap_or(None),
            scale_mode: scale_mode.unwrap_or(ScaleCodes::Maj),
            h_rule,
            v_rule,
            row_offsets,
            saved_layouts: saved_layouts.unwrap_or_default(),
            primary_keyboard_device,
            secondary_keyboard_device,
            multiplayer_enabled: multiplayer_enabled.unwrap_or(false),
            player_modes: player_modes.map(|mode| mode.unwrap_or(BowModeView::Off)),
            player_channels: channels,
            numpads,
            numpad_appearance: numpad_appearance.unwrap_or_default(),
            numpad_deck,
            numpad_routes: numpad_routes.unwrap_or_default(),
            solo_mode: solo_mode.unwrap_or(BowModeView::Off),
            keyboard_octaves: octaves.map(|value| value.unwrap_or(0)),
            keyboard_transposes: transposes.map(|value| value.unwrap_or(0)),
            midi_input: midi_input.unwrap_or_default(),
            midi_outputs: midi_outputs.unwrap_or(None),
        };
        validate(&result)?;
        Ok(result)
    };
    parse().map(Some).map_err(|error| format!("Invalid settings in {}: {error}", path.display()))
}

pub(crate) fn validate(settings: &Settings) -> Result<(), String> {
    if !(1..=65535).contains(&settings.window.width) || !(1..=65535).contains(&settings.window.height) {
        return Err("Window width and height must be between 1 and 65535".into());
    }
    for pad in settings.numpad_appearance.iter().flatten() {
        PadAppearance::from(pad.clone()).validate()?;
    }
    settings.touchpad.validate()?;
    validate_rate(settings.expression_hz)?;
    validate_rules(settings.h_rule, settings.v_rule)?;
    validate_row_offsets(settings.row_offsets)?;
    computharp_core::layout::validate_saved_layouts(
        &settings.saved_layouts.iter().cloned().map(Into::into).collect::<Vec<_>>())?;
    validate_deck_routing(&settings.deck(), settings.output_mappings, settings.multiplayer_enabled || cfg!(target_os = "linux"),
        if settings.multiplayer_enabled { settings.player_channels } else { [1, 1] }, &settings.numpad_routes.clone().map(Into::into))?;
    for route in &settings.numpad_routes {
        if route.channel.is_some_and(|channel| !(1..=16).contains(&channel)) {
            return Err("Numpad MIDI channel must be between 1 and 16".into());
        }
        if route.destination.as_ref().is_some_and(|name| name.is_empty()) {
            return Err("Numpad MIDI destination cannot be empty".into());
        }
    }
    if settings.player_channels.iter().any(|channel| !(1..=16).contains(channel))
        || settings.player_channels[0] == settings.player_channels[1]
    {
        return Err("Multiplayer requires two distinct MIDI channels in 1..=16".into());
    }
    if settings.keyboard_display.color_saturation > 100 {
        return Err("Keyboard color saturation must be between 0 and 100".into());
    }
    if [settings.keyboard_display.background_transparency, settings.keyboard_display.screen_transparency,
        settings.keyboard_display.key_transparency, settings.keyboard_display.colored_key_transparency]
        .iter().any(|value| *value > 100) {
        return Err("Transparency must be between 0 and 100".into());
    }
    if settings.scale_root == Some(AbsNotes::NaN) {
        return Err("Scale root must be a musical note".into());
    }
    if settings.primary_keyboard_device.is_some()
        && settings.primary_keyboard_device == settings.secondary_keyboard_device
    {
        return Err("Primary and secondary keyboards cannot use the same device".into());
    }
    for name in [settings.primary_keyboard_device.as_deref(), settings.secondary_keyboard_device.as_deref()]
        .into_iter().flatten()
    {
        if name.chars().any(|character| matches!(character, '\n' | '\r')) {
            return Err("Keyboard device identifiers cannot contain line breaks".into());
        }
    }
    for config in settings.pfp_mappings {
        config.validate()?;
    }
    for (mapping, (_, source)) in settings.output_mappings.into_iter()
        .zip(computharp_core::view_model::BowModeView::MAPPING_SLOTS)
    {
        mapping.validate_for_source(source)?;
    }
    for (octave, transpose) in settings.keyboard_octaves.into_iter().zip(settings.keyboard_transposes) {
        if !(-1_000_000..=1_000_000).contains(&octave) || !(-1_000_000..=1_000_000).contains(&transpose) {
            return Err("Keyboard octave or transpose is out of range".into());
        }
        if matches!(&settings.midi_input, MidiInputSetting::Port(name) if name.trim().is_empty()) {
            return Err("MIDI input port name cannot be empty".into());
        }
        if let Some(outputs) = &settings.midi_outputs {
            if outputs.shared.as_ref().is_some_and(|name| name.trim().is_empty())
                || outputs.players.as_ref().is_some_and(|players| {
                    players.iter().any(|name| name.trim().is_empty()) || players[0] == players[1]
                })
            {
                return Err("Invalid MIDI output names".into());
            }
        }
    }
    Ok(())
}

pub fn save(path: &Path, settings: Settings) -> Result<(), String> {
    validate(&settings)?;
    let parent = path.parent().ok_or("Settings path has no parent directory")?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let write = || -> io::Result<()> {
        std::fs::create_dir_all(parent)?;
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary)?;
        let result = (|| {
            writeln!(file, "window={}", serde_json::to_string(&settings.window).map_err(io::Error::other)?)?;
            writeln!(file, "sensitivity={}\nsmoothing_ms={}\nexpression_hz={}",
                settings.touchpad.sensitivity, settings.touchpad.smoothing_ms, settings.expression_hz)?;
            writeln!(file, "border_deadzone_percent={}", settings.touchpad.border_deadzone_percent)?;
            writeln!(file, "multitouch_guard_ms={}", settings.touchpad.multitouch_guard_ms)?;
            writeln!(file, "multitouch_player1={}\nmultitouch_player2={}",
                settings.multitouch_enabled[0], settings.multitouch_enabled[1])?;
            for (key, config) in MAPPING_KEYS.iter().zip(settings.pfp_mappings) {
                writeln!(file, "{key}={},{},{}", config.channel, config.x_cc, config.y_cc)?;
            }
            for (key, mapping) in OUTPUT_KEYS.iter().zip(settings.output_mappings) {
                writeln!(file, "{key}={},{},{},{},{},{}", mapping.expression, mapping.modulation,
                    mapping.multitouch_distance, mapping.multitouch_area, mapping.distance_release, mapping.area_release)?;
            }
            for (index, inversion) in settings.axis_inversions.iter().enumerate() {
                writeln!(file, "{}={}\n{}={}", INVERSION_KEYS[index * 2], inversion.invert_x,
                    INVERSION_KEYS[index * 2 + 1], inversion.invert_y)?;
            }
            writeln!(file, "guitar_voicing={}", match settings.guitar_voicing {
                GuitarVoicing::FullPolyphony => "polyphonic",
                GuitarVoicing::RowMonophony => "per_row",
            })?;
            writeln!(file, "x_output={}", settings.x_output)?;
            writeln!(file, "keyboard_note_labels={}\nkeyboard_centered={}\nkeyboard_color_saturation={}\nkeyboard_profile={}\nkeyboard_legends={}",
                settings.keyboard_display.labels == KeyLabels::Notes, settings.keyboard_display.centered,
                settings.keyboard_display.color_saturation, settings.keyboard_display.profile.key(),
                settings.keyboard_display.legends.key())?;
            writeln!(file, "keyboard_labels={}", settings.keyboard_display.labels.key())?;
            writeln!(file, "keyboard_color_scheme={}", settings.keyboard_display.color_scheme.key())?;
            writeln!(file, "background_transparency={}\nscreen_transparency={}\nkey_transparency={}\ncolored_key_transparency={}",
                settings.keyboard_display.background_transparency, settings.keyboard_display.screen_transparency,
                settings.keyboard_display.key_transparency, settings.keyboard_display.colored_key_transparency)?;
            writeln!(file, "transparency_enabled={}", settings.keyboard_display.transparency_enabled)?;
            writeln!(file, "wood_border={}", settings.keyboard_display.wood_border)?;
            writeln!(file, "scale_root={}\nscale_mode={}",
                settings.scale_root.map_or_else(|| "off".into(), |root| (root as u8).to_string()),
                settings.scale_mode.key())?;
            writeln!(file, "h_rule={}\nv_rule={}", settings.h_rule, settings.v_rule)?;
            writeln!(file, "row_offsets={}", serde_json::to_string(&settings.row_offsets)
                .map_err(io::Error::other)?)?;
            writeln!(file, "saved_layouts={}", serde_json::to_string(&settings.saved_layouts)
                .map_err(io::Error::other)?)?;
            writeln!(file, "keyboard_primary_device={}\nkeyboard_secondary_device={}",
                settings.primary_keyboard_device.as_deref().unwrap_or(""),
                settings.secondary_keyboard_device.as_deref().unwrap_or(""))?;
            writeln!(file, "multiplayer_enabled={}\nplayer1_mode={}\nplayer2_mode={}\nplayer1_channel={}\nplayer2_channel={}",
                settings.multiplayer_enabled, settings.player_modes[0].key(), settings.player_modes[1].key(),
                settings.player_channels[0], settings.player_channels[1])?;
            writeln!(file, "numpad1={}\nnumpad2={}", settings.numpads[0], settings.numpads[1])?;
            writeln!(file, "numpad_appearance={}", serde_json::to_string(&settings.numpad_appearance)
                .map_err(io::Error::other)?)?;
            writeln!(file, "numpad_deck={}", serde_json::to_string(&DeckSetting::from(&settings.deck()))
                .map_err(io::Error::other)?)?;
            writeln!(file, "numpad_routes={}", serde_json::to_string(&settings.numpad_routes)
                .map_err(io::Error::other)?)?;
            writeln!(file, "solo_mode={}\nkeyboard1_octave={}\nkeyboard2_octave={}\nkeyboard1_transpose={}\nkeyboard2_transpose={}",
                settings.solo_mode.key(), settings.keyboard_octaves[0], settings.keyboard_octaves[1],
                settings.keyboard_transposes[0], settings.keyboard_transposes[1])?;
            writeln!(file, "midi_input={}", serde_json::to_string(&settings.midi_input)
                .map_err(io::Error::other)?)?;
            writeln!(file, "midi_outputs={}", serde_json::to_string(&settings.midi_outputs)
                .map_err(io::Error::other)?)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&temporary, path)
        })();
        if result.is_err() {
            if let Err(error) = std::fs::remove_file(&temporary) {
                eprintln!("Could not clean up {}: {error}", temporary.display());
            }
        }
        result
    };
    write().map_err(|error| format!("Could not save {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use computharp_core::midi::OutputDestination;
    use computharp_core::numpad::{NumpadBinding, PadSources, ValueSource};

    #[test]
    fn legacy_window_settings_default_and_invalid_sizes_are_rejected() {
        let directory = std::env::temp_dir().join(format!("computharp-window-settings-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("settings.conf");
        let legacy = "sensitivity=1\nsmoothing_ms=80\n";
        std::fs::write(&path, legacy).unwrap();
        assert_eq!(load(&path).unwrap().unwrap().window, WindowSettings::default());
        std::fs::write(&path, format!("{legacy}window={{\"width\":1000,\"height\":600,\"maximized\":true,\"minimized\":false,\"decorations\":false}}\n")).unwrap();
        let old_window = load(&path).unwrap().unwrap().window;
        assert!(!old_window.fullscreen && old_window.maximized && !old_window.decorations);
        assert_eq!((old_window.width, old_window.height), (1000, 600));
        std::fs::write(&path, format!("{legacy}window={{\"width\":0,\"height\":725,\"maximized\":false,\"minimized\":false,\"decorations\":true}}\n")).unwrap();
        assert!(load(&path).unwrap_err().contains("Window width and height"));
        std::fs::write(&path, format!("{legacy}window=invalid\n")).unwrap();
        assert!(load(&path).unwrap_err().contains("Invalid window settings"));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn deck_round_trip_keeps_order_selection_and_fixed_appearance() {
        let mut deck = NumpadDeck::default();
        let mut copy = deck.cards[0].clone();
        copy.id = 42;
        copy.name = "Alternate".into();
        copy.config.keys[2] = NumpadBinding::Note { note: 70, velocity: 100, toggle: true };
        deck.cards.insert(0, copy);
        deck.selected[0] = 42;
        deck.fixed_appearance[1][11].name = "Fixed".into();
        let json = serde_json::to_string(&DeckSetting::from(&deck)).unwrap();
        let loaded: NumpadDeck = serde_json::from_str::<DeckSetting>(&json).unwrap().try_into().unwrap();
        assert_eq!(loaded, deck);
        let mut invalid: serde_json::Value = serde_json::from_str(&json).unwrap();
        invalid["selected"][0] = 999.into();
        assert!(NumpadDeck::try_from(serde_json::from_value::<DeckSetting>(invalid).unwrap()).is_err());
    }

    #[test]
    fn legacy_appearance_is_padded_and_invalid_lengths_rejected() {
        let row = vec![PadAppearanceSetting::default(); 12];
        let mut rows = vec![row.clone(), row];
        rows[0][11].name = "Divide".into();
        let loaded = appearance_from_rows(rows).unwrap();
        assert_eq!(loaded[0][11].name, "Divide");
        assert_eq!(loaded[0][12], PadAppearanceSetting::default());
        let deck = NumpadDeck::from_legacy(Default::default(), loaded.map(|row| row.map(Into::into)));
        assert_eq!(deck.fixed_appearance[0][11].name, "Divide");
        let mut legacy = vec![vec![PadAppearanceSetting::default(); 17]; 2];
        legacy[1][16].name = "End".into();
        let loaded = appearance_from_rows(legacy).unwrap();
        assert_eq!(loaded[1][16].name, "End");
        assert_eq!(loaded[1][17], Default::default());
        assert_eq!(loaded[1][18], Default::default());
        assert!(appearance_from_rows(vec![vec![PadAppearanceSetting::default(); 11]; 2]).is_err());
    }

    #[test]
    fn old_deck_arrays_and_bindings_are_padded_without_losing_fixed_keys() {
        let mut deck = NumpadDeck::default();
        deck.fixed[1].keys[16] = NumpadBinding::Note { note: 77, velocity: 99, toggle: true };
        deck.fixed_appearance[1][16] = PadAppearance { name: "End".into(), color: Some([1, 2, 3]) };
        deck.cards[0].appearance[10].name = "Dot".into();
        let mut json = serde_json::to_value(DeckSetting::from(&deck)).unwrap();
        for field in json["fixed"].as_array_mut().unwrap() {
            *field = field.as_str().unwrap().split(';').take(18).collect::<Vec<_>>().join(";").into();
        }
        for row in json["fixed_appearance"].as_array_mut().unwrap() {
            row.as_array_mut().unwrap().truncate(17);
        }
        for card in json["cards"].as_array_mut().unwrap() {
            let config = card["config"].as_str().unwrap().split(';').take(18).collect::<Vec<_>>().join(";");
            card["config"] = config.into();
            card["appearance"].as_array_mut().unwrap().truncate(17);
        }
        let loaded: NumpadDeck = serde_json::from_value::<DeckSetting>(json).unwrap().try_into().unwrap();
        assert_eq!(loaded, deck);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_migration_keeps_channels_and_shared_destination() {
        let mut settings = Settings::default();
        settings.numpad_routes[0] = NumpadRouteSetting { channel: Some(12), destination: Some("Dedicated virtual output".into()) };
        settings.numpad_routes[1] = NumpadRouteSetting { channel: Some(3),
            destination: Some(computharp_core::midi::NUMPAD_LINUX_OUTPUT.into()) };
        settings.midi_outputs = Some(MidiOutputs { shared: Some("external synth".into()), players: Some(["a".into(), "b".into()]) });
        assert!(settings.migrate_linux_outputs());
        assert_eq!(settings.numpad_routes[0], NumpadRouteSetting { channel: Some(12), destination: None });
        assert_eq!(settings.numpad_routes[1].destination.as_deref(), Some(computharp_core::midi::NUMPAD_LINUX_OUTPUT));
        assert_eq!(settings.midi_outputs, Some(MidiOutputs { shared: Some("external synth".into()), players: None }));
        assert!(!settings.migrate_linux_outputs());
    }

    #[test]
    fn settings_survive_reopening_and_invalid_files_are_reported() {
        let directory = std::env::temp_dir().join(format!("computharp-settings-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        assert!(load(&path).unwrap().is_none());
        let mut numpads = [NumpadConfig::default(); 2];
        numpads[0].keys[1] = NumpadBinding::Note { note: 60, velocity: 90, toggle: true };
        numpads[1].keys[2] = NumpadBinding::Cc { controller: 30, on: 100, off: 12, toggle: false };
        numpads[0].keys[10] = NumpadBinding::Note { note: 127, velocity: 127, toggle: false };
        numpads[1].keys[11] = NumpadBinding::Cc { controller: 31, on: 127, off: 0, toggle: true };
        numpads[0].sources[1].on = ValueSource::Y;
        numpads[1].sources[2] = PadSources { on: ValueSource::X, off: ValueSource::Y };
        numpads[1].cc_events[2].off = false;
        let settings = Settings {
            numpads,
            multitouch_enabled: [false, true],
            numpad_appearance: {
                let mut pads: [[PadAppearanceSetting; NUMPAD_KEYS]; 2] = Default::default();
                pads[1][2] = PadAppearanceSetting { name: "Record".into(), color: Some([10, 20, 200]) };
                pads
            },
            numpad_routes: [
                NumpadRouteSetting { channel: Some(12), destination: Some(computharp_core::midi::NUMPAD_LINUX_OUTPUT.into()) },
                NumpadRouteSetting { channel: Some(3), destination: Some("Synth = two".into()) },
            ],
            multiplayer_enabled: true,
            player_modes: [BowModeView::Pad, BowModeView::Guitar],
            player_channels: [3, 5],
            midi_input: MidiInputSetting::Port("PMP = port".into()),
            guitar_voicing: GuitarVoicing::FullPolyphony,
            keyboard_display: KeyboardDisplay {
                labels: KeyLabels::Notes,
                centered: true,
                color_saturation: 35,
                color_scheme: KeyColorScheme::Neutral,
                profile: KeyboardProfile::LaptopIntegratedIso,
                legends: KeyboardLegends::German,
                background_transparency: 23,
                screen_transparency: 50,
                key_transparency: 100,
                colored_key_transparency: 35,
                transparency_enabled: false,
                wood_border: true,
            },
            touchpad: TouchpadSettings { sensitivity: 2.4, smoothing_ms: 300, border_deadzone_percent: 10, multitouch_guard_ms: 250 },
            expression_hz: 20,
            axis_inversions: [
                AxisInversion { invert_x: true, invert_y: false },
                AxisInversion { invert_x: false, invert_y: true },
            ],
            pfp_mappings: [
                PfpConfig { channel: 2, x_cc: 20, y_cc: 21 },
                PfpConfig { channel: 3, x_cc: 30, y_cc: 31 },
                PfpConfig { channel: 4, x_cc: 70, y_cc: 71 },
                PfpConfig { channel: 5, x_cc: 72, y_cc: 73 },
            ],
            output_mappings: [
                OutputMapping { expression: OutputDestination::PitchBend, modulation: OutputDestination::ChannelPressure, ..Default::default() },
                OutputMapping { expression: OutputDestination::Cc(74), modulation: OutputDestination::Disabled, ..Default::default() },
                OutputMapping::default(), OutputMapping::default(), OutputMapping::default(),
                OutputMapping { multitouch_distance: OutputDestination::Cc(74),
                    multitouch_area: OutputDestination::ChannelPressure,
                    distance_release: "default:96".parse().unwrap(),
                    area_release: "hold:32".parse().unwrap(), ..Default::default() },
                OutputMapping::default(), OutputMapping::default(),
            ],
            scale_root: Some(AbsNotes::D),
            scale_mode: ScaleCodes::Dorian,
            h_rule: -2,
            v_rule: -5,
            row_offsets: [-12, -1, 0, 1, 12],
            saved_layouts: vec![SavedLayoutSetting { name: "My thirds".into(), h_rule: 2, v_rule: 3 }],
            primary_keyboard_device: Some("/dev/input/by-id/keyboard-primary".into()),
            secondary_keyboard_device: Some("/dev/input/by-id/keyboard-secondary".into()),
            ..Settings::default()
        };
        let invalid = Settings {
            keyboard_display: KeyboardDisplay { color_saturation: 101, ..settings.keyboard_display },
            ..settings.clone()
        };
        assert!(save(&path, invalid).unwrap_err().contains("color saturation"));
        assert!(!path.exists());
        let invalid = Settings {
            keyboard_display: KeyboardDisplay { screen_transparency: 101, ..settings.keyboard_display },
            ..settings.clone()
        };
        assert!(save(&path, invalid).unwrap_err().contains("Transparency"));
        save(&path, settings.clone()).unwrap();
        let loaded = load(&path).unwrap().unwrap();
        assert_eq!(loaded.numpad_routes, settings.numpad_routes);
        assert_eq!(loaded.touchpad, settings.touchpad);
        assert_eq!(loaded.multitouch_enabled, [false, true]);
        assert_eq!(loaded.expression_hz, 20);
        assert_eq!(loaded.guitar_voicing, GuitarVoicing::FullPolyphony);
        assert_eq!(loaded.keyboard_display, settings.keyboard_display);
        assert_eq!(loaded.output_mappings, settings.output_mappings);
        assert_eq!(loaded.axis_inversions, settings.axis_inversions);
        assert_eq!(loaded.midi_input, settings.midi_input);
        assert_eq!(loaded.numpads, settings.numpads);
        assert_eq!(loaded.numpad_appearance, settings.numpad_appearance);
        assert_eq!((loaded.multiplayer_enabled, loaded.player_modes, loaded.player_channels),
            (true, settings.player_modes, settings.player_channels));
        assert_eq!(loaded.pfp_mappings.map(|c| (c.channel, c.x_cc, c.y_cc)),
            [(2, 20, 21), (3, 30, 31), (4, 70, 71), (5, 72, 73)]);
        assert_eq!(loaded.scale_root, settings.scale_root);
        assert_eq!(loaded.scale_mode, settings.scale_mode);
        assert_eq!((loaded.h_rule, loaded.v_rule), (-2, -5));
        assert_eq!(loaded.row_offsets, settings.row_offsets);
        assert_eq!(loaded.saved_layouts, settings.saved_layouts);
        assert_eq!(loaded.primary_keyboard_device, settings.primary_keyboard_device);
        assert_eq!(loaded.secondary_keyboard_device, settings.secondary_keyboard_device);
        for mode in ScaleCodes::ALL {
            assert_eq!(ScaleCodes::from_key(mode.key()), Some(mode));
        }
        let updated = TouchpadSettings { sensitivity: 1.7, smoothing_ms: 200, border_deadzone_percent: 0, ..Default::default() };
        save(&path, Settings { touchpad: updated, expression_hz: 50, ..settings.clone() }).unwrap();
        let loaded = load(&path).unwrap().unwrap();
        assert_eq!(loaded.touchpad, updated);
        assert_eq!(loaded.expression_hz, 50);
        assert_eq!(loaded.guitar_voicing, GuitarVoicing::FullPolyphony);
        assert_eq!(loaded.output_mappings, settings.output_mappings);
        let mut degrees = settings.clone();
        degrees.keyboard_display.labels = KeyLabels::Degrees;
        save(&path, degrees).unwrap();
        assert_eq!(load(&path).unwrap().unwrap().keyboard_display.labels, KeyLabels::Degrees);
        for (value, labels) in [("true", KeyLabels::Notes), ("false", KeyLabels::Physical)] {
            std::fs::write(&path, format!("sensitivity=1.7\nsmoothing_ms=200\nkeyboard_note_labels={value}")).unwrap();
            assert_eq!(load(&path).unwrap().unwrap().keyboard_display.labels, labels);
        }
        std::fs::write(&path, "sensitivity=1.7\nsmoothing_ms=200").unwrap();
        let loaded = load(&path).unwrap().unwrap();
        assert_eq!(loaded.touchpad, updated);
        assert_eq!(loaded.expression_hz, DEFAULT_EXPRESSION_HZ);
        assert_eq!(loaded.multitouch_enabled, [true; 2]);
        assert_eq!(loaded.guitar_voicing, GuitarVoicing::RowMonophony);
        assert_eq!(loaded.keyboard_display, KeyboardDisplay::default());
        for key in ["background_transparency", "screen_transparency", "key_transparency", "colored_key_transparency"] {
            std::fs::write(&path, format!("sensitivity=1.7\nsmoothing_ms=200\n{key}=101")).unwrap();
            assert!(load(&path).is_err());
            std::fs::write(&path, format!("sensitivity=1.7\nsmoothing_ms=200\n{key}=invalid")).unwrap();
            assert!(load(&path).is_err());
        }
        std::fs::write(&path, "sensitivity=1.7\nsmoothing_ms=200\nkey_transparency=65").unwrap();
        let display = load(&path).unwrap().unwrap().keyboard_display;
        assert_eq!((display.key_transparency, display.colored_key_transparency), (65, 65));
        assert!(display.transparency_enabled);
        assert!(!display.wood_border);
        std::fs::write(&path, "sensitivity=1.7\nsmoothing_ms=200\ntransparency_enabled=invalid").unwrap();
        assert!(load(&path).is_err());
        std::fs::write(&path, "sensitivity=1.7\nsmoothing_ms=200\nwood_border=invalid").unwrap();
        assert!(load(&path).is_err());
        assert_eq!(loaded.output_mappings, [OutputMapping::default(); 8]);
        assert_eq!(loaded.axis_inversions, [AxisInversion::default(); 2]);
        assert_eq!(loaded.scale_root, None);
        assert_eq!(loaded.scale_mode, ScaleCodes::Maj);
        assert_eq!((loaded.h_rule, loaded.v_rule), (1, 3));
        assert_eq!(loaded.row_offsets, [0; ROW_COUNT]);
        assert_eq!(loaded.primary_keyboard_device, None);
        assert_eq!(loaded.secondary_keyboard_device, None);
        assert_eq!(loaded.numpads, [NumpadConfig::default(); 2]);
        assert_eq!(loaded.pfp_mappings.map(|c| (c.channel, c.x_cc, c.y_cc)),
            [(1, 40, 41); 4]);
        std::fs::write(&path, "sensitivity=1.7\nsmoothing_ms=200\npfp_pad=3,30,31").unwrap();
        assert_eq!(load(&path).unwrap().unwrap().pfp_mappings.map(|c| (c.channel, c.x_cc, c.y_cc)),
            [(1, 40, 41), (3, 30, 31), (1, 40, 41), (3, 30, 31)]);
        std::fs::write(&path, "sensitivity=1.7\nsmoothing_ms=200\noutput_touchpad_pad=cc:74,pressure").unwrap();
        let mappings = load(&path).unwrap().unwrap().output_mappings;
        let legacy = mappings[4];
        assert_eq!(mappings[7], legacy);
        assert_eq!(legacy.expression, OutputDestination::Cc(74));
        assert_eq!(legacy.modulation, OutputDestination::ChannelPressure);
        assert_eq!((legacy.multitouch_distance, legacy.multitouch_area),
            (OutputDestination::Disabled, OutputDestination::Disabled));
        for contents in [
            "sensitivity=2\nsmoothing_ms=80\npmp_invert_x=invalid",
            "sensitivity=2\nsmoothing_ms=80\ntouchpad_invert_y=true\ntouchpad_invert_y=false",
            "sensitivity=NaN\nsmoothing_ms=80",
            "sensitivity=2\nsmoothing_ms=501",
            "sensitivity=2",
            "sensitivity=2\nsensitivity=3\nsmoothing_ms=80",
            "broken",
            "sensitivity=2\nsmoothing_ms=80\nexpression_hz=0",
            "sensitivity=2\nsmoothing_ms=80\npfp_bow=0,20,21",
            "sensitivity=2\nsmoothing_ms=80\npfp_pad=1,128,21",
            "sensitivity=2\nsmoothing_ms=80\npfp_guitar=1,20,20",
            "sensitivity=2\nsmoothing_ms=80\npfp_bow=1,20",
            "sensitivity=2\nsmoothing_ms=80\npfp_pad=1,20,21,22",
            "sensitivity=2\nsmoothing_ms=80\npfp_pad=1,20,21\npfp_pad=2,30,31",
            "sensitivity=2\nsmoothing_ms=80\noutput_pfp_bow=bend,bend",
            "sensitivity=2\nsmoothing_ms=80\noutput_touchpad_pad=cc:128,pressure",
            "sensitivity=2\nsmoothing_ms=80\noutput_pfp_pad=unknown,off",
            "sensitivity=2\nsmoothing_ms=80\noutput_pfp_pad=bend,off\noutput_pfp_pad=pressure,off",
            "sensitivity=2\nsmoothing_ms=80\noutput_touchpad_pad=off,off,cc:128,off",
            "sensitivity=2\nsmoothing_ms=80\noutput_touchpad_pad=off,off,cc:74,cc:74",
            "sensitivity=2\nsmoothing_ms=80\noutput_touchpad_pad=off,off,off,unknown",
            "sensitivity=2\nsmoothing_ms=80\noutput_touchpad_pad=off,off,off,off,off",
            "sensitivity=2\nsmoothing_ms=80\noutput_pfp_pad=off,off,cc:74,off",
            "sensitivity=2\nsmoothing_ms=80\nguitar_voicing=unknown",
            "sensitivity=2\nsmoothing_ms=80\nguitar_voicing=per_row\nguitar_voicing=polyphonic",
            "sensitivity=2\nsmoothing_ms=80\nborder_deadzone_percent=26",
            "sensitivity=2\nsmoothing_ms=80\nborder_deadzone_percent=-1",
            "sensitivity=2\nsmoothing_ms=80\nborder_deadzone_percent=NaN",
            "sensitivity=2\nsmoothing_ms=80\nborder_deadzone_percent=10\nborder_deadzone_percent=20",
            "sensitivity=2\nsmoothing_ms=80\nmultitouch_guard_ms=501",
            "sensitivity=2\nsmoothing_ms=80\nmultitouch_guard_ms=-1",
            "sensitivity=2\nsmoothing_ms=80\nmultitouch_guard_ms=100\nmultitouch_guard_ms=200",
            "sensitivity=2\nsmoothing_ms=80\nkeyboard_centered=maybe",
            "sensitivity=2\nsmoothing_ms=80\nkeyboard_note_labels=true\nkeyboard_note_labels=false",
            "sensitivity=2\nsmoothing_ms=80\nkeyboard_labels=unknown",
            "sensitivity=2\nsmoothing_ms=80\nkeyboard_labels=notes\nkeyboard_labels=degrees",
            "sensitivity=2\nsmoothing_ms=80\nkeyboard_color_saturation=101",
            "sensitivity=2\nsmoothing_ms=80\nkeyboard_profile=unknown",
            "sensitivity=2\nsmoothing_ms=80\nkeyboard_color_scheme=unknown",
            "sensitivity=2\nsmoothing_ms=80\nkeyboard_color_scheme=colored\nkeyboard_color_scheme=neutral",
            "sensitivity=2\nsmoothing_ms=80\nkeyboard_legends=unknown",
            "sensitivity=2\nsmoothing_ms=80\nscale_root=12",
            "sensitivity=2\nsmoothing_ms=80\nscale_mode=unknown",
            "sensitivity=2\nsmoothing_ms=80\nh_rule=0",
            "sensitivity=2\nsmoothing_ms=80\nv_rule=0",
            "sensitivity=2\nsmoothing_ms=80\nh_rule=-8",
            "sensitivity=2\nsmoothing_ms=80\nv_rule=13",
            "sensitivity=2\nsmoothing_ms=80\nrow_offsets=[0,0,0,0,13]",
            "sensitivity=2\nsmoothing_ms=80\nrow_offsets=[0,0]",
            "sensitivity=2\nsmoothing_ms=80\nrow_offsets=[0,0,0,0,0]\nrow_offsets=[0,0,0,0,0]",
            "sensitivity=2\nsmoothing_ms=80\nh_rule=1\nh_rule=2",
            "sensitivity=2\nsmoothing_ms=80\nsaved_layouts=[{\"name\":\"bad\",\"h_rule\":0,\"v_rule\":3}]",
            "sensitivity=2\nsmoothing_ms=80\nsaved_layouts=[{\"name\":\"Computharp\",\"h_rule\":2,\"v_rule\":3}]",
            "sensitivity=2\nsmoothing_ms=80\nscale_root=0\nscale_root=1",
            "sensitivity=2\nsmoothing_ms=80\nkeyboard_primary_device=keyboard\nkeyboard_secondary_device=keyboard",
        ] {
            std::fs::write(&path, contents).unwrap();
            assert!(load(&path).is_err(), "{contents}");
        }
        assert!(save(&path, Settings {
            touchpad: TouchpadSettings { sensitivity: 0.0, smoothing_ms: 80, ..Default::default() }, ..settings.clone()
        }).is_err());
        assert!(save(&path, Settings { h_rule: 0, ..settings.clone() }).is_err());
        assert!(save(&path, Settings { v_rule: 0, ..settings.clone() }).is_err());
        let mut invalid = settings;
        invalid.pfp_mappings[0].channel = 17;
        assert!(save(&path, invalid).is_err());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}
