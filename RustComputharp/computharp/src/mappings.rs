//! Named mapping presets: the whole control setup stored as one JSON file each.

use crate::settings::{self, Settings, MAPPING_KEYS, OUTPUT_KEYS};
use computharp_core::midi::OutputMapping;
use computharp_core::pfp::{AxisInversion, PfpConfig, TouchpadSettings};
use computharp_core::view_model::{BowModeView, GuitarVoicing, KeyboardDisplay, KeyboardLegends, KeyboardProfile, KeyColorScheme, KeyLabels};
use computharp_core::music::{AbsNotes, ScaleCodes};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const FORMAT: &str = "computharp-mapping";
const VERSION: u32 = 6;
const MAX_NAME_CHARS: usize = 40;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MappingFile {
    format: String,
    version: u32,
    name: String,
    surface: Surface,
    guard_hz: u16,
    guitar_voicing: String,
    inputs: BTreeMap<String, Input>,
    outputs: BTreeMap<String, Output>,
    #[serde(default)]
    mapping_cards: settings::CardBankSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mapping_library: Option<settings::MappingLibrarySetting>,
    #[serde(default)]
    touchpad_invert_x: bool,
    #[serde(default)]
    touchpad_invert_y: bool,
    #[serde(default)]
    pmp_invert_x: bool,
    #[serde(default)]
    pmp_invert_y: bool,
    #[serde(default)]
    numpads: Option<[String; 2]>,
    #[serde(default, deserialize_with = "settings::deserialize_appearance")]
    numpad_appearance: [[settings::PadAppearanceSetting; computharp_core::numpad::NUMPAD_KEYS]; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    numpad_deck: Option<settings::DeckSetting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    configuration: Option<Configuration>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Configuration {
    solo_mode: String,
    x_output: bool,
    #[serde(default)]
    surface_sources_swapped: bool,
    midi_input: settings::MidiInputSetting,
    midi_outputs: Option<settings::MidiOutputs>,
    #[serde(default)]
    numpad_routes: [settings::NumpadRouteSetting; 2],
    keyboard_octaves: [i32; 2],
    keyboard_transposes: [i32; 2],
    keyboard_devices: [Option<String>; 2],
    note_labels: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key_labels: Option<String>,
    centered: bool,
    color_saturation: u8,
    color_scheme: String,
    keyboard_profile: String,
    keyboard_legends: String,
    #[serde(default)]
    background_transparency: u8,
    #[serde(default)]
    screen_transparency: u8,
    #[serde(default)]
    key_transparency: u8,
    #[serde(default, deserialize_with = "present_u8", skip_serializing_if = "Option::is_none")]
    colored_key_transparency: Option<u8>,
    #[serde(default = "default_transparency_enabled")]
    transparency_enabled: bool,
    #[serde(default)]
    wood_border: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wood_plank: Option<bool>,
    scale_root: Option<u8>,
    scale_mode: String,
    h_rule: i32,
    v_rule: i32,
    #[serde(default)]
    row_offsets: [i32; computharp_core::layout::ROW_COUNT],
    #[serde(default)]
    saved_layouts: Vec<crate::settings::SavedLayoutSetting>,
    #[serde(default)]
    clock_meter: settings::ClockMeterSetting,
    multiplayer_enabled: bool,
    player_modes: [String; 2],
    player_channels: [u8; 2],
    #[serde(default)]
    drum_library: Option<settings::DrumLibrarySetting>,
    #[serde(default)]
    drum_enabled: [bool; 2],
    #[serde(default)]
    drum_outputs: [Option<String>; 2],
    #[serde(default)]
    arpeggiator_shared: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Surface {
    sensitivity: f64,
    smoothing_ms: u16,
    border_deadzone_percent: u16,
    #[serde(default = "default_multitouch_guard_ms")]
    multitouch_guard_ms: u16,
    #[serde(default = "default_multitouch_enabled")]
    multitouch_enabled: [bool; 2],
}

fn default_multitouch_guard_ms() -> u16 { TouchpadSettings::default().multitouch_guard_ms }
fn default_multitouch_enabled() -> [bool; 2] { [true; 2] }
fn default_transparency_enabled() -> bool { true }

fn present_u8<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<u8>, D::Error> {
    u8::deserialize(deserializer).map(Some)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    channel: u8,
    x_cc: u8,
    y_cc: u8,
    #[serde(default)]
    fingers_cc: Option<u8>,
    #[serde(default)]
    distance_cc: Option<u8>,
    #[serde(default)]
    area_cc: Option<u8>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    expression: String,
    modulation: String,
    #[serde(default = "disabled_output")]
    multitouch_distance: String,
    #[serde(default = "disabled_output")]
    multitouch_area: String,
    #[serde(default = "hold_release")]
    distance_release: String,
    #[serde(default = "hold_release")]
    area_release: String,
}

fn hold_release() -> String { "hold:0".into() }

fn disabled_output() -> String {
    "off".into()
}

/// Folder holding the presets, next to the settings file.
pub fn directory(settings_path: &Path) -> Option<PathBuf> {
    settings_path.parent().map(|parent| parent.join("mappings"))
}

/// Trims and checks a preset name; it doubles as the file stem, so it stays simple.
pub fn validate_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("Mapping names need 1 to {MAX_NAME_CHARS} characters"));
    }
    if !name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')) {
        return Err("Mapping names may only use letters, digits, spaces, '-' and '_'".into());
    }
    Ok(name.to_string())
}

fn file(directory: &Path, name: &str) -> Result<PathBuf, String> {
    Ok(directory.join(format!("{}.json", validate_name(name)?)))
}

/// Names of the valid-looking presets, sorted case-insensitively.
pub fn list(directory: &Path) -> Result<Vec<String>, String> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("Could not read {}: {error}", directory.display())),
    };
    let mut names: Vec<String> = entries.filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|extension| extension == "json"))
        .filter_map(|entry| entry.path().file_stem()?.to_str().map(str::to_string))
        .filter(|name| validate_name(name).is_ok_and(|valid| valid == *name))
        .collect();
    names.sort_by_key(|name| (name.to_lowercase(), name.clone()));
    Ok(names)
}

