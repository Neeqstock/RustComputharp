use crate::midi::{MultitouchRelease, OutputDestination};
use std::str::FromStr;

pub const MAPPING_PAGE_SIZE: usize = 58;

pub fn mapping_editor_key(code: u16) -> bool {
    crate::ROW_KEY_CODES.iter().any(|row| row.contains(&code))
}

pub(crate) fn mapping_key_index(code: u16) -> Option<usize> {
    crate::ROW_KEY_CODES.iter().flat_map(|row| row.iter()).position(|key| *key == code)
}

pub(crate) fn mapping_index_key(index: usize) -> Option<u16> {
    crate::ROW_KEY_CODES.iter().flat_map(|row| row.iter()).nth(index).copied()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MappingSource {
    X, Y, OnsetY, Speed, Expression, Modulation, Distance, Area,
    TouchpadX, TouchpadY, TouchpadOnsetY, TouchpadSpeed, TouchpadDistance, TouchpadArea,
    PmpX, PmpY, PmpOnsetY, PmpSpeed, PmpDistance, PmpArea,
}

impl MappingSource {
    pub const ALL: [Self; 20] = [
        Self::X, Self::Y, Self::OnsetY, Self::Speed, Self::Expression,
        Self::Modulation, Self::Distance, Self::Area,
        Self::TouchpadX, Self::TouchpadY, Self::TouchpadOnsetY, Self::TouchpadSpeed,
        Self::TouchpadDistance, Self::TouchpadArea,
        Self::PmpX, Self::PmpY, Self::PmpOnsetY, Self::PmpSpeed, Self::PmpDistance, Self::PmpArea,
    ];
    pub const PHYSICAL: [Self; 12] = [
        Self::TouchpadX, Self::TouchpadY, Self::TouchpadOnsetY, Self::TouchpadSpeed,
        Self::TouchpadDistance, Self::TouchpadArea,
        Self::PmpX, Self::PmpY, Self::PmpOnsetY, Self::PmpSpeed, Self::PmpDistance, Self::PmpArea,
    ];

    pub fn stepped_physical(self, delta: i32) -> Self {
        let index = Self::PHYSICAL.iter().position(|source| *source == self).unwrap_or(0);
        Self::PHYSICAL[(index as i32 + delta).rem_euclid(Self::PHYSICAL.len() as i32) as usize]
    }

    pub fn is_multitouch(self) -> bool {
        matches!(self, Self::Distance | Self::Area | Self::TouchpadDistance | Self::TouchpadArea
            | Self::PmpDistance | Self::PmpArea)
    }

    pub fn physical_source(self, current: crate::view_model::ControlSource, player_two: bool, swapped: bool)
        -> crate::view_model::ControlSource
    {
        use crate::view_model::ControlSource;
        match self {
            Self::TouchpadX | Self::TouchpadY | Self::TouchpadOnsetY | Self::TouchpadSpeed
            | Self::TouchpadDistance | Self::TouchpadArea =>
                if player_two || swapped { ControlSource::Pmp } else { ControlSource::Touchpad },
            Self::PmpX | Self::PmpY | Self::PmpOnsetY | Self::PmpSpeed | Self::PmpDistance | Self::PmpArea =>
                if swapped { ControlSource::Touchpad } else { ControlSource::Pmp },
            _ => current,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::X => "X", Self::Y => "Y", Self::OnsetY => "Y at onset",
            Self::Speed => "Bow speed", Self::Expression => "Mode expression",
            Self::Modulation => "Mode X / vibrato", Self::Distance => "Touch distance",
            Self::Area => "Touch area",
            Self::TouchpadX => "Touchpad X", Self::TouchpadY => "Touchpad Y",
            Self::TouchpadOnsetY => "Touchpad Y at onset", Self::TouchpadSpeed => "Touchpad swiping speed",
            Self::TouchpadDistance => "Touchpad distance", Self::TouchpadArea => "Touchpad area",
            Self::PmpX => "PMP X", Self::PmpY => "PMP Y", Self::PmpOnsetY => "PMP Y at onset",
            Self::PmpSpeed => "PMP swiping speed", Self::PmpDistance => "PMP distance", Self::PmpArea => "PMP area",
        }
    }

    pub fn key_label_for(self, current: crate::view_model::ControlSource) -> String {
        let surface = self.physical_source(current, false, false);
        let prefix = if surface == crate::view_model::ControlSource::Touchpad { "Touch" } else { "PMP" };
        let axis = match self {
            Self::X | Self::TouchpadX | Self::PmpX => "X",
            Self::Y | Self::TouchpadY | Self::PmpY => "Y",
            Self::OnsetY | Self::TouchpadOnsetY | Self::PmpOnsetY => "On",
            Self::Speed | Self::TouchpadSpeed | Self::PmpSpeed => "Spd",
            Self::Distance | Self::TouchpadDistance | Self::PmpDistance => "Dist",
            Self::Area | Self::TouchpadArea | Self::PmpArea => "Area",
            Self::Expression => "Expr",
            Self::Modulation => "Mod",
        };
        format!("{prefix} {axis}")
    }

    pub fn label_for(self, source: crate::view_model::ControlSource) -> &'static str {
        use crate::view_model::ControlSource;
        match (source, self) {
            (ControlSource::Touchpad, Self::X) => "Touchpad X",
            (ControlSource::Touchpad, Self::Y) => "Touchpad Y",
            (ControlSource::Touchpad, Self::OnsetY) => "Touchpad Y at onset",
            (ControlSource::Touchpad, Self::Speed) => "Touchpad bowing speed",
            (ControlSource::Touchpad, Self::Distance) => "Touchpad distance",
            (ControlSource::Touchpad, Self::Area) => "Touchpad area",
            (ControlSource::Pmp, Self::X) => "PMP X",
            (ControlSource::Pmp, Self::Y) => "PMP Y",
            (ControlSource::Pmp, Self::OnsetY) => "PMP Y at onset",
            (ControlSource::Pmp, Self::Speed) => "PMP bowing speed",
            (ControlSource::Pmp, Self::Distance) => "PMP distance",
            (ControlSource::Pmp, Self::Area) => "PMP area",
            _ => self.label(),
        }
    }

    pub fn stepped(self, delta: i32) -> Self {
        let index = Self::ALL.iter().position(|source| *source == self).expect("mapping source");
        Self::ALL[(index as i32 + delta).rem_euclid(Self::ALL.len() as i32) as usize]
    }
}

