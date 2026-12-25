pub mod color;
pub mod arpeggiator;
pub mod clock_view;
pub mod console;
pub mod drums;
pub mod filter;
pub mod input;
pub mod jack_clock;
pub mod keyboard;
pub mod layout;
pub mod midi;
pub mod midi_clock;
pub mod output_guard;
pub mod music;
pub mod pfp;
pub mod surface_mapping;
pub mod quantizer;
pub mod view_model;
mod multiplayer;
mod owned_midi;
mod shared_midi;
mod arp_scheduler;
mod quantizer_runtime;
pub use arp_scheduler::ClockInput;
mod instrument_arp;
pub mod numpad;

use color::RgbaColor;
use keyboard::{Keyboard, KeyboardId, KeyPressState, KKeyType};
use layout::{LayoutPreset, ROW_COUNT, validate_row_offsets, validate_rules};
use midi::{MidiOutputSelections, MidiPort, OutputMapping};
use music::{AbsNotes, MidiNotes, Scale, ScaleCodes};
use view_model::{BowModeView, ControlSource, KeyboardDisplay, KeyboardView, KeyView, ScaleView, ViewModel};

/// The core instrument — converted from Computharp.Modules.ComputharpDmiBox.
///
/// This is a pure Rust library with no GUI or OS dependencies.
/// It processes raw key events and produces a ViewModel for GUI rendering.
pub struct Instrument {
    pub primary_keyboard: Keyboard,
    pub secondary_keyboard: Keyboard,
    pub midi_port: Box<dyn MidiPort>,
    shared_midi: shared_midi::SharedMidi,
    arp_scheduler: Option<arp_scheduler::Scheduler>,
    arp_enabled_players: [bool; 2],
    arp_shared: bool,
    arp_shared_owner: Option<usize>,
    arp_individual: Option<([arpeggiator::Pattern; 2], [Option<u64>; 2])>,
    arp_clock_input: ClockInput,
    quantizer_config: quantizer::QuantizerConfig,
    quantizer_runtime: Option<quantizer_runtime::QuantizerRuntime>,
    arp_held: [Vec<arpeggiator::HeldNote>; 2],
    arp_touch: [Option<bool>; 2],
    arp_gate_sources: [arpeggiator::GateSource; 2],
    arp_note_modes: [arpeggiator::NoteMode; 2],
    arp_gate_values: [Option<u8>; 2],
    arp_suspending: bool,
    arp_config: arpeggiator::ArpeggiatorConfig,
    arp_patterns: [arpeggiator::Pattern; 2],
    arp_pattern_ids: [Option<u64>; 2],
    arp_editor: Option<instrument_arp::ArpEditor>,
    pub master_pitch: i32,
    pub h_rule: i32,
    pub v_rule: i32,
    pub row_offsets: [i32; ROW_COUNT],
    saved_layouts: Vec<layout::SavedLayout>,
    saved_patterns: Vec<arpeggiator::SavedPattern>,
    drum_library: drums::DrumLibrary,
    drum_enabled: [bool; 2],
    drum_voices: [Vec<(u16, u8, u8)>; 2],
    drum_outputs: [Option<String>; 2],
    pub scale: Option<Scale>,
    pub last_note: Option<MidiNotes>,
    pub bow_mode: BowModeView,
    pub pressure: u8,
    pub notes_on: Vec<MidiNotes>,
    pub drone_notes: Vec<MidiNotes>,
    pub octave_pedal: bool,
    pub octave_pedal_rule: i32,
    pub alt_selector: bool,
    selector_keys: Vec<(KeyboardId, u16)>,
    shortcut_keys: Vec<(KeyboardId, u16)>,
    routed_notes: [Vec<MidiNotes>; 2],
    routed_drones: [Vec<MidiNotes>; 2],
    assignment_keys_down: Vec<(String, u16)>,
    pub alt_gr_pressed: bool,
    pub phone_touch_active: bool,
    pub phone_note_velocity: u8,
    pub current_port_index: usize,
    pub pfp: pfp::PfpState,
    pub(crate) console: console::ConsoleState,
    pub(crate) expression_hz: u16,
    pub(crate) scale_memory: ScaleCodes,
    pub(crate) keyboard_display: KeyboardDisplay,
    output_mappings: [OutputMapping; 8],
    mapping_cards: [Option<Vec<surface_mapping::MappingCard>>; 8],
    mapping_library: surface_mapping::MappingLibrary,
    mapping_library_active: bool,
    surface_sources_swapped: bool,
    multiplayer: multiplayer::Multiplayer,
    numpad: numpad::NumpadState,
}

impl Instrument {
    /// Captures internal MIDI destinations, including inactive retained destinations.
    pub fn midi_output_selections(&self) -> Result<MidiOutputSelections, String> {
        self.midi_port.output_selections()
    }

    /// Silences the old routes before atomically restoring the named destinations.
    pub fn restore_midi_output_selections(&mut self, selections: &MidiOutputSelections) -> Result<(), String> {
        if self.midi_output_selections()? == *selections { return Ok(()); }
        let source = self.selected_surface();
        self.midi_panic();
        let result = self.midi_port.restore_output_selections(selections);
        if result.is_ok() {
            self.clear_numpad_selections();
            if self.multiplayer.enabled {
                for player_source in ControlSource::ALL {
                    self.select_surface(player_source);
                    self.midi_port.restore_keyboard_controls();
                    if self.mode_for_source(player_source) != BowModeView::Off {
                        self.midi_port.reset_expression();
                        self.midi_port.reset_modulation();
                        self.midi_port.reset_multitouch_distance();
                        self.midi_port.reset_multitouch_area();
                    }
                }
            } else {
                self.select_surface(source);
                self.midi_port.restore_keyboard_controls();
                if self.bow_mode != BowModeView::Off {
                    self.midi_port.reset_expression();
                    self.midi_port.reset_modulation();
                    self.midi_port.reset_multitouch_distance();
                    self.midi_port.reset_multitouch_area();
                }
            }
        }
        self.select_surface(source);
        result
    }

    pub fn new(midi_port: Box<dyn MidiPort>) -> Self {
        let mut primary = Keyboard::new();
        let mut secondary = Keyboard::new();
        let shared_midi = shared_midi::SharedMidi::new(midi_port);

        // Initialize 5 rows for each keyboard
        for _ in 0..5 {
            primary.note_keys.push(Vec::new());
            secondary.note_keys.push(Vec::new());
        }

        let mut inst = Self {
            primary_keyboard: primary,
            secondary_keyboard: secondary,
            midi_port: Box::new(shared_midi.clone()),
            shared_midi,
            arp_scheduler: None,
            arp_enabled_players: [false; 2],
            arp_shared: false,
            arp_shared_owner: None,
            arp_individual: None,
            arp_clock_input: ClockInput::default(),
            quantizer_config: quantizer::QuantizerConfig::default(),
            quantizer_runtime: None,
            arp_held: Default::default(),
            arp_touch: [None; 2],
            arp_gate_sources: Default::default(),
            arp_note_modes: Default::default(),
            arp_gate_values: [None; 2],
            arp_suspending: false,
            arp_config: arpeggiator::ArpeggiatorConfig::default(),
            arp_patterns: [arpeggiator::Pattern::default(); 2],
            arp_pattern_ids: [None; 2],
            arp_editor: None,
            master_pitch: 60,
            h_rule: 1,
            v_rule: 3,
            row_offsets: [0; ROW_COUNT],
            saved_layouts: Vec::new(),
            saved_patterns: Vec::new(),
            drum_library: drums::DrumLibrary::default(),
            drum_enabled: [false; 2],
            drum_voices: Default::default(),
            drum_outputs: Default::default(),
            scale: None,
            last_note: None,
            bow_mode: BowModeView::Off,
            pressure: 127,
            notes_on: Vec::new(),
            drone_notes: Vec::new(),
            octave_pedal: false,
            octave_pedal_rule: -12,
            alt_selector: false,
            selector_keys: Vec::new(),
            shortcut_keys: Vec::new(),
            routed_notes: Default::default(),
            routed_drones: Default::default(),
            assignment_keys_down: Vec::new(),
            alt_gr_pressed: false,
            phone_touch_active: false,
            phone_note_velocity: 127,
            current_port_index: 0,
            pfp: pfp::PfpState::default(),
            console: console::ConsoleState::default(),
            expression_hz: output_guard::DEFAULT_EXPRESSION_HZ,
            scale_memory: ScaleCodes::Maj,
            keyboard_display: KeyboardDisplay::default(),
            output_mappings: [OutputMapping::default(); 8],
            mapping_cards: Default::default(),
            mapping_library: Default::default(),
            surface_sources_swapped: false,
            mapping_library_active: false,
            multiplayer: multiplayer::Multiplayer::default(),
            numpad: numpad::NumpadState::default(),
        };

        // Build both keyboards with the Computharp intervals.
        inst.rebuild_primary_keyboard();
        inst.rebuild_secondary_keyboard();

        // Add function keys (matching C# K_Fun list)
        add_fun_keys(&mut inst.primary_keyboard);
        add_fun_keys(&mut inst.secondary_keyboard);

        inst.midi_port.restore_keyboard_controls();
        inst
    }