pub fn save(directory: &Path, name: &str, settings: &Settings) -> Result<(), String> {
    let name = validate_name(name)?;
    let text = encode(&name, settings, true)?;
    let target = file(directory, &name)?;
    let temporary = target.with_extension(format!("json.{}.tmp", std::process::id()));
    let write = || -> io::Result<()> {
        std::fs::create_dir_all(directory)?;
        let mut handle = std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary)?;
        let result = (|| {
            handle.write_all(text.as_bytes())?;
            handle.write_all(b"\n")?;
            handle.sync_all()?;
            drop(handle);
            std::fs::rename(&temporary, &target)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    };
    write().map_err(|error| format!("Could not save {}: {error}", target.display()))
}

fn encode(name: &str, settings: &Settings, complete: bool) -> Result<String, String> {
    let mut checked = settings.clone();
    if !complete { checked.multiplayer_enabled = true; }
    settings::validate_common(&checked)?;
    let contents = MappingFile {
        format: FORMAT.into(),
        version: if complete { VERSION } else { 1 },
        name: name.to_string(),
        surface: Surface {
            sensitivity: settings.touchpad.sensitivity,
            smoothing_ms: settings.touchpad.smoothing_ms,
            border_deadzone_percent: settings.touchpad.border_deadzone_percent,
            multitouch_guard_ms: settings.touchpad.multitouch_guard_ms,
            multitouch_enabled: settings.multitouch_enabled,
        },
        guard_hz: settings.expression_hz,
        guitar_voicing: match settings.guitar_voicing {
            GuitarVoicing::FullPolyphony => "polyphonic",
            GuitarVoicing::RowMonophony => "per_row",
        }.into(),
        inputs: MAPPING_KEYS.iter().zip(settings.pfp_mappings).map(|(key, config)| {
            (key.to_string(), Input { channel: config.channel, x_cc: config.x_cc, y_cc: config.y_cc,
                fingers_cc: config.fingers_cc, distance_cc: config.distance_cc, area_cc: config.area_cc })
        }).collect(),
        outputs: OUTPUT_KEYS.iter().zip(settings.output_mappings).map(|(key, mapping)| {
            (key.to_string(), Output {
                expression: mapping.expression.to_string(), modulation: mapping.modulation.to_string(),
                multitouch_distance: mapping.multitouch_distance.to_string(),
                multitouch_area: mapping.multitouch_area.to_string(),
                distance_release: mapping.distance_release.to_string(),
                area_release: mapping.area_release.to_string(),
            })
        }).collect(),
        mapping_cards: settings::encode_card_banks(&settings.mapping_cards),
        mapping_library: Some((&settings.mapping_library).into()),
        touchpad_invert_x: settings.axis_inversions[0].invert_x,
        touchpad_invert_y: settings.axis_inversions[0].invert_y,
        pmp_invert_x: settings.axis_inversions[1].invert_x,
        pmp_invert_y: settings.axis_inversions[1].invert_y,
        numpads: Some(settings.numpads.map(|config| config.to_string())),
        numpad_appearance: settings.numpad_appearance.clone(),
        numpad_deck: complete.then(|| settings::DeckSetting::from(&settings.deck())),
        configuration: complete.then(|| Configuration {
            solo_mode: settings.solo_mode.key().into(),
            x_output: settings.x_output,
            surface_sources_swapped: settings.surface_sources_swapped,
            midi_input: settings.midi_input.clone(),
            midi_outputs: settings.midi_outputs.clone(),
            numpad_routes: settings.numpad_routes.clone(),
            keyboard_octaves: settings.keyboard_octaves,
            keyboard_transposes: settings.keyboard_transposes,
            keyboard_devices: [settings.primary_keyboard_device.clone(), settings.secondary_keyboard_device.clone()],
            note_labels: settings.keyboard_display.labels == KeyLabels::Notes,
            key_labels: Some(settings.keyboard_display.labels.key().into()),
            centered: settings.keyboard_display.centered,
            color_saturation: settings.keyboard_display.color_saturation,
            color_scheme: settings.keyboard_display.color_scheme.key().into(),
            keyboard_profile: settings.keyboard_display.profile.key().into(),
            keyboard_legends: settings.keyboard_display.legends.key().into(),
            background_transparency: settings.keyboard_display.background_transparency,
            screen_transparency: settings.keyboard_display.screen_transparency,
            key_transparency: settings.keyboard_display.key_transparency,
            colored_key_transparency: Some(settings.keyboard_display.colored_key_transparency),
            transparency_enabled: settings.keyboard_display.transparency_enabled,
            wood_border: settings.keyboard_display.wood_border,
            wood_plank: settings.keyboard_display.wood_plank,
            scale_root: settings.scale_root.map(|root| root as u8),
            scale_mode: settings.scale_mode.key().into(),
            h_rule: settings.h_rule,
            v_rule: settings.v_rule,
            row_offsets: settings.row_offsets,
            saved_layouts: settings.saved_layouts.clone(),
            clock_meter: settings.clock_meter,
            multiplayer_enabled: settings.multiplayer_enabled,
            player_modes: settings.player_modes.map(|mode| mode.key().into()),
            player_channels: settings.player_channels,
            drum_library: Some((&settings.drum_library).into()),
            drum_enabled: settings.drum_enabled,
            drum_outputs: settings.drum_outputs.clone(),
            arpeggiator_shared: settings.arpeggiator.shared,
        }),
    };
    serde_json::to_string_pretty(&contents).map_err(|error| error.to_string())
}

#[cfg(test)]
pub fn load(directory: &Path, name: &str) -> Result<Settings, String> {
    let path = file(directory, name)?;
    read_mapping(&path).map(|(_, settings, _)| settings)
}

pub fn load_for_apply(directory: &Path, name: &str) -> Result<(Settings, bool), String> {
    read_mapping(&file(directory, name)?).map(|(_, settings, complete)| (settings, complete))
}

fn read_mapping(path: &Path) -> Result<(String, Settings, bool), String> {
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let invalid = |error: String| format!("Invalid mapping {}: {error}", path.display());
    let contents: MappingFile = serde_json::from_str(&text).map_err(|error| invalid(error.to_string()))?;
    if contents.format != FORMAT {
        return Err(invalid(format!("not a {FORMAT} file")));
    }
    if !matches!(contents.version, 1..=VERSION) {
        return Err(invalid(format!("unsupported version {}", contents.version)));
    }
    let complete = contents.version >= 2;
    if complete != contents.configuration.is_some() {
        return Err(invalid("configuration does not match the file version".into()));
    }
    if contents.version >= 3 && contents.numpad_deck.is_none() {
        return Err(invalid("missing keypad deck".into()));
    }
    if contents.inputs.keys().any(|key| !MAPPING_KEYS.contains(&key.as_str()))
        || contents.outputs.keys().any(|key| !OUTPUT_KEYS.contains(&key.as_str()))
    {
        return Err(invalid("unknown input or output mapping".into()));
    }
    let name = validate_name(&contents.name).map_err(&invalid)?;
    let take_input = |key: &str| contents.inputs.get(key).map(|input| PfpConfig {
        channel: input.channel, x_cc: input.x_cc, y_cc: input.y_cc,
        fingers_cc: input.fingers_cc, distance_cc: input.distance_cc, area_cc: input.area_cc,
    }).ok_or_else(|| invalid(format!("missing input {key}")));
    let mut pfp_mappings = [PfpConfig::default(); 4];
    for (slot, key) in MAPPING_KEYS.iter().enumerate() {
        pfp_mappings[slot] = if slot == 3 && contents.version < 4 && !contents.inputs.contains_key(*key) {
            pfp_mappings[1]
        } else { take_input(key)? };
    }
    let mut output_mappings = [OutputMapping::default(); 8];
    for (slot, key) in OUTPUT_KEYS.iter().enumerate() {
        if slot >= 6 && contents.version < 4 && !contents.outputs.contains_key(*key) {
            output_mappings[slot] = output_mappings[if slot == 6 { 1 } else { 4 }];
            continue;
        }
        let output = contents.outputs.get(*key).ok_or_else(|| invalid(format!("missing output {key}")))?;
        output_mappings[slot] = OutputMapping {
            expression: output.expression.parse().map_err(&invalid)?,
            modulation: output.modulation.parse().map_err(&invalid)?,
            multitouch_distance: output.multitouch_distance.parse().map_err(&invalid)?,
            multitouch_area: output.multitouch_area.parse().map_err(&invalid)?,
            distance_release: output.distance_release.parse().map_err(&invalid)?,
            area_release: output.area_release.parse().map_err(&invalid)?,
        };
    }
    let mut settings = Settings {
        multitouch_enabled: contents.surface.multitouch_enabled,
        touchpad: TouchpadSettings {
            sensitivity: contents.surface.sensitivity,
            smoothing_ms: contents.surface.smoothing_ms,
            border_deadzone_percent: contents.surface.border_deadzone_percent,
            multitouch_guard_ms: contents.surface.multitouch_guard_ms,
        },
        expression_hz: contents.guard_hz,
        pfp_mappings,
        output_mappings,
        mapping_cards: settings::decode_card_banks(contents.mapping_cards).map_err(&invalid)?,
        mapping_library: contents.mapping_library.map(TryInto::try_into).transpose().map_err(&invalid)?.unwrap_or_default(),
        numpads: match contents.numpads {
            Some(values) => [values[0].parse().map_err(&invalid)?, values[1].parse().map_err(&invalid)?],
            None => Default::default(),
        },
        numpad_appearance: contents.numpad_appearance,
        numpad_deck: contents.numpad_deck.map(TryInto::try_into).transpose().map_err(&invalid)?,
        axis_inversions: [
            AxisInversion { invert_x: contents.touchpad_invert_x, invert_y: contents.touchpad_invert_y },
            AxisInversion { invert_x: contents.pmp_invert_x, invert_y: contents.pmp_invert_y },
        ],
        keyboard_display: Default::default(),
        guitar_voicing: match contents.guitar_voicing.as_str() {
            "polyphonic" => GuitarVoicing::FullPolyphony,
            "per_row" => GuitarVoicing::RowMonophony,
            other => return Err(invalid(format!("invalid guitar voicing {other}"))),
        },
        ..Settings::default()
    };
    if let Some(config) = contents.configuration {
        settings.solo_mode = BowModeView::from_key(&config.solo_mode).ok_or_else(|| invalid("invalid solo mode".into()))?;
        settings.x_output = config.x_output;
        settings.surface_sources_swapped = config.surface_sources_swapped;
        settings.midi_input = config.midi_input;
        settings.midi_outputs = config.midi_outputs;
        settings.numpad_routes = config.numpad_routes;
        settings.drum_library = config.drum_library.map(Into::into).unwrap_or_default();
        settings.drum_enabled = config.drum_enabled;
        settings.drum_outputs = config.drum_outputs;
        settings.arpeggiator.shared = config.arpeggiator_shared;
        settings.keyboard_octaves = config.keyboard_octaves;
        settings.keyboard_transposes = config.keyboard_transposes;
        [settings.primary_keyboard_device, settings.secondary_keyboard_device] = config.keyboard_devices;
        settings.keyboard_display = KeyboardDisplay {
            labels: match config.key_labels {
                Some(labels) => KeyLabels::from_key(&labels).ok_or_else(|| invalid("invalid key labels".into()))?,
                None => KeyLabels::from_legacy(config.note_labels),
            },
            centered: config.centered,
            color_saturation: config.color_saturation,
            color_scheme: KeyColorScheme::from_key(&config.color_scheme).ok_or_else(|| invalid("invalid color scheme".into()))?,
            profile: KeyboardProfile::from_key(&config.keyboard_profile).ok_or_else(|| invalid("invalid keyboard profile".into()))?,
            legends: KeyboardLegends::from_key(&config.keyboard_legends).ok_or_else(|| invalid("invalid keyboard legends".into()))?,
            background_transparency: config.background_transparency,
            screen_transparency: config.screen_transparency,
            key_transparency: config.key_transparency,
            colored_key_transparency: config.colored_key_transparency.unwrap_or(config.key_transparency),
            transparency_enabled: config.transparency_enabled,
            wood_border: config.wood_border,
            wood_plank: config.wood_plank,
        };
        settings.scale_root = match config.scale_root {
            Some(root) if root < AbsNotes::COUNT as u8 => Some(AbsNotes::from_index(root)),
            Some(_) => return Err(invalid("invalid scale root".into())),
            None => None,
        };
        settings.scale_mode = ScaleCodes::from_key(&config.scale_mode).ok_or_else(|| invalid("invalid scale mode".into()))?;
        settings.h_rule = config.h_rule;
        settings.v_rule = config.v_rule;
        settings.row_offsets = config.row_offsets;
        settings.saved_layouts = config.saved_layouts;
        settings.clock_meter = config.clock_meter;
        settings.multiplayer_enabled = config.multiplayer_enabled;
        for (index, mode) in config.player_modes.iter().enumerate() {
            settings.player_modes[index] = BowModeView::from_key(mode).ok_or_else(|| invalid("invalid player mode".into()))?;
        }
        settings.player_channels = config.player_channels;
    }
    let mut checked = settings.clone();
    if !complete { checked.multiplayer_enabled = true; }
    settings::validate_common(&checked).map_err(invalid)?;
    Ok((name, settings, complete))
}

fn write_new(path: &Path, contents: &[u8], create_parent: bool) -> Result<(), String> {
    if create_parent {
        if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
        }
    }
    let mut handle = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                format!("File already exists: {}", path.display())
            } else {
                format!("Could not create {}: {error}", path.display())
            }
        })?;
    let write_result = (|| {
        handle.write_all(contents)?;
        handle.write_all(b"\n")?;
        handle.sync_all()
    })();
    drop(handle);
    if let Err(error) = write_result {
        let cleanup = std::fs::remove_file(path);
        return Err(match cleanup {
            Ok(()) => format!("Could not write {}: {error}", path.display()),
            Err(cleanup_error) => format!(
                "Could not write {}: {error}; could not remove the incomplete file: {cleanup_error}",
                path.display()
            ),
        });
    }
    Ok(())
}

