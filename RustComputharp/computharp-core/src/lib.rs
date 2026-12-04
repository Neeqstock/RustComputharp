pub mod color;
pub mod filter;
pub mod input;
pub mod keyboard;
pub mod layout;
pub mod midi;
pub mod output_guard;
pub mod music;
pub mod pfp;
pub mod view_model;

use color::RgbaColor;
use keyboard::{Keyboard, KeyboardId, KeyPressState, KKeyType};
use layout::{AccordionLayoutFactory, LayoutType};
use midi::{MidiPort, OutputMapping};
use music::{AbsNotes, MidiNotes, Scale, ScaleCodes};
use view_model::{BowModeView, KeyboardView, KeyView, ScaleView, ViewModel};

/// The core instrument — converted from Computharp.Modules.ComputharpDmiBox.
///
/// This is a pure Rust library with no GUI or OS dependencies.
/// It processes raw key events and produces a ViewModel for GUI rendering.
pub struct Instrument {
    pub primary_keyboard: Keyboard,
    pub secondary_keyboard: Keyboard,
    pub midi_port: Box<dyn MidiPort>,
    pub current_layout: LayoutType,
    pub master_pitch: i32,
    pub h_rule: i32,
    pub v_rule: i32,
    pub scale: Option<Scale>,
    pub bow_mode: BowModeView,
    pub pressure: u8,
    pub notes_on: Vec<MidiNotes>,
    pub drone_notes: Vec<MidiNotes>,
    pub octave_pedal: bool,
    pub octave_pedal_rule: i32,
    pub alt_selector: bool,
    selector_keys: Vec<(KeyboardId, u16)>,
    pub alt_gr_pressed: bool,
    pub phone_touch_active: bool,
    pub phone_note_velocity: u8,
    pub current_port_index: usize,
    pub pfp: pfp::PfpState,
    output_mappings: [OutputMapping; 6],
}

impl Instrument {
    pub fn new(midi_port: Box<dyn MidiPort>) -> Self {
        let mut primary = Keyboard::new();
        let mut secondary = Keyboard::new();

        // Initialize 5 rows for each keyboard
        for _ in 0..5 {
            primary.note_keys.push(Vec::new());
            secondary.note_keys.push(Vec::new());
        }

        let mut inst = Self {
            primary_keyboard: primary,
            secondary_keyboard: secondary,
            midi_port,
            current_layout: LayoutType::Strings,
            master_pitch: 60,
            h_rule: 1,
            v_rule: 3,
            scale: None,
            bow_mode: BowModeView::Off,
            pressure: 127,
            notes_on: Vec::new(),
            drone_notes: Vec::new(),
            octave_pedal: false,
            octave_pedal_rule: -12,
            alt_selector: false,
            selector_keys: Vec::new(),
            alt_gr_pressed: false,
            phone_touch_active: false,
            phone_note_velocity: 127,
            current_port_index: 0,
            pfp: pfp::PfpState::default(),
            output_mappings: [OutputMapping::default(); 6],
        };

        // Build both keyboards with the default Strings layout
        inst.rebuild_primary_keyboard();
        inst.rebuild_secondary_keyboard();

        // Add function keys (matching C# K_Fun list)
        add_fun_keys(&mut inst.primary_keyboard);
        add_fun_keys(&mut inst.secondary_keyboard);

        inst
    }

    /// Set the raw device name for the primary keyboard.
    pub fn set_primary_device(&mut self, name: String) {
        if self.primary_keyboard.raw_device_name.as_ref() != Some(&name) {
            self.pfp_keyboard_changed(KeyboardId::Primary);
        }
        self.primary_keyboard.raw_device_name = Some(name);
    }

    /// Set the raw device name for the secondary keyboard.
    pub fn set_secondary_device(&mut self, name: String) {
        if self.secondary_keyboard.raw_device_name.as_ref() != Some(&name) {
            self.pfp_keyboard_changed(KeyboardId::Secondary);
        }
        self.secondary_keyboard.raw_device_name = Some(name);
    }