impl std::fmt::Display for MappingSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::X => "x", Self::Y => "y", Self::OnsetY => "onset_y", Self::Speed => "speed",
            Self::Expression => "expression", Self::Modulation => "modulation",
            Self::Distance => "distance", Self::Area => "area",
            Self::TouchpadX => "touchpad_x", Self::TouchpadY => "touchpad_y",
            Self::TouchpadOnsetY => "touchpad_onset_y", Self::TouchpadSpeed => "touchpad_speed",
            Self::TouchpadDistance => "touchpad_distance", Self::TouchpadArea => "touchpad_area",
            Self::PmpX => "pmp_x", Self::PmpY => "pmp_y", Self::PmpOnsetY => "pmp_onset_y",
            Self::PmpSpeed => "pmp_speed", Self::PmpDistance => "pmp_distance", Self::PmpArea => "pmp_area",
        })
    }
}

impl FromStr for MappingSource {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        Self::ALL.into_iter().find(|source| source.to_string() == text)
            .ok_or_else(|| format!("Invalid mapping source: {text}"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MappingTarget {
    Midi(OutputDestination), Velocity, Gate,
}

impl MappingTarget {
    pub fn key_label(self) -> String {
        match self {
            Self::Midi(OutputDestination::Cc(cc)) => format!("CC{cc}"),
            Self::Midi(OutputDestination::PitchBend) => "Bend".into(),
            Self::Midi(OutputDestination::ChannelPressure) => "Press".into(),
            Self::Midi(OutputDestination::Disabled) => "Off".into(),
            Self::Velocity => "Vel".into(),
            Self::Gate => "Gate".into(),
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Midi(destination) => destination.label(),
            Self::Velocity => "Note velocity".into(), Self::Gate => "Arpeggiator gate".into(),
        }
    }

    pub fn stepped(self, delta: i32) -> Self {
        let count = crate::midi::OUTPUT_CHOICES;
        let index = match self {
            Self::Midi(destination) => destination.choice_index(),
            Self::Velocity => count, Self::Gate => count + 1,
        };
        match (index as i32 + delta).rem_euclid((count + 2) as i32) as usize {
            index if index == count => Self::Velocity,
            index if index == count + 1 => Self::Gate,
            index => Self::Midi(OutputDestination::from_choice_index(index)),
        }
    }
}

impl std::fmt::Display for MappingTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Midi(destination) => write!(f, "{destination}"),
            Self::Velocity => f.write_str("velocity"), Self::Gate => f.write_str("gate"),
        }
    }
}

