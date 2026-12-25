use crate::arpeggiator::{
    ArpeggiatorConfig, ClockSource, EditorSession, EditorTransition, Pattern, PatternEdit,
    PatternEditor, SavedPattern, UnsavedDecision,
};
use crate::arp_scheduler::Scheduler;
use crate::jack_clock::JackPosition;
use crate::keyboard::{KeyboardId, KeyPressState};
use crate::Instrument;
use std::time::Instant;

/// Console state captured when the editor actually opened.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ArpConsoleContext {
    screen: crate::console::ConsoleScreen,
    cursor: usize,
    active: bool,
    player: usize,
    pattern_cursor: usize,
}

pub struct ArpEditor {
    player: usize,
    session: EditorSession,
    context: ArpConsoleContext,
    pending_create: Option<String>,
}

impl ArpEditor {
    pub fn session_mut(&mut self) -> &mut EditorSession { &mut self.session }
}

impl Instrument {
    pub(crate) fn process_view_shortcut(
        &mut self, id: KeyboardId, code: u16, state: KeyPressState, selector: bool,
    ) -> bool {
        let legends = self.keyboard_display.legends;
        if id != KeyboardId::NaK && !selector && !self.console_editing()
            && self.arpeggiator_editor_pending().is_none()
            && matches!(code, 0x6B | 0x6D)
            && self.find_key(id, 0x5D).is_some_and(|(_, _, old)| old == KeyPressState::Down)
        {
            if state != KeyPressState::Down { return false; }
            if !self.find_key(id, code).is_some_and(|(_, _, old)| old == KeyPressState::Up) { return true; }
            self.shortcut_keys.push((id, code));
            self.set_key_state(id, code, state);
            self.cycle_scale_type(if code == 0x6B { 1 } else { -1 });
            self.preview_scale_shortcut();
            self.console.events.push(crate::console::ConsoleEvent::SettingsChanged);
            return true;
        }
        if id != KeyboardId::NaK && !selector && !self.console_editing()
            && (0x70..=0x7B).contains(&code)
            && self.find_key(id, 0x5D).is_some_and(|(_, _, old)| old == KeyPressState::Down)
        {
            if state != KeyPressState::Down { return false; }
            if !self.find_key(id, code).is_some_and(|(_, _, old)| old == KeyPressState::Up) { return true; }
            self.shortcut_keys.push((id, code));
            self.set_key_state(id, code, state);
            let player = usize::from(id == KeyboardId::Secondary);
            let index = usize::from(code - 0x70);
            let result = self.saved_patterns.get(index).map(|pattern| pattern.id)
                .ok_or_else(|| format!("No saved arpeggio in slot {}", index + 1))
                .and_then(|pattern| self.select_arpeggiator_pattern(player, pattern).map(|_| ()));
            if let Err(error) = result { eprintln!("{error}"); self.set_console_message(Some(error)); }
            return true;
        }
        let instrument_key = legends.shortcut_key(0x49);
        let mapping_key = legends.shortcut_key(0x4D);
        let midi_bank_key = legends.shortcut_key(0x53);
        let arp_key = legends.shortcut_key(0x41);
        if id == KeyboardId::NaK || selector || self.console_editing()
            || ![instrument_key, mapping_key, midi_bank_key, arp_key, legends.shortcut_key(0x51),
                legends.shortcut_key(0x43), legends.shortcut_key(0x58), legends.shortcut_key(0x44)].contains(&code)
            || !self.find_key(id, 0x5D).is_some_and(|(_, _, old)| old == KeyPressState::Down)
        {
            return false;
        }
        if state != KeyPressState::Down { return false; }
        if !self.find_key(id, code).is_some_and(|(_, _, old)| old == KeyPressState::Up) {
            return true;
        }
        self.shortcut_keys.push((id, code));
        self.set_key_state(id, code, state);
        let result = if self.arpeggiator_editor_pending().is_some() {
            Err("A pattern save is in progress".into())
        } else {
            match code {
                key if key == midi_bank_key => {
                    self.open_midi_bank_prompt(usize::from(id == KeyboardId::Secondary));
                    Ok(())
                }
                key if key == legends.shortcut_key(0x43) => {
                    self.open_clock_menu();
                    Ok(())
                }
                key if key == legends.shortcut_key(0x51) => {
                    let mut config = self.quantizer_config();
                    config.enabled = !config.enabled;
                    self.configure_quantizer(config).map(|()| {
                        self.preview_quantizer(config.enabled);
                        self.console.events.push(crate::console::ConsoleEvent::SettingsChanged);
                    })
                }
                key if key == legends.shortcut_key(0x58) => {
                    let player = usize::from(id == KeyboardId::Secondary);
                    let enabled = !self.multitouch_enabled()[player];
                    self.set_multitouch_enabled(player, enabled).map(|()| {
                        self.preview_multitouch(player, enabled);
                        self.console.events.push(crate::console::ConsoleEvent::SettingsChanged);
                    })
                }
                key if key == legends.shortcut_key(0x44) => {
                    let player = usize::from(id == KeyboardId::Secondary);
                    let enabled = !self.drums_enabled()[player];
                    self.set_drums_enabled(player, enabled).map(|()| {
                        self.set_console_message(Some(format!("KB{} Drums {}", player + 1,
                            if enabled { "on" } else { "off" })));
                        self.console.events.push(crate::console::ConsoleEvent::SettingsChanged);
                    })
                }
                key if key == instrument_key && self.arpeggiator_editor_open() =>
                    self.request_arpeggiator_transition(EditorTransition::Instrument).map(|_| ()),
                key if key == instrument_key => {
                    self.close_mapping_editor();
                    self.set_console_active(false);
                    Ok(())
                }
                key if key == mapping_key && !self.editor_mode().is_touch_gated() =>
                    Err("Select a touch play mode first".into()),
                key if key == mapping_key && self.arpeggiator_editor_open() =>
                    self.request_arpeggiator_transition(EditorTransition::Mapping).map(|_| ()),
                key if key == mapping_key && self.mapping_editor_open() => {
                    self.set_console_active(false);
                    Ok(())
                }
                key if key == mapping_key => self.open_mapping_editor(),
                key if key == arp_key && self.arpeggiator_editor_open() => {
                    self.set_console_active(false);
                    Ok(())
                }
                key if key == arp_key => {
                    self.close_mapping_editor();
                    let result = self.open_arpeggiator_editor(self.console.arp_player);
                    if result.is_ok() { self.set_console_active(false); }
                    result
                }
                _ => unreachable!(),
            }
        };
        if let Err(error) = result {
            eprintln!("{error}");
            self.set_console_message(Some(error));
        }
        true
    }

