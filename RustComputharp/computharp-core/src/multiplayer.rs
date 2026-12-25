use crate::keyboard::KeyboardId;
use crate::music::MidiNotes;
use crate::view_model::{BowModeView, ControlSource};
use crate::Instrument;

struct Player {
    mode: BowModeView,
    channel: u8,
    pressure: u8,
    notes: Vec<MidiNotes>,
    drones: Vec<MidiNotes>,
    octave_pedal: bool,
    selector: bool,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            mode: BowModeView::Off, channel: 1, pressure: 127,
            notes: Vec::new(), drones: Vec::new(), octave_pedal: false, selector: false,
        }
    }
}

pub(crate) struct Multiplayer {
    pub(crate) enabled: bool,
    pub(crate) active_player: Option<usize>,
    players: [Player; 2],
    initialized: bool,
}

impl Default for Multiplayer {
    fn default() -> Self {
        let mut players = [Player::default(), Player::default()];
        players[1].channel = 2;
        Self { enabled: false, active_player: None, players, initialized: false }
    }
}

impl Instrument {
    pub fn multiplayer_enabled(&self) -> bool { self.multiplayer.enabled }

    pub(crate) fn multiplayer_has_notes(&self) -> bool {
        self.multiplayer.enabled && self.multiplayer.players.iter()
            .any(|player| !player.notes.is_empty() || !player.drones.is_empty())
    }

    pub fn player_mode(&self, player: usize) -> Option<BowModeView> {
        self.multiplayer.players.get(player).map(|state| state.mode)
    }

    pub fn player_channel(&self, player: usize) -> Option<u8> {
        self.multiplayer.players.get(player).map(|state| state.channel)
    }

    pub fn mode_for_source(&self, source: ControlSource) -> BowModeView {
        if self.multiplayer.enabled { self.multiplayer.players[source.index()].mode }
        else { self.bow_mode }
    }

    pub fn editor_mode(&self) -> BowModeView {
        self.mode_for_source(self.output_source())
    }

    pub(crate) fn player_pedal(&self, id: KeyboardId) -> bool {
        if !self.multiplayer.enabled { return self.octave_pedal; }
        match id {
            KeyboardId::Primary if self.multiplayer.active_player == Some(0) => self.octave_pedal,
            KeyboardId::Secondary if self.multiplayer.active_player == Some(1) => self.octave_pedal,
            KeyboardId::Primary => self.multiplayer.players[0].octave_pedal,
            KeyboardId::Secondary => self.multiplayer.players[1].octave_pedal,
            KeyboardId::NaK => false,
        }
    }

    pub(crate) fn player_drone_contains(&self, id: KeyboardId, note: MidiNotes) -> bool {
        if !self.multiplayer.enabled { return self.drone_notes.contains(&note); }
        match id {
            KeyboardId::Primary => self.multiplayer.players[0].drones.contains(&note),
            KeyboardId::Secondary => self.multiplayer.players[1].drones.contains(&note),
            KeyboardId::NaK => false,
        }
    }

    pub fn set_multiplayer_enabled(&mut self, enabled: bool) -> Result<(), String> {
        if self.multiplayer.enabled == enabled { return Ok(()); }
        self.validate_numpad_routing(self.numpad_configs(), self.output_mappings(), enabled)?;
        self.midi_panic();
        self.midi_port.set_multiplayer_outputs(enabled)?;
        if enabled && !self.multiplayer.initialized {
            for player in &mut self.multiplayer.players { player.mode = self.bow_mode; }
            self.multiplayer.initialized = true;
        }
        for index in 0..2 {
            self.select_surface(Self::player_source(index));
            let channel = if enabled { self.multiplayer.players[index].channel } else { 1 };
            if let Err(error) = self.midi_port.set_output_channel(channel) {
                let mut rollback_errors = Vec::new();
                if let Err(err) = self.midi_port.set_multiplayer_outputs(!enabled) {
                    rollback_errors.push(err);
                }
                for rollback in 0..index {
                    self.select_surface(Self::player_source(rollback));
                    let old = if self.multiplayer.enabled {
                        self.multiplayer.players[rollback].channel
                    } else { 1 };
                    if let Err(err) = self.midi_port.set_output_channel(old) {
                        rollback_errors.push(err);
                    }
                }
                return Err(if rollback_errors.is_empty() { error } else {
                    format!("{error}; rollback failed: {}", rollback_errors.join("; "))
                });
            }
        }
        for player in 0..2 {
            let source = Self::player_source(player);
            self.select_surface(source);
            let mode = if enabled { self.multiplayer.players[player].mode } else { self.bow_mode };
            if let Err(error) = self.midi_port.set_output_mapping(self.source_output_mapping(mode, source)) {
                let mut rollback_errors = Vec::new();
                if let Err(err) = self.midi_port.set_multiplayer_outputs(!enabled) {
                    rollback_errors.push(err);
                }
                for rollback in 0..2 {
                    let old_source = Self::player_source(rollback);
                    self.select_surface(old_source);
                    let old_channel = if self.multiplayer.enabled {
                        self.multiplayer.players[rollback].channel
                    } else { 1 };
                    if let Err(err) = self.midi_port.set_output_channel(old_channel) {
                        rollback_errors.push(err);
                    }
                    let old_mode = if self.multiplayer.enabled {
                        self.multiplayer.players[rollback].mode
                    } else { self.bow_mode };
                    if let Err(err) = self.midi_port.set_output_mapping(self.source_output_mapping(old_mode, old_source)) {
                        rollback_errors.push(err);
                    }
                }
                return Err(if rollback_errors.is_empty() { error } else {
                    format!("{error}; rollback failed: {}", rollback_errors.join("; "))
                });
            }
            if mode == BowModeView::Off { self.midi_port.restore_keyboard_controls(); }
        }
        self.multiplayer.enabled = enabled;
        for source in ControlSource::ALL { self.select_surface(source); }
        self.clear_numpad_selections();
        Ok(())
    }

