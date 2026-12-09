//! Named mapping presets: the whole control setup stored as one JSON file each.

use crate::settings::{Settings, MAPPING_KEYS, OUTPUT_KEYS};
use computharp_core::midi::OutputMapping;
use computharp_core::output_guard::validate_rate;
use computharp_core::pfp::{AxisInversion, PfpConfig, TouchpadSettings};
use computharp_core::view_model::GuitarVoicing;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const FORMAT: &str = "computharp-mapping";
const VERSION: u32 = 1;
const MAX_NAME_CHARS: usize = 40;

#[derive(Serialize, Deserialize)]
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
    touchpad_invert_x: bool,
    #[serde(default)]
    touchpad_invert_y: bool,
    #[serde(default)]
    pmp_invert_x: bool,
    #[serde(default)]
    pmp_invert_y: bool,
    #[serde(default)]
    numpads: Option<[String; 2]>,
}

#[derive(Serialize, Deserialize)]
struct Surface {
    sensitivity: f64,
    smoothing_ms: u16,
    border_deadzone_percent: u16,
}

#[derive(Serialize, Deserialize)]
struct Input {
    channel: u8,
    x_cc: u8,
    y_cc: u8,
}

#[derive(Serialize, Deserialize)]
struct Output {
    expression: String,
    modulation: String,
    #[serde(default = "disabled_output")]
    multitouch_distance: String,
    #[serde(default = "disabled_output")]
    multitouch_area: String,
}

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
    let text = encode(&name, settings)?;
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

fn encode(name: &str, settings: &Settings) -> Result<String, String> {
    validate(settings)?;
    let contents = MappingFile {
        format: FORMAT.into(),
        version: VERSION,
        name: name.to_string(),
        surface: Surface {
            sensitivity: settings.touchpad.sensitivity,
            smoothing_ms: settings.touchpad.smoothing_ms,
            border_deadzone_percent: settings.touchpad.border_deadzone_percent,
        },
        guard_hz: settings.expression_hz,
        guitar_voicing: match settings.guitar_voicing {
            GuitarVoicing::FullPolyphony => "polyphonic",
            GuitarVoicing::RowMonophony => "per_row",
        }.into(),
        inputs: MAPPING_KEYS.iter().zip(settings.pfp_mappings).map(|(key, config)| {
            (key.to_string(), Input { channel: config.channel, x_cc: config.x_cc, y_cc: config.y_cc })
        }).collect(),
        outputs: OUTPUT_KEYS.iter().zip(settings.output_mappings).map(|(key, mapping)| {
            (key.to_string(), Output {
                expression: mapping.expression.to_string(), modulation: mapping.modulation.to_string(),
                multitouch_distance: mapping.multitouch_distance.to_string(),
                multitouch_area: mapping.multitouch_area.to_string(),
            })
        }).collect(),
        touchpad_invert_x: settings.axis_inversions[0].invert_x,
        touchpad_invert_y: settings.axis_inversions[0].invert_y,
        pmp_invert_x: settings.axis_inversions[1].invert_x,
        pmp_invert_y: settings.axis_inversions[1].invert_y,
        numpads: Some(settings.numpads.map(|config| config.to_string())),
    };
    serde_json::to_string_pretty(&contents).map_err(|error| error.to_string())
}

fn validate(settings: &Settings) -> Result<(), String> {
    settings.touchpad.validate()?;
    validate_rate(settings.expression_hz)?;
    settings.pfp_mappings.iter().try_for_each(|config| config.validate())?;
    computharp_core::numpad::validate_numpad_configurations(settings.numpads, settings.output_mappings, settings.multiplayer_enabled)?;
    settings.output_mappings.iter()
        .zip(computharp_core::view_model::BowModeView::MAPPING_SLOTS)
        .try_for_each(|(mapping, (_, source))| mapping.validate_for_source(source))
}

pub fn load(directory: &Path, name: &str) -> Result<Settings, String> {
    let path = file(directory, name)?;
    read_mapping(&path).map(|(_, settings)| settings)
}