    pub(crate) fn process_arpeggiator_key(
        &mut self, id: KeyboardId, code: u16, state: KeyPressState, selector: bool,
    ) -> bool {
        if id == KeyboardId::NaK { return false; }
        let down = state == KeyPressState::Down;
        if !self.console_editing() && self.arpeggiator_editor_pending().is_none()
            && selector && code == 0xA2
        {
            if down && self.find_key(id, code).is_some_and(|(_, _, old)| old == KeyPressState::Up) {
                self.shortcut_keys.push((id, code));
                self.set_key_state(id, code, state);
                let player = usize::from(id == KeyboardId::Secondary);
                let enabled = if self.arp_shared { self.arp_shared_owner.is_none() }
                    else { !self.arp_enabled_players[player] };
                let result = self.set_arpeggiator_player_enabled(player, enabled);
                if let Err(error) = result {
                    eprintln!("{error}");
                    self.set_console_message(Some(error));
                }
                return true;
            }
        }
        if !self.arpeggiator_editor_open() || self.console_active() { return false; }
        if code == 0x6A { return false; }
        let keyboard = usize::from(id == KeyboardId::Secondary);
        if self.arpeggiator_editor_pending().is_some() {
            if !down {
                if let Some(index) = crate::numpad::numpad_index(code) {
                    self.process_numpad_key(id, index, state);
                    return true;
                }
            }
            if !down && crate::arpeggiator::editor_cell(code).is_some() {
                if let Err(error) = self.arpeggiator_editor_key(keyboard, code, false) {
                    self.set_console_message(Some(error));
                }
                self.selector_keys.retain(|key| *key != (id, code));
                self.set_key_state(id, code, state);
                return true;
            }
            return down;
        }
        if code == 0xA2 {
            self.set_key_state(id, code, state);
            return true;
        }
        if matches!(code, 0x25 | 0x27) {
            self.set_key_state(id, code, state);
            if down {
                let direction = if code == 0x25 { -1 } else { 1 };
                let ctrl = self.find_key(id, 0xA2).is_some_and(|(_, _, old)| old == KeyPressState::Down);
                let result = if ctrl {
                    let values = [4, 8, 16, 32, 64];
                    let mut config = self.arpeggiator_config();
                    let index = values.iter().position(|value| *value == config.subdivision).unwrap_or(2);
                    let next = (index as i32 + direction).clamp(0, values.len() as i32 - 1) as usize;
                    config.subdivision = values[next];
                    let result = self.configure_arpeggiator(config);
                    if result.is_ok() {
                        self.console.events.push(crate::console::ConsoleEvent::SettingsChanged);
                    }
                    result
                } else {
                    self.scroll_arpeggiator_editor(direction)
                };
                if let Err(error) = result { self.set_console_message(Some(error)); }
            }
            return true;
        }
        if matches!(code, 0x0D | crate::input::NUMPAD_ENTER) {
            if down {
                self.shortcut_keys.push((id, code));
                self.set_key_state(id, code, state);
                self.console.events.push(crate::console::ConsoleEvent::SaveArpeggiator {
                    resolve_transition: false,
                });
            }
            return true;
        }
        if crate::arpeggiator::editor_cell(code).is_some() {
            if let Err(error) = self.arpeggiator_editor_key_with_selector(keyboard, code, down, selector) {
                eprintln!("{error}");
                self.set_console_message(Some(error));
            }
            self.set_key_state(id, code, state);
            if !down { self.selector_keys.retain(|key| *key != (id, code)); }
            return true;
        }
        if matches!(code, 0x08 | 0x20 | 0x26 | 0x28)
            || self.find_key(id, code).is_some_and(|(kind, _, _)| kind == crate::keyboard::KKeyType::Note)
        {
            self.set_key_state(id, code, state);
            if down && !self.selector_keys.contains(&(id, code)) {
                self.selector_keys.push((id, code));
            } else if !down {
                self.selector_keys.retain(|key| *key != (id, code));
            }
            return true;
        }
        false
    }

