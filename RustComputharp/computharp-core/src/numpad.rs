use crate::keyboard::{KeyboardId, KeyPressState};
use crate::midi::{OutputDestination, OutputMapping};
use crate::view_model::BowModeView;
use crate::Instrument;
use std::fmt;
use std::str::FromStr;

pub const NUMPAD_KEYS: usize = 12;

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
}

impl NumpadConfig {
    pub fn validate(self) -> Result<(), String> {
        self.keys.into_iter().try_for_each(NumpadBinding::validate)
    }
}

impl fmt::Display for NumpadConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "midi")?;
        for key in self.keys {
            match key {
                NumpadBinding::Disabled => write!(f, ";off")?,
                NumpadBinding::Note { note, velocity, toggle } =>
                    write!(f, ";note:{note}:{velocity}:{toggle}")?,
                NumpadBinding::Cc { controller, on, off, toggle } =>
                    write!(f, ";cc:{controller}:{on}:{off}:{toggle}")?,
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
        for (index, field) in fields[1..].iter().enumerate() {
            let parts = field.split(':').collect::<Vec<_>>();
            let number = |value: &str| value.parse::<u8>().map_err(|_| "Invalid numpad MIDI value");
            let toggle = |value: &str| value.parse::<bool>().map_err(|_| "Invalid numpad toggle");
            keys[index] = match parts.as_slice() {
                ["off"] => NumpadBinding::Disabled,
                ["note", note, velocity, mode] => NumpadBinding::Note {
                    note: number(note)?, velocity: number(velocity)?, toggle: toggle(mode)?,
                },
                ["cc", controller, on, off, mode] => NumpadBinding::Cc {
                    controller: number(controller)?, on: number(on)?, off: number(off)?, toggle: toggle(mode)?,
                },
                _ => return Err(format!("Invalid numpad key {index}")),
            };
        }
        let config = Self { keys };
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
        self.numpad.active[player][digit] = desired;
        self.send_numpad(player, digit, binding, desired);
        true
    }

    fn send_numpad(&mut self, player: usize, digit: usize, binding: NumpadBinding, active: bool) {
        let previous = self.selected_surface();
        if self.multiplayer_enabled() { self.select_surface(Self::player_source(player)); }
        let owner = (player * NUMPAD_KEYS + digit) as u8;
        match binding {
            NumpadBinding::Disabled => {}
            NumpadBinding::Note { note, velocity, .. } => {
                if active { self.midi_port.note_on_key(owner, note, velocity); }
                else { self.midi_port.note_off_key(owner, note); }
            }
            NumpadBinding::Cc { controller, on, off, .. } =>
                self.midi_port.set_control_change(controller, if active { on } else { off }),
        }
        if self.multiplayer_enabled() { self.select_surface(previous); }
    }

    pub fn reset_numpad(&mut self) {
        for player in 0..2 { self.reset_numpad_player(player); }
    }

    pub(crate) fn reset_numpad_player(&mut self, player: usize) {
        for digit in 0..NUMPAD_KEYS {
            if self.numpad.active[player][digit] {
                self.numpad.active[player][digit] = false;
                let binding = self.numpad.configs[player].keys[digit];
                self.send_numpad(player, digit, binding, false);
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
            config.keys[11] = NumpadBinding::Note { note: 127, velocity: 1, toggle: true };
            assert_eq!(config.to_string().parse::<NumpadConfig>().unwrap(), config);
        }
    }
}