fn read_mapping(path: &Path) -> Result<(String, Settings), String> {
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let invalid = |error: String| format!("Invalid mapping {}: {error}", path.display());
    let contents: MappingFile = serde_json::from_str(&text).map_err(|error| invalid(error.to_string()))?;
    if contents.format != FORMAT {
        return Err(invalid(format!("not a {FORMAT} file")));
    }
    if contents.version != VERSION {
        return Err(invalid(format!("unsupported version {}", contents.version)));
    }
    let name = validate_name(&contents.name).map_err(&invalid)?;
    let take_input = |key: &str| contents.inputs.get(key).map(|input| PfpConfig {
        channel: input.channel, x_cc: input.x_cc, y_cc: input.y_cc,
    }).ok_or_else(|| invalid(format!("missing input {key}")));
    let mut pfp_mappings = [PfpConfig::default(); 3];
    for (slot, key) in MAPPING_KEYS.iter().enumerate() {
        pfp_mappings[slot] = take_input(key)?;
    }
    let mut output_mappings = [OutputMapping::default(); 6];
    for (slot, key) in OUTPUT_KEYS.iter().enumerate() {
        let output = contents.outputs.get(*key).ok_or_else(|| invalid(format!("missing output {key}")))?;
        output_mappings[slot] = OutputMapping {
            expression: output.expression.parse().map_err(&invalid)?,
            modulation: output.modulation.parse().map_err(&invalid)?,
            multitouch_distance: output.multitouch_distance.parse().map_err(&invalid)?,
            multitouch_area: output.multitouch_area.parse().map_err(&invalid)?,
        };
    }
    let mut settings = Settings {
        touchpad: TouchpadSettings {
            sensitivity: contents.surface.sensitivity,
            smoothing_ms: contents.surface.smoothing_ms,
            border_deadzone_percent: contents.surface.border_deadzone_percent,
        },
        expression_hz: contents.guard_hz,
        pfp_mappings,
        output_mappings,
        numpads: match contents.numpads {
            Some(values) => [values[0].parse().map_err(&invalid)?, values[1].parse().map_err(&invalid)?],
            None => Default::default(),
        },
        multiplayer_enabled: true,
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
    validate(&settings).map_err(invalid)?;
    settings.multiplayer_enabled = false;
    Ok((name, settings))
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
    let (name, settings) = read_mapping(source)?;
    let target = file(directory, &name)?;
    let contents = encode(&name, &settings).map_err(|error| format!("Invalid mapping {}: {error}", source.display()))?;
    write_new(&target, contents.as_bytes(), true)?;
    Ok(name)
}

/// Exports a saved preset without overwriting an existing file.
pub fn export_file(directory: &Path, name: &str, target: &Path) -> Result<(), String> {
    let name = validate_name(name)?;
    let settings = load(directory, &name)?;
    let contents = encode(&name, &settings)?;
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
    let settings = load(directory, from)?;
    let name = validate_name(to)?;
    save(directory, &name, &settings)?;
    delete(directory, from)?;
    Ok(name)
}

pub fn duplicate(directory: &Path, from: &str, to: &str) -> Result<String, String> {
    let target = file(directory, to)?;
    if target.exists() {
        return Err(format!("A mapping named '{}' already exists", validate_name(to)?));
    }
    let settings = load(directory, from)?;
    let name = validate_name(to)?;
    save(directory, &name, &settings)?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use computharp_core::midi::OutputDestination;
    use computharp_core::numpad::{NumpadBinding, NumpadConfig};

    fn sample() -> Settings {
        let mut numpads = [NumpadConfig::default(); 2];
        numpads[0].midi = true;
        numpads[0].keys[3] = NumpadBinding::Cc { controller: 30, on: 100, off: 10, toggle: true };
        numpads[1].keys[4] = NumpadBinding::Note { note: 0, velocity: 60, toggle: false };
        Settings {
            numpads,
            keyboard_display: Default::default(),
            guitar_voicing: GuitarVoicing::FullPolyphony,
            touchpad: TouchpadSettings { sensitivity: 2.4, smoothing_ms: 300, border_deadzone_percent: 10 },
            expression_hz: 45,
            axis_inversions: [
                AxisInversion { invert_x: true, invert_y: false },
                AxisInversion { invert_x: false, invert_y: true },
            ],
            pfp_mappings: [
                PfpConfig { channel: 2, x_cc: 20, y_cc: 21 },
                PfpConfig { channel: 3, x_cc: 30, y_cc: 31 },
                PfpConfig { channel: 4, x_cc: 70, y_cc: 71 },
            ],
            output_mappings: [
                OutputMapping { expression: OutputDestination::PitchBend, modulation: OutputDestination::ChannelPressure, ..Default::default() },
                OutputMapping { expression: OutputDestination::Cc(74), modulation: OutputDestination::Disabled, ..Default::default() },
                OutputMapping::default(), OutputMapping::default(), OutputMapping::default(),
                OutputMapping { expression: OutputDestination::Cc(7), modulation: OutputDestination::Cc(2),
                    multitouch_distance: OutputDestination::PitchBend, multitouch_area: OutputDestination::ChannelPressure },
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
        assert_eq!((loaded.expression_hz, loaded.guitar_voicing), (45, GuitarVoicing::FullPolyphony));
        assert_eq!(loaded.pfp_mappings, settings.pfp_mappings);
        assert_eq!(loaded.output_mappings, settings.output_mappings);
        assert_eq!(loaded.axis_inversions, settings.axis_inversions);
        assert_eq!(loaded.numpads, settings.numpads);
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
    fn legacy_presets_default_multitouch_bindings_to_disabled_and_reject_invalid_new_fields() {
        let dir = folder("multitouch-compat");
        save(&dir, "legacy", &sample()).unwrap();
        let path = dir.join("legacy.json");
        let mut contents: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for key in ["touchpad_invert_x", "touchpad_invert_y", "pmp_invert_x", "pmp_invert_y"] {
            contents.as_object_mut().unwrap().remove(key);
        }
        contents.as_object_mut().unwrap().remove("numpads");
        for output in contents["outputs"].as_object_mut().unwrap().values_mut() {
            let output = output.as_object_mut().unwrap();
            output.remove("multitouch_distance");
            output.remove("multitouch_area");
        }
        std::fs::write(&path, serde_json::to_string(&contents).unwrap()).unwrap();
        let loaded = load(&dir, "legacy").unwrap();
        assert_eq!(loaded.axis_inversions, [AxisInversion::default(); 2]);
        assert_eq!(loaded.numpads, [NumpadConfig::default(); 2]);
        for (old, actual) in sample().output_mappings.into_iter().zip(loaded.output_mappings) {
            assert_eq!((actual.expression, actual.modulation), (old.expression, old.modulation));
            assert_eq!((actual.multitouch_distance, actual.multitouch_area),
                (OutputDestination::Disabled, OutputDestination::Disabled));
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
            ("future version", good.replace("\"version\": 1", "\"version\": 2")),
            ("missing output", good.replace("output_touchpad_pad", "output_touchpad_padx")),
            ("bad destination", good.replace("cc:74", "cc:300")),
            ("bad voicing", good.replace("polyphonic", "chorus")),
            ("bad surface", good.replace("\"smoothing_ms\": 300", "\"smoothing_ms\": 3")),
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
            .replace("\"version\": 1", "\"version\": 2");
        std::fs::write(&future_file, future_json).unwrap();
        assert!(import_file(&imported, &future_file).unwrap_err().contains("unsupported version"));
        assert_eq!(list(&imported).unwrap(), ["Portable"]);

        std::fs::remove_dir_all(presets).unwrap();
        std::fs::remove_dir_all(source_folder).unwrap();
        std::fs::remove_dir_all(imported).unwrap();
    }
}