impl FromStr for MappingTarget {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        match text {
            "velocity" => Ok(Self::Velocity), "gate" => Ok(Self::Gate),
            _ => text.parse().map(Self::Midi),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappingCard {
    pub name: String,
    pub source: MappingSource,
    pub target: MappingTarget,
    pub inverted: bool,
    pub release: MultitouchRelease,
    pub enabled: bool,
    /// Persistent keyboard position; absent in legacy files until first edit.
    pub slot: Option<usize>,
    /// Identifies the two copies of a card assigned to both controllers.
    pub link: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappingBank {
    pub id: u64,
    pub name: String,
    pub note_mode: crate::view_model::BowModeView,
    pub cards: Vec<MappingCard>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappingLibrary {
    pub banks: Vec<MappingBank>,
    /// Solo, KB1, KB2.
    pub selected: [u64; 3],
}

impl Default for MappingLibrary {
    fn default() -> Self {
        use crate::view_model::BowModeView;
        let definitions = [
            ("Piano", BowModeView::Off, false),
            ("Guitar", BowModeView::Guitar, false),
            ("Pad", BowModeView::Pad, false),
            ("Pad Hold", BowModeView::PadHold, false),
            ("Bow", BowModeView::Pad, true),
        ];
        let banks = definitions.into_iter().enumerate().map(|(index, (name, note_mode, bow))| {
            let mut cards = Vec::new();
            if note_mode != BowModeView::Off {
                let release = MultitouchRelease { send_default: note_mode != BowModeView::PadHold, default_value: 0 };
                for (x, y, onset, speed) in [
                    (MappingSource::TouchpadX, MappingSource::TouchpadY,
                        MappingSource::TouchpadOnsetY, MappingSource::TouchpadSpeed),
                    (MappingSource::PmpX, MappingSource::PmpY,
                        MappingSource::PmpOnsetY, MappingSource::PmpSpeed),
                ] {
                    for (source, target) in [
                        (if bow { speed } else { y }, MappingTarget::Midi(OutputDestination::Cc(11))),
                        (if bow { onset } else { y }, MappingTarget::Velocity),
                        (x, MappingTarget::Midi(if bow { OutputDestination::Disabled } else { OutputDestination::Cc(1) })),
                    ] {
                        cards.push(MappingCard { name: String::new(), source, target, release,
                            slot: Some(cards.len()), ..MappingCard::default() });
                    }
                }
            }
            MappingBank { id: index as u64 + 1, name: name.into(), note_mode, cards }
        }).collect();
        Self { banks, selected: [1; 3] }
    }
}

impl MappingLibrary {
    pub fn validate(&self) -> Result<(), String> {
        if self.banks.is_empty() { return Err("At least one mapping bank is required".into()); }
        let mut ids = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for bank in &self.banks {
            let name = bank.name.trim();
            if bank.id == 0 || !ids.insert(bank.id) { return Err("Duplicate or invalid mapping bank ID".into()); }
            if name.is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control)
                || !names.insert(name.to_lowercase())
            {
                return Err("Mapping bank names must be unique and contain 1 to 40 printable characters".into());
            }
            if bank.note_mode == crate::view_model::BowModeView::Bow {
                return Err("Bow is a mapping bank, not a note mode".into());
            }
            validate_cards(&bank.cards, crate::view_model::ControlSource::Touchpad)?;
            if bank.cards.iter().any(|card| card.link.is_some()) {
                return Err("Mapping bank cards cannot be linked between players".into());
            }
            if bank.cards.iter().any(|card| !MappingSource::PHYSICAL.contains(&card.source)) {
                return Err("Mapping bank cards require an explicit physical source".into());
            }
        }
        if self.selected.iter().any(|id| !ids.contains(id)) {
            return Err("Selected mapping bank does not exist".into());
        }
        Ok(())
    }

    pub fn bank(&self, id: u64) -> Option<&MappingBank> {
        self.banks.iter().find(|bank| bank.id == id)
    }

    pub fn create(&mut self, name: String, note_mode: crate::view_model::BowModeView) -> Result<u64, String> {
        let id = self.banks.iter().map(|bank| bank.id).max().unwrap_or(0)
            .checked_add(1).ok_or("No mapping bank IDs remain")?;
        let mut proposed = self.clone();
        proposed.banks.push(MappingBank { id, name, note_mode, cards: Vec::new() });
        proposed.validate()?;
        *self = proposed;
        Ok(id)
    }

    pub fn rename(&mut self, id: u64, name: String) -> Result<(), String> {
        let mut proposed = self.clone();
        proposed.banks.iter_mut().find(|bank| bank.id == id).ok_or("Mapping bank not found")?.name = name;
        proposed.validate()?;
        *self = proposed;
        Ok(())
    }
}

impl Default for MappingCard {
    fn default() -> Self {
        Self {
            name: "Mapping".into(), source: MappingSource::Y,
            target: MappingTarget::Midi(OutputDestination::Disabled),
            inverted: false, release: MultitouchRelease::default(), enabled: true,
            slot: None, link: None,
        }
    }
}

pub fn validate_cards(cards: &[MappingCard], _source: crate::view_model::ControlSource) -> Result<(), String> {
    for card in cards {
        if card.name.chars().count() > 40 || card.name.chars().any(char::is_control) {
            return Err("Mapping names need at most 40 printable characters".into());
        }
        if card.release.default_value > 127
            || matches!(card.target, MappingTarget::Midi(OutputDestination::Cc(cc)) if cc > 127)
        {
            return Err(format!("{}: MIDI values must be between 0 and 127", card.display_name()));
        }
    }
    let mut slots = std::collections::HashSet::new();
    let mut links = std::collections::HashSet::new();
    for card in cards {
        if card.slot.is_some_and(|slot| !slots.insert(slot)) {
            return Err("Duplicate mapping keyboard slot".into());
        }
        if card.link.is_some_and(|link| link == 0 || !links.insert(link)) {
            return Err("Invalid or duplicate mapping link".into());
        }
    }
    Ok(())
}

pub fn validate_card_links(banks: &[Option<Vec<MappingCard>>; 8]) -> Result<(), String> {
    let mut links: std::collections::HashMap<u64, Vec<(usize, &MappingCard)>> = Default::default();
    for (index, bank) in banks.iter().enumerate() {
        for card in bank.iter().flatten() {
            if let Some(link) = card.link {
                if card.slot.is_none() { return Err("Linked mappings require a keyboard slot".into()); }
                links.entry(link).or_default().push((index, card));
            }
        }
    }
    for entries in links.values() {
        if entries.len() != 2 { return Err("Linked mapping must exist in both banks".into()); }
        let (first_index, first) = entries[0];
        let (second_index, second) = entries[1];
        let first_bank = crate::view_model::BowModeView::MAPPING_SLOTS[first_index];
        let second_bank = crate::view_model::BowModeView::MAPPING_SLOTS[second_index];
        if first_bank.0 != second_bank.0 || first_bank.1 == second_bank.1 || first != second {
            return Err("Linked mappings must agree across the two source banks".into());
        }
    }
    Ok(())
}

pub(crate) fn assign_legacy_slots(cards: &mut [MappingCard]) {
    let mut used: std::collections::HashSet<_> = cards.iter().filter_map(|card| card.slot).collect();
    let mut next = 0;
    for card in cards.iter_mut().filter(|card| card.slot.is_none()) {
        while used.contains(&next) { next += 1; }
        card.slot = Some(next);
        used.insert(next);
        next += 1;
    }
}

impl MappingCard {
    pub fn display_name(&self) -> String {
        if self.name.trim().is_empty() {
            format!("{}>{}", self.source.label(), self.target.label())
        } else {
            self.name.clone()
        }
    }

    pub fn display_name_for(&self, source: crate::view_model::ControlSource) -> String {
        if self.name.trim().is_empty() {
            format!("{}>{}", self.source.label_for(source), self.target.label())
        } else {
            self.name.clone()
        }
    }
}

pub fn conflicts(cards: &[MappingCard]) -> Vec<String> {
    let mut warnings = Vec::new();
    for (index, card) in cards.iter().enumerate().filter(|(_, card)| card.enabled
        && card.target != MappingTarget::Midi(OutputDestination::Disabled))
    {
        if cards[..index].iter().any(|other| other.enabled && other.target == card.target) { continue; }
        let matches: Vec<_> = cards[index..].iter().enumerate()
            .filter(|(_, other)| other.enabled && other.target == card.target)
            .collect();
        let complementary = |a: MappingSource, b: MappingSource| matches!((a, b),
            (MappingSource::TouchpadX, MappingSource::PmpX)
            | (MappingSource::TouchpadY, MappingSource::PmpY)
            | (MappingSource::TouchpadOnsetY, MappingSource::PmpOnsetY)
            | (MappingSource::TouchpadSpeed, MappingSource::PmpSpeed)
            | (MappingSource::TouchpadDistance, MappingSource::PmpDistance)
            | (MappingSource::TouchpadArea, MappingSource::PmpArea));
        if matches.len() == 2 {
            let first = matches[0].1;
            let second = matches[1].1;
            if (complementary(first.source, second.source) || complementary(second.source, first.source))
                && first.inverted == second.inverted && first.release == second.release
            {
                continue;
            }
        }
        if matches.len() > 1 {
            let names: Vec<_> = matches.iter().map(|(offset, other)|
                format!("{}: {}", index + offset + 1, other.display_name())).collect();
            warnings.push(format!("{}: {}. First available card wins.", card.target.label(), names.join(" / ")));
        }

    }
    warnings
}

#[derive(Default)]
pub(crate) struct MappingState {
    retained: Vec<Option<u8>>,
    was_live: Vec<bool>,
    pub(crate) resolved: Vec<(MappingTarget, u8, bool, MappingSource)>,
}

impl MappingState {
    pub(crate) fn retain_multitouch(&mut self, cards: &[MappingCard]) {
        for (index, value) in self.retained.iter_mut().enumerate() {
            if !cards.get(index).is_some_and(|card| card.source.is_multitouch()) {
                *value = None;
            }
        }
        self.resolved.clear();
    }

    pub(crate) fn update(&mut self, cards: &[MappingCard], samples: [Option<u8>; MappingSource::ALL.len()]) {
        self.update_with_hold(cards, samples, false);
    }

    pub(crate) fn update_with_hold(&mut self, cards: &[MappingCard], samples: [Option<u8>; MappingSource::ALL.len()],
        preserve_multitouch: bool)
    {
        self.retained.resize(cards.len(), None);
        self.was_live.resize(cards.len(), false);
        self.resolved.clear();
        let live: Vec<_> = cards.iter().map(|card| {
            let index = MappingSource::ALL.iter().position(|source| *source == card.source).expect("source");
            card.enabled.then_some(samples[index]).flatten()
                .map(|value| if card.inverted { 127 - value } else { value })
        }).collect();
        for (index, card) in cards.iter().enumerate() {
            if !card.enabled || card.target == MappingTarget::Midi(OutputDestination::Disabled) { continue; }
            if let Some(value) = live[index] {
                self.retained[index] = Some(value);
            } else if self.was_live[index] && card.release.send_default
                && !(preserve_multitouch && card.source.is_multitouch())
            {
                self.retained[index] = Some(card.release.default_value);
            }
            self.was_live[index] = live[index].is_some();
        }
        for card in cards.iter().filter(|card| card.enabled
            && card.target != MappingTarget::Midi(OutputDestination::Disabled))
        {
            if self.resolved.iter().any(|(target, _, _, _)| *target == card.target) { continue; }
            let winner = cards.iter().enumerate()
                .filter(|(_, other)| other.enabled && other.target == card.target)
                .find_map(|(index, other)| live[index].map(|value| (value, true, other.source)))
                .or_else(|| cards.iter().enumerate()
                    .filter(|(_, other)| other.enabled && other.target == card.target)
                    .find_map(|(index, other)| self.retained[index].map(|value| (value, false, other.source))));
            if let Some((value, active, source)) = winner { self.resolved.push((card.target, value, active, source)); }
        }
    }

    pub(crate) fn value(&self, target: MappingTarget) -> Option<u8> {
        self.resolved.iter().find(|(candidate, _, _, _)| *candidate == target).map(|(_, value, _, _)| *value)
    }

    pub(crate) fn card_value(&self, index: usize) -> Option<u8> {
        self.retained.get(index).copied().flatten()
    }
}

impl crate::Instrument {
    pub(crate) fn effective_mapping_card_banks(&self, multiplayer: bool) -> [Option<Vec<MappingCard>>; 8] {
        if !self.mapping_library_active { return self.mapping_card_banks(); }
        crate::view_model::BowModeView::MAPPING_SLOTS.map(|(_, source)| {
            let selection = if multiplayer { source.index() + 1 } else { 0 };
            Some(self.mapping_library.bank(self.mapping_library.selected[selection])
                .expect("validated selection").cards.clone())
        })
    }

    pub fn mapping_library(&self) -> &MappingLibrary {
        &self.mapping_library
    }

    pub fn mapping_library_active(&self) -> bool { self.mapping_library_active }

    pub fn activate_mapping_library(&mut self) -> Result<(), String> {
        self.validate_mapping_library(&self.mapping_library)?;
        let previous_active = self.mapping_library_active;
        let old_solo = self.bow_mode;
        let old_players = [self.player_mode(0).expect("KB1"), self.player_mode(1).expect("KB2")];
        let modes = self.mapping_library.selected.map(|id|
            self.mapping_library.bank(id).expect("validated selection").note_mode);
        self.midi_panic();
        self.mapping_library_active = true;
        self.set_bow_mode(modes[0]);
        let result = if self.bow_mode != modes[0] {
            Err("Could not restore solo note mode".into())
        } else {
            self.set_player_mode(0, modes[1]).and_then(|()| self.set_player_mode(1, modes[2]))
        };
        if let Err(error) = result {
            self.mapping_library_active = previous_active;
            self.set_bow_mode(old_solo);
            for (player, mode) in old_players.into_iter().enumerate() {
                self.set_player_mode(player, mode).map_err(|rollback|
                    format!("{error}; could not restore player mode: {rollback}"))?;
            }
            if self.bow_mode != old_solo { return Err(format!("{error}; could not restore solo note mode")); }
            return Err(error);
        }
        let previous = self.selected_surface();
        for source in crate::view_model::ControlSource::ALL { self.select_surface(source); }
        self.select_surface(previous);
        Ok(())
    }

    pub fn touchpad_required(&self) -> bool {
        use crate::view_model::ControlSource;
        if self.mode_for_source(ControlSource::Touchpad).is_touch_gated() { return true; }
        self.selected_mapping_bank(ControlSource::Touchpad).is_some_and(|bank| bank.cards.iter().any(|card|
            card.enabled && card.source.physical_source(ControlSource::Touchpad, false,
                self.surface_sources_swapped_active()) == ControlSource::Touchpad))
    }

    pub fn configure_mapping_library(&mut self, library: MappingLibrary) -> Result<(), String> {
        self.validate_mapping_library(&library)?;
        if self.mapping_library != library {
            self.midi_panic();
            self.mapping_library = library;
            if self.mapping_library_active {
                let previous = self.selected_surface();
                for source in crate::view_model::ControlSource::ALL { self.select_surface(source); }
                self.select_surface(previous);
            }
        }
        Ok(())
    }

    fn validate_mapping_library(&self, library: &MappingLibrary) -> Result<(), String> {
        library.validate()?;
        let mut banks: [Option<Vec<MappingCard>>; 8] = Default::default();
        for source in crate::view_model::ControlSource::ALL {
            let selection = if self.multiplayer_enabled() { source.index() + 1 } else { 0 };
            let index = crate::view_model::BowModeView::MAPPING_SLOTS.iter()
                .position(|slot| *slot == (crate::view_model::BowModeView::Pad, source))
                .expect("Pad mapping slot");
            banks[index] = Some(library.bank(library.selected[selection]).expect("validated selection").cards.clone());
        }
        let channels = if self.multiplayer_enabled() {
            [self.player_channel(0).expect("KB1"), self.player_channel(1).expect("KB2")]
        } else { [1, 1] };
        validate_card_routing(&banks, self.numpad_deck(), self.multiplayer_enabled() || cfg!(target_os = "linux"),
            channels, &self.numpad_routes())?;
        Ok(())
    }

    pub fn select_mapping_bank(&mut self, selection: usize, id: u64) -> Result<(), String> {
        if selection >= 3 { return Err("Invalid mapping bank selection".into()); }
        let mode = self.mapping_library.bank(id).ok_or("Mapping bank not found")?.note_mode;
        let actual_mode = if selection == 0 { self.bow_mode }
            else { self.player_mode(selection - 1).expect("validated player") };
        if self.mapping_library_active && self.mapping_library.selected[selection] == id && actual_mode == mode { return Ok(()); }
        let mut proposed = self.mapping_library.clone();
        proposed.selected[selection] = id;
        self.validate_mapping_library(&proposed)?;
        self.midi_panic();
        let was_active = self.mapping_library_active;
        self.mapping_library_active = true;
        let previous = self.mapping_library.selected[selection];
        self.mapping_library.selected[selection] = id;
        let result = if selection == 0 {
            self.set_bow_mode(mode);
            if self.bow_mode == mode { Ok(()) } else { Err("Could not change solo note mode".into()) }
        } else if self.multiplayer.active_player == Some(selection - 1) {
            self.set_bow_mode(mode);
            if self.bow_mode == mode { Ok(()) } else { Err("Could not change player note mode".into()) }
        } else {
            self.set_player_mode(selection - 1, mode)
        };
        if let Err(error) = result {
            self.mapping_library.selected[selection] = previous;
            self.mapping_library_active = was_active;
            return Err(error);
        }
        let previous = self.selected_surface();
        for source in crate::view_model::ControlSource::ALL { self.select_surface(source); }
        self.select_surface(previous);
        self.mapping_selection_changed(selection);
        Ok(())
    }

    pub fn set_mapping_bank_mode(&mut self, id: u64, mode: crate::view_model::BowModeView) -> Result<(), String> {
        let previous = self.mapping_library.clone();
        let old_solo = self.bow_mode;
        let old_players = [self.player_mode(0).expect("KB1"), self.player_mode(1).expect("KB2")];
        let mut library = previous.clone();
        let bank = library.banks.iter_mut().find(|bank| bank.id == id).ok_or("Mapping bank not found")?;
        if bank.note_mode == mode { return Ok(()); }
        bank.note_mode = mode;
        self.configure_mapping_library(library)?;
        let result = (|| {
        for selection in 0..3 {
            if self.mapping_library.selected[selection] != id { continue; }
            if selection == 0 {
                self.set_bow_mode(mode);
                if self.bow_mode != mode { return Err("Could not change solo note mode".into()); }
            } else {
                self.set_player_mode(selection - 1, mode)?;
            }
        }
        Ok(())
        })();
        if let Err(error) = result {
            self.configure_mapping_library(previous)?;
            self.set_bow_mode(old_solo);
            for (player, old_mode) in old_players.into_iter().enumerate() {
                self.set_player_mode(player, old_mode).map_err(|rollback|
                    format!("{error}; could not restore player mode: {rollback}"))?;
            }
            if self.bow_mode != old_solo { return Err(format!("{error}; could not restore solo note mode")); }
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn selected_mapping_bank(&self, source: crate::view_model::ControlSource) -> Option<&MappingBank> {
        if !self.mapping_library_active { return None; }
        let selection = if self.multiplayer_enabled() { source.index() + 1 } else { 0 };
        self.mapping_library.bank(self.mapping_library.selected[selection])
    }

    pub(crate) fn update_selected_bank_cards(&mut self, source: crate::view_model::ControlSource,
        cards: Vec<MappingCard>) -> Result<(), String>
    {
        let id = self.selected_mapping_bank(source).ok_or("Mapping library is not active")?.id;
        let mut library = self.mapping_library.clone();
        library.banks.iter_mut().find(|bank| bank.id == id).expect("selected bank").cards = cards;
        self.configure_mapping_library(library)
    }

    pub(crate) fn detach_mapping_links(&mut self, index: usize) {
        let links: Vec<_> = self.mapping_cards[index].iter().flatten().filter_map(|card| card.link).collect();
        for (other_index, bank) in self.mapping_cards.iter_mut().enumerate() {
            if other_index == index { continue; }
            for card in bank.iter_mut().flatten() {
                if card.link.is_some_and(|id| links.contains(&id)) { card.link = None; }
            }
        }
    }

    pub fn configure_mapping_card_banks(&mut self, banks: [Option<Vec<MappingCard>>; 8]) -> Result<(), String> {
        validate_card_links(&banks)?;
        self.validate_mapping_banks(&banks, self.output_mappings)?;
        if self.mapping_cards != banks {
            self.midi_panic();
            self.mapping_cards = banks;
            let previous = self.selected_surface();
            self.select_surface(crate::view_model::ControlSource::Touchpad);
            self.select_surface(crate::view_model::ControlSource::Pmp);
            self.select_surface(previous);
        }
        Ok(())
    }

    pub(crate) fn configure_mapping_pair(
        &mut self, mode: crate::view_model::BowModeView,
        first: Vec<MappingCard>, second: Vec<MappingCard>,
    ) -> Result<(), String> {
        use crate::view_model::{BowModeView, ControlSource};
        let first_index = BowModeView::MAPPING_SLOTS.iter()
            .position(|slot| *slot == (mode, ControlSource::Touchpad)).ok_or("Select a touch play mode")?;
        let second_index = BowModeView::MAPPING_SLOTS.iter()
            .position(|slot| *slot == (mode, ControlSource::Pmp)).ok_or("Select a touch play mode")?;
        validate_cards(&first, ControlSource::Touchpad)?;
        validate_cards(&second, ControlSource::Pmp)?;
        let mut banks = self.mapping_cards.clone();
        banks[first_index] = Some(first);
        banks[second_index] = Some(second);
        self.configure_mapping_card_banks(banks)
    }

    fn validate_mapping_card_routing(&self, index: usize, cards: Option<&[MappingCard]>) -> Result<(), String> {
        let mut banks = self.mapping_cards.clone();
        banks[index] = cards.map(<[MappingCard]>::to_vec);
        self.validate_mapping_banks(&banks, self.output_mappings)
    }

    pub(crate) fn validate_legacy_mapping_change(&self, index: usize,
        mappings: [crate::midi::OutputMapping; 8]) -> Result<(), String>
    {
        let mut banks = self.mapping_cards.clone();
        banks[index] = None;
        self.validate_mapping_banks(&banks, mappings)
    }

    fn validate_mapping_banks(&self, banks: &[Option<Vec<MappingCard>>; 8],
        mappings: [crate::midi::OutputMapping; 8]) -> Result<(), String>
    {
        let channels = if self.multiplayer_enabled() {
            [self.player_channel(0).expect("KB1"), self.player_channel(1).expect("KB2")]
        } else { [1, 1] };
        crate::numpad::validate_deck_routing(self.numpad_deck(), legacy_mappings(mappings, banks),
            self.multiplayer_enabled() || cfg!(target_os = "linux"), channels, &self.numpad_routes())?;
        validate_card_routing(banks, self.numpad_deck(), self.multiplayer_enabled() || cfg!(target_os = "linux"),
            channels, &self.numpad_routes())
    }
    pub fn mapping_card_banks(&self) -> [Option<Vec<MappingCard>>; 8] {
        self.mapping_cards.clone()
    }
}


pub fn validate_card_routing(
    banks: &[Option<Vec<MappingCard>>; 8], deck: &crate::numpad::NumpadDeck, separate: bool,
    channels: [u8; 2], routes: &[crate::midi::NumpadRoute; 2],
) -> Result<(), String> {
    for (index, bank) in banks.iter().enumerate() {
        let Some(cards) = bank else { continue };
        let (_, source) = crate::view_model::BowModeView::MAPPING_SLOTS[index];
        validate_cards(cards, source)?;
        for player in 0..2 {
            if routes[player].destination.is_some() || (separate && source.index() != player) { continue; }
            if routes[player].channel.unwrap_or(channels[player]) != channels[source.index()] { continue; }
            let configs = std::iter::once(&deck.fixed[player])
                .chain(deck.cards.iter().filter(|card| card.player == player).map(|card| &card.config));
            for config in configs {
                for binding in &config.keys {
                    if let crate::numpad::NumpadBinding::Cc { controller, .. } = binding {
                        if let Some(card) = cards.iter().find(|card| card.enabled
                            && card.target == MappingTarget::Midi(OutputDestination::Cc(*controller)))
                        {
                            return Err(format!("CC{controller} conflicts with mapping card '{}'", card.display_name()));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

pub fn legacy_mappings(
    mut mappings: [crate::midi::OutputMapping; 8], banks: &[Option<Vec<MappingCard>>; 8],
) -> [crate::midi::OutputMapping; 8] {
    for (mapping, bank) in mappings.iter_mut().zip(banks) {
        if bank.is_some() {
            mapping.expression = OutputDestination::Disabled;
            mapping.modulation = OutputDestination::Disabled;
            mapping.multitouch_distance = OutputDestination::Disabled;
            mapping.multitouch_area = OutputDestination::Disabled;
        }
    }
    mappings
}

impl crate::Instrument {
    pub(crate) fn has_mapping_cards(&self, mode: crate::view_model::BowModeView,
        source: crate::view_model::ControlSource) -> bool
    {
        if self.mapping_library_active { return self.selected_mapping_bank(source).is_some(); }
        crate::view_model::BowModeView::MAPPING_SLOTS.iter().position(|slot| *slot == (mode, source))
            .is_some_and(|index| self.mapping_cards[index].is_some())
    }

    pub fn mapping_cards(&self, mode: crate::view_model::BowModeView,
        source: crate::view_model::ControlSource) -> Vec<MappingCard>
    {
        if let Some(bank) = self.selected_mapping_bank(source) { return bank.cards.clone(); }
        use crate::view_model::BowModeView;
        if let Some(cards) = BowModeView::MAPPING_SLOTS.iter().position(|slot| *slot == (mode, source))
            .and_then(|index| self.mapping_cards[index].as_ref()) { return cards.clone(); }
        let mapping = self.source_output_mapping(mode, source);
        let reset = MultitouchRelease { send_default: mode != BowModeView::PadHold, default_value: 0 };
        let mut cards = vec![
            MappingCard { name: "Expression".into(), source: MappingSource::Expression,
                target: MappingTarget::Midi(mapping.expression), release: reset, ..MappingCard::default() },
            MappingCard { name: "X / vibrato".into(), source: MappingSource::Modulation,
                target: MappingTarget::Midi(mapping.modulation), release: reset, ..MappingCard::default() },
            MappingCard { name: "Velocity".into(),
                source: if mode.is_speed_bow() { MappingSource::OnsetY } else { MappingSource::Y },
                target: MappingTarget::Velocity, ..MappingCard::default() },
        ];
        if source == crate::view_model::ControlSource::Touchpad {
            for (name, input, destination, release) in [
                ("Distance", MappingSource::Distance, mapping.multitouch_distance, mapping.distance_release),
                ("Area", MappingSource::Area, mapping.multitouch_area, mapping.area_release),
            ] {
                cards.push(MappingCard { name: name.into(), source: input,
                    target: MappingTarget::Midi(destination), release, ..MappingCard::default() });
            }
        }
        let gate = self.arpeggiator_gate_sources()[source.index()];
        if gate != crate::arpeggiator::GateSource::Fixed {
            cards.push(MappingCard { name: "Arpeggiator gate".into(),
                source: if matches!(gate, crate::arpeggiator::GateSource::X | crate::arpeggiator::GateSource::XInverted) {
                    MappingSource::X
                } else { MappingSource::Y },
                target: MappingTarget::Gate,
                inverted: matches!(gate, crate::arpeggiator::GateSource::XInverted | crate::arpeggiator::GateSource::YInverted),
                release: MultitouchRelease { send_default: true,
                    default_value: ((u16::from(self.arpeggiator_config().gate.saturating_sub(1)) * 127 + 49) / 99) as u8 },
                ..MappingCard::default()
            });
        }
        cards
    }

    pub fn configure_mapping_cards(&mut self, mode: crate::view_model::BowModeView,
        source: crate::view_model::ControlSource, cards: Option<Vec<MappingCard>>) -> Result<(), String>
    {
        if let Some(cards) = &cards { validate_cards(cards, source)?; }
        let index = crate::view_model::BowModeView::MAPPING_SLOTS.iter().position(|slot| *slot == (mode, source))
            .ok_or("Select a touch play mode to edit mapping cards")?;
        if self.mapping_cards[index] == cards { return Ok(()); }
        if self.mapping_cards[index].iter().flatten().any(|card| card.link.is_some())
            || cards.iter().flatten().any(|card| card.link.is_some())
        {
            return Err("Linked mapping banks must be updated together".into());
        }
        self.validate_mapping_card_routing(index, cards.as_deref())?;
        self.midi_panic();
        self.mapping_cards[index] = cards;
        let previous = self.selected_surface();
        self.select_surface(source);
        self.select_surface(previous);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_validates_names_selections_and_shared_bank_identity() {
        let mut library = MappingLibrary::default();
        library.validate().unwrap();
        let id = library.create("Custom".into(), crate::view_model::BowModeView::Pad).unwrap();
        library.selected = [1, id, id];
        library.rename(id, "Shared".into()).unwrap();
        assert_eq!(library.bank(library.selected[1]).unwrap().name, "Shared");
        assert_eq!(library.bank(library.selected[2]).unwrap().name, "Shared");
        let previous = library.clone();
        assert!(library.rename(id, "piano".into()).is_err());
        assert_eq!(library, previous);
        library.selected[0] = u64::MAX;
        assert!(library.validate().is_err());
    }

    #[test]
    fn source_labels_and_automatic_names_identify_selected_surface() {
        use crate::view_model::ControlSource;
        let card = MappingCard { name: String::new(), source: MappingSource::Speed,
            target: MappingTarget::Velocity, ..Default::default() };
        assert_eq!(card.display_name_for(ControlSource::Touchpad), "Touchpad bowing speed>Note velocity");
        assert_eq!(card.display_name_for(ControlSource::Pmp), "PMP bowing speed>Note velocity");
        assert_eq!(MappingSource::X.label_for(ControlSource::Pmp), "PMP X");
        assert_eq!(MappingSource::Area.label_for(ControlSource::Touchpad), "Touchpad area");
        assert_eq!(MappingSource::Expression.label_for(ControlSource::Pmp), "Mode expression");
    }

    #[test]
    fn one_source_fans_out_to_independent_midi_destinations() {
        let cards: Vec<_> = [
            OutputDestination::Cc(10), OutputDestination::Cc(47), OutputDestination::PitchBend,
        ].into_iter().map(|destination| MappingCard {
            source: MappingSource::X, target: MappingTarget::Midi(destination), ..Default::default()
        }).collect();
        let mut state = MappingState::default();
        let mut samples = [None; MappingSource::ALL.len()];
        samples[0] = Some(63);
        state.update(&cards, samples);
        for card in &cards { assert_eq!(state.value(card.target), Some(63)); }
        assert!(conflicts(&cards).is_empty());
    }

    #[test]
    fn default_surface_pairs_are_not_reported_as_conflicts() {
        let library = MappingLibrary::default();
        for bank in &library.banks {
            assert!(conflicts(&bank.cards).is_empty(), "{}", bank.name);
        }
        let mut cards = library.bank(3).unwrap().cards.clone();
        cards[3].inverted = true;
        assert!(conflicts(&cards).iter().any(|warning| warning.contains("CC11")));
        cards[3].inverted = false;
        cards.push(cards[0].clone());
        assert!(conflicts(&cards).iter().any(|warning| warning.contains("CC11")));
    }

    #[test]
    fn equivalent_surface_pair_still_prioritizes_the_first_live_card() {
        let library = MappingLibrary::default();
        let cards = &library.bank(3).unwrap().cards;
        let mut state = MappingState::default();
        let mut samples = [None; MappingSource::ALL.len()];
        samples[9] = Some(30);
        samples[15] = Some(90);
        let target = MappingTarget::Midi(OutputDestination::Cc(11));
        state.update(cards, samples);
        assert_eq!(state.value(target), Some(30));
        samples[9] = None;
        state.update(cards, samples);
        assert_eq!(state.value(target), Some(90));
    }

    #[test]
    fn first_live_card_wins_before_release_defaults_and_holds() {
        let target = MappingTarget::Midi(OutputDestination::Cc(20));
        let cards = vec![
            MappingCard { name: "Distance first".into(), source: MappingSource::Distance, target,
                release: MultitouchRelease { send_default: true, default_value: 17 }, ..Default::default() },
            MappingCard { name: "Y fallback".into(), source: MappingSource::Y, target, inverted: true,
                ..Default::default() },
            MappingCard { name: "Y to bend too".into(), source: MappingSource::Y,
                target: MappingTarget::Midi(OutputDestination::PitchBend), ..Default::default() },
        ];
        let mut state = MappingState::default();
        let mut values = [None; MappingSource::ALL.len()];
        values[1] = Some(25);
        state.update(&cards, values);
        assert_eq!(state.value(target), Some(102));
        assert_eq!(state.value(MappingTarget::Midi(OutputDestination::PitchBend)), Some(25));
        values[6] = Some(80);
        state.update(&cards, values);
        assert_eq!(state.value(target), Some(80));
        values[6] = None;
        state.update(&cards, values);
        assert_eq!(state.value(target), Some(102), "release default cannot override a live fallback");
        state.update(&cards, [None; MappingSource::ALL.len()]);
        assert_eq!(state.value(target), Some(17), "first retained/default card wins without live input");
        let warning = conflicts(&cards).join("\n");
        assert!(warning.contains("Distance first") && warning.contains("Y fallback") && warning.contains("CC20"));
    }

    #[test]
    fn later_release_defaults_are_applied_before_resolving_fallback() {
        let target = MappingTarget::Gate;
        let cards = [
            MappingCard { source: MappingSource::Area, target, ..Default::default() },
            MappingCard { source: MappingSource::Y, target,
                release: MultitouchRelease { send_default: true, default_value: 42 }, ..Default::default() },
        ];
        let mut state = MappingState::default();
        let mut samples = [None; MappingSource::ALL.len()];
        samples[1] = Some(80);
        state.update(&cards, samples);
        state.update(&cards, [None; MappingSource::ALL.len()]);
        assert_eq!(state.value(target), Some(42));
    }
}