    /// Set the raw device name for the primary keyboard.
    pub fn set_primary_device(&mut self, name: String) {
        self.assign_device(KeyboardId::Primary, Some(name));
    }

    /// Set the raw device name for the secondary keyboard.
    pub fn set_secondary_device(&mut self, name: String) {
        self.assign_device(KeyboardId::Secondary, Some(name));
    }

    pub fn set_keyboard_devices(&mut self, primary: Option<String>, secondary: Option<String>) {
        self.assign_device(KeyboardId::Primary, primary);
        self.assign_device(KeyboardId::Secondary, secondary);
    }

    pub fn release_keyboard_input(&mut self) {
        self.suspend_midi_for_console();
        for keyboard in [&mut self.primary_keyboard, &mut self.secondary_keyboard] {
            for key in keyboard.note_keys.iter_mut().flatten().chain(&mut keyboard.fun_keys) {
                key.key_press_state = KeyPressState::Up;
            }
        }
        self.selector_keys.clear();
        self.shortcut_keys.clear();
        self.assignment_keys_down.clear();
        self.alt_selector = false;
        self.octave_pedal = false;
    }

    pub fn set_scale_selection(&mut self, root: Option<AbsNotes>, code: ScaleCodes) {
        self.scale_memory = code;
        self.scale = root.map(|root| Scale::new(root, code));
    }

    pub fn scale_selection(&self) -> (Option<AbsNotes>, ScaleCodes) {
        (self.scale.map(|scale| scale.root), self.scale.map_or(self.scale_memory, |scale| scale.code))
    }