    /// Process a raw key event. Returns true if the event was handled.
    pub     fn process_key_event(&mut self, device_name: &str, key_code: u16, state: KeyPressState) -> bool {
        // Identify which keyboard this event belongs to
        let kb_id = self.identify_keyboard(device_name);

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
                } else if self.alt_selector {
                    if previous_state == KeyPressState::Up && !self.selector_keys.contains(&selector_key) {
                        self.selector_keys.push(selector_key);
                        if (0x31..=0x36).contains(&key_code) {
                            self.process_function_key(kb_id, key_code, state, device_name);
                        }
                        if let Some((_, note, _)) = self.find_key(kb_id, key_code) {
                            self.fuzzy_select_scale(note.to_abs_note());
                        }
                        self.set_key_state(kb_id, key_code, state);
                    }
                } else if !self.selector_keys.contains(&selector_key) {
                    self.process_note_key(kb_id, key_code, base_note, state);
                }
            }
            KKeyType::Functional => {
                self.process_function_key(kb_id, key_code, state, device_name);
            }
        }

        if self.bow_mode.is_touch_gated() {
            self.sync_pfp_notes();
        }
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
        if self.bow_mode.is_touch_gated() {
            return;
        }
        let keyboard = match kb_id {
            KeyboardId::Primary => &self.primary_keyboard,
            KeyboardId::Secondary => &self.secondary_keyboard,
            KeyboardId::NaK => return,
        };

        let note = match keyboard.effective_note(base_note) {
            Some(n) => n,
            None => return,
        };

        let note = if self.octave_pedal {
            let val = note.pitch_value() + self.octave_pedal_rule;
            MidiNotes::from_pitch_value(val).unwrap_or(MidiNotes::NAN)
        } else {
            note
        };

        match state {
            KeyPressState::Up => {
                if self.notes_on.contains(&note) && !self.drone_notes.contains(&note) {
                    self.notes_on.retain(|&n| n != note);
                    self.midi_port.note_off(note.pitch_value() as u8);
                }
            }
            KeyPressState::Down => {
                if !self.notes_on.contains(&note) {
                    self.notes_on.push(note);
                    self.midi_port.note_on(note.pitch_value() as u8, self.pressure);
                }
            }
        }
    }

    /// Retune all held non-drone notes when octave pedal toggles.
    fn retune_held_notes(&mut self) {
        if self.bow_mode.is_touch_gated() {
            return;
        }
        let mut retuned = Vec::new();
        for note in self.notes_on.iter() {
            if self.drone_notes.contains(note) {
                continue;
            }
            let val = note.pitch_value() + self.octave_pedal_rule;
            if let Some(new_note) = MidiNotes::from_pitch_value(val) {
                self.midi_port.note_off(note.pitch_value() as u8);
                self.midi_port.note_on(new_note.pitch_value() as u8, self.pressure);
                retuned.push((*note, new_note));
            }
        }
        for (old, new) in retuned {
            self.notes_on.retain(|&n| n != old);
            self.notes_on.push(new);
        }
    }

    fn process_function_key(&mut self, kb_id: KeyboardId, key_code: u16, state: KeyPressState, device_name: &str) {
        // Function key handling — mirrors ComputharpDmiBox.ProcessFunctionKeyChange
        match state {
            KeyPressState::Down => {
                match key_code {
                    // MIDI port cycling
                    0x21 => { // PageUp
                        self.cycle_midi_output(true);
                    }
                    0x22 => { // PageDown
                        self.cycle_midi_output(false);
                    }
                    // Keyboard assignment (Insert=Primary, Delete=Secondary)
                    0x2D => { // Insert — assign this device as Primary
                        self.set_primary_device(device_name.to_string());
                    }
                    0x2E => { // Delete — assign this device as Secondary
                        self.set_secondary_device(device_name.to_string());
                    }
                    // Bow mode cycling
                    0xDC => { // Oem5 (backslash) — KEYBIND_BOW
                        self.cycle_bow_mode();
                    }
                    // Arrow keys: Left/Right = transpose, Up/Down = octave (for the keyboard that sent the event)
                    0x25 => { // Left
                        match kb_id {
                            KeyboardId::Primary => self.primary_keyboard.transp -= 1,
                            KeyboardId::Secondary => self.secondary_keyboard.transp -= 1,
                            KeyboardId::NaK => {}
                        }
                    }
                    0x27 => { // Right
                        match kb_id {
                            KeyboardId::Primary => self.primary_keyboard.transp += 1,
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
                    0x08 => { // Back
                        if !self.bow_mode.is_touch_gated() {
                            self.midi_port.set_modulation(50); // ModulationMax
                        }
                    }
                    // Octave pedal down
                    0x20 => { // Space
                        self.octave_pedal = true;
                        self.retune_held_notes();
                    }
                    // Alt selector
                    0x0D | input::NUMPAD_ENTER => { // Return
                        self.alt_selector = true;
                    }
                    // HRule/VRule selectors (Alt selector + D1-D6)
                    0x31 => { // D1
                        if self.alt_selector { self.h_rule = 1; self.v_rule = 1; self.rebuild_primary_keyboard(); self.rebuild_secondary_keyboard(); }
                    }
                    0x32 => { // D2
                        if self.alt_selector { self.h_rule = 1; self.v_rule = 2; self.rebuild_primary_keyboard(); self.rebuild_secondary_keyboard(); }
                    }
                    0x33 => { // D3
                        if self.alt_selector { self.h_rule = 1; self.v_rule = 3; self.rebuild_primary_keyboard(); self.rebuild_secondary_keyboard(); }
                    }
                    0x34 => { // D4
                        if self.alt_selector { self.h_rule = 1; self.v_rule = 4; self.rebuild_primary_keyboard(); self.rebuild_secondary_keyboard(); }
                    }
                    0x35 => { // D5
                        if self.alt_selector { self.h_rule = 1; self.v_rule = 5; self.rebuild_primary_keyboard(); self.rebuild_secondary_keyboard(); }
                    }
                    0x36 => { // D6
                        if self.alt_selector { self.h_rule = 1; self.v_rule = 6; self.rebuild_primary_keyboard(); self.rebuild_secondary_keyboard(); }
                    }
                    // Scale selection via numpad (fuzzy select: toggle major/minor on same root)
                    k => {
                        if let Some(root) = numpad_key_to_root(k) {
                            self.fuzzy_select_scale(root);
                        } else if k == 0x6A {
                            self.scale = None;
                        }
                    }
                }
            }
            KeyPressState::Up => {
                match key_code {
                    // Octave pedal up
                    0x20 => { // Space
                        self.octave_pedal = false;
                        self.retune_held_notes();
                    }
                    // Alt selector up
                    0x0D | input::NUMPAD_ENTER => { // Return
                        self.alt_selector = [&self.primary_keyboard, &self.secondary_keyboard]
                            .iter()
                            .flat_map(|keyboard| &keyboard.fun_keys)
                            .any(|key| matches!(key.key_code, 0x0D | input::NUMPAD_ENTER)
                                && key.key_press_state == KeyPressState::Down);
                    }
                    // Drone pedal
                    0xA2 => { // LeftCtrl
                        self.process_drone_pedal();
                    }
                    // Modulator key release (Back/Backspace)
                    0x08 => { // Back
                        if !self.bow_mode.is_touch_gated() {
                            self.midi_port.set_modulation(0); // ModulationMin
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn cycle_midi_output(&mut self, forward: bool) {
        if !self.notes_on.is_empty() || !self.drone_notes.is_empty() {
            eprintln!("Release all notes before changing MIDI output");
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
        if self.bow_mode.is_touch_gated() {
            self.reset_pfp_touch();
        }
        if self.midi_port.set_output_device(next) {
            self.current_port_index = next;
        }
    }

    fn cycle_bow_mode(&mut self) {
        let next = match self.bow_mode {
            BowModeView::Off => BowModeView::PfpBow,
            BowModeView::PfpBow => BowModeView::PfpPad,
            BowModeView::PfpPad => BowModeView::PfpGuitar,
            BowModeView::PfpGuitar => BowModeView::Touchpad,
            BowModeView::Touchpad => BowModeView::TouchpadPad,
            BowModeView::TouchpadPad => BowModeView::TouchpadGuitar,
            BowModeView::TouchpadGuitar => BowModeView::Off,
        };
        self.set_bow_mode(next);
    }

    fn process_drone_pedal(&mut self) {
        if self.bow_mode.is_touch_gated() {
            return;
        }
        // Turn off previous drone notes
        for note in self.drone_notes.iter() {
            self.midi_port.note_off(note.pitch_value() as u8);
        }
        self.drone_notes.clear();

        // Move all notes_on to drone_notes
        for note in self.notes_on.iter() {
            if !self.drone_notes.contains(note) {
                self.drone_notes.push(*note);
            }
        }
    }

    /// Fuzzy scale selection: toggle between major/minor on same root.
    /// Mirrors ComputharpDmiBox.CurrentScaleFuzzySelect.
    fn fuzzy_select_scale(&mut self, root: AbsNotes) {
        match &self.scale {
            Some(scale) => {
                if scale.root == root {
                    // Same root: toggle between major and minor
                    self.scale = Some(match scale.code {
                        ScaleCodes::Maj => Scale::new(root, ScaleCodes::Min),
                        ScaleCodes::Min => Scale::new(root, ScaleCodes::Maj),
                        ScaleCodes::Chrom => Scale::new(root, ScaleCodes::Maj),
                    });
                } else {
                    // Different root: set to major
                    self.scale = Some(Scale::new(root, ScaleCodes::Maj));
                }
            }
            None => {
                self.scale = Some(Scale::new(root, ScaleCodes::Maj));
            }
        }
    }
}

/// Map numpad virtual key codes to absolute notes.
/// Mirrors ComputharpDmiBox.NumpadScaleSelectors.
fn numpad_key_to_root(vk: u16) -> Option<AbsNotes> {
    match vk {
        0x60 => Some(AbsNotes::C),      // NumPad0
        0x6E => Some(AbsNotes::SC),     // Decimal
        0x61 => Some(AbsNotes::D),      // NumPad1
        0x62 => Some(AbsNotes::SD),     // NumPad2
        0x63 => Some(AbsNotes::E),      // NumPad3
        0x64 => Some(AbsNotes::F),      // NumPad4
        0x65 => Some(AbsNotes::SF),     // NumPad5
        0x66 => Some(AbsNotes::G),      // NumPad6
        0x67 => Some(AbsNotes::SG),     // NumPad7
        0x68 => Some(AbsNotes::A),      // NumPad8
        0x69 => Some(AbsNotes::SA),     // NumPad9
        0x6F => Some(AbsNotes::B),      // Divide
        0x6A => None,                   // Multiply -> NaN
        _ => None,
    }
}

impl Instrument {
    /// Cycle layout (Strings <-> Accordion).
    pub fn cycle_layout(&mut self) {
        self.current_layout = match self.current_layout {
            LayoutType::Strings => LayoutType::Accordion,
            LayoutType::Accordion => LayoutType::Strings,
        };
        self.rebuild_primary_keyboard();
        if self.bow_mode.is_touch_gated() {
            self.sync_pfp_notes();
        }
    }

    pub fn set_layout(&mut self, layout: LayoutType) {
        if self.current_layout != layout {
            self.current_layout = layout;
            self.rebuild_primary_keyboard();
            if self.bow_mode.is_touch_gated() {
                self.sync_pfp_notes();
            }
        }
    }

    fn rebuild_primary_keyboard(&mut self) {
        // Rebuild note keys based on current layout
        let layout = match self.current_layout {
            LayoutType::Accordion => AccordionLayoutFactory::create_accordion(),
            LayoutType::Strings => AccordionLayoutFactory::create_strings(),
        };

        // Windows VK codes matching the C# Computharp key layout
        let row_key_codes: [&[u16]; 5] = [
            &[0x5A, 0x58, 0x43, 0x56, 0x42, 0x4E, 0x4D, 0xBC, 0xBE, 0xBD], // Z X C V B N M , . -
            &[0x41, 0x53, 0x44, 0x46, 0x47, 0x48, 0x4A, 0x4B, 0x4C, 0xC0, 0xDE, 0xBF], // A S D F G H J K L and OEM keys
            &[0x51, 0x57, 0x45, 0x52, 0x54, 0x59, 0x55, 0x49, 0x4F, 0x50, 0xBA, 0xBB], // Q W E R T Y U I O P and OEM keys
            &[0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x30, 0xDB, 0xDD], // 1 2 3 4 5 6 7 8 9 0 [ ]
            &[0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x7B], // F1-F12
        ];

        self.primary_keyboard.note_keys = vec![Vec::new(); 5];

        for row in 0..5 {
            for (col, &key_code) in row_key_codes[row].iter().enumerate() {
                if let Some(note) = layout.get_note(row, col, self.master_pitch, self.h_rule, self.v_rule) {
                    let base_color = note.to_abs_note().get_standard_color();
                    self.primary_keyboard.note_keys[row].push(keyboard::KKey {
                        text: key_text(key_code),
                        key_code,
                        key_press_state: KeyPressState::Up,
                        midi_note: note,
                        key_type: KKeyType::Note,
                        base_background: base_color,
                    });
                }
            }
        }
    }

    fn rebuild_secondary_keyboard(&mut self) {
        // Secondary keyboard uses the same Strings layout as primary
        let row_key_codes: [&[u16]; 5] = [
            &[0x5A, 0x58, 0x43, 0x56, 0x42, 0x4E, 0x4D, 0xBC, 0xBE, 0xBD],
            &[0x41, 0x53, 0x44, 0x46, 0x47, 0x48, 0x4A, 0x4B, 0x4C, 0xC0, 0xDE, 0xBF],
            &[0x51, 0x57, 0x45, 0x52, 0x54, 0x59, 0x55, 0x49, 0x4F, 0x50, 0xBA, 0xBB],
            &[0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x30, 0xDB, 0xDD],
            &[0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x7B],
        ];

        self.secondary_keyboard.note_keys = vec![Vec::new(); 5];

        for row in 0..5 {
            let mut note = self.master_pitch + (row as i32 * self.v_rule);
            for &key_code in row_key_codes[row] {
                if let Some(midi_note) = MidiNotes::from_pitch_value(note) {
                    let base_color = midi_note.to_abs_note().get_standard_color();
                    self.secondary_keyboard.note_keys[row].push(keyboard::KKey {
                        text: key_text(key_code),
                        key_code,
                        key_press_state: KeyPressState::Up,
                        midi_note,
                        key_type: KKeyType::Note,
                        base_background: base_color,
                    });
                }
                note += self.h_rule;
            }
        }
    }

    /// Produce the ViewModel for GUI rendering.
    pub fn view_model(&self) -> ViewModel {
        ViewModel {
            guitar_voicing: self.guitar_voicing(),
            output_mapping: self.output_mapping(self.bow_mode),
            primary_keyboard: KeyboardView {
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
                        key_type: k.key_type,
                        background: k.base_background,
                        is_active_key: false,
                    }).collect()
                }).collect(),
                fun_keys: self.primary_keyboard.fun_keys.iter().map(|k| KeyView {
                    text: k.text.clone(),
                    key_code: k.key_code,
                    state: k.key_press_state,
                    midi_note: if k.midi_note == MidiNotes::NAN { None } else { Some(k.midi_note) },
                    key_type: k.key_type,
                    background: k.base_background,
                    is_active_key: false,
                }).collect(),
            },
            secondary_keyboard: KeyboardView {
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
                        key_type: k.key_type,
                        background: k.base_background,
                        is_active_key: false,
                    }).collect()
                }).collect(),
                fun_keys: self.secondary_keyboard.fun_keys.iter().map(|k| KeyView {
                    text: k.text.clone(),
                    key_code: k.key_code,
                    state: k.key_press_state,
                    midi_note: if k.midi_note == MidiNotes::NAN { None } else { Some(k.midi_note) },
                    key_type: k.key_type,
                    background: k.base_background,
                    is_active_key: false,
                }).collect(),
            },
            layout_type: self.current_layout,
            layout_name: match self.current_layout {
                LayoutType::Strings => "Strings".to_string(),
                LayoutType::Accordion => "Accordion".to_string(),
            },
            scale: self.scale.map(|s| ScaleView {
                root: s.root,
                code: s.code,
                name: s.get_name(),
            }),
            bow_mode: self.bow_mode,
            pressure: self.pressure,
            pfp_input: self.pfp.input,
            midi_output: self.midi_port.get_current_device_name(),
            master_pitch: self.master_pitch,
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