    pub fn set_player_channels(&mut self, channels: [u8; 2]) -> Result<(), String> {
        if channels.iter().any(|channel| !(1..=16).contains(channel)) {
            return Err("MIDI output channels must be between 1 and 16".into());
        }
        if channels == [self.multiplayer.players[0].channel, self.multiplayer.players[1].channel] {
            return Ok(());
        }
        crate::numpad::validate_numpad_routing(
            self.numpad_configs(), crate::surface_mapping::legacy_mappings(self.output_mappings(), &self.effective_mapping_card_banks(self.multiplayer.enabled)), self.multiplayer.enabled,
            channels, &self.numpad_routes(),
        )?;
        crate::surface_mapping::validate_card_routing(&self.effective_mapping_card_banks(self.multiplayer.enabled), self.numpad_deck(),
            self.multiplayer.enabled || cfg!(target_os = "linux"),
            if self.multiplayer.enabled { channels } else { [1, 1] }, &self.numpad_routes())?;
        if self.multiplayer.enabled {
            self.midi_panic();
            for index in 0..2 {
                self.select_surface(Self::player_source(index));
                if let Err(error) = self.midi_port.set_output_channel(channels[index]) {
                    for rollback in 0..index {
                        self.select_surface(Self::player_source(rollback));
                        if let Err(rollback_error) =
                            self.midi_port.set_output_channel(self.multiplayer.players[rollback].channel)
                        {
                            eprintln!("Could not restore MIDI channel: {rollback_error}");
                        }
                    }
                    return Err(error);
                }
            }
        }
        for (player, channel) in self.multiplayer.players.iter_mut().zip(channels) {
            player.channel = channel;
        }
        Ok(())
    }

    pub fn set_player_mode(&mut self, player: usize, mode: BowModeView) -> Result<(), String> {
        if player >= 2 { return Err("Invalid player".into()); }
        self.multiplayer.initialized = true;
        if self.multiplayer.enabled {
            self.with_player(player, |instrument| instrument.set_bow_mode(mode));
            if self.multiplayer.players[player].mode != mode {
                return Err(self.pfp.error.clone().unwrap_or_else(|| "Could not change player mode".into()));
            }
        } else {
            self.multiplayer.players[player].mode = mode;
        }
        Ok(())
    }

    pub(crate) fn player_source(player: usize) -> ControlSource {
        if player == 0 { ControlSource::Touchpad } else { ControlSource::Pmp }
    }

    pub(crate) fn active_keyboard(&self) -> Option<KeyboardId> {
        self.multiplayer.active_player.map(|player| {
            if player == 0 { KeyboardId::Primary } else { KeyboardId::Secondary }
        })
    }

    pub(crate) fn with_player<R>(&mut self, player: usize, work: impl FnOnce(&mut Self) -> R) -> R {
        debug_assert!(self.multiplayer.active_player.is_none());
        self.select_surface(Self::player_source(player));
        self.multiplayer.active_player = Some(player);
        self.swap_player(player);
        let result = work(self);
        self.swap_player(player);
        self.multiplayer.active_player = None;
        result
    }

    fn swap_player(&mut self, index: usize) {
        let player = &mut self.multiplayer.players[index];
        std::mem::swap(&mut self.bow_mode, &mut player.mode);
        std::mem::swap(&mut self.pressure, &mut player.pressure);
        std::mem::swap(&mut self.notes_on, &mut player.notes);
        std::mem::swap(&mut self.drone_notes, &mut player.drones);
        std::mem::swap(&mut self.octave_pedal, &mut player.octave_pedal);
        std::mem::swap(&mut self.alt_selector, &mut player.selector);
    }
}