    fn clear_keyboard_assignment(&mut self, id: KeyboardId) {
        let player = match id {
            KeyboardId::Primary => 0,
            KeyboardId::Secondary => 1,
            KeyboardId::NaK => return,
        };
        if let Err(error) = self.clear_drum_voices(player) {
            eprintln!("Could not release drums: {error}");
            self.pfp.error = Some(error);
        }
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            self.with_player(player, |instrument| instrument.midi_panic());
        }
        self.forget_numpad_player(player);
        if cfg!(target_os = "linux") && !self.multiplayer.enabled {
            let mut desired = self.routed_notes.clone();
            desired[player].clear();
            self.routed_drones[player].clear();
            self.sync_routed_notes(desired, self.pressure);
        }
        self.pfp_keyboard_changed(id);
        if !self.bow_mode.is_touch_gated() {
            let (changed, other) = match id {
                KeyboardId::Primary => (&self.primary_keyboard, &self.secondary_keyboard),
                KeyboardId::Secondary => (&self.secondary_keyboard, &self.primary_keyboard),
                KeyboardId::NaK => return,
            };
            let effective = |keyboard: &Keyboard, note: MidiNotes| {
                keyboard.effective_note(note).and_then(|note| MidiNotes::from_pitch_value(
                    note.pitch_value() + if self.octave_pedal { self.octave_pedal_rule } else { 0 }))
            };
            let held_notes = |keyboard: &Keyboard| keyboard.note_keys.iter().flatten()
                .filter(|key| key.key_press_state == KeyPressState::Down)
                .filter_map(|key| effective(keyboard, key.midi_note)).collect::<Vec<_>>();
            let other_notes = held_notes(other);
            for note in held_notes(changed) {
                if !other_notes.contains(&note) && !self.drone_notes.contains(&note) && self.notes_on.contains(&note) {
                    self.notes_on.retain(|playing| *playing != note);
                    self.midi_port.note_off(note.pitch_value() as u8);
                }
            }
        }
        self.selector_keys.retain(|(keyboard, _)| *keyboard != id);
        self.shortcut_keys.retain(|(keyboard, _)| *keyboard != id);
        let keyboard = match id {
            KeyboardId::Primary => &mut self.primary_keyboard,
            KeyboardId::Secondary => &mut self.secondary_keyboard,
            KeyboardId::NaK => return,
        };
        for key in keyboard.note_keys.iter_mut().flatten().chain(&mut keyboard.fun_keys) {
            key.key_press_state = KeyPressState::Up;
        }
        keyboard.raw_device_name = None;
        if self.arp_scheduler.is_some() {
            self.sync_arp_notes();
        }
        self.alt_selector = [&self.primary_keyboard, &self.secondary_keyboard].iter()
            .flat_map(|keyboard| &keyboard.fun_keys)
            .any(|key| key.key_code == 0xA3 && key.key_press_state == KeyPressState::Down);
        let pedal = [&self.primary_keyboard, &self.secondary_keyboard].iter()
            .flat_map(|keyboard| &keyboard.fun_keys)
            .any(|key| key.key_code == 0x20 && key.key_press_state == KeyPressState::Down);
        if self.octave_pedal != pedal {
            self.octave_pedal = pedal;
            if !self.bow_mode.is_touch_gated() {
                self.sync_held_notes();
            }
        }
    }

    fn sync_held_notes(&mut self) {
        if self.arp_scheduler.is_some() {
            self.sync_arp_notes();
        }
        if cfg!(target_os = "linux") && !self.multiplayer.enabled {
            let desired = std::array::from_fn(|player| {
                let (id, keyboard) = if player == 0 { (KeyboardId::Primary, &self.primary_keyboard) }
                    else { (KeyboardId::Secondary, &self.secondary_keyboard) };
                let mut notes = self.routed_drones[player].iter().copied()
                    .filter(|note| !self.arpeggiates_keyboard(player) && self.drone_notes.contains(note)).collect::<Vec<_>>();
                for key in keyboard.note_keys.iter().flatten().filter(|key|
                    !self.drum_enabled[player] && !self.arpeggiates_keyboard(player)
                        && key.key_press_state == KeyPressState::Down
                        && !self.selector_keys.contains(&(id, key.key_code)))
                {
                    if let Some(note) = keyboard.effective_note(key.midi_note).and_then(|note|
                        MidiNotes::from_pitch_value(note.pitch_value()
                            + if self.octave_pedal { self.octave_pedal_rule } else { 0 }))
                    {
                        if note != MidiNotes::NAN && !notes.contains(&note) { notes.push(note); }
                    }
                }
                notes
            });
            self.sync_routed_notes(desired, self.pressure);
            return;
        }
        let keyboards = [(KeyboardId::Primary, &self.primary_keyboard), (KeyboardId::Secondary, &self.secondary_keyboard)];
        let desired: Vec<_> = keyboards.iter()
            .filter(|(id, _)| self.multiplayer.active_player.is_none_or(|player| {
                (*id == KeyboardId::Primary && player == 0)
                    || (*id == KeyboardId::Secondary && player == 1)
            }))
            .filter(|(id, _)| !self.drum_enabled[usize::from(*id == KeyboardId::Secondary)])
            .filter(|(id, _)| !self.arpeggiates_keyboard(usize::from(*id == KeyboardId::Secondary)))
            .flat_map(|(id, keyboard)| {
            keyboard.note_keys.iter().flatten()
                .filter(|key| key.key_press_state == KeyPressState::Down && !self.selector_keys.contains(&(*id, key.key_code)))
                .filter_map(|key| keyboard.effective_note(key.midi_note))
                .filter_map(|note| MidiNotes::from_pitch_value(note.pitch_value()
                    + if self.octave_pedal { self.octave_pedal_rule } else { 0 }))
                .filter(|note| *note != MidiNotes::NAN)
        }).collect();
        for note in self.notes_on.clone() {
            if !self.drone_notes.contains(&note) && !desired.contains(&note) {
                self.midi_port.note_off(note.pitch_value() as u8);
                self.notes_on.retain(|playing| *playing != note);
            }
        }
        for note in desired {
            if !self.notes_on.contains(&note) && !self.drone_notes.contains(&note) {
                self.midi_port.note_on(note.pitch_value() as u8, self.pressure);
                self.notes_on.push(note);
            }
        }
    }

    fn sync_routed_notes(&mut self, desired: [Vec<MidiNotes>; 2], velocity: u8) {
        let previous = self.selected_surface();
        for (player, notes) in desired.iter().enumerate() {
            self.select_surface(Self::player_source(player));
            for note in &self.routed_notes[player] {
                if !notes.contains(note) { self.midi_port.note_off(note.pitch_value() as u8); }
            }
            for note in notes {
                if !self.routed_notes[player].contains(note) {
                    if self.routed_drones[player].contains(note) && self.drone_notes.contains(note) {
                        self.shared_midi.drone_note_on(note.pitch_value() as u8, velocity);
                    } else {
                        self.midi_port.note_on(note.pitch_value() as u8, velocity);
                    }
                }
            }
        }
        self.select_surface(previous);
        self.routed_notes = desired;
        self.notes_on.clear();
        for note in self.routed_notes.iter().flatten() {
            if !self.notes_on.contains(note) { self.notes_on.push(*note); }
        }
    }

    fn assign_device(&mut self, id: KeyboardId, name: Option<String>) {
        let (current, other_id, other) = match id {
            KeyboardId::Primary => (&self.primary_keyboard, KeyboardId::Secondary, &self.secondary_keyboard),
            KeyboardId::Secondary => (&self.secondary_keyboard, KeyboardId::Primary, &self.primary_keyboard),
            KeyboardId::NaK => return,
        };
        let clear_current = current.raw_device_name != name;
        let clear_other = name.is_some() && other.raw_device_name == name;
        if clear_current { self.clear_keyboard_assignment(id); }
        if clear_other { self.clear_keyboard_assignment(other_id); }
        match id {
            KeyboardId::Primary => self.primary_keyboard.raw_device_name = name,
            KeyboardId::Secondary => self.secondary_keyboard.raw_device_name = name,
            KeyboardId::NaK => {}
        }
    }

    /// Process a raw key event. Returns true if the event was handled.
    pub     fn process_key_event(&mut self, device_name: &str, key_code: u16, state: KeyPressState) -> bool {
        let id = self.identify_keyboard(device_name);
        let selector = self.selector_pressed(if id == KeyboardId::NaK { KeyboardId::Primary } else { id });
        let shortcut = (id, key_code);
        if self.shortcut_keys.contains(&shortcut) {
            self.set_key_state(id, key_code, state);
            if state == KeyPressState::Up {
                self.shortcut_keys.retain(|key| *key != shortcut);
                self.selector_keys.retain(|key| *key != shortcut);
            }
            return true;
        }
        if key_code == 0x5D && id != KeyboardId::NaK {
            self.set_key_state(id, key_code, state);
            return true;
        }
        if self.process_view_shortcut(id, key_code, state, selector) { return true; }
        if id != KeyboardId::NaK && selector && state == KeyPressState::Down
            && key_code == self.keyboard_display.legends.shortcut_key(0x42)
            && !self.console_editing() && self.arpeggiator_editor_pending().is_none()
            && self.find_key(id, key_code).is_some_and(|(_, _, old)| old == KeyPressState::Up)
        {
            self.set_key_state(id, key_code, state);
            self.shortcut_keys.push(shortcut);
            self.open_midi_bank_prompt(usize::from(id == KeyboardId::Secondary));
            return true;
        }
        if state == KeyPressState::Down && matches!(key_code, 0x6B | 0x6D)
            && id != KeyboardId::NaK && !self.console.active
            && self.find_key(id, key_code).is_some_and(|(_, _, previous)| previous == KeyPressState::Up)
            && [0xA2, 0xA3].iter().any(|&code| self.find_key(id, code).is_some_and(|(_, _, state)| state == KeyPressState::Down))
            && [0xA0, 0xA1].iter().any(|&code| self.find_key(id, code).is_some_and(|(_, _, state)| state == KeyPressState::Down))
        {
            self.shortcut_keys.push(shortcut);
            if self.find_key(id, 0xA2).is_some_and(|(_, _, state)| state == KeyPressState::Down)
                && !self.shortcut_keys.contains(&(id, 0xA2))
            {
                self.shortcut_keys.push((id, 0xA2));
            }
            self.set_key_state(id, key_code, state);
            match self.cycle_layout(if key_code == 0x6B { 1 } else { -1 }) {
                Ok(()) => self.console.events.push(console::ConsoleEvent::SettingsChanged),
                Err(error) => {
                    eprintln!("{error}");
                    self.set_console_message(Some(error));
                }
            }
            return true;
        }
        if self.mapping_library_active() && selector && matches!(key_code, 0x6B | 0x6D)
            && id != KeyboardId::NaK && !self.console_editing()
            && self.arpeggiator_editor_pending().is_none()
        {
            let previous = self.find_key(id, key_code).map(|(_, _, old)| old);
            self.set_key_state(id, key_code, state);
            if state == KeyPressState::Down && previous == Some(KeyPressState::Up) {
                self.shortcut_keys.push(shortcut);
                let player = usize::from(id == KeyboardId::Secondary);
                let selection = if self.multiplayer_enabled() { player + 1 } else { 0 };
                let library = self.mapping_library();
                let index = library.banks.iter().position(|bank| bank.id == library.selected[selection])
                    .expect("validated bank selection");
                let delta = if key_code == 0x6B { 1 } else { -1 };
                let next = (index as i32 + delta).rem_euclid(library.banks.len() as i32) as usize;
                let id = library.banks[next].id;
                if self.multiplayer_enabled() { self.console.mapping_source = Self::player_source(player); }
                match self.select_mapping_bank(selection, id) {
                    Ok(()) => self.console.events.push(console::ConsoleEvent::SettingsChanged),
                    Err(error) => self.set_console_message(Some(error)),
                }
            }
            return true;
        }
        if self.process_mapping_editor_key(id, key_code, state, selector) { return true; }
        if !self.mapping_editor_open() && self.process_arpeggiator_key(id, key_code, state, selector) { return true; }
        if state == KeyPressState::Down && selector && matches!(key_code, 0x6A | 0x6B | 0x6D | 0x21 | 0x22)
            && (key_code == 0x6A || !self.console.active)
            && self.find_key(id, key_code).is_some_and(|(_, _, previous)| previous == KeyPressState::Up)
        {
            self.shortcut_keys.push(shortcut);
            self.set_key_state(id, key_code, state);
            match key_code {
                0x6A => self.midi_panic(),
                0x6B => self.cycle_scale_type(1),
                0x6D => self.cycle_scale_type(-1),
                _ => {
                    let previous = self.selected_surface();
                    if id != KeyboardId::NaK {
                        self.select_surface(Self::player_source(usize::from(id == KeyboardId::Secondary)));
                    }
                    self.cycle_midi_output(key_code == 0x21);
                    self.select_surface(previous);
                }
            }
            return true;
        }
        if !self.console_editing() && matches!(key_code, 0x21 | 0x22) {
            let previous = self.find_key(id, key_code).map(|(_, _, previous)| previous);
            self.set_key_state(id, key_code, state);
            if state == KeyPressState::Down && previous == Some(KeyPressState::Up) && id != KeyboardId::NaK {
                if let Err(error) = self.cycle_numpad_card(usize::from(id == KeyboardId::Secondary), key_code == 0x22) {
                    eprintln!("{error}");
                    self.set_console_message(Some(error));
                } else {
                    self.follow_numpad_card(usize::from(id == KeyboardId::Secondary));
                    self.console.events.push(console::ConsoleEvent::SettingsChanged);
                }
            }
            return true;
        }
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none()
            && !self.console.active && !matches!(key_code, 0x2D | 0x2E)
        {
            let player = match self.identify_keyboard(device_name) {
                KeyboardId::Primary => Some(0),
                KeyboardId::Secondary => Some(1),
                KeyboardId::NaK => None,
            };
            if let Some(player) = player {
                return self.with_player(player, |instrument| {
                    instrument.process_key_event(device_name, key_code, state)
                });
            }
        }
        if let Some(index) = numpad::numpad_index(key_code) {
            let id = self.identify_keyboard(device_name);
            if self.process_numpad_key(id, index, state) {
                self.set_key_state(id, key_code, state);
                return true;
            }
        }
        if matches!(key_code, 0x2D | 0x2E) && state == KeyPressState::Up {
            self.assignment_keys_down.retain(|(device, code)| device != device_name || *code != key_code);
            return true;
        }
        if self.console.active && key_code == 0x08 {
            self.set_key_state(self.identify_keyboard(device_name), key_code, state);
        }
        if self.console.active {
            if matches!(key_code, 0xA3 | 0x0D | input::NUMPAD_ENTER | 0x20) {
                let id = self.identify_keyboard(device_name);
                self.set_key_state(id, key_code, state);
                if key_code == 0xA3 {
                    self.process_function_key(id, key_code, state);
                    return true;
                }
                if state == KeyPressState::Up {
                    let player = match id { KeyboardId::Primary => Some(0), KeyboardId::Secondary => Some(1), _ => None };
                    if self.multiplayer.enabled {
                        if let Some(player) = player {
                            self.with_player(player, |instrument| instrument.process_function_key(id, key_code, state));
                        }
                    } else {
                        self.process_function_key(id, key_code, state);
                    }
                }
                if self.console_editing() {
                    let id = self.identify_keyboard(device_name);
                    if let Some((KKeyType::Note, _, _)) = self.find_key(id, key_code) {
                        self.set_key_state(id, key_code, state);
                        let key = (id, key_code);
                        if state == KeyPressState::Down && !self.selector_keys.contains(&key) {
                            self.selector_keys.push(key);
                        } else if state == KeyPressState::Up {
                            self.selector_keys.retain(|held| *held != key);
                        }
                    }
                    return true;
                }
            }
            if let Some(console_key) = console::console_key(key_code) {
                if let (KeyPressState::Down, Some(console_key)) = (state, console_key) {
                    self.console_input(console_key);
                }

                return true;
            }
            if !matches!(key_code, 0x2D | 0x2E) {
                let id = self.identify_keyboard(device_name);
                if let Some((kind, _, _)) = self.find_key(id, key_code) {
                    self.set_key_state(id, key_code, state);
                    if kind == KKeyType::Note {
                        let key = (id, key_code);
                        if state == KeyPressState::Down && !self.selector_keys.contains(&key) {
                            self.selector_keys.push(key);
                        } else if state == KeyPressState::Up {
                            self.selector_keys.retain(|held| *held != key);
                        }
                    }
                }
                return true;
            }
        }

        if matches!(key_code, 0x2D | 0x2E) {
            if !self.assignment_keys_down.iter().any(|(device, code)| device == device_name && *code == key_code) {
                if self.multiplayer.enabled { self.midi_panic(); }
                self.assignment_keys_down.push((device_name.to_string(), key_code));
                let id = if key_code == 0x2D { KeyboardId::Primary } else { KeyboardId::Secondary };
                let current = if id == KeyboardId::Primary { &self.primary_keyboard } else { &self.secondary_keyboard };
                let name = (current.raw_device_name.as_deref() != Some(device_name)).then(|| device_name.to_string());
                self.assign_device(id, name);
            }
            return true;
        }

        // Identify which keyboard this event belongs to
        let kb_id = self.identify_keyboard(device_name);
        if kb_id == KeyboardId::NaK && key_code == 0x20 {
            return false;
        }

        // Find the matching key
        let Some((key_type, base_note, previous_state)) = self.find_key(kb_id, key_code) else {
            return false;
        };

        // Update key press state
        self.set_key_state(kb_id, key_code, state);

        // Handle based on key type and modifiers
        match key_type {
            KKeyType::Note => {
                let selector_key = (kb_id, key_code);
                if state == KeyPressState::Up {
                    if let Some(index) = self.selector_keys.iter().position(|key| *key == selector_key) {
                        self.selector_keys.remove(index);
                    } else {
                        self.process_note_key(kb_id, key_code, base_note, state);
                    }
                } else if selector {
                    if previous_state == KeyPressState::Up && !self.selector_keys.contains(&selector_key) {
                        self.selector_keys.push(selector_key);
                        if self.drum_enabled[usize::from(kb_id == KeyboardId::Secondary)] {
                            self.open_drum_key_prompt(usize::from(kb_id == KeyboardId::Secondary), key_code);
                        } else if let Some(note) = self.effective_keyboard_note(kb_id, base_note) {
                            self.select_scale_root(note.to_abs_note());
                        } else {
                            self.set_console_message(Some("Cannot select a scale root: key has no playable note".into()));
                        }
                        self.set_key_state(kb_id, key_code, state);
                    }
                } else if !self.selector_keys.contains(&selector_key) {
                    self.process_note_key(kb_id, key_code, base_note, state);
                }
            }
            KKeyType::Functional => {
                if !(matches!(key_code, 0x08 | 0xDC | 0xA3 | 0x20)
                    && state == KeyPressState::Down && previous_state == KeyPressState::Down)
                    && (key_code != 0xA2 || state != KeyPressState::Up || previous_state == KeyPressState::Down)
                {
                    self.process_function_key(kb_id, key_code, state);
                }
            }
        }

        if self.bow_mode.is_touch_gated() {
            self.sync_pfp_notes();
        }
        self.sync_drums();
        true
    }

    fn identify_keyboard(&self, device_name: &str) -> KeyboardId {
        if let Some(ref name) = self.primary_keyboard.raw_device_name {
            if name == device_name {
                return KeyboardId::Primary;
            }
        }
        if let Some(ref name) = self.secondary_keyboard.raw_device_name {
            if name == device_name {
                return KeyboardId::Secondary;
            }
        }
        KeyboardId::NaK
    }

    fn selector_pressed(&self, id: KeyboardId) -> bool {
        let keyboard = match id {
            KeyboardId::Primary => &self.primary_keyboard,
            KeyboardId::Secondary => &self.secondary_keyboard,
            KeyboardId::NaK => return false,
        };
        keyboard.fun_keys.iter().any(|key| key.key_code == 0xA3 && key.key_press_state == KeyPressState::Down)
    }

    fn find_key(&self, kb_id: KeyboardId, key_code: u16) -> Option<(KKeyType, MidiNotes, KeyPressState)> {
        // For unassigned keyboards, only search fun keys (Insert/Delete for assignment)
        let keyboard = match kb_id {
            KeyboardId::Primary => &self.primary_keyboard,
            KeyboardId::Secondary => &self.secondary_keyboard,
            KeyboardId::NaK => {
                for key in &self.primary_keyboard.fun_keys {
                    if key.key_code == key_code {
                        return Some((key.key_type, key.midi_note, key.key_press_state));
                    }
                }
                for key in &self.secondary_keyboard.fun_keys {
                    if key.key_code == key_code {
                        return Some((key.key_type, key.midi_note, key.key_press_state));
                    }
                }
                return None;
            }
        };

        // Search note keys first
        for row in &keyboard.note_keys {
            for key in row {
                if key.key_code == key_code {
                    return Some((key.key_type, key.midi_note, key.key_press_state));
                }
            }
        }
        // Then fun keys
        for key in &keyboard.fun_keys {
            if key.key_code == key_code {
                return Some((key.key_type, key.midi_note, key.key_press_state));
            }
        }

        None
    }

    fn set_key_state(&mut self, kb_id: KeyboardId, key_code: u16, state: KeyPressState) {
        match kb_id {
            KeyboardId::Primary => {
                for row in &mut self.primary_keyboard.note_keys {
                    for key in row.iter_mut() {
                        if key.key_code == key_code {
                            key.key_press_state = state;
                            return;
                        }
                    }
                }
                for key in &mut self.primary_keyboard.fun_keys {
                    if key.key_code == key_code {
                        key.key_press_state = state;
                        return;
                    }
                }
            }
            KeyboardId::Secondary => {
                for row in &mut self.secondary_keyboard.note_keys {
                    for key in row.iter_mut() {
                        if key.key_code == key_code {
                            key.key_press_state = state;
                            return;
                        }
                    }
                }
                for key in &mut self.secondary_keyboard.fun_keys {
                    if key.key_code == key_code {
                        key.key_press_state = state;
                        return;
                    }
                }
            }
            KeyboardId::NaK => {
                for key in &mut self.primary_keyboard.fun_keys {
                    if key.key_code == key_code {
                        key.key_press_state = state;
                        return;
                    }
                }
                for key in &mut self.secondary_keyboard.fun_keys {
                    if key.key_code == key_code {
                        key.key_press_state = state;
                        return;
                    }
                }
            }
        }
    }

    fn process_note_key(&mut self, kb_id: KeyboardId, key_code: u16, base_note: MidiNotes, state: KeyPressState) {
        self.pfp_key(kb_id, key_code, state);
        if kb_id != KeyboardId::NaK && self.drum_enabled[usize::from(kb_id == KeyboardId::Secondary)] {
            return;
        }
        let keyboard = match kb_id {
            KeyboardId::Primary => &self.primary_keyboard,
            KeyboardId::Secondary => &self.secondary_keyboard,
            KeyboardId::NaK => return,
        };

        if state == KeyPressState::Down {
            if let Some(note) = keyboard.effective_note(base_note).and_then(|note| {
                MidiNotes::from_pitch_value(note.pitch_value()
                    + if self.octave_pedal { self.octave_pedal_rule } else { 0 })
            }) {
                self.last_note = Some(note);
            }
        }
        if self.bow_mode.is_touch_gated() {
            return;
        }
        self.sync_held_notes();
    }

    fn sync_octave_pedal(&mut self) {
        let pedal = [&self.primary_keyboard, &self.secondary_keyboard].iter()
            .enumerate()
            .filter(|(index, _)| self.multiplayer.active_player.is_none_or(|player| *index == player))
            .map(|(_, keyboard)| keyboard)
            .flat_map(|keyboard| &keyboard.fun_keys)
            .any(|key| key.key_code == 0x20 && key.key_press_state == KeyPressState::Down);
        if self.octave_pedal != pedal {
            self.octave_pedal = pedal;
            if !self.bow_mode.is_touch_gated() {
                self.sync_held_notes();
            }
        }
    }

    fn process_function_key(&mut self, kb_id: KeyboardId, key_code: u16, state: KeyPressState) {
        // Function key handling — mirrors ComputharpDmiBox.ProcessFunctionKeyChange
        match state {
            KeyPressState::Down => {
                match key_code {
                    // Play mode cycling
                    0xDC => {
                        if self.selector_pressed(kb_id)
                            || (self.multiplayer.active_player.is_none() && self.alt_selector)
                        {
                            self.cycle_bow_mode();
                        }
                    }
                    // Arrow keys: Left/Right = transpose, Up/Down = octave (for the keyboard that sent the event)
                    0x25 => { // Left
                        match kb_id {
                            KeyboardId::Primary => {
                                self.primary_keyboard.transp -= 1;
                                if let Some(scale) = self.scale {
                                    self.set_scale_selection(Some(scale.root.previous()), scale.code);
                                }
                            }
                            KeyboardId::Secondary => self.secondary_keyboard.transp -= 1,
                            KeyboardId::NaK => {}
                        }
                    }
                    0x27 => { // Right
                        match kb_id {
                            KeyboardId::Primary => {
                                self.primary_keyboard.transp += 1;
                                if let Some(scale) = self.scale {
                                    self.set_scale_selection(Some(scale.root.next()), scale.code);
                                }
                            }
                            KeyboardId::Secondary => self.secondary_keyboard.transp += 1,
                            KeyboardId::NaK => {}
                        }
                    }
                    0x26 => { // Up
                        match kb_id {
                            KeyboardId::Primary => self.primary_keyboard.octave += 1,
                            KeyboardId::Secondary => self.secondary_keyboard.octave += 1,
                            KeyboardId::NaK => {}
                        }
                    }
                    0x28 => { // Down
                        match kb_id {
                            KeyboardId::Primary => self.primary_keyboard.octave -= 1,
                            KeyboardId::Secondary => self.secondary_keyboard.octave -= 1,
                            KeyboardId::NaK => {}
                        }
                    }
                    // Modulator key (Back/Backspace)
                    0x08 => self.set_virtual_touch(kb_id, true),
                    // Octave pedal down
                    0x20 => { // Space
                        if kb_id != KeyboardId::NaK { self.sync_octave_pedal(); }
                    }
                    // Alt selector
                    0xA3 => { // Right Control
                        self.alt_selector = true;
                    }
                    _ => {}
                }
            }
            KeyPressState::Up => {
                match key_code {
                    // Octave pedal up
                    0x20 => { // Space
                        if kb_id != KeyboardId::NaK { self.sync_octave_pedal(); }
                    }
                    // Alt selector up
                    0xA3 => { // Right Control
                        self.alt_selector = [&self.primary_keyboard, &self.secondary_keyboard]
                            .iter()
                            .enumerate()
                            .filter(|(index, _)| self.multiplayer.active_player.is_none_or(|player| *index == player))
                            .map(|(_, keyboard)| keyboard)
                            .flat_map(|keyboard| &keyboard.fun_keys)
                            .any(|key| key.key_code == 0xA3
                                && key.key_press_state == KeyPressState::Down);
                    }
                    // Drone pedal
                    0xA2 => { // LeftCtrl
                        let player = self.multiplayer.active_player.unwrap_or(usize::from(kb_id == KeyboardId::Secondary));
                        if self.arpeggiates_keyboard(player) && !self.drum_enabled[player] {
                            let arp_player = self.arp_shared_owner.unwrap_or(player);
                            if let Err(error) = self.arpeggiator_drone(arp_player) {
                                eprintln!("Could not latch arpeggiator drone: {error}");
                                self.set_console_message(Some(error));
                            }
                        } else {
                            self.process_drone_pedal();
                        }
                    }
                    // Modulator key release (Back/Backspace)
                    0x08 => self.set_virtual_touch(kb_id, false),
                    _ => {}
                }
            }
        }
    }

    fn cycle_midi_output(&mut self, forward: bool) {
        if !self.notes_on.is_empty() || !self.drone_notes.is_empty()
            || self.multiplayer_has_notes() || self.numpad_has_active()
            || (self.arp_scheduler.is_some() && self.arp_held.iter().any(|notes| !notes.is_empty()))
            || (self.multiplayer.enabled && self.output_controllers_active()) {
            eprintln!("Release all notes and controllers before changing MIDI output");
            return;
        }
        if let Err(error) = self.midi_port.refresh_interfaces() {
            eprintln!("Could not refresh MIDI outputs: {error}");
            return;
        }
        let ports = self.midi_port.get_interfaces();
        if ports.is_empty() {
            eprintln!("No MIDI outputs available");
            return;
        }
        let current = self.midi_port.get_current_device_name()
            .and_then(|name| ports.iter().position(|port| port == &name));
        if ports.len() == 1 && current == Some(0) {
            return;
        }
        let next = match (current, forward) {
            (Some(index), true) => (index + 1) % ports.len(),
            (Some(index), false) => (index + ports.len() - 1) % ports.len(),
            (None, true) => 0,
            (None, false) => ports.len() - 1,
        };
        if !self.multiplayer.enabled && self.bow_mode.is_touch_gated() {
            self.reset_pfp_touch();
        }
        if self.quantizer_config.enabled {
            self.midi_panic();
        }
        if self.midi_port.set_output_device(next) {
            self.clear_numpad_selections();
            self.current_port_index = next;
            if self.multiplayer.enabled {
                let current = self.selected_surface();
                for source in ControlSource::ALL {
                    self.select_surface(source);
                    let mode = if self.multiplayer.active_player.is_some() && source == current {
                        self.bow_mode
                    } else { self.mode_for_source(source) };
                    if mode == BowModeView::Off {
                        self.midi_port.restore_keyboard_controls();
                    } else {
                        self.midi_port.reset_expression();
                        self.midi_port.reset_modulation();
                        self.midi_port.reset_multitouch_distance();
                        self.midi_port.reset_multitouch_area();
                    }
                }
                self.select_surface(current);
            } else if self.bow_mode == BowModeView::Off {
                self.midi_port.restore_keyboard_controls();
            }
        }
    }

    fn cycle_bow_mode(&mut self) {
        if self.mapping_library_active() {
            let selection = self.multiplayer.active_player.map_or(0, |player| player + 1);
            let library = self.mapping_library();
            let current = library.selected[selection];
            let index = library.banks.iter().position(|bank| bank.id == current).expect("validated bank selection");
            let next = library.banks[(index + 1) % library.banks.len()].id;
            if let Some(player) = self.multiplayer.active_player {
                self.console.mapping_source = Self::player_source(player);
            }
            if let Err(error) = self.select_mapping_bank(selection, next) {
                self.set_console_message(Some(error));
            }
            return;
        }
        let next = match self.bow_mode {
            BowModeView::Off => BowModeView::Bow,
            BowModeView::Bow => BowModeView::Pad,
            BowModeView::Pad => BowModeView::Guitar,
            BowModeView::Guitar => BowModeView::PadHold,
            BowModeView::PadHold => BowModeView::Off,
        };
        self.set_bow_mode(next);
    }

    fn process_drone_pedal(&mut self) {
        let previous = std::mem::take(&mut self.drone_notes);
        if cfg!(target_os = "linux") && !self.multiplayer.enabled {
            let desired = self.routed_notes.clone().map(|mut notes| {
                notes.retain(|note| !previous.contains(note));
                notes
            });
            self.sync_routed_notes(desired, self.pressure);
            self.drone_notes.clone_from(&self.notes_on);
            self.routed_drones.clone_from(&self.routed_notes);
            let source = self.selected_surface();
            for player in 0..2 {
                self.select_surface(Self::player_source(player));
                for note in &self.routed_drones[player] {
                    self.shared_midi.drone_note_on(note.pitch_value() as u8, self.pressure.max(1));
                }
            }
            self.select_surface(source);
            return;
        }
        for note in previous {
            if self.notes_on.contains(&note) {
                self.midi_port.note_off(note.pitch_value() as u8);
                self.notes_on.retain(|playing| *playing != note);
            }
        }
        self.drone_notes.clone_from(&self.notes_on);
        for note in &self.drone_notes {
            self.shared_midi.drone_note_on(note.pitch_value() as u8, self.pressure.max(1));
        }
    }

    fn select_scale_root(&mut self, root: AbsNotes) {
        self.set_scale_selection(Some(root), self.scale_selection().1);
    }

    fn effective_keyboard_note(&self, id: KeyboardId, note: MidiNotes) -> Option<MidiNotes> {
        let keyboard = match id {
            KeyboardId::Primary => &self.primary_keyboard,
            KeyboardId::Secondary => &self.secondary_keyboard,
            KeyboardId::NaK => return None,
        };
        keyboard.effective_note(note)
            .and_then(|note| MidiNotes::from_pitch_value(
                note.pitch_value() + if self.player_pedal(id) { self.octave_pedal_rule } else { 0 }))
            .filter(|note| *note != MidiNotes::NAN)
    }

    fn cycle_scale_type(&mut self, delta: i32) {
        let (root, code) = self.scale_selection();
        let current = ScaleCodes::ALL.iter().position(|candidate| *candidate == code).unwrap_or(0) as i32;
        let next = (current + delta).rem_euclid(ScaleCodes::ALL.len() as i32) as usize;
        self.set_scale_selection(root, ScaleCodes::ALL[next]);
        if !self.console.active {
            self.console.show_scale_types = true;
            self.console.preview_numpad_player = None;
        }
    }
}

