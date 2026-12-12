use crate::keyboard::{KeyboardId, KeyPressState};
use crate::midi::{OutputDestination, OutputMapping};
use crate::view_model::{BowModeView, ControlSource};
use crate::Instrument;
use std::fmt;
use std::str::FromStr;

pub const NUMPAD_KEYS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ValueSource {
    #[default]
    Fixed,
    X,
    Y,
}

impl ValueSource {
    pub fn label(self) -> &'static str {
        match self { Self::Fixed => "Fixed", Self::X => "X", Self::Y => "Y" }
    }

    pub fn stepped(self, direction: i32) -> Self {
        let index = match self { Self::Fixed => 0, Self::X => 1, Self::Y => 2 };
        [Self::Fixed, Self::X, Self::Y][(index + direction).rem_euclid(3) as usize]
    }

    fn parse(value: &str) -> Result<Self, String> {
        match value { "fixed" => Ok(Self::Fixed), "x" => Ok(Self::X), "y" => Ok(Self::Y),
            _ => Err(format!("Invalid numpad value source: {value}")) }
    }

    fn key(self) -> &'static str {
        match self { Self::Fixed => "fixed", Self::X => "x", Self::Y => "y" }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PadSources {
    pub on: ValueSource,
    pub off: ValueSource,
}

pub fn numpad_index(code: u16) -> Option<usize> {
    match code {
        0x60..=0x69 => Some((code - 0x60) as usize),
        0x6E => Some(10),
        0x6F => Some(11),
        _ => None,
    }
}

pub fn numpad_key_label(index: usize) -> String {
    match index { 10 => ".".into(), 11 => "/".into(), _ => index.to_string() }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumpadBinding {
    #[default]
    Disabled,
    Note { note: u8, velocity: u8, toggle: bool },
    Cc { controller: u8, on: u8, off: u8, toggle: bool },
}

impl NumpadBinding {
    pub fn validate(self) -> Result<(), String> {
        match self {
            Self::Disabled => Ok(()),
            Self::Note { note, velocity, .. } if note <= 127 && (1..=127).contains(&velocity) => Ok(()),
            Self::Cc { controller, on, off, .. }
                if controller <= 127 && on <= 127 && off <= 127 && on != off => Ok(()),
            _ => Err("Invalid numpad note or CC values".into()),
        }
    }

    fn cc(self) -> Option<u8> {
        match self { Self::Cc { controller, .. } => Some(controller), _ => None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NumpadConfig {
    pub keys: [NumpadBinding; NUMPAD_KEYS],
    pub sources: [PadSources; NUMPAD_KEYS],
}

impl NumpadConfig {
    pub fn validate(self) -> Result<(), String> {
        for (binding, sources) in self.keys.into_iter().zip(self.sources) {
            binding.validate()?;
            if (matches!(binding, NumpadBinding::Disabled) && sources != PadSources::default())
                || (matches!(binding, NumpadBinding::Note { .. }) && sources.off != ValueSource::Fixed)
            {
                return Err("Invalid numpad value sources for binding".into());
            }
        }
        Ok(())
    }
}

impl fmt::Display for NumpadConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "midi")?;
        for (index, key) in self.keys.into_iter().enumerate() {
            match key {
                NumpadBinding::Disabled => write!(f, ";off")?,
                NumpadBinding::Note { note, velocity, toggle } => {
                    write!(f, ";note:{note}:{velocity}:{toggle}")?;
                    if self.sources[index].on != ValueSource::Fixed {
                        write!(f, ":{}", self.sources[index].on.key())?;
                    }
                }
                NumpadBinding::Cc { controller, on, off, toggle } => {
                    write!(f, ";cc:{controller}:{on}:{off}:{toggle}")?;
                    if self.sources[index] != PadSources::default() {
                        write!(f, ":{}:{}", self.sources[index].on.key(), self.sources[index].off.key())?;
                    }
                }
            }
        }
        Ok(())
    }
}

impl FromStr for NumpadConfig {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let fields = text.split(';').collect::<Vec<_>>();
        if fields.len() != 11 && fields.len() != NUMPAD_KEYS + 1 {
            return Err("Numpad mapping requires a mode and ten or twelve keys".into());
        }
        match fields[0] { "midi" | "scale" => {}, _ => return Err("Invalid numpad mode".into()) };
        let mut keys = [NumpadBinding::Disabled; NUMPAD_KEYS];
        let mut sources = [PadSources::default(); NUMPAD_KEYS];
        for (index, field) in fields[1..].iter().enumerate() {
            let parts = field.split(':').collect::<Vec<_>>();
            let number = |value: &str| value.parse::<u8>().map_err(|_| "Invalid numpad MIDI value");
            let toggle = |value: &str| value.parse::<bool>().map_err(|_| "Invalid numpad toggle");
            keys[index] = match parts.as_slice() {
                ["off"] => NumpadBinding::Disabled,
                ["note", note, velocity, mode] => NumpadBinding::Note {
                    note: number(note)?, velocity: number(velocity)?, toggle: toggle(mode)?,
                },
                ["note", note, velocity, mode, source] => {
                    sources[index].on = ValueSource::parse(source)?;
                    NumpadBinding::Note { note: number(note)?, velocity: number(velocity)?, toggle: toggle(mode)? }
                },
                ["cc", controller, on, off, mode] => NumpadBinding::Cc {
                    controller: number(controller)?, on: number(on)?, off: number(off)?, toggle: toggle(mode)?,
                },
                ["cc", controller, on, off, mode, on_source, off_source] => {
                    sources[index] = PadSources { on: ValueSource::parse(on_source)?, off: ValueSource::parse(off_source)? };
                    NumpadBinding::Cc { controller: number(controller)?, on: number(on)?, off: number(off)?, toggle: toggle(mode)? }
                },
                _ => return Err(format!("Invalid numpad key {index}")),
            };
        }
        let config = Self { keys, sources };
        config.validate()?;
        Ok(config)
    }
}