    pub(crate) fn arpeggiator_cell(&self, code: u16) -> Option<crate::view_model::ArpeggiatorCell> {
        let editor = self.arp_editor.as_ref()?;
        let (row, column) = crate::arpeggiator::editor_cell(code)?;
        let step = editor.session.editor().offset() + column;
        Some(crate::view_model::ArpeggiatorCell {
            enabled: editor.session.editor().edit().live().get(row, step)?,
            muted: editor.session.editor().edit().live().muted(row, step)?,
            current: self.arpeggiator_position(editor.player) == Some(step),
        })
    }

    pub(crate) fn arpeggiator_preview(&self) -> Option<crate::console::ConsolePreview> {
        let editor = self.arp_editor.as_ref()?;
        let session = &editor.session;
        let edit = session.editor().edit();
        let mut entries = vec![
            format!("KB{}: {}{}", editor.player + 1, edit.name(), if session.is_dirty() { " *" } else { "" }),
            format!("Steps {}-{}", session.editor().offset() + 1, session.editor().offset() + 10),
        ];
        entries.push("Auto-save; MENU+I instrument".into());
        entries.push("Left/Right: scroll".into());
        Some(crate::console::ConsolePreview { title: "ARPEGGIATOR".into(), entries, selected: 0 })
    }

    pub fn arpeggiator_enabled(&self) -> bool { self.arp_scheduler.is_some() }

    pub fn arpeggiator_shared(&self) -> bool { self.arp_shared }
    pub fn arpeggiator_players(&self) -> [bool; 2] { self.arp_enabled_players }
    pub fn arpeggiator_shared_owner(&self) -> Option<usize> { self.arp_shared_owner }

    pub(crate) fn arpeggiates_keyboard(&self, player: usize) -> bool {
        self.arp_scheduler.is_some() && if self.arp_shared {
            self.arp_shared_owner.is_some()
        } else {
            self.arp_enabled_players[player]
        }
    }

    pub fn set_arpeggiator_shared(&mut self, shared: bool) -> Result<(), String> {
        if self.arp_shared == shared { return Ok(()); }
        if self.arp_editor.is_some() {
            return Err("Close the arpeggiator editor before changing scope".into());
        }
        self.set_arpeggiator_enabled(false)?;
        if shared {
            self.arp_individual = Some((self.arp_patterns, self.arp_pattern_ids));
        } else if let Some((patterns, ids)) = self.arp_individual.take() {
            self.arp_pattern_ids = ids;
            self.arp_patterns = std::array::from_fn(|player| ids[player]
                .and_then(|id| self.saved_patterns.iter().find(|saved| saved.id == id))
                .map_or(patterns[player], |saved| saved.pattern));
        }
        self.arp_shared = shared;
        Ok(())
    }

    pub fn set_arpeggiator_player_enabled(&mut self, player: usize, enabled: bool) -> Result<(), String> {
        if player >= 2 { return Err("Invalid arpeggiator player".into()); }
        let mut players = self.arp_enabled_players;
        let mut owner = self.arp_shared_owner;
        if self.arp_shared {
            owner = enabled.then_some(player);
            players = [false; 2];
            if enabled { players[player] = true; }
        } else {
            players[player] = enabled;
        }
        self.set_arpeggiator_players(players, owner)
    }

    fn set_arpeggiator_players(&mut self, players: [bool; 2], owner: Option<usize>) -> Result<(), String> {
        if players == self.arp_enabled_players && owner == self.arp_shared_owner { return Ok(()); }
        let was_enabled = self.arpeggiator_enabled();
        let enabled = players.iter().any(|enabled| *enabled);
        if !was_enabled && enabled {
            let scheduler = self.create_arpeggiator(self.arp_config)?;
            self.arp_enabled_players = players;
            self.arp_shared_owner = owner;
            self.arp_scheduler = Some(scheduler);
            self.resync_arp_and_live_notes();
            let result = (|| {
                if self.arp_config.clock == ClockSource::Internal {
                    self.arp_scheduler.as_ref().expect("scheduler just installed")
                        .start_at(self.arp_clock_input.internal_origin()?)?;
                }
                self.arp_clock_input.attach(self.arp_config.clock,
                    self.arp_scheduler.as_ref().expect("scheduler just installed"))
            })();
            if let Err(error) = result {
                self.arp_scheduler = None;
                self.arp_enabled_players = [false; 2];
                self.arp_shared_owner = None;
                self.resync_arp_and_live_notes();
                return Err(error);
            }
        } else if was_enabled && !enabled {
            self.arp_clock_input.detach()?;
            if let Some(scheduler) = self.arp_scheduler.take() { scheduler.stop()?; }
            self.arp_held = Default::default();
            self.arp_touch = [None; 2];
            self.arp_enabled_players = players;
            self.arp_shared_owner = owner;
            self.resync_arp_and_live_notes();
        } else {
            if let Some(scheduler) = &self.arp_scheduler {
                for player in 0..2 {
                    if self.arp_enabled_players[player] && !players[player] {
                        scheduler.clear(player)?;
                        self.arp_held[player].clear();
                        self.arp_touch[player] = None;
                    }
                }
            }
            self.arp_enabled_players = players;
            self.arp_shared_owner = owner;
            self.resync_arp_and_live_notes();
        }
        Ok(())
    }