pub(crate) const ROW_KEY_CODES: [&[u16]; ROW_COUNT] = [
    &[0x5A, 0x58, 0x43, 0x56, 0x42, 0x4E, 0x4D, 0xBC, 0xBE, 0xBD],
    &[0x41, 0x53, 0x44, 0x46, 0x47, 0x48, 0x4A, 0x4B, 0x4C, 0xC0, 0xDE, 0xBF],
    &[0x51, 0x57, 0x45, 0x52, 0x54, 0x59, 0x55, 0x49, 0x4F, 0x50, 0xBA, 0xBB],
    &[0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x30, 0xDB, 0xDD],
    &[0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x7B],
];

fn rebuild_note_keys(keyboard: &mut Keyboard, master_pitch: i32, h: i32, v: i32, offsets: [i32; ROW_COUNT]) {
    keyboard.note_keys = ROW_KEY_CODES.iter().enumerate().map(|(row, codes)| {
        codes.iter().enumerate().map(|(col, &key_code)| {
            let note = MidiNotes::from_pitch_value(master_pitch + row as i32 * v + col as i32 * h + offsets[row])
                .unwrap_or(MidiNotes::NAN);
            let state = keyboard.note_keys.iter().flatten().find(|key| key.key_code == key_code)
                .map_or(KeyPressState::Up, |key| key.key_press_state);
            keyboard::KKey {
                text: key_text(key_code), key_code, key_press_state: state, midi_note: note,
                key_type: KKeyType::Note, base_background: note.to_abs_note().get_standard_color(),
            }
        }).collect()
    }).collect();
}

