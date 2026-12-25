use crate::keyboard::{KeyboardId, KeyPressState};
use crate::midi::{NumpadRoute, OutputDestination, OutputMapping};
use crate::view_model::{BowModeView, ControlSource};
use crate::Instrument;
use std::fmt;
use std::str::FromStr;

pub const NUMPAD_KEYS: usize = 19;
pub const CARD_KEYS: usize = 11;
pub const MAX_PAD_NAME_CHARS: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PadAppearance {
    pub name: String,
    pub color: Option<[u8; 3]>,
}

impl PadAppearance {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.chars().count() > MAX_PAD_NAME_CHARS || self.name.chars().any(char::is_control) {
            return Err(format!("Numpad names must be at most {MAX_PAD_NAME_CHARS} printable characters"));
        }
        Ok(())
    }
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CcEvents {
    pub on: bool,
    pub off: bool,
}

impl Default for CcEvents {
    fn default() -> Self { Self { on: true, off: false } }
}

pub fn numpad_index(code: u16) -> Option<usize> {
    match code {
        0x60..=0x69 => Some((code - 0x60) as usize),
        0x6E => Some(10),
        0x6F => Some(11),
        0x6A => Some(12),
        0x6D => Some(13),
        0x6B => Some(14),
        0x24 => Some(15),
        0x23 => Some(16),
        0x90 => Some(17),
        crate::input::NUMPAD_ENTER => Some(18),
        _ => None,
    }
}