    fn resync_arp_and_live_notes(&mut self) {
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            for player in 0..2 {
                self.with_player(player, |instrument| {
                    if instrument.bow_mode.is_touch_gated() { instrument.sync_pfp_notes(); }
                    else { instrument.sync_held_notes(); }
                });
            }
        } else if self.bow_mode.is_touch_gated() { self.sync_pfp_notes(); }
        else { self.sync_held_notes(); }
        self.sync_drums();
    }

    pub(crate) fn playback_view(&self) -> crate::view_model::PlaybackView {
        use crate::view_model::PlaybackView;
        if self.arpeggiator_enabled() {
            let pattern = if let Some(editor) = &self.arp_editor {
                editor.session.editor().edit().name()
            } else {
                match self.arpeggiator_pattern_id(self.console.arp_player) {
                    None => "Unnamed",
                    Some(id) => self.saved_patterns.iter().find(|pattern| pattern.id == id)
                        .map_or("Unknown pattern", |pattern| pattern.name.as_str()),
                }
            };
            PlaybackView::Arpeggiator { pattern: pattern.into() }
        } else if self.quantizer_config.enabled {
            PlaybackView::Quantizer { subdivision: self.quantizer_config.subdivision }
        } else {
            PlaybackView::Normal
        }
    }

    pub fn quantizer_config(&self) -> crate::quantizer::QuantizerConfig { self.quantizer_config }

    pub fn quantizer_status(&self) -> Option<String> {
        self.quantizer_runtime.as_ref().map(|runtime| match runtime.status() {
            Ok(status) => status,
            Err(error) => {
                eprintln!("{error}");
                error
            }
        })
    }

    pub fn configure_quantizer(&mut self, config: crate::quantizer::QuantizerConfig) -> Result<(), String> {
        config.validate().map_err(str::to_string)?;
        if self.quantizer_config == config { return Ok(()); }
        self.replace_quantizer(config)?;
        self.quantizer_config = config;
        Ok(())
    }

    fn replace_quantizer(&mut self, config: crate::quantizer::QuantizerConfig) -> Result<(), String> {
        let runtime = if config.enabled {
            let origin = if self.arp_config.clock == ClockSource::Internal {
                self.arp_clock_input.internal_origin()?
            } else { Instant::now() };
            Some(crate::quantizer_runtime::QuantizerRuntime::new(
                self.shared_midi.clone(), config, self.arp_config, origin,
            )?)
        } else { None };
        if self.arpeggiator_enabled() {
            self.shared_midi.quantizer_suspend(true)?;
            for player in 0..2 {
                if let Err(error) = self.clear_drum_voices(player) {
                    if let Err(resume) = self.shared_midi.quantizer_suspend(false) {
                        return Err(format!("{error}; could not resume quantizer: {resume}"));
                    }
                    return Err(error);
                }
            }
            if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
                for player in 0..2 {
                    self.with_player(player, |instrument| {
                        for note in std::mem::take(&mut instrument.notes_on) {
                            instrument.midi_port.note_off(note.pitch_value() as u8);
                        }
                    });
                }
            } else if cfg!(target_os = "linux") && !self.multiplayer.enabled {
                self.sync_routed_notes(Default::default(), 127);
            } else {
                for note in std::mem::take(&mut self.notes_on) {
                    self.midi_port.note_off(note.pitch_value() as u8);
                }
            }
        } else {
            self.midi_panic();
        }
        self.arp_clock_input.detach_quantizer()?;
        self.shared_midi.set_quantizer(None)?;
        self.quantizer_runtime = None;
        if let Some(runtime) = runtime {
            self.arp_clock_input.attach_quantizer(self.arp_config.clock, runtime.sender())?;
            self.shared_midi.set_quantizer(Some(runtime.sender()))?;
            self.quantizer_runtime = Some(runtime);
        }
        if self.arpeggiator_enabled() { self.resync_arp_and_live_notes(); }
        Ok(())
    }

    pub(crate) fn arpeggiator_drone(&mut self, player: usize) -> Result<(), String> {
        let scheduler = self.arp_scheduler.as_ref().ok_or("Arpeggiator is disabled")?;
        let notes = scheduler.latch_drone(player)?;
        if !self.multiplayer.enabled { self.routed_drones[player].clear(); }
        self.drone_notes.clear();
        for note in notes {
            let Some(pitch) = crate::music::MidiNotes::from_pitch_value(i32::from(note.pitch)) else { continue };
            if !self.drone_notes.contains(&pitch) {
                self.drone_notes.push(pitch);
                if !self.multiplayer.enabled && cfg!(target_os = "linux") {
                    self.routed_drones[player].push(pitch);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn clear_arpeggiator_drones(&mut self) {
        if let Some(scheduler) = &self.arp_scheduler {
            let players: &[usize] = match self.multiplayer.active_player {
                Some(player) if self.arp_shared && self.arp_shared_owner != Some(player) => &[],
                Some(0) => &[0], Some(1) => &[1], _ => &[0, 1],
            };
            for &player in players {
                if let Err(error) = scheduler.clear_drone(player) {
                    eprintln!("Could not clear arpeggiator drone: {error}");
                    self.pfp.error = Some(error);
                }
            }
        }
        self.drone_notes.clear();
        if !self.multiplayer.enabled { self.routed_drones = Default::default(); }
    }

    pub fn arpeggiator_clock_input(&self) -> crate::ClockInput { self.arp_clock_input.clone() }

    pub fn clock_meter(&self) -> crate::clock_view::ClockMeter { self.arp_clock_input.meter() }

    pub fn set_clock_meter(&mut self, meter: crate::clock_view::ClockMeter) -> Result<(), String> {
        meter.validate()?;
        self.arp_clock_input.set_meter(meter)
    }

    pub fn clock_view_at(&self, at: Instant) -> crate::clock_view::ClockView {
        self.arp_clock_input.view(at)
    }

    pub fn take_arpeggiator_error(&self) -> Result<Option<String>, String> {
        match &self.arp_scheduler {
            Some(scheduler) => scheduler.take_error(),
            None => Ok(None),
        }
    }

    pub fn arpeggiator_config(&self) -> ArpeggiatorConfig { self.arp_config }

    pub fn arpeggiator_gate_sources(&self) -> [crate::arpeggiator::GateSource; 2] {
        self.arp_gate_sources
    }

    pub fn arpeggiator_note_modes(&self) -> [crate::arpeggiator::NoteMode; 2] {
        self.arp_note_modes
    }

    pub fn set_arpeggiator_note_mode(&mut self, player: usize, mode: crate::arpeggiator::NoteMode)
        -> Result<(), String>
    {
        if player >= 2 { return Err("Invalid arpeggiator player".into()); }
        if self.arp_note_modes[player] == mode { return Ok(()); }
        if let Some(scheduler) = &self.arp_scheduler { scheduler.note_mode(player, mode)?; }
        self.arp_note_modes[player] = mode;
        Ok(())
    }

    pub fn set_arpeggiator_gate_source(&mut self, player: usize, source: crate::arpeggiator::GateSource)
        -> Result<(), String>
    {
        let current = self.arp_gate_sources.get_mut(player).ok_or("Invalid arpeggiator player")?;
        *current = source;
        self.arp_gate_values[player] = None;
        self.sync_arp_notes();
        Ok(())
    }

    pub fn arpeggiator_pattern(&self, player: usize) -> Option<Pattern> {
        self.arp_patterns.get(player).copied()
    }

    pub fn arpeggiator_position(&self, player: usize) -> Option<usize> {
        self.arp_scheduler.as_ref().and_then(|scheduler| scheduler.position(player))
    }

    pub fn set_arpeggiator_pattern(&mut self, player: usize, pattern: Pattern, switch: bool)
        -> Result<(), String>
    {
        if player >= 2 { return Err("Invalid arpeggiator player".into()); }
        if let Some(scheduler) = &self.arp_scheduler {
            if switch { scheduler.pattern(player, pattern)?; }
            else { scheduler.edit_pattern(player, pattern)?; }
        }
        self.arp_patterns[player] = pattern;
        Ok(())
    }

    pub fn configure_arpeggiator(&mut self, config: ArpeggiatorConfig) -> Result<(), String> {
        config.validate().map_err(str::to_string)?;
        if config.clock == ClockSource::Jack && !cfg!(target_os = "linux") {
            return Err("JACK transport is supported only on Linux".into());
        }
        if self.arp_config == config { return Ok(()); }
        if self.arpeggiator_enabled() {
            let scheduler = self.create_arpeggiator(config)?;
            self.replace_arpeggiator(scheduler, config)?;
        }
        self.arp_config = config;
        self.arp_clock_input.configure_view(config)?;
        if self.quantizer_config.enabled {
            self.replace_quantizer(self.quantizer_config)?;
        }
        self.arp_gate_values = [None; 2];
        self.sync_arp_notes();
        Ok(())
    }

    pub fn set_arpeggiator_enabled(&mut self, enabled: bool) -> Result<(), String> {
        let owner = (self.arp_shared && enabled).then_some(self.console.arp_player);
        let players = if self.arp_shared {
            std::array::from_fn(|player| owner == Some(player))
        } else { [enabled; 2] };
        self.set_arpeggiator_players(players, owner)
    }

    fn create_arpeggiator(&self, config: ArpeggiatorConfig) -> Result<Scheduler, String> {
        config.validate().map_err(str::to_string)?;
        let scheduler = match config.clock {
            ClockSource::Internal => Scheduler::new_internal_at(
                self.shared_midi.clone(), config.bpm, config.subdivision, self.arp_clock_input.internal_origin()?,
            )?,
            ClockSource::Midi => Scheduler::midi_clock(self.shared_midi.clone(), config.subdivision)?,
            ClockSource::Jack if cfg!(target_os = "linux") =>
                Scheduler::jack_clock(self.shared_midi.clone(), config.subdivision)?,
            ClockSource::Jack => return Err("JACK transport is supported only on Linux".into()),
        };
        for player in 0..2 {
            scheduler.pattern(player, self.arp_patterns[player])?;
            scheduler.gate(player, config.gate)?;
            scheduler.note_mode(player, self.arp_note_modes[player])?;
        }
        Ok(scheduler)
    }

    fn replace_arpeggiator(&mut self, scheduler: Scheduler, config: ArpeggiatorConfig) -> Result<(), String> {
        self.midi_panic();
        self.arp_clock_input.detach()?;
        if let Some(old) = self.arp_scheduler.take() { old.stop()?; }
        self.arp_held = Default::default();
        self.arp_touch = [None; 2];
        self.arp_gate_values = [None; 2];
        self.arp_scheduler = Some(scheduler);
        self.sync_arp_notes();
        if config.clock == ClockSource::Internal {
            let scheduler = self.arp_scheduler.as_ref().expect("scheduler just installed");
            let result = scheduler.start_at(self.arp_clock_input.internal_origin()?);
            if let Err(error) = result {
                self.arp_scheduler = None;
                return Err(error);
            }
        }
        self.arp_clock_input.attach(config.clock, self.arp_scheduler.as_ref().expect("scheduler just installed"))?;
        Ok(())
    }

    pub fn arpeggiator_midi_clock(&self, message: &[u8], at: Instant) -> Result<(), String> {
        self.arp_scheduler.as_ref().ok_or("Arpeggiator is disabled")?.midi(message, at)
    }

    pub fn arpeggiator_jack_position(&self, position: JackPosition, at: Instant) -> Result<(), String> {
        self.arp_scheduler.as_ref().ok_or("Arpeggiator is disabled")?.jack(position, at)
    }

    pub fn arpeggiator_clock_failure(&self, error: String) -> Result<(), String> {
        self.arp_scheduler.as_ref().ok_or("Arpeggiator is disabled")?.clock_failure(error)
    }

    pub fn open_arpeggiator_editor(&mut self, player: usize) -> Result<(), String> {
        if player >= 2 { return Err("Invalid arpeggiator player".into()); }
        let player = self.arp_shared_owner.unwrap_or(player);
        if self.arp_editor.is_some() { return Err("The arpeggiator editor is already open".into()); }
        let selected = match self.arp_pattern_ids[player] {
            Some(id) => Some(self.saved_patterns.iter().find(|pattern| pattern.id == id)
                .ok_or("Selected arpeggiator pattern no longer exists")?.clone()),
            None => self.saved_patterns.first().cloned(),
        };
        let creating = selected.is_none();
        let saved = match selected {
            Some(saved) => saved,
            None => {
                let id = self.saved_patterns.iter().map(|pattern| pattern.id).max().unwrap_or(0)
                    .checked_add(1).ok_or("No pattern IDs remain")?;
                let name = format!("Pattern {id}");
                SavedPattern { id, name, pattern: Pattern::default() }
            }
        };
        let session = EditorSession::new(PatternEditor::new(PatternEdit::new(saved.clone())?), creating);
        self.midi_panic();
        self.set_arpeggiator_pattern(player, saved.pattern, true)?;
        self.arp_pattern_ids[player] = Some(saved.id);
        let context = self.enter_arpeggiator_context();
        self.arp_editor = Some(ArpEditor { player, session, context, pending_create: None });
        self.console.arp_player = player;
        if creating {
            self.console.events.push(crate::console::ConsoleEvent::SaveArpeggiator { resolve_transition: false });
        }
        Ok(())
    }

    pub fn arpeggiator_editor_open(&self) -> bool { self.arp_editor.is_some() }

    pub fn arpeggiator_editor_view(&self) -> Option<crate::view_model::ArpeggiatorEditorView> {
        self.arp_editor.as_ref().map(|editor| {
            let edit = editor.session.editor().edit();
            let pattern = edit.live();
            let offset = editor.session.editor().offset();
            let occupied = pattern.occupied_steps();
            let clock = self.clock_view_at(Instant::now());
            crate::view_model::ArpeggiatorEditorView {
                player: editor.player, name: edit.name().into(), offset, length: pattern.len(),
                hidden_left: occupied & ((1u64 << offset) - 1) != 0,
                hidden_right: offset + crate::arpeggiator::WINDOW_STEPS < crate::arpeggiator::STEPS
                    && occupied >> (offset + crate::arpeggiator::WINDOW_STEPS) != 0,
                subdivision: self.arp_config.subdivision,
                meter: if clock.source == ClockSource::Jack { clock.meter } else { self.clock_meter() },
            }
        })
    }

    pub fn rename_arpeggiator_pattern(&mut self, player: usize, name: String) -> Result<(), String> {
        let id = self.arpeggiator_pattern_id(player).ok_or("No pattern selected")?;
        let mut patterns = self.saved_patterns.clone();
        let pattern = patterns.iter_mut().find(|pattern| pattern.id == id).ok_or("Pattern is not saved")?;
        pattern.name = name.clone();
        crate::arpeggiator::validate_patterns(&patterns)?;
        if let Some(editor) = &mut self.arp_editor {
            if editor.session.editor().edit().id() != id {
                return Err("Select this pattern in the editor first".into());
            }
            editor.session.editor_mut().edit_mut().rename(name);
            self.console.events.push(crate::console::ConsoleEvent::SaveArpeggiator { resolve_transition: false });
        } else {
            self.saved_patterns = patterns;
            self.console.events.push(crate::console::ConsoleEvent::SettingsChanged);
        }
        Ok(())
    }

    /// Snapshots the console once and selects the Arpeggiator panel.
    fn enter_arpeggiator_context(&mut self) -> ArpConsoleContext {
        let context = ArpConsoleContext {
            screen: self.console.screen, cursor: self.console.cursor, active: self.console.active,
            player: self.console.arp_player, pattern_cursor: self.console.arp_pattern_cursor,
        };
        self.console.screen = crate::console::ConsoleScreen::Arpeggiator;
        self.console.cursor = 0;
        self.set_console_message(None);
        context
    }

    fn restore_arpeggiator_context(&mut self, context: ArpConsoleContext) {
        self.set_console_active(context.active);
        self.console.screen = context.screen;
        self.console.cursor = context.cursor;
        self.console.arp_player = context.player;
        self.console.arp_pattern_cursor = context.pattern_cursor;
        self.set_console_message(None);
    }

    pub fn arpeggiator_pattern_id(&self, player: usize) -> Option<u64> {
        if player >= 2 { return None; }
        self.arp_pattern_ids[self.arp_shared_owner.unwrap_or(player)]
    }

    pub fn saved_arpeggiator_selections(&self) -> [Option<u64>; 2] {
        self.arp_individual.as_ref().map_or(self.arp_pattern_ids, |(_, ids)| *ids)
            .map(|id| id.filter(|id| self.saved_patterns.iter().any(|pattern| pattern.id == *id)))
    }

    pub fn restore_arpeggiator_selections(&mut self, ids: [Option<u64>; 2]) -> Result<(), String> {
        let patterns = ids.map(|id| id.map(|id| self.saved_patterns.iter().find(|pattern| pattern.id == id)
            .map(|pattern| pattern.pattern).ok_or("Selected arpeggiator pattern no longer exists")).transpose());
        let [first, second] = patterns;
        let patterns = [first?, second?];
        for player in 0..2 {
            self.set_arpeggiator_pattern(player, patterns[player].unwrap_or_default(), true)?;
        }
        self.arp_pattern_ids = ids;
        if self.arp_shared { self.arp_individual = Some((self.arp_patterns, ids)); }
        Ok(())
    }

    pub fn create_arpeggiator_pattern(&mut self, player: usize, name: String) -> Result<(), String> {
        if player >= 2 { return Err("Invalid arpeggiator player".into()); }
        let player = self.arp_shared_owner.unwrap_or(player);
        if let Some(editor) = &mut self.arp_editor {
            if editor.session.pending().is_some() { return Err("A pattern save is already in progress".into()); }
            let current = editor.session.editor().edit().pending_save();
            let mut patterns = self.saved_patterns.clone();
            if let Some(saved) = patterns.iter_mut().find(|saved| saved.id == current.id) {
                *saved = current;
            } else {
                patterns.push(current);
            }
            let id = patterns.iter().map(|pattern| pattern.id).max().unwrap_or(0)
                .checked_add(1).ok_or("No pattern IDs remain")?;
            patterns.push(SavedPattern { id, name: name.clone(), pattern: Pattern::default() });
            crate::arpeggiator::validate_patterns(&patterns)?;
            editor.pending_create = Some(name);
            self.request_arpeggiator_transition(EditorTransition::Create { player })?;
            return Ok(());
        }
        let id = self.saved_patterns.iter().map(|pattern| pattern.id).max().unwrap_or(0)
            .checked_add(1).ok_or("No pattern IDs remain")?;
        let saved = SavedPattern { id, name, pattern: Pattern::default() };
        let mut patterns = self.saved_patterns.clone();
        patterns.push(saved.clone());
        crate::arpeggiator::validate_patterns(&patterns)?;
        let session = EditorSession::new(PatternEditor::new(PatternEdit::new(saved.clone())?), true);
        self.midi_panic();
        self.set_arpeggiator_pattern(player, saved.pattern, true)?;
        self.arp_pattern_ids[player] = Some(saved.id);
        let context = self.enter_arpeggiator_context();
        self.arp_editor = Some(ArpEditor { player, session, context, pending_create: None });
        self.console.arp_player = player;
        self.console.events.push(crate::console::ConsoleEvent::SaveArpeggiator { resolve_transition: false });
        Ok(())
    }

    pub fn select_arpeggiator_pattern(&mut self, player: usize, id: u64) -> Result<bool, String> {
        let saved = self.saved_patterns.iter().find(|pattern| pattern.id == id)
            .ok_or("Selected arpeggiator pattern no longer exists")?.clone();
        if player >= 2 { return Err("Invalid arpeggiator player".into()); }
        let player = self.arp_shared_owner.unwrap_or(player);
        if self.arp_editor.is_some() {
            return self.request_arpeggiator_transition(EditorTransition::Select { player, pattern_id: id });
        }
        self.set_arpeggiator_pattern(player, saved.pattern, true)?;
        self.arp_pattern_ids[player] = Some(id);
        self.console.events.push(crate::console::ConsoleEvent::SettingsChanged);
        Ok(true)
    }

    pub fn arpeggiator_editor_pending(&self) -> Option<EditorTransition> {
        self.arp_editor.as_ref().and_then(|editor| editor.session.pending())
    }

    pub fn arpeggiator_editor_key(&mut self, keyboard: usize, code: u16, down: bool) -> Result<bool, String> {
        self.arpeggiator_editor_key_with_selector(keyboard, code, down, false)
    }

    fn arpeggiator_editor_key_with_selector(&mut self, keyboard: usize, code: u16, down: bool, selector: bool) -> Result<bool, String> {
        let Some(editor) = &mut self.arp_editor else { return Ok(false) };
        if down && editor.session.pending().is_some() { return Ok(false); }
        let previous = editor.session.editor().edit().live();
        let handled = editor.session.editor_mut().key_with_selector(keyboard, code, down, selector).map_err(str::to_string)?;
        let current = editor.session.editor().edit().live();
        let player = editor.player;
        if current != previous {
            self.set_arpeggiator_pattern(player, current, false)?;
            self.console.events.push(crate::console::ConsoleEvent::SaveArpeggiator { resolve_transition: false });
        }
        Ok(handled)
    }

    pub fn scroll_arpeggiator_editor(&mut self, amount: i32) -> Result<(), String> {
        let editor = self.arp_editor.as_mut().ok_or("Arpeggiator editor is not open")?;
        if editor.session.pending().is_some() { return Err("A pattern save is in progress".into()); }
        editor.session.editor_mut().scroll(amount);
        Ok(())
    }

    pub fn request_arpeggiator_transition(&mut self, transition: EditorTransition) -> Result<bool, String> {
        if let EditorTransition::Select { player, pattern_id } = transition {
            if player >= 2 || !self.saved_patterns.iter().any(|pattern| pattern.id == pattern_id) {
                return Err("Invalid arpeggiator pattern selection".into());
            }
        }
        let editor = self.arp_editor.as_mut().ok_or("Arpeggiator editor is not open")?;
        let transition = editor.session.request(transition).map_err(str::to_string)?;
        if let Some(transition) = transition {
            self.apply_arpeggiator_transition(transition)?;
            Ok(true)
        } else {
            self.console.events.push(crate::console::ConsoleEvent::SaveArpeggiator { resolve_transition: true });
            Ok(false)
        }
    }

    pub fn take_arpeggiator_editor(&mut self) -> Option<ArpEditor> { self.arp_editor.take() }

    pub fn restore_arpeggiator_editor(&mut self, editor: ArpEditor) -> Result<(), String> {
        if self.arp_editor.is_some() { return Err("The arpeggiator editor is already open".into()); }
        self.arp_editor = Some(editor);
        Ok(())
    }

    pub fn resolve_arpeggiator_transition(
        &mut self, decision: UnsavedDecision,
        write: impl FnOnce(&mut PatternEdit, bool) -> Result<(), String>,
    ) -> Result<bool, String> {
        let editor = self.arp_editor.as_mut().ok_or("Arpeggiator editor is not open")?;
        let player = editor.player;
        let creating = editor.session.is_creating();
        let transition = editor.session.resolve(decision, write)?;
        let pattern = editor.session.editor().edit().live();
        if decision == UnsavedDecision::Discard {
            self.set_arpeggiator_pattern(player, pattern, false)?;
            if creating { self.arp_pattern_ids[player] = None; }
        }
        if let Some(transition) = transition {
            self.apply_arpeggiator_transition(transition)?;
            Ok(true)
        } else { Ok(false) }
    }

    pub fn apply_arpeggiator_transition(&mut self, transition: EditorTransition) -> Result<(), String> {
        match transition {
            EditorTransition::Close | EditorTransition::Instrument | EditorTransition::Mapping | EditorTransition::Quit => {
                self.midi_panic();
                if let Some(editor) = self.arp_editor.take() {
                    self.restore_arpeggiator_context(editor.context);
                }
                match transition {
                    EditorTransition::Instrument => self.set_console_active(false),
                    EditorTransition::Mapping => self.open_mapping_editor()?,
                    _ => {}
                }
            }
            EditorTransition::Select { player, pattern_id } => {
                let saved = self.saved_patterns.iter().find(|pattern| pattern.id == pattern_id)
                    .ok_or("Selected arpeggiator pattern no longer exists")?.clone();
                let session = EditorSession::new(PatternEditor::new(PatternEdit::new(saved.clone())?), false);
                let context = self.arp_editor.as_ref().map(|editor| editor.context)
                    .unwrap_or_else(|| self.enter_arpeggiator_context());
                self.set_arpeggiator_pattern(player, saved.pattern, true)?;
                self.arp_pattern_ids[player] = Some(pattern_id);
                self.arp_editor = Some(ArpEditor { player, session, context, pending_create: None });
                self.console.arp_player = player;
                self.console.arp_pattern_cursor = self.saved_patterns.iter()
                    .position(|pattern| pattern.id == pattern_id).expect("selected pattern");
                self.console.events.push(crate::console::ConsoleEvent::SettingsChanged);
            }
            EditorTransition::Create { player } => {
                let name = self.arp_editor.as_mut().and_then(|editor| editor.pending_create.take())
                    .ok_or("New pattern name is missing")?;
                let id = self.saved_patterns.iter().map(|pattern| pattern.id).max().unwrap_or(0)
                    .checked_add(1).ok_or("No pattern IDs remain")?;
                let saved = SavedPattern { id, name, pattern: Pattern::default() };
                let mut patterns = self.saved_patterns.clone();
                patterns.push(saved.clone());
                crate::arpeggiator::validate_patterns(&patterns)?;
                let session = EditorSession::new(PatternEditor::new(PatternEdit::new(saved.clone())?), true);
                let context = self.arp_editor.as_ref().ok_or("The arpeggiator editor is not open")?.context;
                self.midi_panic();
                self.set_arpeggiator_pattern(player, saved.pattern, true)?;
                self.arp_pattern_ids[player] = Some(id);
                self.arp_editor = Some(ArpEditor { player, session, context, pending_create: None });
                self.console.arp_player = player;
                self.console.events.push(crate::console::ConsoleEvent::SaveArpeggiator { resolve_transition: false });
            }
        }
        Ok(())
    }
}