impl Instrument {
    pub fn saved_patterns(&self) -> &[arpeggiator::SavedPattern] { &self.saved_patterns }

    pub fn set_saved_patterns(&mut self, patterns: Vec<arpeggiator::SavedPattern>) -> Result<(), String> {
        arpeggiator::validate_patterns(&patterns)?;
        self.saved_patterns = patterns;
        Ok(())
    }

    pub fn saved_layouts(&self) -> &[layout::SavedLayout] { &self.saved_layouts }

    pub fn set_saved_layouts(&mut self, layouts: Vec<layout::SavedLayout>) -> Result<(), String> {
        layout::validate_saved_layouts(&layouts)?;
        self.saved_layouts = layouts;
        Ok(())
    }

    pub fn layouts(&self) -> Vec<layout::SavedLayout> {
        let mut layouts = layout::builtin_layouts();
        layouts.extend_from_slice(&self.saved_layouts);
        layouts
    }

    pub fn save_layout(&mut self, name: String) -> Result<(), String> {
        let mut layouts = self.saved_layouts.clone();
        layouts.push(layout::SavedLayout { name, h_rule: self.h_rule, v_rule: self.v_rule });
        self.set_saved_layouts(layouts)
    }

    pub(crate) fn next_layout(&self, direction: i32) -> layout::SavedLayout {
        let layouts = self.layouts();
        let current = layouts.iter().position(|layout| (layout.h_rule, layout.v_rule) == (self.h_rule, self.v_rule))
            .map_or(if direction > 0 { -1 } else { layouts.len() as i32 }, |index| index as i32);
        layouts[(current + direction.signum()).rem_euclid(layouts.len() as i32) as usize].clone()
    }