#[derive(Default)]
pub(crate) struct NumpadState {
    configs: [NumpadConfig; 2],
    down: [[bool; NUMPAD_KEYS]; 2],
    active: [[bool; NUMPAD_KEYS]; 2],
    blocked: [[bool; NUMPAD_KEYS]; 2],
    last_cc: [[Option<u8>; NUMPAD_KEYS]; 2],
}

pub fn validate_numpad_configurations(
    configs: [NumpadConfig; 2], mappings: [OutputMapping; 6], multiplayer: bool,
) -> Result<(), String> {
    for config in configs { config.validate()?; }
    for player in 0..2 {
        for digit in 0..NUMPAD_KEYS {
            let Some(cc) = configs[player].keys[digit].cc() else { continue };
            for other_player in 0..2 {
                if multiplayer && other_player != player { continue; }
                for other_digit in 0..NUMPAD_KEYS {
                    if (other_player, other_digit) > (player, digit)
                        && configs[other_player].keys[other_digit].cc() == Some(cc)
                    {
                        return Err(format!("CC{cc} is assigned to multiple numpad keys on the same channel"));
                    }
                }
            }
            for ((_, source), mapping) in BowModeView::MAPPING_SLOTS.into_iter().zip(mappings) {
                if multiplayer && source.index() != player { continue; }
                if [mapping.expression, mapping.modulation, mapping.multitouch_distance, mapping.multitouch_area]
                    .contains(&OutputDestination::Cc(cc))
                {
                    return Err(format!("CC{cc} conflicts with a controller output mapping"));
                }
            }
        }
    }
    Ok(())
}

impl Instrument {
    pub fn numpad_configs(&self) -> [NumpadConfig; 2] { self.numpad.configs }

    pub fn set_numpad_configs(&mut self, configs: [NumpadConfig; 2]) -> Result<(), String> {
        validate_numpad_configurations(configs, self.output_mappings(), self.multiplayer_enabled())?;
        if configs != self.numpad.configs {
            self.reset_numpad();
            self.numpad.configs = configs;
        }

        Ok(())
    }

    pub(crate) fn numpad_has_active(&self) -> bool {
        self.numpad.active.iter().flatten().any(|active| *active)
    }

    pub(crate) fn process_numpad_key(&mut self, id: KeyboardId, digit: usize, state: KeyPressState) -> bool {
        let player = match id { KeyboardId::Primary => 0, KeyboardId::Secondary => 1, KeyboardId::NaK => return false };
        let down = state == KeyPressState::Down;
        let previous = self.numpad.down[player][digit];
        self.numpad.down[player][digit] = down;
        let blocked = self.numpad.blocked[player][digit];
        if !down && blocked {
            self.numpad.blocked[player][digit] = false;
        }
        if self.console_active() {
            if down { self.numpad.blocked[player][digit] = true; }
            return false;
        }
        if previous == down || blocked { return true; }
        let binding = self.numpad.configs[player].keys[digit];
        let toggle = match binding {
            NumpadBinding::Disabled => return true,
            NumpadBinding::Note { toggle, .. } | NumpadBinding::Cc { toggle, .. } => toggle,
        };
        let desired = if toggle {
            if !down { return true; }
            !self.numpad.active[player][digit]
        } else { down };
        if !desired && !self.numpad.active[player][digit] { return true; }
        if desired {
            let source = self.numpad.configs[player].sources[digit].on;
            if self.numpad_value(player, source, 127, 127).is_none() {
                return true;
            }
        }
        self.numpad.active[player][digit] = desired;
        self.send_numpad(player, digit, binding, desired, false);
        true
    }

    fn numpad_value(&self, player: usize, source: ValueSource, fixed: u8, keyboard_default: u8) -> Option<u8> {
        if source == ValueSource::Fixed { return Some(fixed); }
        let controller = Self::player_source(player);
        let mode = if self.multiplayer.active_player == Some(player) { self.bow_mode }
            else { self.mode_for_source(controller) };
        if mode == BowModeView::Off { return Some(keyboard_default); }
        self.numpad_axis(controller, source == ValueSource::X)
    }