/// Imports and validates a mapping file, refusing to replace an existing preset.
pub fn import_file(directory: &Path, source: &Path) -> Result<String, String> {
    let (name, settings, complete) = read_mapping(source)?;
    let target = file(directory, &name)?;
    let contents = encode(&name, &settings, complete).map_err(|error| format!("Invalid mapping {}: {error}", source.display()))?;
    write_new(&target, contents.as_bytes(), true)?;
    Ok(name)
}

/// Exports a saved preset without overwriting an existing file.
pub fn export_file(directory: &Path, name: &str, target: &Path) -> Result<(), String> {
    let name = validate_name(name)?;
    let (_, settings, complete) = read_mapping(&file(directory, &name)?)?;
    let contents = encode(&name, &settings, complete)?;
    write_new(target, contents.as_bytes(), false)
}

pub fn delete(directory: &Path, name: &str) -> Result<(), String> {
    let path = file(directory, name)?;
    std::fs::remove_file(&path).map_err(|error| format!("Could not delete {}: {error}", path.display()))
}

pub fn rename(directory: &Path, from: &str, to: &str) -> Result<String, String> {
    let (source, target) = (file(directory, from)?, file(directory, to)?);
    if source == target {
        return Ok(validate_name(to)?);
    }
    if target.exists() {
        return Err(format!("A mapping named '{}' already exists", validate_name(to)?));
    }
    // Rewrite through load/save so the name stored inside the file follows the file name.
    let (_, settings, complete) = read_mapping(&source)?;
    let name = validate_name(to)?;
    let contents = encode(&name, &settings, complete)?;
    write_new(&target, contents.as_bytes(), true)?;
    delete(directory, from)?;
    Ok(name)
}