    pub fn cycle_layout(&mut self, direction: i32) -> Result<(), String> {
        let selected = self.next_layout(direction);
        self.set_rules(selected.h_rule, selected.v_rule)
    }

    pub fn layout_name(&self) -> String {
        self.saved_layouts.iter().find(|layout| (layout.h_rule, layout.v_rule) == (self.h_rule, self.v_rule))
            .map_or_else(|| self.layout_preset().name().into(), |layout| layout.name.clone())
    }

    pub fn layout_preset(&self) -> LayoutPreset {
        if self.row_offsets == [0; ROW_COUNT] {
            LayoutPreset::from_rules(self.h_rule, self.v_rule)
        } else {
            LayoutPreset::Customized
        }
    }

    pub fn set_layout_preset(&mut self, preset: LayoutPreset) -> Result<(), String> {
        let (h, v) = preset.rules().ok_or("Edit H/V rules to customize the layout")?;
        self.set_layout(h, v, [0; ROW_COUNT])
    }

    /// Sets the horizontal and vertical interval rules and retunes both keyboards.
    pub fn set_rules(&mut self, h_rule: i32, v_rule: i32) -> Result<(), String> {
        self.set_layout(h_rule, v_rule, self.row_offsets)
    }

    pub fn set_layout(&mut self, h_rule: i32, v_rule: i32, row_offsets: [i32; ROW_COUNT]) -> Result<(), String> {
        validate_rules(h_rule, v_rule)?;
        validate_row_offsets(row_offsets)?;
        if (self.h_rule, self.v_rule, self.row_offsets) != (h_rule, v_rule, row_offsets) {
            self.h_rule = h_rule;
            self.v_rule = v_rule;
            self.row_offsets = row_offsets;
            self.rebuild_primary_keyboard();
            self.rebuild_secondary_keyboard();
            if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
                for player in 0..2 {
                    self.with_player(player, |instrument| {
                        if instrument.bow_mode.is_touch_gated() { instrument.sync_pfp_notes(); }
                        else { instrument.sync_held_notes(); }
                    });
                }
            } else if self.bow_mode.is_touch_gated() {
                self.sync_pfp_notes();
            } else {
                self.sync_held_notes();
            }
        }
        Ok(())
    }

    fn rebuild_primary_keyboard(&mut self) {
        rebuild_note_keys(&mut self.primary_keyboard, self.master_pitch, self.h_rule, self.v_rule, self.row_offsets);
    }

    fn rebuild_secondary_keyboard(&mut self) {
        rebuild_note_keys(&mut self.secondary_keyboard, self.master_pitch, self.h_rule, self.v_rule, self.row_offsets);
    }

    /// Produce the ViewModel for GUI rendering.
    pub fn view_model(&self) -> ViewModel {
        let effective = |id: KeyboardId, _: &Keyboard, note: MidiNotes| self.effective_keyboard_note(id, note);
        let is_drone = |id: KeyboardId, keyboard: &Keyboard, note: MidiNotes| {
            keyboard.raw_device_name.is_some()
                && effective(id, keyboard, note).is_some_and(|note| self.player_drone_contains(id, note))
        };
        let drum_label = |player: usize, code: u16| {
            self.drum_enabled[player].then(|| {
                self.drum_library.layout(self.drum_library.selected[player])
                    .and_then(|layout| layout.key(code))
                    .map_or_else(|| "-".into(), |key| {
                        if !key.label.is_empty() { key.label.clone() }
                        else { key.note.map_or_else(|| "-".into(), |note| note.to_string()) }
                    })
            })
        };
        ViewModel {
            clock: self.clock_view_at(std::time::Instant::now()),
            arpeggiator_editor: self.arpeggiator_editor_view(),
            mapping_editor: self.mapping_editor_view(),
            keyboard_display: self.keyboard_display,
            guitar_voicing: self.guitar_voicing(),
            console: self.console_view(),
            modulation: self.pfp_modulation(),
            multitouch_distance: self.multitouch_distance(),
            multitouch_area: self.multitouch_area(),
            output_mapping: self.source_output_mapping(self.mode_for_source(self.playing_source()), self.playing_source()),
            touchpad_output_mapping: self.source_output_mapping(self.mode_for_source(view_model::ControlSource::Touchpad), view_model::ControlSource::Touchpad),
            primary_keyboard: KeyboardView {
                mapping_banks_active: self.mapping_library_active(),
                selector_active: !self.console_active() && self.selector_pressed(KeyboardId::Primary),
                numpad: self.numpad_configs()[0],
                numpad_appearance: self.numpad_appearance()[0].clone(),
                id: KeyboardId::Primary,
                octave: self.primary_keyboard.octave,
                transp: self.primary_keyboard.transp,
                is_active: true,
                device_name: self.primary_keyboard.raw_device_name.clone(),
                rows: self.primary_keyboard.note_keys.iter().map(|row| {
                    row.iter().map(|k| KeyView {
                        text: k.text.clone(),
                        key_code: k.key_code,
                        state: k.key_press_state,
                        midi_note: if k.midi_note == MidiNotes::NAN { None } else { Some(k.midi_note) },
                        effective_note: effective(KeyboardId::Primary, &self.primary_keyboard, k.midi_note),
                        scale_degree: effective(KeyboardId::Primary, &self.primary_keyboard, k.midi_note)
                            .and_then(|note| self.scale.and_then(|scale| note.to_abs_note().scale_degree(scale.root))),
                        key_type: k.key_type,
                        background: k.base_background,
                        is_active_key: false,
                        is_drone: is_drone(KeyboardId::Primary, &self.primary_keyboard, k.midi_note),
                        arp_cell: self.arpeggiator_cell(k.key_code),
                        drum_label: drum_label(0, k.key_code),
                    }).collect()
                }).collect(),
                fun_keys: self.primary_keyboard.fun_keys.iter().map(|k| KeyView {
                    text: k.text.clone(),
                    key_code: k.key_code,
                    state: k.key_press_state,
                    midi_note: if k.midi_note == MidiNotes::NAN { None } else { Some(k.midi_note) },
                    effective_note: None,
                    scale_degree: None,
                    key_type: k.key_type,
                    background: k.base_background,
                    is_active_key: false,
                    is_drone: false,
                    arp_cell: None,
                    drum_label: None,
                }).collect(),
            },
            secondary_keyboard: KeyboardView {
                mapping_banks_active: self.mapping_library_active(),
                selector_active: !self.console_active() && self.selector_pressed(KeyboardId::Secondary),
                numpad: self.numpad_configs()[1],
                numpad_appearance: self.numpad_appearance()[1].clone(),
                id: KeyboardId::Secondary,
                octave: self.secondary_keyboard.octave,
                transp: self.secondary_keyboard.transp,
                is_active: false,
                device_name: self.secondary_keyboard.raw_device_name.clone(),
                rows: self.secondary_keyboard.note_keys.iter().map(|row| {
                    row.iter().map(|k| KeyView {
                        text: k.text.clone(),
                        key_code: k.key_code,
                        state: k.key_press_state,
                        midi_note: if k.midi_note == MidiNotes::NAN { None } else { Some(k.midi_note) },
                        effective_note: effective(KeyboardId::Secondary, &self.secondary_keyboard, k.midi_note),
                        scale_degree: effective(KeyboardId::Secondary, &self.secondary_keyboard, k.midi_note)
                            .and_then(|note| self.scale.and_then(|scale| note.to_abs_note().scale_degree(scale.root))),
                        key_type: k.key_type,
                        background: k.base_background,
                        is_active_key: false,
                        is_drone: is_drone(KeyboardId::Secondary, &self.secondary_keyboard, k.midi_note),
                        arp_cell: self.arpeggiator_cell(k.key_code),
                        drum_label: drum_label(1, k.key_code),
                    }).collect()
                }).collect(),
                fun_keys: self.secondary_keyboard.fun_keys.iter().map(|k| KeyView {
                    text: k.text.clone(),
                    key_code: k.key_code,
                    state: k.key_press_state,
                    midi_note: if k.midi_note == MidiNotes::NAN { None } else { Some(k.midi_note) },
                    effective_note: None,
                    scale_degree: None,
                    key_type: k.key_type,
                    background: k.base_background,
                    is_active_key: false,
                    is_drone: false,
                    arp_cell: None,
                    drum_label: None,
                }).collect(),
            },
            layout_preset: self.layout_preset(),
            layout_name: self.layout_name(),
            last_note: self.last_note,
            scale: self.scale.map(|s| ScaleView {
                root: s.root,
                code: s.code,
                name: s.get_name(),
            }),
            bow_mode: self.mode_for_source(self.playing_source()),
            mapping_bank: self.selected_mapping_bank(self.playing_source()).map(|bank| bank.name.clone()),
            surface_outputs: self.surface_output_views(),
            surface_sources_swapped: self.surface_sources_swapped_active(),
            playback: self.playback_view(),
            players: self.multiplayer_enabled().then(|| [
                (self.player_mode(0).expect("player exists"), self.player_channel(0).expect("player exists")),
                (self.player_mode(1).expect("player exists"), self.player_channel(1).expect("player exists")),
            ]),
            pressure: self.output_pressure(),
            output_source: self.playing_source(),
            output_held: self.output_held(),
            touchpad_held_position: self.touchpad_held_position(),
            pfp_input: self.pfp.input,
            midi_output: self.midi_port.get_current_device_name(),
            player_outputs: self.multiplayer_enabled().then(|| [
                self.midi_port.get_device_name_for_source(ControlSource::Touchpad),
                self.midi_port.get_device_name_for_source(ControlSource::Pmp),
            ]),
            master_pitch: self.master_pitch,
            numpad_programs: self.numpad_programs(),
            h_rule: self.h_rule,
            v_rule: self.v_rule,
        }
    }
}