    fn send_numpad(&mut self, player: usize, digit: usize, binding: NumpadBinding, active: bool, safety: bool) {
        let sources = self.numpad.configs[player].sources[digit];
        let value = match binding {
            NumpadBinding::Note { velocity, .. } if active =>
                self.numpad_value(player, sources.on, velocity, 127).map(|value| value.max(1)),
            NumpadBinding::Cc { on, .. } if active =>
                self.numpad_value(player, sources.on, on, 127),
            NumpadBinding::Cc { off, .. } =>
                Some(if safety && sources.off != ValueSource::Fixed { 0 }
                    else { self.numpad_value(player, sources.off, off, 0).unwrap_or(0) }),
            _ => None,
        };
        let previous = self.selected_surface();
        if self.multiplayer_enabled() { self.select_surface(Self::player_source(player)); }
        let owner = (player * NUMPAD_KEYS + digit) as u8;
        match binding {
            NumpadBinding::Disabled => {}
            NumpadBinding::Note { note, .. } => {
                if active { self.midi_port.note_on_key(owner, note, value.expect("validated pad value")); }
                else { self.midi_port.note_off_key(owner, note); }
            }
            NumpadBinding::Cc { controller, .. } => {
                self.midi_port.cancel_numpad_cc_live(owner);
                let value = value.expect("CC value");
                self.midi_port.set_control_change(controller, value);
                self.numpad.last_cc[player][digit] = active.then_some(value);
            }
        }
        if self.multiplayer_enabled() { self.select_surface(previous); }
    }

    pub(crate) fn update_numpad_axes(&mut self, source: ControlSource) {
        let player = source.index();
        for digit in 0..NUMPAD_KEYS {
            if !self.numpad.active[player][digit] { continue; }
            let NumpadBinding::Cc { controller, .. } = self.numpad.configs[player].keys[digit] else { continue };
            let source = self.numpad.configs[player].sources[digit].on;
            if source == ValueSource::Fixed { continue; }
            let Some(value) = self.numpad_value(player, source, 127, 127) else { continue };
            if self.numpad.last_cc[player][digit] == Some(value) { continue; }
            let previous = self.selected_surface();
            if self.multiplayer_enabled() { self.select_surface(Self::player_source(player)); }
            self.midi_port.set_numpad_cc_live((player * NUMPAD_KEYS + digit) as u8, controller, value);
            if self.multiplayer_enabled() { self.select_surface(previous); }
            self.numpad.last_cc[player][digit] = Some(value);
        }
    }

    pub fn reset_numpad(&mut self) {
        for player in 0..2 { self.reset_numpad_player(player); }
    }

    pub(crate) fn reset_numpad_player(&mut self, player: usize) {
        for digit in 0..NUMPAD_KEYS {
            if self.numpad.active[player][digit] {
                self.numpad.active[player][digit] = false;
                let binding = self.numpad.configs[player].keys[digit];
                self.send_numpad(player, digit, binding, false, true);
            }
            if self.numpad.down[player][digit] { self.numpad.blocked[player][digit] = true; }
        }
    }

    pub(crate) fn forget_numpad_player(&mut self, player: usize) {
        self.reset_numpad_player(player);
        self.numpad.down[player] = [false; NUMPAD_KEYS];
        self.numpad.blocked[player] = [false; NUMPAD_KEYS];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_modes_preserve_ten_bindings_and_new_keys_default_to_disabled() {
        for mode in ["scale", "midi"] {
            let legacy = format!("{mode};note:98:100:false;cc:8:127:0:true;off;off;off;off;off;off;off;off");
            let mut config: NumpadConfig = legacy.parse().unwrap();
            assert_eq!(config.keys[0], NumpadBinding::Note { note: 98, velocity: 100, toggle: false });
            assert_eq!(config.keys[1], NumpadBinding::Cc { controller: 8, on: 127, off: 0, toggle: true });
            assert_eq!(config.keys[10..], [NumpadBinding::Disabled; 2]);
            assert_eq!(config.sources, [PadSources::default(); NUMPAD_KEYS]);
            config.keys[11] = NumpadBinding::Note { note: 127, velocity: 1, toggle: true };
            assert_eq!(config.to_string().parse::<NumpadConfig>().unwrap(), config);
        }
    }

    #[test]
    fn axis_sources_round_trip_and_unused_sources_are_rejected() {
        let mut config = NumpadConfig::default();
        config.keys[1] = NumpadBinding::Note { note: 98, velocity: 100, toggle: true };
        config.sources[1].on = ValueSource::Y;
        config.keys[10] = NumpadBinding::Cc { controller: 8, on: 127, off: 0, toggle: false };
        config.sources[10] = PadSources { on: ValueSource::X, off: ValueSource::Y };
        assert_eq!(config.to_string().parse::<NumpadConfig>().unwrap(), config);
        config.sources[0].on = ValueSource::X;
        assert!(config.validate().is_err());
    }
}
