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
}

impl MappingSource {
    pub const ALL: [Self; 8] = [
        Self::X, Self::Y, Self::OnsetY, Self::Speed, Self::Expression,
        Self::Modulation, Self::Distance, Self::Area,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::X => "X", Self::Y => "Y", Self::OnsetY => "Y at onset",
            Self::Speed => "Bow speed", Self::Expression => "Mode expression",
            Self::Modulation => "Mode X / vibrato", Self::Distance => "Touch distance",
            Self::Area => "Touch area",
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

pub fn validate_cards(cards: &[MappingCard], source: crate::view_model::ControlSource) -> Result<(), String> {
    for card in cards {
        if card.name.chars().count() > 40 || card.name.chars().any(char::is_control) {
            return Err("Mapping names need at most 40 printable characters".into());
        }
        if card.release.default_value > 127
            || matches!(card.target, MappingTarget::Midi(OutputDestination::Cc(cc)) if cc > 127)
        {
            return Err(format!("{}: MIDI values must be between 0 and 127", card.display_name()));
        }
        if source != crate::view_model::ControlSource::Touchpad
            && matches!(card.source, MappingSource::Distance | MappingSource::Area)
        {
            return Err(format!("{}: multitouch requires the touchpad", card.display_name()));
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
}

pub fn conflicts(cards: &[MappingCard]) -> Vec<String> {
    let mut warnings = Vec::new();
    for (index, card) in cards.iter().enumerate().filter(|(_, card)| card.enabled
        && card.target != MappingTarget::Midi(OutputDestination::Disabled))
    {
        if cards[..index].iter().any(|other| other.enabled && other.target == card.target) { continue; }
        let names: Vec<_> = cards[index..].iter().enumerate()
            .filter(|(_, other)| other.enabled && other.target == card.target)
            .map(|(offset, other)| format!("{}: {}", index + offset + 1, other.display_name())).collect();
        if names.len() > 1 {
            warnings.push(format!("{}: {}. First available card wins.", card.target.label(), names.join(" / ")));
        }

    }
    warnings
}

#[derive(Default)]
pub(crate) struct MappingState {
    retained: Vec<Option<u8>>,
    was_live: Vec<bool>,
    pub(crate) resolved: Vec<(MappingTarget, u8, bool)>,
}

impl MappingState {
    pub(crate) fn retain_multitouch(&mut self, cards: &[MappingCard]) {
        for (index, value) in self.retained.iter_mut().enumerate() {
            if !cards.get(index).is_some_and(|card| matches!(card.source, MappingSource::Distance | MappingSource::Area)) {
                *value = None;
            }
        }
        self.resolved.clear();
    }

    pub(crate) fn update(&mut self, cards: &[MappingCard], samples: [Option<u8>; 8]) {
        self.update_with_hold(cards, samples, false);
    }

    pub(crate) fn update_with_hold(&mut self, cards: &[MappingCard], samples: [Option<u8>; 8],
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
                && !(preserve_multitouch && matches!(card.source, MappingSource::Distance | MappingSource::Area))
            {
                self.retained[index] = Some(card.release.default_value);
            }
            self.was_live[index] = live[index].is_some();
        }
        for card in cards.iter().filter(|card| card.enabled
            && card.target != MappingTarget::Midi(OutputDestination::Disabled))
        {
            if self.resolved.iter().any(|(target, _, _)| *target == card.target) { continue; }
            let winner = cards.iter().enumerate()
                .filter(|(_, other)| other.enabled && other.target == card.target)
                .find_map(|(other, _)| live[other].map(|value| (value, true)))
                .or_else(|| cards.iter().enumerate()
                    .filter(|(_, other)| other.enabled && other.target == card.target)
                    .find_map(|(other, _)| self.retained[other].map(|value| (value, false))));
            if let Some((value, active)) = winner { self.resolved.push((card.target, value, active)); }
        }
    }

    pub(crate) fn value(&self, target: MappingTarget) -> Option<u8> {
        self.resolved.iter().find(|(candidate, _, _)| *candidate == target).map(|(_, value, _)| *value)
    }
}

impl crate::Instrument {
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
        crate::view_model::BowModeView::MAPPING_SLOTS.iter().position(|slot| *slot == (mode, source))
            .is_some_and(|index| self.mapping_cards[index].is_some())
    }

    pub fn mapping_cards(&self, mode: crate::view_model::BowModeView,
        source: crate::view_model::ControlSource) -> Vec<MappingCard>
    {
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
    fn one_source_fans_out_to_independent_midi_destinations() {
        let cards: Vec<_> = [
            OutputDestination::Cc(10), OutputDestination::Cc(47), OutputDestination::PitchBend,
        ].into_iter().map(|destination| MappingCard {
            source: MappingSource::X, target: MappingTarget::Midi(destination), ..Default::default()
        }).collect();
        let mut state = MappingState::default();
        let mut samples = [None; 8];
        samples[0] = Some(63);
        state.update(&cards, samples);
        for card in &cards { assert_eq!(state.value(card.target), Some(63)); }
        assert!(conflicts(&cards).is_empty());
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
        let mut values = [None; 8];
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
        state.update(&cards, [None; 8]);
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
        let mut samples = [None; 8];
        samples[1] = Some(80);
        state.update(&cards, samples);
        state.update(&cards, [None; 8]);
        assert_eq!(state.value(target), Some(42));
    }
}