pub fn numpad_key_label(index: usize) -> String {
    match index {
        10 => ".".into(), 11 => "/".into(), 12 => "*".into(), 13 => "-".into(),
        14 => "+".into(), 15 => "Home".into(), 16 => "End".into(),
        17 => "Num Lock".into(), 18 => "Enter".into(), _ => index.to_string(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumpadBinding {
    #[default]
    Disabled,
    Note { note: u8, velocity: u8, toggle: bool },
    Cc { controller: u8, on: u8, off: u8, toggle: bool },
    Bank { selection: MidiSelection },
    Program { selection: MidiSelection },
    Pattern { id: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiSelection {
    Previous,
    Next,
    Set(u8),
}

impl MidiSelection {
    pub fn label(self) -> String {
        match self {
            Self::Previous => "Previous".into(),
            Self::Next => "Next".into(),
            Self::Set(value) => value.to_string(),
        }
    }

    pub fn stepped(self, delta: i32) -> Self {
        let current = match self { Self::Previous => 0, Self::Next => 1, Self::Set(value) => i32::from(value) + 2 };
        match (current + delta).clamp(0, 129) {
            0 => Self::Previous,
            1 => Self::Next,
            value => Self::Set((value - 2) as u8),
        }
    }

    fn apply(self, current: u8) -> u8 {
        match self {
            Self::Previous => current.wrapping_add(127) % 128,
            Self::Next => current.wrapping_add(1) % 128,
            Self::Set(value) => value,
        }
    }

    fn key(self) -> String {
        match self { Self::Previous => "previous".into(), Self::Next => "next".into(), Self::Set(value) => value.to_string() }
    }

    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "previous" => Ok(Self::Previous),
            "next" => Ok(Self::Next),
            _ => value.parse::<u8>().ok().filter(|value| *value <= 127).map(Self::Set)
                .ok_or_else(|| "Invalid bank or program selection".into()),
        }
    }
}

impl NumpadBinding {
    pub fn validate(self) -> Result<(), String> {
        match self {
            Self::Disabled => Ok(()),
            Self::Note { note, velocity, .. } if note <= 127 && (1..=127).contains(&velocity) => Ok(()),
            Self::Cc { controller, on, off, .. }
                if controller <= 127 && on <= 127 && off <= 127 && on != off => Ok(()),
            Self::Bank { selection } | Self::Program { selection }
                if !matches!(selection, MidiSelection::Set(128..=255)) => Ok(()),
            Self::Pattern { id } if id != 0 => Ok(()),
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
    pub cc_events: [CcEvents; NUMPAD_KEYS],
}

impl NumpadConfig {
    pub fn validate(self) -> Result<(), String> {
        for ((binding, sources), events) in self.keys.into_iter().zip(self.sources).zip(self.cc_events) {
            binding.validate()?;
            if (matches!(binding, NumpadBinding::Disabled | NumpadBinding::Bank { .. } | NumpadBinding::Program { .. } | NumpadBinding::Pattern { .. })
                    && sources != PadSources::default())
                || (matches!(binding, NumpadBinding::Note { .. }) && sources.off != ValueSource::Fixed)
                || (!matches!(binding, NumpadBinding::Cc { .. }) && events != CcEvents::default())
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
                    if self.cc_events[index] != (CcEvents { on: true, off: true }) {
                        write!(f, ":{}:{}:{}:{}", self.sources[index].on.key(), self.sources[index].off.key(),
                            self.cc_events[index].on, self.cc_events[index].off)?;
                    } else if self.sources[index] != PadSources::default() {
                        write!(f, ":{}:{}", self.sources[index].on.key(), self.sources[index].off.key())?;
                    }
                }
                NumpadBinding::Bank { selection } => write!(f, ";bank:{}", selection.key())?,
                NumpadBinding::Program { selection } => write!(f, ";program:{}", selection.key())?,
                NumpadBinding::Pattern { id } => write!(f, ";pattern:{id}")?,
            }
        }
        Ok(())
    }
}

impl FromStr for NumpadConfig {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let fields = text.split(';').collect::<Vec<_>>();
        if ![11, 13, 18, NUMPAD_KEYS + 1].contains(&fields.len()) {
            return Err("Numpad mapping requires a mode and ten, twelve, seventeen or nineteen keys".into());
        }
        match fields[0] { "midi" | "scale" => {}, _ => return Err("Invalid numpad mode".into()) };
        let mut keys = [NumpadBinding::Disabled; NUMPAD_KEYS];
        let mut sources = [PadSources::default(); NUMPAD_KEYS];
        let mut cc_events = [CcEvents::default(); NUMPAD_KEYS];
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
                    cc_events[index] = CcEvents { on: true, off: true };
                    NumpadBinding::Cc { controller: number(controller)?, on: number(on)?, off: number(off)?, toggle: toggle(mode)? }
                },
                ["cc", controller, on, off, mode, on_source, off_source, send_on, send_off] => {
                    sources[index] = PadSources { on: ValueSource::parse(on_source)?, off: ValueSource::parse(off_source)? };
                    cc_events[index] = CcEvents { on: toggle(send_on)?, off: toggle(send_off)? };
                    NumpadBinding::Cc { controller: number(controller)?, on: number(on)?, off: number(off)?, toggle: toggle(mode)? }
                },
                ["bank", selection] => NumpadBinding::Bank { selection: MidiSelection::parse(selection)? },
                ["program", selection] => NumpadBinding::Program { selection: MidiSelection::parse(selection)? },
                ["pattern", id] => NumpadBinding::Pattern {
                    id: id.parse::<u64>().map_err(|_| "Invalid arpeggiator pattern ID")?,
                },
                _ => return Err(format!("Invalid numpad key {index}")),
            };
            if matches!(parts.as_slice(), ["cc", _, _, _, _]) {
                cc_events[index] = CcEvents { on: true, off: true };
            }
        }
        let config = Self { keys, sources, cc_events };
        config.validate()?;
        Ok(config)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumpadCard {
    pub id: u64,
    pub name: String,
    pub player: usize,
    pub config: NumpadConfig,
    pub appearance: [PadAppearance; NUMPAD_KEYS],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumpadDeck {
    pub cards: Vec<NumpadCard>,
    pub selected: [u64; 2],
    pub fixed: [NumpadConfig; 2],
    pub fixed_appearance: [[PadAppearance; NUMPAD_KEYS]; 2],
}

impl Default for NumpadDeck {
    fn default() -> Self {
        Self {
            cards: (0..2).map(|player| NumpadCard {
                id: player as u64 + 1, name: format!("KB{} default", player + 1), player,
                config: Default::default(), appearance: Default::default(),
            }).collect(),
            selected: [1, 2], fixed: Default::default(), fixed_appearance: Default::default(),
        }
    }
}

impl NumpadDeck {
    pub fn validate_patterns(&self, patterns: &[crate::arpeggiator::SavedPattern]) -> Result<(), String> {
        for config in self.cards.iter().map(|card| &card.config).chain(self.fixed.iter()) {
            for binding in config.keys {
                if let NumpadBinding::Pattern { id } = binding {
                    if !patterns.iter().any(|pattern| pattern.id == id) {
                        return Err(format!("Keypad references missing arpeggiator pattern {id}"));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn from_legacy(configs: [NumpadConfig; 2], appearance: [[PadAppearance; NUMPAD_KEYS]; 2]) -> Self {
        let mut deck = Self::default();
        for player in 0..2 {
            for index in 0..NUMPAD_KEYS {
                let (config, look) = if index < CARD_KEYS {
                    let card = &mut deck.cards[player];
                    (&mut card.config, &mut card.appearance)
                } else {
                    (&mut deck.fixed[player], &mut deck.fixed_appearance[player])
                };
                config.keys[index] = configs[player].keys[index];
                config.sources[index] = configs[player].sources[index];
                config.cc_events[index] = configs[player].cc_events[index];
                look[index] = appearance[player][index].clone();
            }
        }
        deck
    }

    pub fn validate(&self) -> Result<(), String> {
        for (index, card) in self.cards.iter().enumerate() {
            if card.id == 0 || card.player >= 2 || self.cards[..index].iter().any(|other| other.id == card.id) {
                return Err("Invalid or duplicate keypad card identity/keyboard".into());
            }
            PadAppearance { name: card.name.clone(), color: None }.validate()?;
            if card.name.trim().is_empty() { return Err("Type a keypad card name".into()); }
            card.config.validate()?;
            for look in &card.appearance { look.validate()?; }
            for key in CARD_KEYS..NUMPAD_KEYS {
                if card.config.keys[key] != NumpadBinding::Disabled
                    || card.config.sources[key] != PadSources::default()
                    || card.config.cc_events[key] != CcEvents::default()
                    || card.appearance[key] != PadAppearance::default()
                { return Err("Card cannot contain fixed-key assignments".into()); }
            }
        }
        for player in 0..2 {
            if !self.cards.iter().any(|card| card.id == self.selected[player] && card.player == player) {
                return Err("Each keyboard needs an assigned, selected keypad card".into());
            }
            self.fixed[player].validate()?;
            for look in &self.fixed_appearance[player] { look.validate()?; }
            for key in 0..CARD_KEYS {
                if self.fixed[player].keys[key] != NumpadBinding::Disabled
                    || self.fixed[player].sources[key] != PadSources::default()
                    || self.fixed[player].cc_events[key] != CcEvents::default()
                    || self.fixed_appearance[player][key] != PadAppearance::default()
                { return Err("Fixed mappings cannot contain card-key assignments".into()); }
            }
        }
        Ok(())
    }

    pub fn effective(&self) -> ([NumpadConfig; 2], [[PadAppearance; NUMPAD_KEYS]; 2]) {
        let mut configs = self.fixed;
        let mut appearance = self.fixed_appearance.clone();
        for player in 0..2 {
            if let Some(card) = self.cards.iter().find(|card| card.id == self.selected[player] && card.player == player) {
                for key in 0..CARD_KEYS {
                    configs[player].keys[key] = card.config.keys[key];
                    configs[player].sources[key] = card.config.sources[key];
                    configs[player].cc_events[key] = card.config.cc_events[key];
                    appearance[player][key] = card.appearance[key].clone();
                }
            }
        }
        (configs, appearance)
    }
}

#[derive(Default)]
pub(crate) struct NumpadState {
    deck: NumpadDeck,
    configs: [NumpadConfig; 2],
    down: [[bool; NUMPAD_KEYS]; 2],
    active: [[bool; NUMPAD_KEYS]; 2],
    blocked: [[bool; NUMPAD_KEYS]; 2],
    last_cc: [[Option<u8>; NUMPAD_KEYS]; 2],
    routes: [NumpadRoute; 2],
    appearance: [[PadAppearance; NUMPAD_KEYS]; 2],
    selections: [[BankProgram; 16]; 2],
}

#[derive(Clone, Copy, Default)]
struct BankProgram {
    bank: u8,
    program: u8,
}

pub fn validate_numpad_configurations(
    configs: [NumpadConfig; 2], mappings: [OutputMapping; 8], multiplayer: bool,
) -> Result<(), String> {
    validate_numpad_routing(configs, mappings, multiplayer, [1, 2], &Default::default())
}

pub fn validate_numpad_routing(
    configs: [NumpadConfig; 2], mappings: [OutputMapping; 8], multiplayer: bool,
    keyboard_channels: [u8; 2], routes: &[NumpadRoute; 2],
) -> Result<(), String> {
    for config in configs { config.validate()?; }
    let channels = std::array::from_fn::<_, 2, _>(|player| routes[player].channel
        .unwrap_or(if multiplayer { keyboard_channels[player] } else { 1 }));
    if channels.iter().any(|channel| !(1..=16).contains(channel)) {
        return Err("Numpad MIDI channel must be between 1 and 16".into());
    }
    for player in 0..2 {
        for digit in 0..NUMPAD_KEYS {
            let Some(cc) = configs[player].keys[digit].cc() else { continue };
            for ((_, source), mapping) in BowModeView::MAPPING_SLOTS.into_iter().zip(mappings) {
                if routes[player].destination.is_some() { continue; }
                if multiplayer && source.index() != player { continue; }
                let keyboard_channel = if multiplayer { keyboard_channels[source.index()] } else { 1 };
                if channels[player] != keyboard_channel { continue; }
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

pub fn validate_deck_routing(
    deck: &NumpadDeck, mappings: [OutputMapping; 8], separate: bool,
    keyboard_channels: [u8; 2], routes: &[NumpadRoute; 2],
) -> Result<(), String> {
    deck.validate()?;
    for first in deck.cards.iter().filter(|card| card.player == 0) {
        for second in deck.cards.iter().filter(|card| card.player == 1) {
            let mut configs = deck.fixed;
            for (player, card) in [first, second].into_iter().enumerate() {
                configs[player].keys[..CARD_KEYS].copy_from_slice(&card.config.keys[..CARD_KEYS]);
                configs[player].sources[..CARD_KEYS].copy_from_slice(&card.config.sources[..CARD_KEYS]);
                configs[player].cc_events[..CARD_KEYS].copy_from_slice(&card.config.cc_events[..CARD_KEYS]);
            }
            validate_numpad_routing(configs, mappings, separate, keyboard_channels, routes)?;
        }
    }
    Ok(())
}

impl Instrument {
    pub fn numpad_deck(&self) -> &NumpadDeck { &self.numpad.deck }

    pub(crate) fn clear_numpad_selections(&mut self) {
        self.numpad.selections = [[BankProgram::default(); 16]; 2];
    }

    pub(crate) fn select_midi_bank(&mut self, player: usize, bank: u8) {
        self.apply_midi_selection(player, MidiSelection::Set(bank), true);
    }

    fn apply_midi_selection(&mut self, player: usize, selection: MidiSelection, is_bank: bool) {
        let channel = self.numpad_channel(player);
        let state = &mut self.numpad.selections[player][usize::from(channel - 1)];
        if is_bank { state.bank = selection.apply(state.bank); }
        else { state.program = selection.apply(state.program); }
        let BankProgram { bank, program } = *state;
        let previous = self.selected_surface();
        self.select_surface(Self::player_source(player));
        let dedicated = self.numpad.routes[player].destination.is_some();
        if is_bank {
            self.midi_port.send_numpad_message(player, dedicated, [0xB0 | (channel - 1), 0, bank]);
        }
        self.midi_port.numpad_program_change(player, dedicated, channel, program);
        self.select_surface(previous);
    }

    pub fn swap_numpad_card_keys(&mut self, player: usize, first: usize, second: usize) -> Result<(), String> {
        if player >= 2 || first >= CARD_KEYS || second >= CARD_KEYS {
            return Err("Choose two keys in the active card".into());
        }
        if first == second { return Err("Choose a different destination key".into()); }
        let mut deck = self.numpad.deck.clone();
        let id = deck.selected[player];
        let card = deck.cards.iter_mut().find(|card| card.id == id)
            .ok_or("Selected keypad card not found")?;
        card.config.keys.swap(first, second);
        card.config.sources.swap(first, second);
        card.config.cc_events.swap(first, second);
        card.appearance.swap(first, second);
        self.set_numpad_deck(deck)
    }

    pub fn set_numpad_deck(&mut self, deck: NumpadDeck) -> Result<(), String> {
        deck.validate_patterns(self.saved_patterns())?;
        let banks = self.effective_mapping_card_banks(self.multiplayer_enabled());
        crate::surface_mapping::validate_card_routing(&banks, &deck,
            self.multiplayer_enabled() || cfg!(target_os = "linux"),
            self.numpad_keyboard_channels(self.multiplayer_enabled()), &self.numpad.routes)?;
        validate_deck_routing(&deck, crate::surface_mapping::legacy_mappings(self.output_mappings(), &banks), self.multiplayer_enabled() || cfg!(target_os = "linux"),
            self.numpad_keyboard_channels(self.multiplayer_enabled()), &self.numpad.routes)?;
        let (configs, appearance) = deck.effective();
        for player in 0..2 {
            for key in 0..NUMPAD_KEYS {
                if (key < CARD_KEYS && self.numpad.deck.selected[player] != deck.selected[player])
                    || self.numpad.configs[player].keys[key] != configs[player].keys[key]
                    || self.numpad.configs[player].sources[key] != configs[player].sources[key]
                    || self.numpad.configs[player].cc_events[key] != configs[player].cc_events[key]
                {
                    self.reset_numpad_key(player, key);
                }
            }
        }
        self.numpad.deck = deck;
        self.numpad.configs = configs;
        self.numpad.appearance = appearance;
        Ok(())
    }

    pub fn select_numpad_card(&mut self, id: u64) -> Result<(), String> {
        let mut deck = self.numpad.deck.clone();
        let player = deck.cards.iter().find(|card| card.id == id)
            .ok_or("Keypad card not found")?.player;
        deck.selected[player] = id;
        self.set_numpad_deck(deck)
    }

    pub fn cycle_numpad_card(&mut self, player: usize, forward: bool) -> Result<(), String> {
        if player >= 2 { return Err("Invalid keypad keyboard".into()); }
        let ids = self.numpad.deck.cards.iter().filter(|card| card.player == player)
            .map(|card| card.id).collect::<Vec<_>>();
        let index = ids.iter().position(|id| *id == self.numpad.deck.selected[player])
            .ok_or("Selected keypad card not found")?;
        let next = if forward { (index + 1) % ids.len() } else { (index + ids.len() - 1) % ids.len() };
        self.select_numpad_card(ids[next])?;
        self.console.preview_numpad_player = Some(player);
        self.console.show_scale_types = false;
        Ok(())
    }

    pub fn create_numpad_card(&mut self, name: String, player: usize, duplicate: Option<u64>) -> Result<u64, String> {
        if player >= 2 { return Err("Invalid keypad keyboard".into()); }
        let mut deck = self.numpad.deck.clone();
        let id = deck.cards.iter().map(|card| card.id).max().unwrap_or(0)
            .checked_add(1).ok_or("Keypad card identity limit reached")?;
        let mut card = match duplicate {
            Some(source) => deck.cards.iter().find(|card| card.id == source).cloned().ok_or("Keypad card not found")?,
            None => NumpadCard { id, name: name.clone(), player, config: Default::default(), appearance: Default::default() },
        };
        card.id = id;
        card.name = name;
        card.player = player;
        deck.cards.push(card);
        deck.selected[player] = id;
        self.set_numpad_deck(deck)?;
        Ok(id)
    }

    pub fn rename_numpad_card(&mut self, id: u64, name: String) -> Result<(), String> {
        let mut deck = self.numpad.deck.clone();
        deck.cards.iter_mut().find(|card| card.id == id).ok_or("Keypad card not found")?.name = name;
        self.set_numpad_deck(deck)
    }

    pub fn move_numpad_card(&mut self, id: u64, forward: bool) -> Result<(), String> {
        let mut deck = self.numpad.deck.clone();
        let index = deck.cards.iter().position(|card| card.id == id).ok_or("Keypad card not found")?;
        let next = if forward { (index + 1).min(deck.cards.len() - 1) } else { index.saturating_sub(1) };
        deck.cards.swap(index, next);
        self.set_numpad_deck(deck)
    }

    pub fn assign_numpad_card(&mut self, id: u64, player: usize) -> Result<(), String> {
        if player >= 2 { return Err("Invalid keypad keyboard".into()); }
        let mut deck = self.numpad.deck.clone();
        let card = deck.cards.iter_mut().find(|card| card.id == id).ok_or("Keypad card not found")?;
        let old = card.player;
        if old == player { return Ok(()); }
        card.player = player;
        if deck.selected[old] == id {
            deck.selected[old] = deck.cards.iter().find(|card| card.player == old)
                .ok_or("Cannot transfer the last card of a keyboard")?.id;
        }
        deck.selected[player] = id;
        self.set_numpad_deck(deck)
    }

    pub fn delete_numpad_card(&mut self, id: u64) -> Result<(), String> {
        let mut deck = self.numpad.deck.clone();
        let index = deck.cards.iter().position(|card| card.id == id).ok_or("Keypad card not found")?;
        let player = deck.cards.remove(index).player;
        if deck.selected[player] == id {
            deck.selected[player] = deck.cards.iter().find(|card| card.player == player)
                .ok_or("Cannot delete the last card of a keyboard")?.id;
        }
        self.set_numpad_deck(deck)
    }

    pub fn numpad_configs(&self) -> [NumpadConfig; 2] { self.numpad.configs }
    pub fn numpad_appearance(&self) -> [[PadAppearance; NUMPAD_KEYS]; 2] { self.numpad.appearance.clone() }
    pub fn set_numpad_appearance(&mut self, appearance: [[PadAppearance; NUMPAD_KEYS]; 2]) -> Result<(), String> {
        for pad in appearance.iter().flatten() { pad.validate()?; }
        let mut deck = self.numpad.deck.clone();
        for player in 0..2 {
            let card = deck.cards.iter_mut().find(|card| card.id == deck.selected[player]).expect("selected card");
            card.appearance[..CARD_KEYS].clone_from_slice(&appearance[player][..CARD_KEYS]);
            deck.fixed_appearance[player][CARD_KEYS..].clone_from_slice(&appearance[player][CARD_KEYS..]);
        }
        self.set_numpad_deck(deck)
    }
    pub fn numpad_routes(&self) -> [NumpadRoute; 2] { self.numpad.routes.clone() }
    pub fn numpad_output_choices(&self) -> Vec<String> { self.midi_port.numpad_output_choices() }

    pub fn set_numpad_route(&mut self, player: usize, route: NumpadRoute) -> Result<(), String> {
        if player >= 2 { return Err("Invalid numpad player".into()); }
        if route.channel.is_some_and(|channel| !(1..=16).contains(&channel)) {
            return Err("Numpad MIDI channel must be between 1 and 16".into());
        }
        if route.destination.as_ref().is_some_and(|name| name.is_empty()) {
            return Err("Numpad MIDI destination cannot be empty".into());
        }
        if self.numpad.routes[player] == route { return Ok(()); }
        let mut routes = self.numpad.routes.clone();
        routes[player] = route.clone();
        let banks = self.effective_mapping_card_banks(self.multiplayer_enabled());
        crate::surface_mapping::validate_card_routing(&banks, &self.numpad.deck,
            self.multiplayer_enabled() || cfg!(target_os = "linux"),
            self.numpad_keyboard_channels(self.multiplayer_enabled()), &routes)?;
        validate_deck_routing(&self.numpad.deck, crate::surface_mapping::legacy_mappings(self.output_mappings(), &banks), self.multiplayer_enabled() || cfg!(target_os = "linux"),
            self.numpad_keyboard_channels(self.multiplayer_enabled()), &routes)?;
        self.reset_numpad_player(player);
        if self.numpad.routes[player].destination != route.destination {
            self.midi_port.configure_numpad_output(player, route.destination.as_deref())?;
            self.numpad.selections[player] = [BankProgram::default(); 16];
        }
        self.numpad.routes[player] = route;
        Ok(())
    }

    fn numpad_channel(&self, player: usize) -> u8 {
        self.numpad.routes[player].channel.unwrap_or_else(|| {
            if self.multiplayer_enabled() { self.player_channel(player).expect("valid numpad player") } else { 1 }
        })
    }

    pub(crate) fn numpad_programs(&self) -> [u8; 2] {
        std::array::from_fn(|player| {
            self.numpad.selections[player][usize::from(self.numpad_channel(player) - 1)].program
        })
    }

    pub(crate) fn numpad_banks(&self) -> [u8; 2] {
        std::array::from_fn(|player| {
            self.numpad.selections[player][usize::from(self.numpad_channel(player) - 1)].bank
        })
    }

    fn numpad_keyboard_channels(&self, multiplayer: bool) -> [u8; 2] {
        if multiplayer { [self.player_channel(0).expect("KB1"), self.player_channel(1).expect("KB2")] }
        else { [1, 1] }
    }

    pub fn set_numpad_configs(&mut self, configs: [NumpadConfig; 2]) -> Result<(), String> {
        let mut deck = self.numpad.deck.clone();
        for player in 0..2 {
            let card = deck.cards.iter_mut().find(|card| card.id == deck.selected[player]).expect("selected card");
            for key in 0..NUMPAD_KEYS {
                let target = if key < CARD_KEYS { &mut card.config } else { &mut deck.fixed[player] };
                target.keys[key] = configs[player].keys[key];
                target.sources[key] = configs[player].sources[key];
                target.cc_events[key] = configs[player].cc_events[key];
            }
        }
        self.set_numpad_deck(deck)
    }

    pub(crate) fn validate_numpad_routing(
        &self, configs: [NumpadConfig; 2], mappings: [OutputMapping; 8], multiplayer: bool,
    ) -> Result<(), String> {
        let mut deck = self.numpad.deck.clone();
        for player in 0..2 {
            let card = deck.cards.iter_mut().find(|card| card.id == deck.selected[player]).expect("selected card");
            for key in 0..NUMPAD_KEYS {
                let target = if key < CARD_KEYS { &mut card.config } else { &mut deck.fixed[player] };
                target.keys[key] = configs[player].keys[key];
                target.sources[key] = configs[player].sources[key];
                target.cc_events[key] = configs[player].cc_events[key];
            }
        }
        let banks = self.effective_mapping_card_banks(multiplayer);
        crate::surface_mapping::validate_card_routing(&banks, &deck,
            multiplayer || cfg!(target_os = "linux"), self.numpad_keyboard_channels(multiplayer),
            &self.numpad.routes)?;
        validate_deck_routing(&deck, crate::surface_mapping::legacy_mappings(mappings, &banks), multiplayer || cfg!(target_os = "linux"),
            self.numpad_keyboard_channels(multiplayer),
            &self.numpad.routes)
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
        if let NumpadBinding::Pattern { id } = binding {
            if down {
                if let Err(error) = self.select_arpeggiator_pattern(player, id) {
                    eprintln!("{error}");
                    self.set_console_message(Some(error));
                }
            }
            return true;
        }
        if let NumpadBinding::Bank { selection } | NumpadBinding::Program { selection } = binding {
            if down {
                self.apply_midi_selection(player, selection, matches!(binding, NumpadBinding::Bank { .. }));
            }
            return true;
        }
        let toggle = match binding {
            NumpadBinding::Disabled => return true,
            NumpadBinding::Note { toggle, .. } | NumpadBinding::Cc { toggle, .. } => toggle,
            NumpadBinding::Bank { .. } | NumpadBinding::Program { .. } | NumpadBinding::Pattern { .. } => unreachable!(),
        };
        let desired = if toggle {
            if !down { return true; }
            !self.numpad.active[player][digit]
        } else { down };
        if !desired && !self.numpad.active[player][digit] { return true; }
        if desired && (!matches!(binding, NumpadBinding::Cc { .. }) || self.numpad.configs[player].cc_events[digit].on) {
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
        self.numpad_axis(controller, source == ValueSource::X, mode == BowModeView::PadHold)
    }

    fn send_numpad(&mut self, player: usize, digit: usize, binding: NumpadBinding, active: bool, safety: bool) {
        let sources = self.numpad.configs[player].sources[digit];
        let events = self.numpad.configs[player].cc_events[digit];
        if matches!(binding, NumpadBinding::Cc { .. })
            && (if active { !events.on } else { !events.off || (safety && !events.on) })
        {
            let owner = (player * NUMPAD_KEYS + digit) as u8;
            self.midi_port.cancel_numpad_cc_live(owner);
            self.numpad.last_cc[player][digit] = None;
            return;
        }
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
        self.select_surface(Self::player_source(player));
        let owner = (player * NUMPAD_KEYS + digit) as u8;
        let channel = self.numpad_channel(player);
        let dedicated = self.numpad.routes[player].destination.is_some();
        match binding {
            NumpadBinding::Disabled => {}
            NumpadBinding::Note { note, .. } => {
                if active { self.midi_port.numpad_note_on(owner, note, value.expect("validated pad value"), channel, dedicated); }
                else { self.midi_port.numpad_note_off(owner, note, channel, dedicated); }
            }
            NumpadBinding::Cc { controller, .. } => {
                self.midi_port.cancel_numpad_cc_live(owner);
                let value = value.expect("CC value");
                self.midi_port.send_numpad_message(player, dedicated, [0xB0 | (channel - 1), controller, value]);
                if controller == 0 {
                    self.numpad.selections[player][usize::from(channel - 1)].bank = value;
                }
                self.numpad.last_cc[player][digit] = active.then_some(value);
            }
            NumpadBinding::Bank { .. } | NumpadBinding::Program { .. } | NumpadBinding::Pattern { .. } => unreachable!(),
        }
        self.select_surface(previous);
    }

    pub(crate) fn update_numpad_axes(&mut self, source: ControlSource) {
        let player = source.index();
        for digit in 0..NUMPAD_KEYS {
            if !self.numpad.active[player][digit] { continue; }
            let NumpadBinding::Cc { controller, .. } = self.numpad.configs[player].keys[digit] else { continue };
            if !self.numpad.configs[player].cc_events[digit].on { continue; }
            let source = self.numpad.configs[player].sources[digit].on;
            if source == ValueSource::Fixed { continue; }
            let Some(value) = self.numpad_value(player, source, 127, 127) else { continue };
            if self.numpad.last_cc[player][digit] == Some(value) { continue; }
            let previous = self.selected_surface();
            self.select_surface(Self::player_source(player));
            let channel = self.numpad_channel(player);
            let dedicated = self.numpad.routes[player].destination.is_some();
            self.midi_port.numpad_cc_live((player * NUMPAD_KEYS + digit) as u8, controller, value, channel, dedicated);
            if controller == 0 {
                self.numpad.selections[player][usize::from(channel - 1)].bank = value;
            }
            self.select_surface(previous);
            self.numpad.last_cc[player][digit] = Some(value);
        }
    }

    pub fn reset_numpad(&mut self) {
        for player in 0..2 { self.reset_numpad_player(player); }
    }

    pub(crate) fn reset_numpad_player(&mut self, player: usize) {
        for digit in 0..NUMPAD_KEYS {
            self.reset_numpad_key(player, digit);
        }
    }

    fn reset_numpad_key(&mut self, player: usize, digit: usize) {
        if self.numpad.active[player][digit] {
            self.numpad.active[player][digit] = false;
            self.send_numpad(player, digit, self.numpad.configs[player].keys[digit], false, true);
        }
        self.midi_port.cancel_numpad_cc_live((player * NUMPAD_KEYS + digit) as u8);
        self.numpad.last_cc[player][digit] = None;
        if self.numpad.down[player][digit] { self.numpad.blocked[player][digit] = true; }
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
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct RecordingMidi(Arc<Mutex<Vec<[u8; 3]>>>);

    impl crate::midi::MidiPort for RecordingMidi {
        fn note_on(&mut self, note: u8, velocity: u8) { self.send_message(0x90, note, velocity); }
        fn note_off(&mut self, note: u8) { self.send_message(0x90, note, 0); }
        fn set_pressure(&mut self, _: u8) {}
        fn set_modulation(&mut self, _: u8) {}
        fn set_pitch_bend(&mut self, _: i16) {}
        fn set_pitch_no_bend(&mut self) {}
        fn send_message(&mut self, a: u8, b: u8, c: u8) { self.0.lock().unwrap().push([a, b, c]); }
        fn set_expression(&mut self, _: u8) {}
        fn get_interfaces(&self) -> Vec<String> { vec![] }
        fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
        fn get_current_device_name(&self) -> Option<String> { None }
        fn set_output_device(&mut self, _: usize) -> bool { true }
    }

    #[test]
    fn pattern_bindings_round_trip_and_select_for_the_right_player() {
        use crate::arpeggiator::{Pattern, SavedPattern};
        use crate::keyboard::KeyPressState::{Down, Up};

        let output = RecordingMidi::default();
        let mut instrument = Instrument::new(Box::new(output));
        instrument.set_primary_device("one".into());
        instrument.set_secondary_device("two".into());
        instrument.set_saved_patterns(vec![
            SavedPattern { id: 21, name: "First".into(), pattern: Pattern::from_rows([1, 0, 0, 0, 0]) },
            SavedPattern { id: 99, name: "Second".into(), pattern: Pattern::from_rows([2, 0, 0, 0, 0]) },
        ]).unwrap();
        let mut configs = instrument.numpad_configs();
        configs[0].keys[1] = NumpadBinding::Pattern { id: 21 };
        configs[1].keys[2] = NumpadBinding::Pattern { id: 99 };
        assert_eq!(configs[0].to_string().parse::<NumpadConfig>().unwrap(), configs[0]);
        instrument.set_numpad_configs(configs).unwrap();
        instrument.process_key_event("one", 0x61, Down);
        instrument.process_key_event("one", 0x61, Up);
        instrument.process_key_event("two", 0x62, Down);
        instrument.process_key_event("two", 0x62, Up);
        assert_eq!(instrument.saved_arpeggiator_selections(), [Some(21), Some(99)]);
        assert_eq!(instrument.arpeggiator_pattern(0).unwrap().rows()[0], 1);
        assert_eq!(instrument.arpeggiator_pattern(1).unwrap().rows()[0], 2);
        configs[0].keys[1] = NumpadBinding::Pattern { id: 100 };
        assert!(instrument.set_numpad_configs(configs).is_err());
    }

    #[test]
    fn pattern_pad_schedules_save_before_switch_and_releases_while_pending() {
        use crate::arpeggiator::{EditorTransition, Pattern, SavedPattern, UnsavedDecision};
        use crate::keyboard::KeyPressState::{Down, Up};

        let mut instrument = Instrument::new(Box::new(RecordingMidi::default()));
        instrument.set_primary_device("one".into());
        instrument.set_saved_patterns(vec![
            SavedPattern { id: 21, name: "First".into(), pattern: Pattern::from_rows([1, 0, 0, 0, 0]) },
            SavedPattern { id: 99, name: "Second".into(), pattern: Pattern::from_rows([2, 0, 0, 0, 0]) },
        ]).unwrap();
        let mut configs = instrument.numpad_configs();
        configs[0].keys[4] = NumpadBinding::Pattern { id: 99 };
        instrument.set_numpad_configs(configs).unwrap();
        instrument.select_arpeggiator_pattern(0, 21).unwrap();
        instrument.open_arpeggiator_editor(0).unwrap();
        instrument.arpeggiator_editor_key(0, 0x58, true).unwrap();
        instrument.arpeggiator_editor_key(0, 0x58, false).unwrap();
        instrument.process_key_event("one", 0x64, Down);
        assert_eq!(instrument.arpeggiator_editor_pending(), Some(EditorTransition::Select { player: 0, pattern_id: 99 }));
        instrument.process_key_event("one", 0x64, Up);
        assert!(instrument.take_console_events().iter().any(|event| matches!(event,
            crate::console::ConsoleEvent::SaveArpeggiator { resolve_transition: true })));
        instrument.resolve_arpeggiator_transition(UnsavedDecision::Save, |edit, _|
            edit.persist(|_| Ok(()))).unwrap();
        assert_eq!(instrument.arpeggiator_pattern_id(0), Some(99));
    }

    #[test]
    fn new_fixed_keys_play_for_both_players_and_enter_only_confirms_in_menu() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let output = RecordingMidi::default();
        let mut instrument = Instrument::new(Box::new(output.clone()));
        instrument.set_primary_device("one".into());
        instrument.set_secondary_device("two".into());
        let mut configs = instrument.numpad_configs();
        for (player, key, note) in [(0, 17, 81), (0, 18, 82), (1, 17, 83), (1, 18, 84)] {
            configs[player].keys[key] = NumpadBinding::Note { note, velocity: 100, toggle: false };
        }
        instrument.set_numpad_configs(configs).unwrap();
        output.0.lock().unwrap().clear();
        for (device, code, note) in [("one", 0x90, 81), ("one", crate::input::NUMPAD_ENTER, 82),
            ("two", 0x90, 83), ("two", crate::input::NUMPAD_ENTER, 84)] {
            instrument.process_key_event(device, code, Down);
            instrument.process_key_event(device, code, Up);
            let wire = output.0.lock().unwrap();
            assert!(wire.contains(&[0x90, note, 100]));
            assert!(wire.contains(&[0x90, note, 0]));
        }
        instrument.set_console_active(true);
        output.0.lock().unwrap().clear();
        let before = instrument.console_view().breadcrumb;
        instrument.process_key_event("one", crate::input::NUMPAD_ENTER, Down);
        instrument.process_key_event("one", crate::input::NUMPAD_ENTER, Up);
        assert_ne!(instrument.console_view().breadcrumb, before);
        assert!(output.0.lock().unwrap().is_empty());
        instrument.process_key_event("two", 0x90, Down);
        instrument.set_console_active(false);
        instrument.process_key_event("two", 0x90, Up);
        assert!(output.0.lock().unwrap().is_empty(), "menu-held keys remain blocked until release");
    }

    #[test]
    fn new_fixed_keys_preserve_legacy_indices_and_seventeen_key_configs() {
        let codes = [0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
            0x69, 0x6E, 0x6F, 0x6A, 0x6D, 0x6B, 0x24, 0x23, 0x90, crate::input::NUMPAD_ENTER];
        for (index, code) in codes.into_iter().enumerate() {
            assert_eq!(numpad_index(code), Some(index));
        }
        assert_eq!(numpad_index(0x0D), None);
        assert_eq!(numpad_key_label(16), "End");
        assert_eq!(numpad_key_label(17), "Num Lock");
        assert_eq!(numpad_key_label(18), "Enter");
        let mut old = NumpadConfig::default();
        old.keys[16] = NumpadBinding::Note { note: 99, velocity: 100, toggle: true };
        let serialized = old.to_string().split(';').take(18).collect::<Vec<_>>().join(";");
        assert_eq!(serialized.parse::<NumpadConfig>().unwrap(), old);
        for index in 17..19 {
            old.keys[index] = NumpadBinding::Note { note: index as u8, velocity: 100, toggle: false };
        }
        assert_eq!(old.to_string().parse::<NumpadConfig>().unwrap(), old);
    }

    #[test]
    fn bank_and_program_bindings_round_trip_and_reject_invalid_values() {
        let mut config = NumpadConfig::default();
        config.keys[0] = NumpadBinding::Bank { selection: MidiSelection::Previous };
        config.keys[1] = NumpadBinding::Program { selection: MidiSelection::Next };
        config.keys[11] = NumpadBinding::Bank { selection: MidiSelection::Set(127) };
        assert_eq!(config.to_string().parse::<NumpadConfig>().unwrap(), config);
        assert!(config.to_string().replace("bank:127", "bank:128").parse::<NumpadConfig>().is_err());
        config.sources[0].on = ValueSource::X;
        assert!(config.validate().is_err());
    }

    #[test]
    fn legacy_modes_preserve_ten_bindings_and_new_keys_default_to_disabled() {
        for mode in ["scale", "midi"] {
            let legacy = format!("{mode};note:98:100:false;cc:8:127:0:true;off;off;off;off;off;off;off;off");
            let mut config: NumpadConfig = legacy.parse().unwrap();
            assert_eq!(config.keys[0], NumpadBinding::Note { note: 98, velocity: 100, toggle: false });
            assert_eq!(config.keys[1], NumpadBinding::Cc { controller: 8, on: 127, off: 0, toggle: true });
            assert_eq!(config.keys[10..], [NumpadBinding::Disabled; NUMPAD_KEYS - 10]);
            assert_eq!(config.sources, [PadSources::default(); NUMPAD_KEYS]);
            assert_eq!(config.cc_events[1], CcEvents { on: true, off: true });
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
        config.cc_events[10].off = false;
        assert_eq!(config.to_string().parse::<NumpadConfig>().unwrap(), config);
        config.sources[0].on = ValueSource::X;
        assert!(config.validate().is_err());
    }

    #[test]
    fn new_cc_events_and_legacy_events_round_trip_without_changing_behavior() {
        let legacy = "midi;cc:30:127:0:false;off;off;off;off;off;off;off;off;off;off;off";
        let legacy: NumpadConfig = legacy.parse().unwrap();
        assert_eq!(legacy.cc_events[0], CcEvents { on: true, off: true });
        assert_eq!(legacy.to_string().parse::<NumpadConfig>().unwrap(), legacy);
        let mut new = NumpadConfig::default();
        new.keys[0] = NumpadBinding::Cc { controller: 30, on: 127, off: 0, toggle: false };
        assert_eq!(new.cc_events[0], CcEvents { on: true, off: false });
        assert_eq!(new.to_string().parse::<NumpadConfig>().unwrap(), new);
    }

    #[test]
    fn cc_conflicts_follow_actual_keypad_channels_and_destinations() {
        let mut configs = [NumpadConfig::default(); 2];
        let cc = NumpadBinding::Cc { controller: 11, on: 100, off: 0, toggle: false };
        configs[0].keys[0] = cc;
        let mappings = [OutputMapping::default(); 8];
        let mut routes = [NumpadRoute::default(), NumpadRoute::default()];
        assert!(validate_numpad_routing(configs, mappings, false, [1, 2], &routes).is_err());
        routes[0].channel = Some(2);
        assert!(validate_numpad_routing(configs, mappings, false, [1, 2], &routes).is_ok());
        configs[1].keys[0] = cc;
        routes[1].channel = Some(2);
        assert!(validate_numpad_routing(configs, mappings, false, [1, 2], &routes).is_ok());
        routes[0].destination = Some(crate::midi::NUMPAD_VIRTUAL_OUTPUT.into());
        routes[1].destination = Some(crate::midi::NUMPAD_VIRTUAL_OUTPUT.into());
        assert!(validate_numpad_routing(configs, mappings, false, [1, 2], &routes).is_ok());
        routes[0].destination = Some(crate::midi::NUMPAD_LINUX_OUTPUT.into());
        routes[1].destination = Some(crate::midi::NUMPAD_LINUX_OUTPUT.into());
        assert!(validate_numpad_routing(configs, mappings, false, [1, 2], &routes).is_ok());
        configs[0].keys[1] = cc;
        assert!(validate_numpad_routing(configs, mappings, false, [1, 2], &routes).is_ok());
    }

    #[test]
    fn deck_migration_splits_card_and_fixed_keys_without_losing_appearance() {
        let mut configs = [NumpadConfig::default(); 2];
        let binding = NumpadBinding::Cc { controller: 30, on: 100, off: 0, toggle: false };
        configs[0].keys[10] = binding;
        configs[0].keys[11] = binding;
        configs[0].cc_events[10].off = true;
        let mut appearance: [[PadAppearance; NUMPAD_KEYS]; 2] = Default::default();
        appearance[0][11] = PadAppearance { name: "Stop".into(), color: Some([10, 20, 30]) };
        let deck = NumpadDeck::from_legacy(configs, appearance.clone());
        deck.validate().unwrap();
        assert_eq!(deck.cards[0].config.keys[10], binding);
        assert_eq!(deck.cards[0].config.keys[11], NumpadBinding::Disabled);
        assert_eq!(deck.fixed[0].keys[11], binding);
        assert_eq!(deck.effective(), (configs, appearance));
    }

    #[test]
    fn card_and_fixed_keys_can_share_ccs_across_players() {
        let mut deck = NumpadDeck::default();
        let cc = NumpadBinding::Cc { controller: 30, on: 100, off: 0, toggle: false };
        deck.cards[0].config.keys[0] = cc;
        let mut duplicate = deck.cards[0].clone();
        duplicate.id = 3;
        deck.cards.push(duplicate);
        let mappings = [OutputMapping::default(); 8];
        let routes = Default::default();
        validate_deck_routing(&deck, mappings, false, [1, 2], &routes).unwrap();
        deck.fixed[0].keys[11] = cc;
        assert!(validate_deck_routing(&deck, mappings, false, [1, 2], &routes).is_ok());
        deck.fixed[0].keys[11] = NumpadBinding::Disabled;
        deck.cards[1].config.keys[0] = cc;
        assert!(validate_deck_routing(&deck, mappings, false, [1, 2], &routes).is_ok());
        validate_deck_routing(&deck, mappings, true, [1, 2], &routes).unwrap();
        deck.selected[1] = 3;
        assert!(deck.validate().is_err());
    }
}