/// Add function keys to a keyboard (matching C# K_Fun list).
fn add_fun_keys(keyboard: &mut Keyboard) {
    let fun_key_codes: &[u16] = &[
        0xA2, 0x5B, 0xA4, 0x20, 0xA5, 0x5C, 0x5D, 0xA3, // LCtrl, LWin, LAlt, Space, RAlt, RWin, Apps, RCtrl
        0x25, 0x26, 0x27, 0x28, // Left, Up, Right, Down
        0xA0, 0xE1, 0xA1, 0x14, 0x09, 0x0D, input::NUMPAD_ENTER, 0xE2, 0xDC, 0x08, 0x1B, // Shift, Caps, Tab, Return, Oem keys, Back, Esc
        0x2C, 0x2D, 0x2E, // Snapshot, Insert, Delete
        0x6B, 0x90, 0x6D, // NumAdd, NumLock, NumSubtract
        0x24, 0x23, 0x21, 0x22, // Home, End, PageUp, PageDown
        0x60, 0x6E, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, // NumPad0-9
        0x6F, 0x6A, // NumDivide, NumMultiply
    ];

    for &key_code in fun_key_codes {
        keyboard.fun_keys.push(keyboard::KKey {
            text: key_text(key_code),
            key_code,
            key_press_state: KeyPressState::Up,
            midi_note: MidiNotes::NAN,
            key_type: KKeyType::Functional,
            base_background: RgbaColor::from_gray(0),
        });
    }
}