pub fn duplicate(directory: &Path, from: &str, to: &str) -> Result<String, String> {
    let target = file(directory, to)?;
    if target.exists() {
        return Err(format!("A mapping named '{}' already exists", validate_name(to)?));
    }
    let (_, settings, complete) = read_mapping(&file(directory, from)?)?;
    let name = validate_name(to)?;
    let contents = encode(&name, &settings, complete)?;
    write_new(&target, contents.as_bytes(), true)?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use computharp_core::midi::OutputDestination;
    use computharp_core::numpad::{NumpadBinding, NumpadConfig, PadSources, ValueSource};

    #[test]
    fn legacy_twelve_key_appearance_deserializes_without_losing_divide() {
        let mut value: serde_json::Value = serde_json::from_str(&encode("legacy", &sample(), true).unwrap()).unwrap();
        value["version"] = 2.into();
        value.as_object_mut().unwrap().remove("numpad_deck");
        for row in value["numpad_appearance"].as_array_mut().unwrap() {
            row.as_array_mut().unwrap().truncate(12);
        }
        value["numpad_appearance"][0][11]["name"] = "Divide".into();
        let file: MappingFile = serde_json::from_value(value).unwrap();
        assert_eq!(file.numpad_appearance[0][11].name, "Divide");
        assert_eq!(file.numpad_appearance[0][16], Default::default());
    }

    #[test]
    fn legacy_seventeen_key_preset_deck_preserves_appearances() {
        let mut value: serde_json::Value = serde_json::from_str(&encode("legacy", &sample(), true).unwrap()).unwrap();
        value["numpad_deck"]["fixed_appearance"][1][16]["name"] = "End".into();
        for row in value["numpad_appearance"].as_array_mut().unwrap() {
            row.as_array_mut().unwrap().truncate(17);
        }
        for row in value["numpad_deck"]["fixed_appearance"].as_array_mut().unwrap() {
            row.as_array_mut().unwrap().truncate(17);
        }
        for card in value["numpad_deck"]["cards"].as_array_mut().unwrap() {
            card["appearance"].as_array_mut().unwrap().truncate(17);
        }
        let file: MappingFile = serde_json::from_value(value).unwrap();
        let deck: computharp_core::numpad::NumpadDeck = file.numpad_deck.unwrap().try_into().unwrap();
        assert_eq!(deck.fixed_appearance[1][16].name, "End");
        assert_eq!(deck.fixed_appearance[1][17], Default::default());
        assert_eq!(deck.fixed_appearance[1][18], Default::default());
    }

    fn sample() -> Settings {
        let mut numpads = [NumpadConfig::default(); 2];
        numpads[0].keys[3] = NumpadBinding::Cc { controller: 30, on: 100, off: 10, toggle: true };
        numpads[1].keys[4] = NumpadBinding::Note { note: 0, velocity: 60, toggle: false };
        numpads[0].keys[10] = NumpadBinding::Note { note: 127, velocity: 127, toggle: false };
        numpads[1].keys[11] = NumpadBinding::Cc { controller: 31, on: 127, off: 0, toggle: true };
        numpads[0].sources[3] = PadSources { on: ValueSource::X, off: ValueSource::Y };
        numpads[0].cc_events[3].on = false;
        numpads[1].sources[4].on = ValueSource::Y;
        Settings {
            numpads,
            numpad_appearance: {
                let mut pads: [[settings::PadAppearanceSetting; computharp_core::numpad::NUMPAD_KEYS]; 2] = Default::default();
                pads[0][3] = settings::PadAppearanceSetting { name: "Loop".into(), color: Some([10, 25, 200]) };
                pads
            },
            numpad_routes: [
                settings::NumpadRouteSetting { channel: Some(10), destination: Some(computharp_core::midi::NUMPAD_LINUX_OUTPUT.into()) },
                settings::NumpadRouteSetting { channel: Some(3), destination: Some("Synth two".into()) },
            ],
            multiplayer_enabled: true,
            multitouch_enabled: [false, true],
            player_modes: [BowModeView::Pad, BowModeView::Guitar],
            player_channels: [4, 9],
            solo_mode: BowModeView::Bow,
            x_output: false,
            surface_sources_swapped: true,
            midi_input: settings::MidiInputSetting::Port("PMP loopback".into()),
            midi_outputs: Some(settings::MidiOutputs {
                shared: Some("main synth".into()), players: Some(["synth 1".into(), "synth 2".into()]),
            }),
            keyboard_octaves: [1, -2],
            keyboard_transposes: [-3, 5],
            primary_keyboard_device: Some("keyboard 1".into()),
            secondary_keyboard_device: Some("keyboard 2".into()),
            scale_root: Some(AbsNotes::D),
            scale_mode: ScaleCodes::Dorian,
            h_rule: -2,
            v_rule: 4,
            row_offsets: [-12, -1, 0, 1, 12],
            saved_layouts: vec![crate::settings::SavedLayoutSetting { name: "My thirds".into(), h_rule: 2, v_rule: 3 }],
            keyboard_display: KeyboardDisplay { labels: KeyLabels::Notes, centered: true,
                color_saturation: 42, color_scheme: KeyColorScheme::Neutral,
                profile: KeyboardProfile::Tkl, legends: KeyboardLegends::Us,
                background_transparency: 25, screen_transparency: 50, key_transparency: 100,
                colored_key_transparency: 30, transparency_enabled: false, wood_border: true, wood_plank: Some(false) },
            guitar_voicing: GuitarVoicing::FullPolyphony,
            touchpad: TouchpadSettings { sensitivity: 2.4, smoothing_ms: 300, border_deadzone_percent: 10, multitouch_guard_ms: 250 },
            expression_hz: 45,
            axis_inversions: [
                AxisInversion { invert_x: true, invert_y: false },
                AxisInversion { invert_x: false, invert_y: true },
            ],
            pfp_mappings: [
                PfpConfig { channel: 2, x_cc: 20, y_cc: 21,
                    fingers_cc: Some(50), distance_cc: Some(51), area_cc: Some(52) },
                PfpConfig { channel: 3, x_cc: 30, y_cc: 31, ..PfpConfig::default() },
                PfpConfig { channel: 4, x_cc: 70, y_cc: 71, ..PfpConfig::default() },
                PfpConfig { channel: 5, x_cc: 72, y_cc: 73, ..PfpConfig::default() },
            ],
            output_mappings: [
                OutputMapping { expression: OutputDestination::PitchBend, modulation: OutputDestination::ChannelPressure, ..Default::default() },
                OutputMapping { expression: OutputDestination::Cc(74), modulation: OutputDestination::Disabled, ..Default::default() },
                OutputMapping::default(), OutputMapping::default(), OutputMapping::default(),
                OutputMapping { expression: OutputDestination::Cc(7), modulation: OutputDestination::Cc(2),
                    multitouch_distance: OutputDestination::PitchBend, multitouch_area: OutputDestination::ChannelPressure,
                    distance_release: "default:96".parse().unwrap(), area_release: "hold:32".parse().unwrap() },
                OutputMapping::default(), OutputMapping::default(),
            ],
            ..Settings::default()
        }
    }

    fn folder(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("computharp-mappings-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        path
    }

    #[test]
    fn presets_round_trip_list_rename_duplicate_and_delete() {
        let dir = folder("ops");
        assert_eq!(list(&dir).unwrap(), Vec::<String>::new());
        let settings = sample();
        save(&dir, "  Live set  ", &settings).unwrap();
        save(&dir, "alpha", &settings).unwrap();
        assert_eq!(list(&dir).unwrap(), ["alpha", "Live set"]);
        let loaded = load(&dir, "Live set").unwrap();
        assert_eq!(loaded.touchpad, settings.touchpad);
        assert_eq!(loaded.multitouch_enabled, [false, true]);
        assert_eq!((loaded.expression_hz, loaded.guitar_voicing), (45, GuitarVoicing::FullPolyphony));
        assert_eq!(loaded.pfp_mappings, settings.pfp_mappings);
        assert_eq!(loaded.output_mappings, settings.output_mappings);
        assert_eq!(loaded.axis_inversions, settings.axis_inversions);
        assert_eq!(loaded.numpads, settings.numpads);
        assert_eq!(loaded.numpad_appearance, settings.numpad_appearance);
        assert_eq!(loaded.numpad_routes, settings.numpad_routes);
        assert_eq!((loaded.multiplayer_enabled, loaded.player_modes, loaded.player_channels),
            (settings.multiplayer_enabled, settings.player_modes, settings.player_channels));
        assert_eq!((loaded.solo_mode, loaded.keyboard_octaves, loaded.keyboard_transposes),
            (settings.solo_mode, settings.keyboard_octaves, settings.keyboard_transposes));
        assert_eq!(loaded.x_output, settings.x_output);
        assert!(loaded.surface_sources_swapped);
        assert_eq!(loaded.midi_input, settings.midi_input);
        assert_eq!(loaded.midi_outputs, settings.midi_outputs);
        assert_eq!(loaded.row_offsets, settings.row_offsets);
        assert_eq!(loaded.saved_layouts, settings.saved_layouts);
        assert_eq!((loaded.keyboard_display, loaded.scale_root, loaded.scale_mode, loaded.h_rule, loaded.v_rule),
            (settings.keyboard_display, settings.scale_root, settings.scale_mode, settings.h_rule, settings.v_rule));
        assert_eq!((loaded.primary_keyboard_device, loaded.secondary_keyboard_device),
            (settings.primary_keyboard_device.clone(), settings.secondary_keyboard_device.clone()));
        let text = std::fs::read_to_string(dir.join("Live set.json")).unwrap();
        assert!(text.contains("\"format\": \"computharp-mapping\"") && text.contains("\"name\": \"Live set\""));

        assert_eq!(duplicate(&dir, "alpha", "beta").unwrap(), "beta");
        assert!(duplicate(&dir, "alpha", "beta").unwrap_err().contains("already exists"));
        assert_eq!(rename(&dir, "beta", "gamma").unwrap(), "gamma");
        assert!(load(&dir, "beta").is_err());
        assert!(std::fs::read_to_string(dir.join("gamma.json")).unwrap().contains("\"name\": \"gamma\""));
        assert!(rename(&dir, "gamma", "alpha").unwrap_err().contains("already exists"));
        assert_eq!(rename(&dir, "gamma", "gamma").unwrap(), "gamma");
        delete(&dir, "gamma").unwrap();
        assert_eq!(list(&dir).unwrap(), ["alpha", "Live set"]);
        assert!(delete(&dir, "gamma").is_err());
        save(&dir, "alpha", &Settings { expression_hz: 20, ..settings }).unwrap();
        assert_eq!(load(&dir, "alpha").unwrap().expression_hz, 20, "Saving over a name replaces it");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clock_meter_configuration_presets_round_trip_and_old_presets_default() {
        let directory = PathBuf::from(format!("clock-meter-mappings-test-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let mut settings = Settings::default();
        settings.clock_meter = settings::ClockMeterSetting { numerator: 3, denominator: 4 };
        settings.surface_sources_swapped = true;
        settings.arpeggiator.shared = true;
        save(&directory, "full", &settings).unwrap();
        assert_eq!(load(&directory, "full").unwrap().clock_meter, settings.clock_meter);
        assert!(load(&directory, "full").unwrap().surface_sources_swapped);
        assert!(load(&directory, "full").unwrap().arpeggiator.shared);

        let path = directory.join("full.json");
        let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        json["configuration"].as_object_mut().unwrap().remove("clock_meter");
        json["configuration"].as_object_mut().unwrap().remove("surface_sources_swapped");
        json["configuration"].as_object_mut().unwrap().remove("arpeggiator_shared");
        std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        assert_eq!(load(&directory, "full").unwrap().clock_meter, settings::ClockMeterSetting::default());
        assert!(!load(&directory, "full").unwrap().surface_sources_swapped);
        assert!(!load(&directory, "full").unwrap().arpeggiator.shared);

        json["configuration"]["clock_meter"] = serde_json::json!({"numerator": 6, "denominator": 8});
        std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        assert_eq!(load(&directory, "full").unwrap().clock_meter,
            settings::ClockMeterSetting { numerator: 6, denominator: 8 });

        json["configuration"]["clock_meter"] = serde_json::json!({"numerator": 6, "denominator": 0});
        std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(load(&directory, "full").is_err());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn old_full_presets_default_missing_row_offsets_and_reject_invalid_offsets() {
        let dir = folder("row-compat");
        save(&dir, "old", &sample()).unwrap();
        let path = dir.join("old.json");
        let mut contents: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        contents["configuration"].as_object_mut().unwrap().remove("row_offsets");
        std::fs::write(&path, serde_json::to_vec(&contents).unwrap()).unwrap();
        assert_eq!(load(&dir, "old").unwrap().row_offsets, [0; 5]);
        for value in [serde_json::json!([0, 0, 0, 0, 13]), serde_json::json!([0, 0])] {
            contents["configuration"]["row_offsets"] = value;
            std::fs::write(&path, serde_json::to_vec(&contents).unwrap()).unwrap();
            assert!(load(&dir, "old").is_err());
        }

        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn legacy_presets_default_transparency_and_reject_invalid_values() {
        let dir = folder("transparency-compat");
        save(&dir, "old", &sample()).unwrap();
        let path = dir.join("old.json");
        let mut contents: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for key in ["background_transparency", "screen_transparency", "key_transparency", "colored_key_transparency"] {
            contents["configuration"].as_object_mut().unwrap().remove(key);
        }
        contents["configuration"].as_object_mut().unwrap().remove("transparency_enabled");
        contents["configuration"].as_object_mut().unwrap().remove("wood_border");
        contents["configuration"].as_object_mut().unwrap().remove("wood_plank");
        contents["configuration"]["colored_key_transparency"] = serde_json::Value::Null;
        std::fs::write(&path, serde_json::to_vec(&contents).unwrap()).unwrap();
        assert!(load(&dir, "old").is_err());
        contents["configuration"].as_object_mut().unwrap().remove("colored_key_transparency");
        std::fs::write(&path, serde_json::to_vec(&contents).unwrap()).unwrap();
        let display = load(&dir, "old").unwrap().keyboard_display;
        assert_eq!((display.background_transparency, display.screen_transparency, display.key_transparency), (0, 0, 0));
        assert!(display.transparency_enabled);
        assert!(!display.wood_border);
        assert_eq!(display.wood_plank, None);
        contents["configuration"]["key_transparency"] = serde_json::json!(65);
        std::fs::write(&path, serde_json::to_vec(&contents).unwrap()).unwrap();
        let display = load(&dir, "old").unwrap().keyboard_display;
        assert_eq!((display.key_transparency, display.colored_key_transparency), (65, 65));
        for key in ["background_transparency", "screen_transparency", "key_transparency", "colored_key_transparency"] {
            contents["configuration"][key] = serde_json::json!(101);
            std::fs::write(&path, serde_json::to_vec(&contents).unwrap()).unwrap();
            assert!(load(&dir, "old").is_err());
            contents["configuration"].as_object_mut().unwrap().remove(key);
        }
        contents["configuration"]["transparency_enabled"] = serde_json::Value::Null;
        std::fs::write(&path, serde_json::to_vec(&contents).unwrap()).unwrap();
        assert!(load(&dir, "old").is_err());
        contents["configuration"].as_object_mut().unwrap().remove("transparency_enabled");
        contents["configuration"]["wood_border"] = serde_json::Value::Null;
        std::fs::write(&path, serde_json::to_vec(&contents).unwrap()).unwrap();
        assert!(load(&dir, "old").is_err());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn legacy_presets_copy_pad_mappings_to_pad_hold_and_current_presets_require_them() {
        let dir = folder("pad-hold-compat");
        save(&dir, "old", &sample()).unwrap();
        let path = dir.join("old.json");
        let mut contents: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        contents["inputs"].as_object_mut().unwrap().remove("pfp_pad_hold");
        contents["outputs"].as_object_mut().unwrap().remove("output_pfp_pad_hold");
        contents["outputs"].as_object_mut().unwrap().remove("output_touchpad_pad_hold");
        for version in 1..=4 {
            contents["version"] = version.into();
            if version == 1 { contents.as_object_mut().unwrap().remove("configuration"); }
            else if contents.get("configuration").is_none() {
                let full: serde_json::Value = serde_json::from_str(&encode("old", &sample(), true).unwrap()).unwrap();
                contents["configuration"] = full["configuration"].clone();
            }
            std::fs::write(&path, serde_json::to_vec(&contents).unwrap()).unwrap();
            if version < 4 {
                let loaded = load(&dir, "old").unwrap();
                assert_eq!(loaded.pfp_mappings[3], loaded.pfp_mappings[1]);
                assert_eq!(loaded.output_mappings[6], loaded.output_mappings[1]);
                assert_eq!(loaded.output_mappings[7], loaded.output_mappings[4]);
            } else {
                assert!(load(&dir, "old").unwrap_err().contains("missing input pfp_pad_hold"));
            }
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn presets_preserve_fixed_key_appearance_and_card_key_changes() {
        use computharp_core::numpad::{MidiSelection, NumpadBinding, CARD_KEYS};
        let dir = folder("keypad-deck");
        let mut settings = Settings::default();
        let mut deck = settings.deck();
        deck.fixed[0].keys[CARD_KEYS] = NumpadBinding::Note { note: 55, velocity: 100, toggle: false };
        deck.fixed_appearance[0][CARD_KEYS].name = "Slash".into();
        deck.fixed_appearance[0][CARD_KEYS].color = Some([10, 20, 30]);
        deck.cards[0].config.keys[2] = NumpadBinding::Note { note: 60, velocity: 90, toggle: false };
        deck.cards[0].appearance[2].name = "Moved".into();
        deck.cards[0].appearance[2].color = Some([30, 20, 10]);
        deck.fixed[1].keys[CARD_KEYS] = NumpadBinding::Bank { selection: MidiSelection::Previous };
        deck.cards[1].config.keys[3] = NumpadBinding::Program { selection: MidiSelection::Set(81) };
        for player in 0..2 {
            for key in [17, 18] {
                deck.fixed[player].keys[key] = NumpadBinding::Note { note: 70 + key as u8, velocity: 100, toggle: false };
                deck.fixed_appearance[player][key].name = format!("Key {player} {key}");
                deck.fixed_appearance[player][key].color = Some([player as u8, key as u8, 42]);
            }
        }
        settings.numpad_deck = Some(deck.clone());
        save(&dir, "Keys", &settings).unwrap();
        assert_eq!(load(&dir, "Keys").unwrap().deck(), deck);
        std::fs::remove_file(dir.join("Keys.json")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn legacy_presets_default_multitouch_bindings_to_disabled_and_reject_invalid_new_fields() {
        let dir = folder("multitouch-compat");
        save(&dir, "legacy", &sample()).unwrap();
        let path = dir.join("legacy.json");
        let mut contents: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        contents["version"] = 1.into();
        contents["surface"].as_object_mut().unwrap().remove("multitouch_guard_ms");
        contents["surface"].as_object_mut().unwrap().remove("multitouch_enabled");
        contents.as_object_mut().unwrap().remove("configuration");
        for key in ["touchpad_invert_x", "touchpad_invert_y", "pmp_invert_x", "pmp_invert_y"] {
            contents.as_object_mut().unwrap().remove(key);
        }
        contents.as_object_mut().unwrap().remove("numpads");
        for output in contents["outputs"].as_object_mut().unwrap().values_mut() {
            let output = output.as_object_mut().unwrap();
            output.remove("multitouch_distance");
            output.remove("multitouch_area");
            output.remove("distance_release");
            output.remove("area_release");
        }
        std::fs::write(&path, serde_json::to_string(&contents).unwrap()).unwrap();
        let loaded = load(&dir, "legacy").unwrap();
        assert_eq!(loaded.touchpad.multitouch_guard_ms, 150);
        assert_eq!(loaded.multitouch_enabled, [true; 2]);
        assert!(!load_for_apply(&dir, "legacy").unwrap().1);
        duplicate(&dir, "legacy", "copy").unwrap();
        assert!(!load_for_apply(&dir, "copy").unwrap().1);
        assert_eq!(loaded.axis_inversions, [AxisInversion::default(); 2]);
        assert_eq!(loaded.numpads, [NumpadConfig::default(); 2]);
        for (old, actual) in sample().output_mappings.into_iter().zip(loaded.output_mappings) {
            assert_eq!((actual.expression, actual.modulation), (old.expression, old.modulation));
            assert_eq!((actual.multitouch_distance, actual.multitouch_area),
                (OutputDestination::Disabled, OutputDestination::Disabled));
            assert_eq!((actual.distance_release, actual.area_release), Default::default());
        }
        for value in [serde_json::json!("unknown"), serde_json::json!("cc:128"), serde_json::Value::Null] {
            contents["outputs"]["output_touchpad_pad"]["multitouch_area"] = value;
            std::fs::write(&path, serde_json::to_string(&contents).unwrap()).unwrap();
            assert!(load(&dir, "legacy").is_err());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_names_and_files_are_rejected_without_touching_anything() {
        let dir = folder("invalid");
        for name in ["", "   ", "a/b", "..", "x.y", &"n".repeat(41)] {
            assert!(validate_name(name).is_err(), "{name:?}");
            assert!(save(&dir, name, &sample()).is_err());
        }
        assert!(!dir.exists());
        let mut bad = sample();
        bad.pfp_mappings[0].y_cc = bad.pfp_mappings[0].x_cc;
        assert!(save(&dir, "bad", &bad).is_err());
        assert!(!dir.exists());
        save(&dir, "ok", &sample()).unwrap();
        let path = dir.join("ok.json");
        let good = std::fs::read_to_string(&path).unwrap();
        for (label, broken) in [
            ("not json", "{".to_string()),
            ("wrong format", good.replace("computharp-mapping", "other")),
            ("future version", good.replace("\"version\": 6", "\"version\": 7")),
            ("missing output", good.replace("output_touchpad_pad", "output_touchpad_padx")),
            ("bad destination", good.replace("cc:74", "cc:300")),
            ("bad voicing", good.replace("polyphonic", "chorus")),
            ("bad surface", good.replace("\"smoothing_ms\": 300", "\"smoothing_ms\": 3")),
            ("bad multitouch guard", good.replace("\"multitouch_guard_ms\": 250", "\"multitouch_guard_ms\": 501")),
        ] {
            std::fs::write(&path, broken).unwrap();
            let error = load(&dir, "ok").unwrap_err();
            assert!(error.contains("ok.json"), "{label}: {error}");
        }
        std::fs::write(dir.join("not valid.txt"), "x").unwrap();
        std::fs::write(dir.join("bad.name.json"), "x").unwrap();
        assert_eq!(list(&dir).unwrap(), ["ok"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn key_label_presets_round_trip_and_legacy_note_labels_remain_supported() {
        let dir = folder("key-labels");
        for labels in KeyLabels::ALL {
            let mut settings = sample();
            settings.keyboard_display.labels = labels;
            save(&dir, labels.key(), &settings).unwrap();
            assert_eq!(load(&dir, labels.key()).unwrap().keyboard_display.labels, labels);
        }
        let path = dir.join("notes.json");
        let mut contents: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        contents["configuration"].as_object_mut().unwrap().remove("key_labels");
        for (value, labels) in [(true, KeyLabels::Notes), (false, KeyLabels::Physical)] {
            contents["configuration"]["note_labels"] = serde_json::json!(value);
            std::fs::write(&path, serde_json::to_string(&contents).unwrap()).unwrap();
            assert_eq!(load(&dir, "notes").unwrap().keyboard_display.labels, labels);
        }
        contents["configuration"]["key_labels"] = serde_json::json!("unknown");
        std::fs::write(&path, serde_json::to_string(&contents).unwrap()).unwrap();
        assert!(load(&dir, "notes").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn external_import_export_round_trip_and_refuse_overwrites() {
        let presets = folder("exchange-presets");
        let source_folder = folder("exchange-files with spaces");
        let imported = folder("exchange-imported");
        let external_file = source_folder.join("nested").join("portable mapping.json");
        std::fs::create_dir_all(external_file.parent().unwrap()).unwrap();

        save(&presets, "Portable", &sample()).unwrap();
        export_file(&presets, "Portable", &external_file).unwrap();
        assert_eq!(import_file(&imported, &external_file).unwrap(), "Portable");
        let loaded = load(&imported, "Portable").unwrap();
        assert_eq!(loaded.touchpad, sample().touchpad);
        assert_eq!(loaded.expression_hz, sample().expression_hz);
        assert_eq!(loaded.pfp_mappings, sample().pfp_mappings);
        assert_eq!(loaded.output_mappings, sample().output_mappings);

        let external_contents = std::fs::read(&external_file).unwrap();
        assert!(export_file(&presets, "Portable", &external_file).unwrap_err().contains("already exists"));
        assert_eq!(std::fs::read(&external_file).unwrap(), external_contents);

        let mut changed = sample();
        changed.expression_hz = 60;
        save(&presets, "Portable", &changed).unwrap();
        assert!(import_file(&imported, &external_file).unwrap_err().contains("already exists"));
        assert_eq!(load(&imported, "Portable").unwrap().expression_hz, 45);

        let invalid_file = source_folder.join("invalid.json");
        std::fs::write(&invalid_file, "{").unwrap();
        assert!(import_file(&imported, &invalid_file).unwrap_err().contains("Invalid mapping"));
        let future_file = source_folder.join("future.json");
        let future_json = String::from_utf8(external_contents)
            .unwrap()
            .replace("\"version\": 6", "\"version\": 7");
        std::fs::write(&future_file, future_json).unwrap();
        assert!(import_file(&imported, &future_file).unwrap_err().contains("unsupported version"));
        assert_eq!(list(&imported).unwrap(), ["Portable"]);

        std::fs::remove_dir_all(presets).unwrap();
        std::fs::remove_dir_all(source_folder).unwrap();
        std::fs::remove_dir_all(imported).unwrap();
    }
    #[test]
    fn mapping_card_presets_round_trip_and_migrate_legacy() {
        use computharp_core::surface_mapping::MappingCard;
        let directory = PathBuf::from(format!("mapping-card-presets-test-{}", std::process::id()));
        let mut settings = Settings::default();
        let id = settings.mapping_library.create("Shared".into(), BowModeView::Pad).unwrap();
        settings.mapping_library.selected = [1, id, id];
        settings.mapping_cards[0] = Some(Vec::new());
        settings.mapping_cards[3] = Some((0..32).map(|index| MappingCard {
            name: format!("Card {index}"), enabled: index % 2 == 0,
            ..MappingCard::default()
        }).collect());
        settings.mapping_cards[3].as_mut().unwrap()[0].slot = Some(140);
        settings.mapping_cards[3].as_mut().unwrap()[0].link = Some(4);
        settings.mapping_cards[0] = Some(vec![settings.mapping_cards[3].as_ref().unwrap()[0].clone()]);
        save(&directory, "cards", &settings).unwrap();
        assert_eq!(load(&directory, "cards").unwrap().mapping_cards, settings.mapping_cards);
        assert_eq!(load(&directory, "cards").unwrap().mapping_library, settings.mapping_library);

        let path = directory.join("cards.json");
        std::fs::write(&path, encode("cards", &settings, false).unwrap()).unwrap();
        assert_eq!(load(&directory, "cards").unwrap().mapping_cards, settings.mapping_cards);
        let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        json["mapping_cards"][3][0]["unexpected"] = serde_json::json!(true);
        std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(load(&directory, "cards").is_err());
        json.as_object_mut().unwrap().remove("mapping_cards");
        json.as_object_mut().unwrap().remove("mapping_library");
        json["version"] = 1.into();
        json.as_object_mut().unwrap().remove("configuration");
        std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(load(&directory, "cards").unwrap().mapping_cards.iter().all(Option::is_none));
        std::fs::remove_dir_all(directory).unwrap();
    }
}