/// Convert a Windows VK code to a display text.
fn key_text(vk: u16) -> String {
    match vk {
        0x5A => "Z".to_string(), 0x58 => "X".to_string(), 0x43 => "C".to_string(),
        0x56 => "V".to_string(), 0x42 => "B".to_string(), 0x4E => "N".to_string(),
        0x4D => "M".to_string(), 0xBC => ",".to_string(), 0xBE => ".".to_string(),
        0xBD => "-".to_string(),
        0x41 => "A".to_string(), 0x53 => "S".to_string(), 0x44 => "D".to_string(),
        0x46 => "F".to_string(), 0x47 => "G".to_string(), 0x48 => "H".to_string(),
        0x4A => "J".to_string(), 0x4B => "K".to_string(), 0x4C => "L".to_string(),
        0xC0 => "ò".to_string(), 0xDE => "à".to_string(), 0xBF => "ù".to_string(),
        0x51 => "Q".to_string(), 0x57 => "W".to_string(), 0x45 => "E".to_string(),
        0x52 => "R".to_string(), 0x54 => "T".to_string(), 0x59 => "Y".to_string(),
        0x55 => "U".to_string(), 0x49 => "I".to_string(), 0x4F => "O".to_string(),
        0x50 => "P".to_string(), 0xBA => "è".to_string(), 0xBB => "+".to_string(),
        0x31 => "1".to_string(), 0x32 => "2".to_string(), 0x33 => "3".to_string(),
        0x34 => "4".to_string(), 0x35 => "5".to_string(), 0x36 => "6".to_string(),
        0x37 => "7".to_string(), 0x38 => "8".to_string(), 0x39 => "9".to_string(),
        0x30 => "0".to_string(), 0xDB => "'".to_string(), 0xDD => "ì".to_string(),
        0x70 => "F1".to_string(), 0x71 => "F2".to_string(), 0x72 => "F3".to_string(),
        0x73 => "F4".to_string(), 0x74 => "F5".to_string(), 0x75 => "F6".to_string(),
        0x76 => "F7".to_string(), 0x77 => "F8".to_string(), 0x78 => "F9".to_string(),
        0x79 => "F10".to_string(), 0x7A => "F11".to_string(), 0x7B => "F12".to_string(),
        _ => format!("VK{:02X}", vk),
    }
}

