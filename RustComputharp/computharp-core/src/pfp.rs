use std::time::Duration;

use crate::keyboard::{KeyboardId, KeyPressState};
use crate::music::MidiNotes;
use crate::view_model::{BowModeView, ControlSource, GuitarVoicing};
use crate::Instrument;
use crate::input::TouchpadFrame;

const ONSET_TIMEOUT: Duration = Duration::from_millis(20);
const STOP_TIMEOUT: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchpadSettings {
    pub sensitivity: f64,
    pub smoothing_ms: u16,
    pub border_deadzone_percent: u16,
    pub multitouch_guard_ms: u16,
}

impl Default for TouchpadSettings {
    fn default() -> Self {
        Self { sensitivity: 1.0, smoothing_ms: 80, border_deadzone_percent: 0, multitouch_guard_ms: 150 }
    }
}

impl TouchpadSettings {
    pub fn validate(self) -> Result<(), String> {
        if !self.sensitivity.is_finite() || !(0.1..=5.0).contains(&self.sensitivity) {
            return Err("Surface sensitivity must be between 0.1 and 5".into());
        }
        if !(10..=500).contains(&self.smoothing_ms) {
            return Err("Surface smoothing must be between 10 and 500 ms".into());
        }
        if self.border_deadzone_percent > 25 {
            return Err("Surface border deadzone must be between 0 and 25 percent per edge".into());
        }
        if self.multitouch_guard_ms > 500 {
            return Err("Multitouch guard must be between 0 and 500 ms".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PfpConfig {
    pub channel: u8,
    pub x_cc: u8,
    pub y_cc: u8,
    pub fingers_cc: Option<u8>,
    pub distance_cc: Option<u8>,
    pub area_cc: Option<u8>,
}

impl Default for PfpConfig {
    fn default() -> Self {
        Self { channel: 1, x_cc: 40, y_cc: 41, fingers_cc: None, distance_cc: None, area_cc: None }
    }
}

impl PfpConfig {
    pub fn validate(self) -> Result<(), String> {
        if !(1..=16).contains(&self.channel) {
            return Err("PMP MIDI channel must be between 1 and 16".into());
        }
        let ccs = [Some(self.x_cc), Some(self.y_cc), self.fingers_cc, self.distance_cc, self.area_cc];
        for (index, cc) in ccs.iter().enumerate() {
            if let Some(cc) = cc {
                if *cc > 127 || ccs[..index].contains(&Some(*cc)) {
                    return Err("Enabled PMP CCs must be distinct numbers between 0 and 127".into());
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PfpInputMonitor {
    pub config: PfpConfig,
    pub x: Option<u8>,
    pub y: Option<u8>,
    pub note: Option<u8>,
    pub velocity: Option<u8>,
    pub fingers: u8,
    pub distance: Option<u8>,
    pub area: Option<u8>,
    pub received_count: u64,
    pub last_message: Option<[u8; 3]>,
    pub last_message_len: usize,
    pub last_received_at: Option<Duration>,
}

impl PfpInputMonitor {
    pub fn is_receiving(&self, at: Duration) -> bool {
        self.last_received_at.is_some_and(|last| {
            at.saturating_sub(last) < Duration::from_millis(250)
        })
    }
}

#[derive(Default)]
struct Axis {
    sample: Option<(f64, Duration)>,
    speed: f64,
    moved_at: Option<Duration>,
}

impl Axis {
    fn update(&mut self, value: f64, at: Duration) {
        if let Some((previous, time)) = self.sample {
            if value != previous {
                let elapsed = at.saturating_sub(time).as_secs_f64().max(0.001);
                self.speed = (value - previous) / elapsed;
                self.moved_at = Some(at);
            }
        }
        self.sample = Some((value, at));
    }

    fn decayed_speed(&self, at: Duration) -> f64 {
        self.moved_at.map_or(0.0, |time| {
            let age = at.saturating_sub(time);
            if age >= STOP_TIMEOUT { 0.0 } else {
                self.speed * (-age.as_secs_f64() / 0.030).exp()
            }
        })
    }
}

pub struct PfpState {
    pub(crate) input: PfpInputMonitor,
    vibrato: bool,
    pub error: Option<String>,
    held: Vec<(KeyboardId, u16)>,
    virtual_touches: Vec<KeyboardId>,
    blocked_pmp_note: Option<u8>,
    blocked_pmp_fingers: bool,
    blocked_touchpad: bool,
    surface: SurfaceState,
    other_surface: SurfaceState,
    source: ControlSource,
    held_source: Option<ControlSource>,
    inversions: [AxisInversion; 2],
    touchpad_settings: TouchpadSettings,
    multitouch_enabled: [bool; 2],
    touchpad_contacts: Vec<u64>,
    musical_contact: Option<u64>,
    hold_mapping_multitouch: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AxisInversion {
    pub invert_x: bool,
    pub invert_y: bool,
}

struct SurfaceState {
    mapping: crate::surface_mapping::MappingState,
    onset_y: u8,
    started_at: Option<Duration>,
    touch_note: Option<u8>,
    pending_since: Option<Duration>,
    midi_position: [Option<(f64, Duration)>; 2],
    active: bool,
    onset_velocity: u8,
    x: Axis,
    y: Axis,
    smoothed_pressure: f64,
    last_tick: Option<Duration>,
    modulation: u8,
    multitouch_distance: Option<u8>,
    multitouch_area: Option<u8>,
    multitouch_candidate: Option<(u8, Duration)>,
    multitouch_values: [Option<u8>; 2],
    multitouch_emitted: [bool; 2],
    distance_from_area: bool,
    held_position: Option<(f64, f64)>,
    bow_seeded_at: Option<Duration>,
    expression_reset: bool,
    modulation_reset: bool,
    pressure: u8,
}

impl Default for SurfaceState {
    fn default() -> Self {
        Self {
            mapping: Default::default(),
            onset_y: 127,
            started_at: None,
            touch_note: None,
            pending_since: None,
            midi_position: [None; 2],
            active: false,
            onset_velocity: 127,
            x: Axis::default(),
            y: Axis::default(),
            smoothed_pressure: 0.0,
            last_tick: None,
            modulation: 0,
            multitouch_distance: None,
            multitouch_area: None,
            multitouch_candidate: None,
            multitouch_values: [None; 2],
            multitouch_emitted: [false; 2],
            distance_from_area: false,
            held_position: None,
            bow_seeded_at: None,
            expression_reset: true,
            modulation_reset: true,
            pressure: 0,
        }
    }
}

impl Default for PfpState {
    fn default() -> Self {
        Self {
            input: PfpInputMonitor::default(), vibrato: true, error: None, held: Vec::new(),
            virtual_touches: Vec::new(), blocked_pmp_note: None, blocked_pmp_fingers: false, blocked_touchpad: false,
            surface: SurfaceState::default(), other_surface: SurfaceState::default(),
            source: ControlSource::Touchpad, held_source: None, inversions: [AxisInversion::default(); 2],
            touchpad_settings: TouchpadSettings::default(),
            multitouch_enabled: [true; 2], touchpad_contacts: Vec::new(), musical_contact: None,
            hold_mapping_multitouch: false,
        }
    }
}

impl Instrument {
    pub fn guitar_voicing(&self) -> GuitarVoicing {
        GuitarVoicing::RowMonophony
    }

    pub fn set_guitar_voicing(&mut self, _legacy_voicing: GuitarVoicing) {
        // Old presets may contain FullPolyphony; Guitar is now always one note per row.
    }

    pub fn output_mapping(&self, mode: BowModeView) -> crate::midi::OutputMapping {
        self.source_output_mapping(mode, self.console.mapping_source)
    }

    pub fn source_output_mapping(&self, mode: BowModeView, source: ControlSource) -> crate::midi::OutputMapping {
        BowModeView::MAPPING_SLOTS.iter().position(|slot| *slot == (mode, source))
            .map_or_else(Default::default, |index| self.output_mappings[index])
    }

    pub fn output_mappings(&self) -> [crate::midi::OutputMapping; 8] {
        self.output_mappings
    }

    pub fn configure_output_mapping(
        &mut self, mode: BowModeView, mapping: crate::midi::OutputMapping,
    ) -> Result<(), String> {
        self.configure_source_output_mapping(mode, self.console.mapping_source, mapping)
    }

    pub fn configure_source_output_mapping(
        &mut self, mode: BowModeView, source: ControlSource, mapping: crate::midi::OutputMapping,
    ) -> Result<(), String> {
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            return self.with_player(source.index(), |instrument| {
                instrument.configure_source_output_mapping(mode, source, mapping)
            });
        }
        mapping.validate_for_source(source)?;
        let index = BowModeView::MAPPING_SLOTS.iter().position(|slot| *slot == (mode, source))
            .ok_or("Select Bow, Pad, Guitar or Pad Hold to map MIDI output")?;
        let mut proposed = self.output_mappings;
        proposed[index] = mapping;
        self.validate_legacy_mapping_change(index, proposed)?;
        if self.output_mappings[index] != mapping {
            if let Some(player) = self.multiplayer.active_player { self.reset_numpad_player(player); }
            else { self.reset_numpad(); }
        }
        if mode == self.bow_mode {
            self.select_surface(source);
            self.reset_surface();
            self.midi_port.set_output_mapping(mapping)?;
        }
        self.output_mappings[index] = mapping;
        self.detach_mapping_links(index);
        self.mapping_cards[index] = None;
        self.select_surface(source);
        Ok(())
    }

    pub fn set_bow_mode(&mut self, mode: BowModeView) {
        self.console.show_scale_types = false;
        self.console.preview_numpad_player = None;
        if mode == self.bow_mode {
            return;
        }
        if self.multiplayer.active_player.is_none() && (self.arp_scheduler.is_some() || self.quantizer_config.enabled) {
            self.midi_panic();
        }
        if self.multiplayer.active_player.is_none() { self.reset_numpad(); }
        if self.multiplayer.active_player.is_some() {
            self.midi_panic();
            if let Err(error) = self.midi_port.set_output_mapping(self.source_output_mapping(mode, self.pfp.source)) {
                eprintln!("{error}");
                self.pfp.error = Some(error);
                return;
            }
            self.bow_mode = mode;
            self.select_surface(self.pfp.source);
            self.pressure = if mode == BowModeView::Off { 127 } else { 0 };
            if mode == BowModeView::Off { self.midi_port.restore_keyboard_controls(); }
            if mode == BowModeView::PadHold { self.initialize_pad_hold(); }
            self.sync_arp_notes();
            return;
        }
        let pfp_transition = mode.is_touch_gated() || self.bow_mode.is_touch_gated();
        if pfp_transition {
            self.reset_pfp_touch();
            if cfg!(target_os = "linux") && !self.multiplayer.enabled {
                self.sync_routed_notes(Default::default(), 127);
            } else {
                for note in self.notes_on.drain(..) {
                    self.midi_port.note_off(note.pitch_value() as u8);
                }
            }
            for note in self.drone_notes.drain(..) {
                self.midi_port.note_off(note.pitch_value() as u8);
            }
        }
        for source in ControlSource::ALL {
            self.select_surface(source);
            if let Err(error) = self.midi_port.set_output_mapping(self.source_output_mapping(mode, source)) {
                eprintln!("{error}");
                self.pfp.error = Some(error);
                return;
            }
        }
        self.bow_mode = mode;
        self.select_surface(self.pfp.source);
        self.pressure = if mode == BowModeView::Off { 127 } else { 0 };
        if pfp_transition {
            if mode == BowModeView::Off {
                self.midi_port.restore_keyboard_controls();
            } else {
                self.midi_port.reset_expression();
                self.midi_port.reset_modulation();
                self.midi_port.reset_multitouch_distance();
                self.midi_port.reset_multitouch_area();
            }
        }
        if mode == BowModeView::PadHold {
            for source in ControlSource::ALL {
                self.select_surface(source);
                self.initialize_pad_hold();
            }
        }
    }

    fn initialize_pad_hold(&mut self) {
        self.midi_port.restore_keyboard_controls();
        if self.source_output_mapping(BowModeView::PadHold, self.pfp.source).expression
            == crate::midi::OutputDestination::Cc(11)
        {
            self.pfp.surface.pressure = 127;
        }
    }

    pub fn configure_pfp(&mut self, config: PfpConfig) -> Result<(), String> {
        config.validate()?;
        self.reset_pfp_input();
        self.pfp.input.config = config;
        self.pfp.error = None;
        Ok(())
    }

    pub fn reset_pfp_input(&mut self) {
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            self.with_player(1, |instrument| instrument.reset_pfp_input());
            self.with_player(0, |instrument| instrument.update_surface_mapping());
            return;
        }
        if let Some(player) = self.multiplayer.active_player { self.reset_numpad_player(player); }
        else { self.reset_numpad(); }
        if self.bow_mode.is_touch_gated() {
            self.select_surface(ControlSource::Pmp);
            self.reset_surface();
        } else if self.multiplayer.enabled || self.mapping_library_active {
            self.select_surface(ControlSource::Pmp);
            if self.pfp.surface.touch_note.is_some() { self.release_pmp_physical_only(); }
        }
        let block_fingers = self.multiplayer.enabled && self.pfp.input.fingers > 0;
        self.pfp.input = PfpInputMonitor {
            config: self.pfp.input.config,
            ..PfpInputMonitor::default()
        };
        self.pfp.blocked_pmp_note = None;
        self.pfp.blocked_pmp_fingers |= block_fingers;
        if self.mapping_library_active && !self.multiplayer.enabled {
            self.select_surface(ControlSource::Touchpad);
            self.update_surface_mapping();
        }
    }

    /// X/modulation for the current touch, or the last held value in Pad Hold.
    pub fn pfp_modulation(&self) -> u8 {
        self.surface(self.playing_source()).modulation
    }

    pub fn pfp_vibrato(&self) -> bool {
        self.pfp.vibrato
    }

    pub fn set_pfp_vibrato(&mut self, enabled: bool) {
        self.pfp.vibrato = enabled;
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            for player in 0..2 {
                self.with_player(player, |instrument| {
                    instrument.update_pfp_modulation();
                    if instrument.mapping_library_active { instrument.update_surface_mapping(); }
                });
            }
            return;
        }
        for source in ControlSource::ALL {
            self.select_surface(source);
            self.update_pfp_modulation();
            if self.mapping_library_active { self.update_surface_mapping(); }
        }
    }

    /// Also used when changing or losing the MIDI input.
    pub fn reset_pfp_touch(&mut self) {
        self.finish_pfp_touch(false);
    }

    pub(crate) fn suspend_pfp_touch(&mut self) {
        self.finish_pfp_touch(true);
        self.restore_multitouch_output();
    }

    fn finish_pfp_touch(&mut self, hold_multitouch: bool) {
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            self.finish_midi_panic(hold_multitouch);
            return;
        }
        self.pfp.virtual_touches.clear();
        self.pfp.blocked_touchpad = false;
        self.pfp.blocked_pmp_note = None;
        self.pfp.touchpad_contacts.clear();
        self.pfp.musical_contact = None;
        if self.bow_mode.notes_require_touch() {
            if self.arp_scheduler.is_some() { self.clear_arpeggiator_drones(); }
            self.drone_notes.clear();
        }
        for source in ControlSource::ALL {
            self.select_surface(source);
            self.pfp.hold_mapping_multitouch = hold_multitouch && source == ControlSource::Touchpad;
            self.end_surface(false, false, hold_multitouch && source == ControlSource::Touchpad);
            self.reset_surface_card_state(hold_multitouch && source == ControlSource::Touchpad);
            self.pfp.hold_mapping_multitouch = false;
        }
    }

    pub fn reset_touchpad_touch(&mut self) {
        self.finish_touchpad_capture(false);
        self.refresh_other_surface_after_touchpad(false);
    }

    /// Releases the touchpad and notes while preserving the last multitouch values.
    pub fn suspend_touchpad_touch(&mut self) {
        self.finish_touchpad_capture(true);
        self.refresh_other_surface_after_touchpad(true);
    }

    fn refresh_other_surface_after_touchpad(&mut self, hold_multitouch: bool) {
        if !self.mapping_library_active || self.multiplayer.enabled { return; }
        let previous = self.selected_surface();
        self.select_surface(ControlSource::Pmp);
        self.pfp.hold_mapping_multitouch = hold_multitouch;
        self.update_surface_mapping();
        self.pfp.hold_mapping_multitouch = false;
        self.select_surface(previous);
    }

    fn finish_touchpad_capture(&mut self, hold_multitouch: bool) {
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            self.with_player(0, |instrument| instrument.finish_touchpad_capture(hold_multitouch));
            return;
        }
        if let Some(player) = self.multiplayer.active_player { self.reset_numpad_player(player); }
        else { self.reset_numpad(); }
        self.select_surface(ControlSource::Touchpad);
        self.finish_surface(hold_multitouch);
    }

    fn reset_surface(&mut self) {
        self.finish_surface(false);
    }

    fn finish_surface(&mut self, hold_multitouch: bool) {
        if self.pfp.source == ControlSource::Touchpad {
            self.pfp.touchpad_contacts.clear();
            self.pfp.musical_contact = None;
        }
        self.reset_numpad_player(self.mapping_input_source(self.pfp.source).index());
        if self.bow_mode.notes_require_touch()
            && (self.multiplayer.active_player.is_some() || !self.pfp.other_surface.active)
            && !self.virtual_touch_active()
        {
            if self.arp_scheduler.is_some() { self.clear_arpeggiator_drones(); }
            self.drone_notes.clear();
        }
        self.pfp.hold_mapping_multitouch = hold_multitouch;
        self.end_surface(false, false, hold_multitouch);
        self.reset_surface_card_state(hold_multitouch);
        self.pfp.hold_mapping_multitouch = false;
    }

    fn reset_surface_card_state(&mut self, hold_multitouch: bool) {
        if hold_multitouch {
            let cards = self.mapping_cards(self.bow_mode, self.pfp.source);
            self.pfp.surface.mapping.retain_multitouch(&cards);
            self.update_surface_mapping();
        } else {
            self.midi_port.clear_surface_controls();
            self.pfp.surface.mapping = Default::default();
        }
    }

    pub(crate) fn select_surface(&mut self, source: ControlSource) {
        if self.pfp.source != source {
            std::mem::swap(&mut self.pfp.surface, &mut self.pfp.other_surface);
            self.pfp.source = source;
        }
        self.midi_port.set_control_source(source);
        let mode = self.surface_mode(source);
        self.midi_port.set_surface_mapping_enabled(self.has_mapping_cards(mode, source));
    }

    fn surface_mode(&self, source: ControlSource) -> BowModeView {
        if self.multiplayer.active_player == Some(source.index()) {
            self.bow_mode
        } else { self.mode_for_source(source) }
    }

    pub(crate) fn selected_surface(&self) -> ControlSource { self.pfp.source }

    pub fn surface_sources_swapped(&self) -> bool { self.surface_sources_swapped }

    pub fn surface_sources_swapped_active(&self) -> bool {
        self.surface_sources_swapped && !self.multiplayer.enabled
    }

    pub fn set_surface_sources_swapped(&mut self, swapped: bool) {
        if self.surface_sources_swapped == swapped { return; }
        if !self.multiplayer.enabled { self.midi_panic(); }
        self.surface_sources_swapped = swapped;
    }

    pub(crate) fn mapping_input_source(&self, source: ControlSource) -> ControlSource {
        if !self.surface_sources_swapped_active() { return source; }
        match source {
            ControlSource::Touchpad => ControlSource::Pmp,
            ControlSource::Pmp => ControlSource::Touchpad,
        }
    }

    pub(crate) fn numpad_axis(&self, source: ControlSource, x_axis: bool, hold: bool) -> Option<u8> {
        let surface = self.surface(self.mapping_input_source(source));
        if !surface.active && !hold { return None; }
        let axis = if x_axis { &surface.x } else { &surface.y };
        axis.sample.map(|(value, _)| value.round().clamp(0.0, 127.0) as u8)
    }

    pub(crate) fn output_controllers_active(&self) -> bool {
        ControlSource::ALL.into_iter().any(|source| {
            let surface = self.surface(source);
            surface.active || surface.started_at.is_some()
        }) || !self.pfp.virtual_touches.is_empty()
    }

    fn touchpad_surface(&self) -> &SurfaceState {
        self.surface(ControlSource::Touchpad)
    }

    fn surface(&self, source: ControlSource) -> &SurfaceState {
        if self.pfp.source == source { &self.pfp.surface }
        else { &self.pfp.other_surface }
    }

    pub fn playing_source(&self) -> ControlSource {
        if self.pfp.surface.active && (!self.pfp.other_surface.active
            || self.pfp.surface.started_at >= self.pfp.other_surface.started_at)
        {
            self.pfp.source
        } else if self.pfp.other_surface.active {
            match self.pfp.source {
                ControlSource::Touchpad => ControlSource::Pmp,
                ControlSource::Pmp => ControlSource::Touchpad,
            }
        } else {
            self.pfp.held_source.filter(|source| self.mode_for_source(*source) == BowModeView::PadHold)
                .unwrap_or(ControlSource::Touchpad)
        }
    }

    pub fn output_pressure(&self) -> u8 {
        if self.mode_for_source(self.playing_source()) == BowModeView::Off && !self.mapping_library_active { 127 }
        else { self.surface(self.playing_source()).pressure }
    }

    pub(crate) fn surface_output_views(&self) -> [Vec<crate::view_model::SurfaceOutputView>; 2] {
        use crate::midi::OutputDestination;
        use crate::surface_mapping::{MappingSource, MappingTarget};
        use crate::view_model::SurfaceOutputView;

        let mut outputs: [Vec<SurfaceOutputView>; 2] = Default::default();
        let players: &[ControlSource] = if self.multiplayer_enabled() || !self.mapping_library_active {
            &ControlSource::ALL
        } else {
            &[ControlSource::Touchpad]
        };
        for &player in players {
            if !self.has_mapping_cards(self.mode_for_source(player), player) { continue; }
            let cards = self.mapping_cards(self.mode_for_source(player), player);
            for (index, card) in cards.iter().enumerate() {
                if !card.enabled || card.target == MappingTarget::Midi(OutputDestination::Disabled) { continue; }
                let source = card.source.physical_source(player,
                    self.multiplayer_enabled() && player == ControlSource::Pmp,
                    self.surface_sources_swapped_active());
                let state_source = if self.multiplayer_enabled() || !self.mapping_library_active { player } else { source };
                let x_suppressed = self.mapping_library_active && !self.pfp.vibrato
                    && matches!(card.source, MappingSource::TouchpadX | MappingSource::PmpX)
                    && matches!(card.target, MappingTarget::Midi(_));
                let value = if x_suppressed { None } else { self.surface(state_source).mapping.card_value(index) };
                let source_label = card.source.label_for(player);
                let source_label = source_label.strip_prefix("Touchpad ")
                    .or_else(|| source_label.strip_prefix("PMP ")).unwrap_or(source_label);
                let name = if card.name.trim().is_empty() { source_label } else { card.name.as_str() };
                let target = match card.target {
                    MappingTarget::Midi(OutputDestination::Cc(cc)) => format!("CC{cc}"),
                    MappingTarget::Midi(OutputDestination::PitchBend) => "Pitch bend".into(),
                    MappingTarget::Midi(OutputDestination::ChannelPressure) => "Pressure".into(),
                    MappingTarget::Midi(OutputDestination::Disabled) => unreachable!(),
                    MappingTarget::Velocity => "Velocity".into(),
                    MappingTarget::Gate => "Arp gate".into(),
                };
                let prefix = if self.multiplayer_enabled() {
                    if player == ControlSource::Touchpad { "KB1 " } else { "KB2 " }
                } else { "" };
                outputs[source.index()].push(SurfaceOutputView {
                    label: format!("{prefix}{name} > {target}"),
                    value,
                });
            }
        }
        outputs
    }

    pub fn output_held(&self) -> bool {
        let source = self.playing_source();
        self.pfp.held_source == Some(source) && !self.surface(source).active
            && self.mode_for_source(source) == BowModeView::PadHold
    }

    pub fn touchpad_pressure(&self) -> u8 { self.touchpad_surface().pressure }

    pub fn touchpad_held_position(&self) -> Option<(f64, f64)> {
        let surface = self.touchpad_surface();
        if self.mode_for_source(ControlSource::Touchpad) == BowModeView::PadHold
            && !surface.active && surface.started_at.is_none()
        {
            surface.held_position
        } else {
            None
        }
    }

    pub fn axis_inversion(&self, source: ControlSource) -> AxisInversion {
        self.pfp.inversions[source.index()]
    }

    pub fn set_axis_inversion(&mut self, source: ControlSource, inversion: AxisInversion) {
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            self.with_player(source.index(), |instrument| instrument.set_axis_inversion(source, inversion));
            return;
        }
        if self.axis_inversion(source) != inversion {
            self.select_surface(source);
            self.end_pfp_touch();
            self.pfp.inversions[source.index()] = inversion;
        }
    }

    fn end_pfp_touch(&mut self) {
        self.end_surface(false, false, false);
    }

    fn lift_pfp_touch(&mut self, keep_contacts: bool) {
        let hold_values = self.bow_mode == BowModeView::PadHold;
        self.end_surface(keep_contacts, hold_values, hold_values || self.pfp.source == ControlSource::Touchpad);
    }

    fn end_surface(&mut self, keep_contacts: bool, hold_values: bool, hold_multitouch: bool) {
        if !hold_values && self.pfp.held_source == Some(self.pfp.source) {
            self.pfp.held_source = None;
        } else if hold_values && self.pfp.surface.started_at.is_some() {
            self.pfp.held_source = Some(self.pfp.source);
        }
        if self.bow_mode.is_touch_gated() {
            if self.bow_mode.notes_require_touch()
                && (self.multiplayer.active_player.is_some() || !self.pfp.other_surface.active)
                && !self.virtual_touch_active()
            {
                if cfg!(target_os = "linux") && !self.multiplayer.enabled {
                    self.sync_routed_notes(Default::default(), 127);
                } else {
                    for note in self.notes_on.drain(..) {
                        self.midi_port.note_off(note.pitch_value() as u8);
                    }
                }
            }
            if !hold_values && (self.pfp.surface.pressure != 0 || self.source_output_mapping(self.bow_mode, self.pfp.source).expression
                == crate::midi::OutputDestination::PitchBend
            ) {
                self.midi_port.reset_expression();
            }
            if !hold_values { self.pfp.surface.pressure = 0; }
            self.pressure = if self.multiplayer.active_player.is_some() { 0 }
                else { self.pfp.other_surface.pressure };
            if !hold_values {
                self.midi_port.reset_modulation();
            }
            if !hold_multitouch {
                let player = self.multiplayer.active_player.unwrap_or(0);
                if self.pfp.multitouch_enabled[player] {
                    self.midi_port.reset_multitouch_distance();
                    self.midi_port.reset_multitouch_area();
                }
            }
        }
        self.pfp.surface.touch_note = None;
        self.pfp.surface.pending_since = None;
        self.pfp.surface.midi_position = [None; 2];
        self.pfp.surface.active = false;
        if !keep_contacts {
            self.pfp.surface.multitouch_candidate = None;
            self.pfp.surface.multitouch_values = [None; 2];
            self.pfp.surface.multitouch_emitted = [false; 2];
            self.pfp.surface.distance_from_area = false;
        }
        let x = hold_values.then_some(self.pfp.surface.x.sample).flatten();
        let y = hold_values.then_some(self.pfp.surface.y.sample).flatten();
        self.pfp.surface.x = Axis { sample: x, ..Axis::default() };
        self.pfp.surface.y = Axis { sample: y, ..Axis::default() };
        if !hold_values { self.pfp.surface.onset_velocity = 127; }
        self.pfp.surface.smoothed_pressure = 0.0;
        self.pfp.surface.bow_seeded_at = None;
        self.pfp.surface.last_tick = None;
        if !hold_values {
            self.pfp.surface.modulation = 0;
            self.pfp.surface.held_position = None;
        }
        if !hold_multitouch {
            self.pfp.surface.multitouch_distance = None;
            self.pfp.surface.multitouch_area = None;
        }
        self.pfp.surface.expression_reset = true;
        self.pfp.surface.modulation_reset = true;
        if !keep_contacts {
            self.pfp.surface.started_at = None;
            if self.bow_mode.is_touch_gated() || self.mapping_library_active {
                if hold_multitouch { self.midi_port.end_control_touch_hold(); }
                else { self.midi_port.set_control_touch(None); }
            }
        }
        self.update_surface_mapping();
        self.sync_drums();
        if self.arp_scheduler.is_some() {
            self.sync_arp_notes();
        }
    }

    pub(crate) fn pfp_key(&mut self, id: KeyboardId, code: u16, state: KeyPressState) {
        let key = (id, code);
        match state {
            KeyPressState::Down if !self.pfp.held.contains(&key) => {
                self.pfp.held.push(key);
            }
            KeyPressState::Up => self.pfp.held.retain(|held| *held != key),
            _ => {}
        }
    }

    pub fn drums_enabled(&self) -> [bool; 2] { self.drum_enabled }

    pub fn set_drums_enabled(&mut self, player: usize, enabled: bool) -> Result<(), String> {
        if player >= 2 { return Err("Invalid drum player".into()); }
        if self.drum_enabled[player] == enabled { return Ok(()); }
        self.clear_drum_voices(player)?;
        let id = if player == 0 { KeyboardId::Primary } else { KeyboardId::Secondary };
        let keyboard = if player == 0 { &self.primary_keyboard } else { &self.secondary_keyboard };
        for key in keyboard.note_keys.iter().flatten().filter(|key| key.key_press_state == KeyPressState::Down) {
            if !self.selector_keys.contains(&(id, key.key_code)) {
                self.selector_keys.push((id, key.key_code));
            }
        }
        self.pfp.held.retain(|(keyboard, _)| *keyboard != id);
        self.drum_enabled[player] = enabled;
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            self.with_player(player, |instrument| {
                if instrument.bow_mode.is_touch_gated() { instrument.sync_pfp_notes(); }
                else { instrument.sync_held_notes(); }
            });
        } else if self.bow_mode.is_touch_gated() {
            self.sync_pfp_notes();
        } else {
            self.sync_held_notes();
        }
        Ok(())
    }

    pub(crate) fn clear_drum_voices(&mut self, player: usize) -> Result<(), String> {
        let mut notes = Vec::new();
        for &(_, note, channel) in &self.drum_voices[player] {
            if !notes.contains(&(note, channel)) { notes.push((note, channel)); }
        }
        for (note, channel) in notes {
            self.shared_midi.drum_note(player, channel, note, 0, false)?;
        }
        self.shared_midi.clear_quantized_drums(player)?;
        self.drum_voices[player].clear();
        Ok(())
    }

    pub(crate) fn sync_drums(&mut self) {
        if self.arp_suspending { return; }
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            for player in 0..2 {
                self.with_player(player, |instrument| instrument.sync_drums());
            }
            return;
        }
        let players: &[usize] = match self.multiplayer.active_player {
            Some(0) => &[0], Some(1) => &[1], _ => &[0, 1],
        };
        for &player in players {
            if let Err(error) = self.sync_drum_player(player) {
                eprintln!("Drum MIDI: {error}");
                self.pfp.error = Some(error);
            }
        }
    }

    fn sync_drum_player(&mut self, player: usize) -> Result<(), String> {
        let channel = if self.multiplayer.enabled {
            self.player_channel(player).ok_or("Invalid drum player")?
        } else { 1 };
        if self.drum_voices[player].iter().any(|&(_, _, old)| old != channel) {
            self.clear_drum_voices(player)?;
        }
        let id = if player == 0 { KeyboardId::Primary } else { KeyboardId::Secondary };
        let source = if self.multiplayer.active_player.is_some() { self.pfp.source } else { self.playing_source() };
        let surface = self.surface(source);
        let virtual_touch = self.virtual_touch_active();
        let gate = !self.bow_mode.notes_require_touch() || virtual_touch || surface.active
            || (self.multiplayer.active_player.is_none() && self.pfp.other_surface.active);
        let velocity = if !self.bow_mode.is_touch_gated() { self.pressure.max(1) }
            else if virtual_touch { 127 }
            else {
                let velocity = if self.bow_mode.is_speed_bow() { surface.onset_velocity }
                    else { surface.y.sample.map_or(surface.onset_velocity, |(y, _)| (y.round() as u8).max(1)) };
                let fallback = if self.has_mapping_cards(self.bow_mode, source) { 127 } else { velocity };
                surface.mapping.value(crate::surface_mapping::MappingTarget::Velocity).map_or(fallback, |value| value.max(1))
            };
        let layout = self.drum_library.layout(self.drum_library.selected[player]).ok_or("Selected drum layout does not exist")?;
        let desired: Vec<(u16, u8)> = if self.drum_enabled[player] && gate {
            self.pfp.held.iter().filter(|(keyboard, key)| *keyboard == id
                && !self.selector_keys.contains(&(id, *key)))
                .filter_map(|&(_, key)| layout.key(key).and_then(|binding| binding.note).map(|note| (key, note)))
                .collect()
        } else { Vec::new() };
        let mut sounding = Vec::new();
        for &(_, note, _) in &self.drum_voices[player] {
            if !sounding.contains(&note) { sounding.push(note); }
        }
        for &note in &sounding {
            if !desired.iter().any(|&(_, target)| target == note) {
                self.shared_midi.drum_note(player, channel, note, 0, false)?;
            }
        }
        sounding.retain(|note| desired.iter().any(|&(_, target)| target == *note));
        self.drum_voices[player].retain(|&(key, note, _)| desired.contains(&(key, note)));
        for (key, note) in desired {
            if self.drum_voices[player].iter().any(|&(old, pitch, _)| old == key && pitch == note) { continue; }
            self.shared_midi.drum_note(player, channel, note, velocity, sounding.contains(&note))?;
            if !sounding.contains(&note) { sounding.push(note); }
            self.drum_voices[player].push((key, note, channel));
        }
        Ok(())
    }

    pub(crate) fn set_virtual_touch(&mut self, id: KeyboardId, pressed: bool) {
        if !self.bow_mode.notes_require_touch() { return; }
        if pressed {
            if !self.pfp.virtual_touches.contains(&id) { self.pfp.virtual_touches.push(id); }
        } else {
            self.pfp.virtual_touches.retain(|keyboard| *keyboard != id);
        }
        self.sync_drums();
        if self.arp_scheduler.is_some() {
            self.sync_arp_notes();
        }
        if self.pfp.surface.active
            || (self.multiplayer.active_player.is_none() && self.pfp.other_surface.active)
            || self.virtual_touch_active()
        {
            self.sync_pfp_notes();
        } else {
            if cfg!(target_os = "linux") && !self.multiplayer.enabled {
                self.sync_routed_notes(Default::default(), 127);
            } else {
                for note in self.notes_on.drain(..) { self.midi_port.note_off(note.pitch_value() as u8); }
            }
        }
    }

    pub fn midi_panic(&mut self) {
        self.finish_midi_panic(false);
    }

    pub(crate) fn suspend_midi_for_console(&mut self) {
        self.finish_midi_panic(true);
    }

    fn finish_midi_panic(&mut self, hold_multitouch: bool) {
        let previous = self.arp_suspending;
        let local = !previous && self.multiplayer.active_player.is_some();
        self.arp_suspending = true;
        if local {
            let source = Self::player_source(self.multiplayer.active_player.expect("local player"));
            if let Err(error) = self.shared_midi.clear_quantized_notes(source) {
                eprintln!("Could not clear player quantizer: {error}");
                self.pfp.error = Some(error);
            }
        } else if !previous {
            if let Err(error) = self.shared_midi.quantizer_suspend(true) {
                eprintln!("Could not suspend quantizer: {error}");
                self.pfp.error = Some(error);
            }
        }
        self.finish_midi_panic_inner(hold_multitouch, local && self.arp_shared);
        if !previous && !local {
            if let Err(error) = self.shared_midi.quantizer_suspend(false) {
                eprintln!("Could not resume quantizer: {error}");
                self.pfp.error = Some(error);
            }
        }
        self.arp_suspending = previous;
        if local && self.arp_shared { self.sync_arp_notes(); }
    }

    fn finish_midi_panic_inner(&mut self, hold_multitouch: bool, preserve_shared_arp: bool) {
        let players: &[usize] = match self.multiplayer.active_player {
            Some(0) => &[0], Some(1) => &[1], _ => &[0, 1],
        };
        for &player in players {
            if let Err(error) = self.clear_drum_voices(player) {
                eprintln!("Could not release drums: {error}");
                self.pfp.error = Some(error);
            }
        }
        if let Some(player) = self.multiplayer.active_player {
            self.reset_numpad_player(player);
        } else {
            self.reset_numpad();
        }
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            for player in 0..2 {
                self.with_player(player, |instrument| instrument.finish_midi_panic(hold_multitouch));
            }
            return;
        }
        if let Some(scheduler) = self.arp_scheduler.as_ref().filter(|_| !preserve_shared_arp) {
            let players: &[usize] = match self.multiplayer.active_player {
                Some(0) => &[0],
                Some(1) => &[1],
                _ => &[0, 1],
            };
            for &player in players {
                if let Err(error) = scheduler.clear(player) {
                    eprintln!("Could not clear arpeggiator player {player}: {error}");
                    self.pfp.error = Some(error);
                } else {
                    self.arp_held[player].clear();
                    self.arp_touch[player] = None;
                }
            }
        }
        if let Some(player) = self.multiplayer.active_player {
            let touchpad_down = self.touchpad_surface().started_at.is_some();
            let pmp_note = self.pfp.input.note;
            let id = self.active_keyboard().expect("active player has a keyboard");
            self.pfp.virtual_touches.retain(|keyboard| *keyboard != id);
            self.finish_surface(hold_multitouch && player == 0);
            if player == 0 { self.pfp.blocked_touchpad = touchpad_down; }
            else {
                self.pfp.blocked_pmp_note = pmp_note;
                self.pfp.blocked_pmp_fingers = self.pfp.input.fingers > 0;
            }
            let mut notes = std::mem::take(&mut self.notes_on);
            for note in std::mem::take(&mut self.drone_notes) {
                if !notes.contains(&note) { notes.push(note); }
            }
            for note in notes { self.midi_port.note_off(note.pitch_value() as u8); }
            self.pfp.held.retain(|(keyboard, _)| *keyboard != id);
            if self.bow_mode == BowModeView::PadHold {
                self.sync_pfp_notes();
            }
            self.alt_selector = false;
            self.octave_pedal = false;
            let keyboard = if player == 0 { &self.primary_keyboard } else { &self.secondary_keyboard };
            for key in keyboard.note_keys.iter().flatten().filter(|key| key.key_press_state == KeyPressState::Down) {
                if !self.selector_keys.contains(&(id, key.key_code)) { self.selector_keys.push((id, key.key_code)); }
            }
            if !hold_multitouch {
                for cc in [64, 120, 123] { self.midi_port.set_control_change(cc, 0); }
                self.midi_port.restore_keyboard_controls();
            }
            return;
        }
        let touchpad_down = self.touchpad_surface().started_at.is_some();
        let pmp_note = self.pfp.input.note;
        self.finish_pfp_touch(hold_multitouch);
        self.pfp.blocked_touchpad = touchpad_down;
        self.pfp.blocked_pmp_note = pmp_note;
        let mut notes = std::mem::take(&mut self.notes_on);
        for note in std::mem::take(&mut self.drone_notes) {
            if !notes.contains(&note) { notes.push(note); }
        }
        if cfg!(target_os = "linux") {
            self.routed_drones = Default::default();
            self.sync_routed_notes(Default::default(), 127);
        } else {
            for note in notes { self.midi_port.note_off(note.pitch_value() as u8); }
        }
        self.pfp.held.clear();
        for (id, keyboard) in [
            (KeyboardId::Primary, &self.primary_keyboard), (KeyboardId::Secondary, &self.secondary_keyboard),
        ] {
            for key in keyboard.note_keys.iter().flatten().filter(|key| key.key_press_state == KeyPressState::Down) {
                if !self.selector_keys.contains(&(id, key.key_code)) {
                    self.selector_keys.push((id, key.key_code));
                }
            }
        }
        let previous = self.selected_surface();
        for source in ControlSource::ALL {
            if cfg!(target_os = "linux") { self.select_surface(source); }
            if !hold_multitouch {
                for cc in [64, 120, 123] { self.midi_port.set_control_change(cc, 0); }
                self.midi_port.restore_keyboard_controls();
            }
            if !cfg!(target_os = "linux") { break; }
        }
        self.select_surface(previous);
    }

    fn restore_multitouch_output(&mut self) {
        let previous = self.selected_surface();
        self.select_surface(ControlSource::Touchpad);
        self.midi_port.set_control_touch(Some(Duration::ZERO));
        if let Some(value) = self.pfp.surface.multitouch_distance {
            self.midi_port.set_multitouch_distance(value);
        }
        if let Some(value) = self.pfp.surface.multitouch_area {
            self.midi_port.set_multitouch_area(value);
        }
        self.midi_port.end_control_touch_hold();
        self.select_surface(previous);
    }

    pub(crate) fn pfp_keyboard_changed(&mut self, id: KeyboardId) {
        if !self.multiplayer.enabled && self.bow_mode.is_touch_gated() {
            self.reset_pfp_touch();
        }
        self.pfp.held.retain(|(keyboard, _)| *keyboard != id);
    }

    fn virtual_touch_active(&self) -> bool {
        match self.active_keyboard() {
            Some(id) => self.pfp.virtual_touches.contains(&id),
            None => !self.pfp.virtual_touches.is_empty(),
        }
    }

    fn pfp_note(&self, id: KeyboardId, code: u16) -> Option<(MidiNotes, usize)> {
        let keyboard = match id {
            KeyboardId::Primary => &self.primary_keyboard,
            KeyboardId::Secondary => &self.secondary_keyboard,
            KeyboardId::NaK => return None,
        };
        let (row, key) = keyboard.note_keys.iter().enumerate().find_map(|(row, keys)| {
            keys.iter().find(|key| key.key_code == code).map(|key| (row, key))
        })?;
        let note = keyboard.effective_note(key.midi_note)?;
        MidiNotes::from_pitch_value(note.pitch_value()
            + if self.player_pedal(id) { self.octave_pedal_rule } else { 0 }).map(|note| (note, row))
    }

    pub(crate) fn sync_arp_notes(&mut self) {
        if self.arp_suspending { return; }
        if self.arp_scheduler.is_none() { return; }
        let players: Vec<usize> = if self.arp_shared {
            self.arp_shared_owner.into_iter().collect()
        } else {
            match self.multiplayer.active_player {
                Some(player) => vec![player],
                None => vec![0, 1],
            }
        };
        for player in players {
            let scheduler = self.arp_scheduler.as_ref().expect("checked above");
            let id = if player == 0 { KeyboardId::Primary } else { KeyboardId::Secondary };
            let mode = if self.multiplayer.enabled && self.multiplayer.active_player != Some(player) {
                self.player_mode(player).expect("valid arpeggiator player")
            } else { self.bow_mode };
            let source = if self.multiplayer.enabled {
                ControlSource::ALL[player]
            } else {
                self.playing_source()
            };
            let surface = self.surface(source);
            let virtual_touch = if self.multiplayer.enabled { self.pfp.virtual_touches.contains(&id) }
                else { self.virtual_touch_active() };
            let touch = !mode.notes_require_touch() || virtual_touch
                || surface.active
                || (!self.multiplayer.enabled && self.pfp.other_surface.active);
            let velocity = if !mode.is_touch_gated() || virtual_touch {
                127
            } else if mode.is_speed_bow() {
                surface.onset_velocity
            } else {
                surface.y.sample.map_or(surface.onset_velocity, |(y, _)| (y.round() as u8).max(1))
            };
            let velocity = if virtual_touch { velocity } else {
                let fallback = if self.has_mapping_cards(mode, source) { 127 } else { velocity };
                surface.mapping.value(crate::surface_mapping::MappingTarget::Velocity).map_or(fallback, |value| value.max(1))
            };
            let controller = ControlSource::ALL[player];
            let gate_source = if self.has_mapping_cards(mode, controller) {
                crate::arpeggiator::GateSource::Fixed
            } else { self.arp_gate_sources[player] };
            let hold = mode == BowModeView::PadHold;
            let gate = match gate_source {
                crate::arpeggiator::GateSource::Fixed => None,
                crate::arpeggiator::GateSource::X | crate::arpeggiator::GateSource::XInverted =>
                    self.numpad_axis(controller, true, hold),
                crate::arpeggiator::GateSource::Y | crate::arpeggiator::GateSource::YInverted =>
                    self.numpad_axis(controller, false, hold),
            }.map(|value| match gate_source {
                crate::arpeggiator::GateSource::XInverted | crate::arpeggiator::GateSource::YInverted => 127 - value,
                _ => value,
            }).map_or(self.arp_config.gate, |value| ((u16::from(value) * 99 + 63) / 127 + 1) as u8);
            let gate = self.surface(controller).mapping.value(crate::surface_mapping::MappingTarget::Gate)
                .map_or(gate, |value| ((u16::from(value) * 99 + 63) / 127 + 1) as u8);
            let desired: Vec<_> = self.pfp.held.iter()
                .filter(|(keyboard, _)| {
                    if *keyboard == KeyboardId::NaK { return false; }
                    let keyboard_player = usize::from(*keyboard == KeyboardId::Secondary);
                    !self.drum_enabled[keyboard_player]
                        && if self.arp_shared { true } else { *keyboard == id && self.arp_enabled_players[player] }
                })
                .filter_map(|&(keyboard, key)| {
                    let (note, _) = self.pfp_note(keyboard, key)?;
                    let pitch = u8::try_from(note.pitch_value()).ok().filter(|pitch| *pitch < 128)?;
                    let key = if self.arp_shared && keyboard == KeyboardId::Secondary {
                        key | crate::arpeggiator::SHARED_SECONDARY_KEY
                    } else { key };
                    Some(crate::arpeggiator::HeldNote { key, pitch, velocity })
                }).collect();
            let previous = &self.arp_held[player];
            let result = (|| {
                for note in previous.iter().filter(|old| !desired.iter().any(|new| new.key == old.key)) {
                    scheduler.release(player, note.key)?;
                }
                for note in &desired {
                    match previous.iter().find(|old| old.key == note.key) {
                        None => scheduler.press(player, *note)?,
                        Some(old) if old != note => scheduler.update(player, *note)?,
                        Some(_) => {}
                    }
                }
                if self.arp_touch[player] != Some(touch) {
                    scheduler.touch(player, touch)?;
                }
                if self.arp_gate_values[player] != Some(gate) {
                    scheduler.gate(player, gate)?;
                }
                Ok::<(), String>(())
            })();
            if let Err(error) = result {
                if let Err(stop_error) = scheduler.stop() {
                    eprintln!("Could not stop arpeggiator: {stop_error}");
                }
                eprintln!("Could not update arpeggiator: {error}");
                self.pfp.error = Some(error);
                return;
            }
            self.arp_held[player] = desired;
            self.arp_touch[player] = Some(touch);
            self.arp_gate_values[player] = Some(gate);
        }
    }

    pub(crate) fn sync_pfp_notes(&mut self) {
        self.sync_drums();
        if self.arp_scheduler.is_some() {
            self.sync_arp_notes();
        }
        if self.bow_mode.notes_require_touch() && !self.pfp.surface.active
            && (self.multiplayer.active_player.is_some() || !self.pfp.other_surface.active)
            && !self.virtual_touch_active()
        {
            return;
        }
        let arp_drone = self.multiplayer.active_player.map_or(self.arp_scheduler.is_some(),
            |player| self.arpeggiates_keyboard(player));
        let mut desired = if arp_drone { Vec::new() } else { self.drone_notes.clone() };
        let mut routed: [Vec<MidiNotes>; 2] = std::array::from_fn(|player|
            self.routed_drones[player].iter().copied().filter(|note|
                !self.arpeggiates_keyboard(player) && self.drone_notes.contains(note)).collect());
        let mut strings: Vec<(KeyboardId, usize, u16, MidiNotes)> = Vec::new();
        let guitar = self.bow_mode.is_guitar();
        let row_monophony = guitar;
        for &(id, code) in &self.pfp.held {
            if self.active_keyboard().is_some_and(|keyboard| id != keyboard) { continue; }
            if id != KeyboardId::NaK && self.drum_enabled[usize::from(id == KeyboardId::Secondary)] { continue; }
            if id != KeyboardId::NaK && self.arpeggiates_keyboard(usize::from(id == KeyboardId::Secondary)) { continue; }
            if let Some((note, row)) = self.pfp_note(id, code) {
                if row_monophony {
                    if let Some(string) = strings.iter_mut().find(|(keyboard, index, _, _)| {
                        *keyboard == id && *index == row
                    }) {
                        *string = (id, row, code, note);
                    } else {
                        strings.push((id, row, code, note));
                    }
                } else {
                    if id != KeyboardId::NaK {
                        let notes = &mut routed[usize::from(id == KeyboardId::Secondary)];
                        if !notes.contains(&note) { notes.push(note); }
                    }
                    if !desired.contains(&note) {
                        desired.push(note);
                    }
                }
            }
        }
        for (id, _, _, note) in strings {
            if id != KeyboardId::NaK {
                let notes = &mut routed[usize::from(id == KeyboardId::Secondary)];
                if !notes.contains(&note) { notes.push(note); }
            }
            if !desired.contains(&note) {
                desired.push(note);
            }
        }
        if !(cfg!(target_os = "linux") && !self.multiplayer.enabled) { self.notes_on.retain(|note| {
            if desired.contains(note) { true } else {
                self.midi_port.note_off(note.pitch_value() as u8);
                false
            }
        }); }
        let surface = if self.multiplayer.active_player.is_some() { &self.pfp.surface }
            else { self.surface(self.playing_source()) };
        let velocity = if self.virtual_touch_active() {
            127
        } else if self.bow_mode.is_speed_bow() {
            surface.onset_velocity
        } else {
            surface.y.sample.map_or(surface.onset_velocity, |(y, _)| (y.round() as u8).max(1))
        };
        let velocity = if self.virtual_touch_active() { velocity } else {
            let source = if self.multiplayer.active_player.is_some() { self.pfp.source } else { self.playing_source() };
            let fallback = if self.has_mapping_cards(self.bow_mode, source) { 127 } else { velocity };
            surface.mapping.value(crate::surface_mapping::MappingTarget::Velocity).map_or(fallback, |value| value.max(1))
        };
        if cfg!(target_os = "linux") && !self.multiplayer.enabled {
            self.sync_routed_notes(routed, velocity);
            return;
        }
        for note in desired {
            if !self.notes_on.contains(&note) {
                if self.drone_notes.contains(&note) {
                    self.shared_midi.drone_note_on(note.pitch_value() as u8, velocity);
                } else {
                    self.midi_port.note_on(note.pitch_value() as u8, velocity);
                }
                self.notes_on.push(note);
            }
        }
    }

    /// `at` is the event's receive time on the same monotonic clock as `tick_pfp`.
    pub fn process_pfp_midi(&mut self, message: &[u8], at: Duration) {
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            self.with_player(1, |instrument| instrument.process_pfp_midi_inner(message, at));
            self.with_player(0, |instrument| instrument.update_surface_mapping());
            return;
        }
        self.process_pfp_midi_inner(message, at);
        if self.mapping_library_active && !self.multiplayer.enabled {
            let previous = self.selected_surface();
            self.select_surface(ControlSource::Touchpad);
            self.update_surface_mapping();
            self.select_surface(previous);
        }
    }

    fn process_pfp_midi_inner(&mut self, message: &[u8], at: Duration) {
        if message.is_empty() {
            return;
        }
        let input = &mut self.pfp.input;
        let len = message.len().min(3);
        let mut preview = [0; 3];
        preview[..len].copy_from_slice(&message[..len]);
        input.received_count = input.received_count.saturating_add(1);
        input.last_message = Some(preview);
        input.last_message_len = len;
        input.last_received_at = Some(at);
        let [mut status, mut data1, mut data2] = *message else { return };
        let config = self.pfp.input.config;
        if status & 0x0F != config.channel - 1
            || data1 > 127 || data2 > 127
        {
            return;
        }
        let input = &mut self.pfp.input;
        let previous_fingers = input.fingers;
        match status & 0xF0 {
            0x90 if data2 > 0 => {
                input.note = Some(data1);
                input.velocity = Some(data2);
            }
            0x80 | 0x90 if input.note == Some(data1) => {
                input.note = None;
                if !self.multiplayer.enabled {
                    input.distance = None;
                    input.area = None;
                }
            }
            0xB0 if data1 == config.x_cc => input.x = Some(data2),
            0xB0 if data1 == config.y_cc => input.y = Some(data2),
            0xB0 if Some(data1) == config.fingers_cc => {
                input.fingers = data2;
                if data2 != 2 { input.distance = None; }
                if data2 < 3 { input.area = None; }
            }
            0xB0 if Some(data1) == config.distance_cc && input.fingers == 2 => input.distance = Some(data2),
            0xB0 if Some(data1) == config.area_cc && input.fingers >= 3 => input.area = Some(data2),
            _ => {}
        }
        self.select_surface(ControlSource::Pmp);
        if self.multiplayer.enabled && self.multiplayer.active_player == Some(1) {
            if config.fingers_cc.is_none() && self.bow_mode.is_touch_gated() {
                let error = "PMP multiplayer: configure Fingers CC to enable touch";
                if self.pfp.error.as_deref() != Some(error) { eprintln!("{error}"); }
                self.pfp.error = Some(error.into());
            }
            if self.pfp.blocked_pmp_fingers && status & 0xF0 == 0xB0 && Some(data1) == config.fingers_cc {
                if data2 == 0 {
                    self.pfp.blocked_pmp_fingers = false;
                    self.pfp.surface.midi_position = [None; 2];
                }
                return;
            }
            if status & 0xF0 == 0xB0 && Some(data1) == config.fingers_cc {
                match (previous_fingers, data2) {
                    (0, 1..=127) => { status = 0x90; data1 = 0; data2 = 127; }
                    (1..=127, 0) => { status = 0x80; data1 = 0; }
                    _ => {}
                }
            } else if matches!(status & 0xF0, 0x80 | 0x90) {
                return;
            }
        } else if let Some(blocked) = self.pfp.blocked_pmp_note {
            match status & 0xF0 {
                0x90 if data2 > 0 && data1 == blocked => return,
                0x80 | 0x90 if data1 == blocked => {
                    self.pfp.blocked_pmp_note = None;
                    self.pfp.surface.midi_position = [None; 2];
                    return;
                }
                0x90 if data2 > 0 => self.pfp.blocked_pmp_note = None,
                _ => {}
            }
        }
        if !self.bow_mode.is_touch_gated() {
            if self.multiplayer.enabled || self.mapping_library_active {
                self.process_pmp_physical_only(status, data1, data2, config, at);
            }
            return;
        }
        self.update_pmp_multitouch();
        if self.check_pfp_onset_timeout(at) && status & 0xF0 != 0x90 {
            return;
        }
        match status & 0xF0 {
            0x90 if data2 > 0 => {
                if self.pfp.surface.touch_note == Some(data1) {
                    return;
                }
                let position = self.pfp.surface.midi_position.map(|sample| {
                    sample.filter(|(_, time)| at.saturating_sub(*time) <= ONSET_TIMEOUT)
                });
                if self.bow_mode == BowModeView::PadHold { self.lift_pfp_touch(false); }
                else { self.end_pfp_touch(); }
                self.pfp.error = None;
                self.pfp.surface.touch_note = Some(data1);
                self.pfp.surface.pending_since = Some(at);
                self.pfp.surface.midi_position = position;
                self.pfp.surface.started_at = Some(at);
                self.midi_port.set_control_touch(Some(at));
                self.process_surface_position(
                    position[0].map(|(x, _)| x), position[1].map(|(y, _)| y), at,
                );
            }
            0x80 | 0x90 if self.pfp.surface.touch_note == Some(data1) => self.lift_pfp_touch(false),
            0xB0 if data1 == config.x_cc || data1 == config.y_cc => {
                let x_axis = data1 == config.x_cc;
                let value = f64::from(data2) / 127.0;
                // Preserve PMP's musical-Y convention in the shared top-to-bottom surface.
                let value = if x_axis { value } else { 1.0 - value };
                self.pfp.surface.midi_position[if x_axis { 0 } else { 1 }] = Some((value, at));
                if self.pfp.surface.touch_note.is_some() {
                    self.process_surface_position(
                        x_axis.then_some(value), (!x_axis).then_some(value), at,
                    );
                }
            }
            _ => {}
        }
        self.update_pmp_multitouch();
    }

    fn process_pmp_physical_only(&mut self, status: u8, data1: u8, data2: u8, config: PfpConfig, at: Duration) {
        if status & 0xF0 != 0x90
            && self.pfp.surface.pending_since.is_some_and(|start| at.saturating_sub(start) > ONSET_TIMEOUT)
        {
            self.tick_pmp_physical_only(at);
            if matches!(status & 0xF0, 0x80 | 0x90) && (status & 0xF0 == 0x80 || data2 == 0) {
                if self.multiplayer.enabled { self.pfp.blocked_pmp_fingers = false; }
                else { self.pfp.blocked_pmp_note = None; }
            }
            return;
        }
        match status & 0xF0 {
            0x90 if data2 > 0 && self.pfp.surface.touch_note != Some(data1) => {
                if self.pfp.surface.touch_note.is_some() { self.release_pmp_physical_only(); }
                let position = self.pfp.surface.midi_position.map(|sample|
                    sample.filter(|(_, time)| at.saturating_sub(*time) <= ONSET_TIMEOUT));
                self.pfp.surface.touch_note = Some(data1);
                self.pfp.surface.started_at = Some(at);
                self.pfp.surface.pending_since = Some(at);
                self.midi_port.set_control_touch(Some(at));
                self.sample_physical_only(position[0].map(|(x, _)| x), position[1].map(|(y, _)| y), at);
            }
            0x80 | 0x90 if self.pfp.surface.touch_note == Some(data1) => self.release_pmp_physical_only(),
            0xB0 if data1 == config.x_cc || data1 == config.y_cc => {
                let x_axis = data1 == config.x_cc;
                let value = f64::from(data2) / 127.0;
                let value = if x_axis { value } else { 1.0 - value };
                self.pfp.surface.midi_position[usize::from(!x_axis)] = Some((value, at));
                if self.pfp.surface.touch_note.is_some() {
                    self.sample_physical_only(x_axis.then_some(value), (!x_axis).then_some(value), at);
                }
            }
            _ => {}
        }
        let surface = &mut self.pfp.surface;
        let input = &self.pfp.input;
        surface.multitouch_distance = if surface.active && input.fingers == 2 { input.distance } else { None };
        surface.multitouch_area = if surface.active && input.fingers >= 3 { input.area } else { None };
        surface.multitouch_values = [surface.multitouch_distance, surface.multitouch_area];
        self.update_surface_mapping();
    }

    fn sample_physical_only(&mut self, x: Option<f64>, y: Option<f64>, at: Duration) {
        let inversion = self.axis_inversion(self.pfp.source);
        let border = f64::from(self.pfp.touchpad_settings.border_deadzone_percent) / 100.0;
        let normalize = |value: f64| ((value - border) / (1.0 - 2.0 * border)).clamp(0.0, 1.0);
        let x = x.map(|value| normalize(if inversion.invert_x { 1.0 - value } else { value }));
        let y = y.map(|value| 1.0 - normalize(if inversion.invert_y { 1.0 - value } else { value }));
        let surface = &mut self.pfp.surface;
        if !surface.active {
            if let Some(y) = y {
                surface.onset_y = (y * 127.0).round() as u8;
                surface.onset_velocity = surface.onset_y.max(1);
                surface.active = true;
                surface.pending_since = None;
                surface.last_tick = Some(at);
            }
        }
        if let Some(x) = x { surface.x.update(x * 127.0, at); }
        if let Some(y) = y { surface.y.update(y * 127.0, at); }
        if surface.active && (surface.bow_seeded_at.is_none() || surface.bow_seeded_at == Some(at))
            && (surface.x.moved_at.is_some() || surface.y.moved_at.is_some())
        {
            surface.smoothed_pressure = (surface.x.speed.hypot(surface.y.speed)
                * self.pfp.touchpad_settings.sensitivity).min(127.0);
            surface.bow_seeded_at = Some(at);
            surface.last_tick = Some(at);
        }
    }

    fn release_pmp_physical_only(&mut self) {
        let surface = &mut self.pfp.surface;
        surface.active = false;
        surface.touch_note = None;
        surface.started_at = None;
        surface.pending_since = None;
        surface.midi_position = [None; 2];
        surface.x = Axis::default();
        surface.y = Axis::default();
        surface.smoothed_pressure = 0.0;
        surface.multitouch_values = [None; 2];
        surface.multitouch_distance = None;
        surface.multitouch_area = None;
        surface.bow_seeded_at = None;
        self.update_surface_mapping();
        self.midi_port.end_control_touch_hold();
    }

    fn update_pmp_multitouch(&mut self) {
        let input = &self.pfp.input;
        let active = self.pfp.surface.active;
        let distance = if active && input.fingers == 2 { input.distance } else { None };
        let area = if active && input.fingers >= 3 { input.area } else { None };
        self.pfp.surface.multitouch_values = [distance, area];
        self.pfp.surface.multitouch_distance = distance;
        self.pfp.surface.multitouch_area = area;
        self.update_surface_mapping();
    }

    fn check_pfp_onset_timeout(&mut self, at: Duration) -> bool {
        if self.pfp.surface.pending_since.is_some_and(|start| at.saturating_sub(start) > ONSET_TIMEOUT) {
            self.reset_surface();
            let error = "PMP: no fresh Y within 20 ms of touch onset; check the Y CC and channel";
            eprintln!("{error}");
            self.pfp.error = Some(error.into());
            return true;
        }
        false
    }

    pub fn tick_pfp(&mut self, at: Duration) {
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            for player in 0..2 {
                self.with_player(player, |instrument| {
                    if instrument.bow_mode.is_touch_gated() {
                        if player == 1 { instrument.check_pfp_onset_timeout(at); }
                        instrument.tick_surface(at);
                    } else if player == 1 {
                        instrument.tick_pmp_physical_only(at);
                    } else if instrument.mapping_library_active {
                        if instrument.pfp.surface.active { instrument.tick_physical_speed(at); }
                        instrument.update_surface_mapping();
                    }
                });
            }
            for player in 0..2 {
                self.with_player(player, |instrument| instrument.update_surface_mapping());
            }
            return;
        }
        if !self.bow_mode.is_touch_gated() {
            if self.mapping_library_active {
                self.select_surface(ControlSource::Pmp);
                self.tick_pmp_physical_only(at);
                self.select_surface(ControlSource::Touchpad);
                if self.pfp.surface.active { self.tick_physical_speed(at); }
                self.update_surface_mapping();
            }
            return;
        }
        for source in ControlSource::ALL {
            self.select_surface(source);
            if source == ControlSource::Pmp { self.check_pfp_onset_timeout(at); }
            self.tick_surface(at);
        }
        if self.mapping_library_active {
            for source in ControlSource::ALL {
                self.select_surface(source);
                self.update_surface_mapping();
            }
        }
    }

    fn tick_surface(&mut self, at: Duration) {
        self.flush_multitouch_controls(at);
        if !self.pfp.surface.active {
            self.update_surface_mapping();
            return;
        }
        self.tick_physical_speed(at);
        if self.bow_mode.is_speed_bow() {
            self.set_pfp_pressure(self.pfp.surface.smoothed_pressure.round().clamp(0.0, 127.0) as u8);
        }
        self.update_surface_mapping();
    }

    fn tick_pmp_physical_only(&mut self, at: Duration) {
        if self.pfp.surface.pending_since.is_some_and(|start| at.saturating_sub(start) > ONSET_TIMEOUT) {
            if self.multiplayer.enabled { self.pfp.blocked_pmp_fingers = true; }
            else { self.pfp.blocked_pmp_note = self.pfp.surface.touch_note; }
            self.release_pmp_physical_only();
            let error = "PMP: no fresh Y within 20 ms of touch onset; check the Y CC and channel";
            eprintln!("{error}");
            self.pfp.error = Some(error.into());
        }
        if self.pfp.surface.active { self.tick_physical_speed(at); }
        self.update_surface_mapping();
    }

    fn tick_physical_speed(&mut self, at: Duration) {
        let elapsed = self.pfp.surface.last_tick.map_or(0.0, |last| at.saturating_sub(last).as_secs_f64());
        self.pfp.surface.last_tick = Some(at);
        let sensitivity = self.pfp.touchpad_settings.sensitivity;
        let target = (self.pfp.surface.x.decayed_speed(at).hypot(self.pfp.surface.y.decayed_speed(at))
            * sensitivity).min(127.0);
        let smoothing_seconds = f64::from(self.pfp.touchpad_settings.smoothing_ms) / 1000.0;
        self.pfp.surface.smoothed_pressure += (target - self.pfp.surface.smoothed_pressure)
            * (1.0 - (-elapsed / smoothing_seconds).exp());
        let stopped = [&self.pfp.surface.x, &self.pfp.surface.y].iter().all(|axis| {
            axis.moved_at.is_none_or(|last| at.saturating_sub(last) >= STOP_TIMEOUT)
        });
        if stopped {
            self.pfp.surface.smoothed_pressure = 0.0;
        }
    }

    fn set_pfp_pressure(&mut self, pressure: u8) {
        if self.pfp.surface.pressure != pressure || self.pfp.surface.expression_reset
        {
            self.pfp.surface.pressure = pressure;
            self.pressure = if self.multiplayer.active_player.is_some() { pressure }
                else { pressure.max(self.pfp.other_surface.pressure) };
            self.midi_port.set_expression(pressure);
            self.pfp.surface.expression_reset = false;
        }
    }

    pub fn set_touchpad_sensitivity(&mut self, sensitivity: f64) -> Result<(), String> {
        self.configure_touchpad(TouchpadSettings { sensitivity, ..self.touchpad_settings() })
    }

    pub fn set_touchpad_smoothing(&mut self, milliseconds: u16) -> Result<(), String> {
        self.configure_touchpad(TouchpadSettings { smoothing_ms: milliseconds, ..self.touchpad_settings() })
    }

    pub fn set_touchpad_border_deadzone(&mut self, percent: u16) -> Result<(), String> {
        self.configure_touchpad(TouchpadSettings {
            border_deadzone_percent: percent, ..self.touchpad_settings()
        })
    }

    pub fn set_multitouch_guard(&mut self, milliseconds: u16) -> Result<(), String> {
        self.configure_touchpad(TouchpadSettings {
            multitouch_guard_ms: milliseconds, ..self.touchpad_settings()
        })
    }

    pub fn touchpad_settings(&self) -> TouchpadSettings {
        self.pfp.touchpad_settings
    }

    pub fn multitouch_enabled(&self) -> [bool; 2] {
        self.pfp.multitouch_enabled
    }

    pub fn set_multitouch_enabled(&mut self, player: usize, enabled: bool) -> Result<(), String> {
        if player >= 2 { return Err("Player must be 0 or 1".into()); }
        if self.pfp.multitouch_enabled[player] == enabled { return Ok(()); }
        self.pfp.multitouch_enabled[player] = enabled;
        if !enabled && (self.multiplayer.enabled || player == 0) {
            let source = if self.multiplayer.enabled { Self::player_source(player) } else { ControlSource::Touchpad };
            let previous = self.selected_surface();
            self.select_surface(source);
            self.midi_port.reset_multitouch_distance();
            self.midi_port.reset_multitouch_area();
            self.pfp.surface.multitouch_distance = None;
            self.pfp.surface.multitouch_area = None;
            self.pfp.surface.multitouch_candidate = None;
            self.pfp.surface.multitouch_values = [None; 2];
            self.select_surface(previous);
        }
        Ok(())
    }

    pub fn configure_touchpad(&mut self, settings: TouchpadSettings) -> Result<(), String> {
        settings.validate()?;
        if self.pfp.touchpad_settings.multitouch_guard_ms != settings.multitouch_guard_ms {
            for surface in [&mut self.pfp.surface, &mut self.pfp.other_surface] {
                surface.multitouch_candidate = None;
                surface.multitouch_values = [None; 2];
            }
        }
        if self.bow_mode.is_touch_gated()
            && self.pfp.touchpad_settings.border_deadzone_percent != settings.border_deadzone_percent
        {
            // Changing the coordinate scale must not be interpreted as bow motion.
            for surface in [&mut self.pfp.surface, &mut self.pfp.other_surface] {
                surface.x = Axis::default();
                surface.y = Axis::default();
                surface.bow_seeded_at = None;
                surface.smoothed_pressure = 0.0;
                surface.last_tick = None;
            }
        }
        self.pfp.touchpad_settings = settings;
        Ok(())
    }

    pub fn process_touchpad(&mut self, frame: TouchpadFrame) -> Result<(), String> {
        if self.multiplayer.enabled && self.multiplayer.active_player.is_none() {
            let result = self.with_player(0, |instrument| instrument.process_touchpad_inner(frame));
            self.with_player(1, |instrument| instrument.update_surface_mapping());
            return result;
        }
        let result = self.process_touchpad_inner(frame);
        if self.mapping_library_active && !self.multiplayer.enabled {
            let previous = self.selected_surface();
            self.select_surface(ControlSource::Pmp);
            self.update_surface_mapping();
            self.select_surface(previous);
        }
        result
    }

    fn process_touchpad_inner(&mut self, frame: TouchpadFrame) -> Result<(), String> {
        if !self.bow_mode.is_touch_gated() && !self.mapping_library_active {
            return Ok(());
        }
        self.select_surface(ControlSource::Touchpad);
        let valid = |(x, y): (f64, f64)| x.is_finite() && y.is_finite()
            && (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y);
        if frame.position.is_some_and(|point| !valid(point))
            || frame.contacts.iter().any(|point| !valid(*point))
            || (!frame.contact_ids.is_empty() && frame.contact_ids.len() != frame.contacts.len())
            || frame.contact_ids.iter().enumerate().any(|(i, id)| frame.contact_ids[..i].contains(id))
        {
            self.reset_surface();
            return Err("Touchpad supplied invalid coordinates".into());
        }
        if self.pfp.blocked_touchpad {
            if frame.position.is_none() && frame.contacts.is_empty() { self.pfp.blocked_touchpad = false; }
            return Ok(());
        }
        let enabled = self.pfp.multitouch_enabled[0];
        if enabled && frame.contacts.len() < 2 {
            self.commit_pending_distance();
        }
        let previous_ids = std::mem::replace(&mut self.pfp.touchpad_contacts, frame.contact_ids.clone());
        let new_contacts: Vec<_> = frame.contact_ids.iter().zip(&frame.contacts)
            .filter(|(id, _)| !previous_ids.contains(id)).map(|(_, point)| *point).collect();
        let was_active = self.pfp.surface.active;
        if enabled {
            if let Some(position) = frame.position {
                if self.pfp.musical_contact.is_none_or(|id| {
                    frame.contact_ids.iter().position(|other| *other == id)
                        .is_none_or(|index| frame.contacts[index] != position)
                }) {
                    self.pfp.musical_contact = frame.contacts.iter().position(|point| *point == position)
                        .and_then(|index| frame.contact_ids.get(index).copied());
                }
            }
        }
        let position = if !enabled && !frame.contact_ids.is_empty() {
            if self.pfp.musical_contact.is_none_or(|id| !frame.contact_ids.contains(&id)) {
                self.pfp.musical_contact = frame.contact_ids.first().copied();
            }
            self.pfp.musical_contact.and_then(|id| frame.contact_ids.iter().position(|other| *other == id))
                .map(|index| frame.contacts[index])
        } else {
            if frame.contact_ids.is_empty() { self.pfp.musical_contact = None; }
            frame.position
        };
        let Some((x, y)) = position else {
            let had_contact = self.pfp.surface.started_at.is_some();
            if self.pfp.surface.active {
                self.lift_pfp_touch(!frame.contacts.is_empty());
            }
            if enabled { self.update_multitouch_controls(&frame.contacts, frame.at); }
            if frame.contacts.is_empty() {
                if had_contact && enabled {
                    let mapping = self.source_output_mapping(self.bow_mode, ControlSource::Touchpad);
                    if mapping.distance_release.send_default {
                        self.midi_port.release_multitouch_distance(mapping.distance_release.default_value);
                        self.pfp.surface.multitouch_distance = Some(mapping.distance_release.default_value);
                    }
                    if mapping.area_release.send_default {
                        self.midi_port.release_multitouch_area(mapping.area_release.default_value);
                        self.pfp.surface.multitouch_area = Some(mapping.area_release.default_value);
                    }
                }
                self.pfp.surface.started_at = None;
                self.midi_port.end_control_touch_hold();
            }
            return Ok(());
        };
        if !self.pfp.surface.active {
            self.lift_pfp_touch(false);
            self.pfp.surface.started_at = Some(frame.at);
            self.midi_port.set_control_touch(Some(frame.at));
        }
        if self.bow_mode == BowModeView::PadHold {
            self.pfp.surface.held_position = Some((x, y));
        }
        self.process_surface_position(Some(x), Some(y), frame.at);
        if enabled {
            self.update_multitouch_controls(&frame.contacts, frame.at);
        } else if self.bow_mode.notes_require_touch() {
            for (_, y) in new_contacts.into_iter().skip(usize::from(!was_active)) {
                let y = if self.axis_inversion(ControlSource::Touchpad).invert_y { 1.0 - y } else { y };
                let border = f64::from(self.pfp.touchpad_settings.border_deadzone_percent) / 100.0;
                let normalized = ((y - border) / (1.0 - 2.0 * border)).clamp(0.0, 1.0);
                let velocity = ((1.0 - normalized) * 127.0).round().max(1.0) as u8;
                self.retrigger_touch_notes(velocity);
            }
        }
        Ok(())
    }

    fn retrigger_touch_notes(&mut self, velocity: u8) {
        if cfg!(target_os = "linux") && !self.multiplayer.enabled {
            let previous = self.selected_surface();
            for player in 0..2 {
                self.select_surface(Self::player_source(player));
                for note in self.routed_notes[player].clone() {
                    if !self.routed_drones[player].contains(&note) {
                        self.midi_port.retrigger_note(note.pitch_value() as u8, velocity);
                    }
                }
            }
            self.select_surface(previous);
        } else {
            for note in self.notes_on.clone() {
                if !self.drone_notes.contains(&note) {
                    self.midi_port.retrigger_note(note.pitch_value() as u8, velocity);
                }
            }
        }
    }

    fn update_multitouch_controls(&mut self, contacts: &[(f64, f64)], at: Duration) {
        let distance = crate::input::multitouch_pair(contacts).map(|[(x1, y1), (x2, y2)]| {
            ((x2 - x1).hypot(y2 - y1).min(1.0) * 127.0).round() as u8
        });
        let area = (contacts.len() >= 3).then(|| {
            let hull = crate::input::multitouch_hull(contacts);
            (crate::input::multitouch_area(&hull).min(1.0) * 127.0).round() as u8
        });
        let kind = if area.is_some() { 3 } else if distance.is_some() { 2 } else { 0 };
        if self.pfp.surface.multitouch_candidate.is_none_or(|(previous, _)| previous != kind) {
            self.pfp.surface.distance_from_area = kind == 2
                && self.pfp.surface.multitouch_candidate.is_some_and(|(previous, _)| previous == 3);
            self.pfp.surface.multitouch_candidate = Some((kind, at));
        }
        self.pfp.surface.multitouch_values = [distance, area];
        self.flush_multitouch_controls(at);
        self.update_surface_mapping();
    }

    fn commit_pending_distance(&mut self) {
        if self.pfp.surface.distance_from_area
            || !self.pfp.surface.multitouch_candidate.is_some_and(|(kind, _)| kind == 2)
        {
            return;
        }
        if let Some(value) = self.pfp.surface.multitouch_values[0] {
            if self.pfp.surface.multitouch_distance != Some(value) || !self.pfp.surface.multitouch_emitted[0] {
                self.midi_port.set_multitouch_distance(value);
                self.pfp.surface.multitouch_distance = Some(value);
                self.pfp.surface.multitouch_emitted[0] = true;
            }
        }
    }

    fn flush_multitouch_controls(&mut self, at: Duration) {
        let Some((kind, since)) = self.pfp.surface.multitouch_candidate else { return };
        if kind != 0 && at.saturating_sub(since)
            < Duration::from_millis(u64::from(self.pfp.touchpad_settings.multitouch_guard_ms))
        {
            return;
        }
        let [distance, area] = self.pfp.surface.multitouch_values;
        if let Some(value) = distance {
            if distance != self.pfp.surface.multitouch_distance || !self.pfp.surface.multitouch_emitted[0] {
                self.midi_port.set_multitouch_distance(value);
                self.pfp.surface.multitouch_distance = Some(value);
                self.pfp.surface.multitouch_emitted[0] = true;
            }
        }
        if let Some(value) = area {
            if area != self.pfp.surface.multitouch_area || !self.pfp.surface.multitouch_emitted[1] {
                self.midi_port.set_multitouch_area(value);
                self.pfp.surface.multitouch_area = Some(value);
                self.pfp.surface.multitouch_emitted[1] = true;
            }
        }
    }

    pub fn multitouch_distance(&self) -> Option<u8> {
        self.touchpad_surface().multitouch_distance
    }

    pub fn multitouch_area(&self) -> Option<u8> {
        self.touchpad_surface().multitouch_area
    }

    fn process_surface_position(&mut self, x: Option<f64>, y: Option<f64>, at: Duration) {
        if !self.bow_mode.is_touch_gated() {
            self.sample_physical_only(x, y, at);
            if self.pfp.surface.active {
                self.update_numpad_axes(self.mapping_input_source(self.pfp.source));
                self.update_surface_mapping();
            }
            return;
        }
        let inversion = self.axis_inversion(self.pfp.source);
        let x = x.map(|value| if inversion.invert_x { 1.0 - value } else { value });
        let y = y.map(|value| if inversion.invert_y { 1.0 - value } else { value });
        let border = f64::from(self.pfp.touchpad_settings.border_deadzone_percent) / 100.0;
        let normalize = |position: f64| ((position - border) / (1.0 - 2.0 * border)).clamp(0.0, 1.0);
        let x = x.map(normalize);
        let y = y.map(|position| 1.0 - normalize(position));
        if !self.pfp.surface.active {
            if let Some(y) = y {
                self.pfp.surface.onset_y = (y * 127.0).round() as u8;
                self.pfp.surface.onset_velocity = (y * 127.0).round().max(1.0) as u8;
                self.pfp.surface.active = true;
                self.pfp.surface.pending_since = None;
                self.pfp.surface.last_tick = Some(at);
            }
        }
        let bow = self.bow_mode.is_speed_bow();
        if bow && self.pfp.surface.active && self.pfp.surface.expression_reset {
            self.set_pfp_pressure(0);
        }
        let value = |position: f64| position * 127.0;
        if let Some(x) = x {
            self.pfp.surface.x.update(value(x), at);
        }
        if let Some(y) = y {
            self.pfp.surface.y.update(value(y), at);
        }
        if !self.pfp.surface.active {
            return;
        }
        self.update_numpad_axes(self.mapping_input_source(self.pfp.source));
        if (self.pfp.surface.bow_seeded_at.is_none()
            || self.pfp.surface.bow_seeded_at == Some(at))
            && (self.pfp.surface.x.moved_at.is_some() || self.pfp.surface.y.moved_at.is_some())
        {
            // MIDI can deliver the two axes separately at the same frame timestamp.
            let pressure = (self.pfp.surface.x.speed.hypot(self.pfp.surface.y.speed)
                * self.pfp.touchpad_settings.sensitivity).min(127.0);
            self.pfp.surface.smoothed_pressure = pressure;
            self.pfp.surface.bow_seeded_at = Some(at);
            self.pfp.surface.last_tick = Some(at);
            if bow { self.set_pfp_pressure(pressure.round() as u8); }
        }
        if !bow {
            if let Some(y) = y {
                self.set_pfp_pressure(value(y).round() as u8);
            }
            self.update_pfp_modulation();
        }
        self.update_surface_mapping();
        self.sync_pfp_notes();
    }

    fn update_surface_mapping(&mut self) {
        use crate::surface_mapping::MappingSource;
        if !self.has_mapping_cards(self.bow_mode, self.pfp.source) { return; }
        let mut cards = self.mapping_cards(self.bow_mode, self.pfp.source);
        if self.mapping_library_active && !self.pfp.vibrato {
            for card in &mut cards {
                if matches!(card.source, MappingSource::TouchpadX | MappingSource::PmpX)
                    && matches!(card.target, crate::surface_mapping::MappingTarget::Midi(_))
                {
                    card.enabled = false;
                }
            }
        }
        let physical_samples = |surface: &SurfaceState| {
            let active = surface.active;
            [
                surface.x.sample.filter(|_| active).map(|(value, _)| value.round() as u8),
                surface.y.sample.filter(|_| active).map(|(value, _)| value.round() as u8),
                active.then_some(surface.onset_y),
                active.then_some(surface.smoothed_pressure.round().clamp(0.0, 127.0) as u8),
                surface.multitouch_values[0].and(surface.multitouch_distance),
                surface.multitouch_values[1].and(surface.multitouch_area),
            ]
        };
        let (touchpad, pmp) = if self.pfp.source == ControlSource::Touchpad {
            (&self.pfp.surface, &self.pfp.other_surface)
        } else {
            (&self.pfp.other_surface, &self.pfp.surface)
        };
        let swapped = self.surface_sources_swapped_active();
        let (touchpad, pmp) = if swapped { (pmp, touchpad) } else { (touchpad, pmp) };
        let touchpad = if self.multiplayer.active_player == Some(1) { pmp } else { touchpad };
        let touchpad_samples = physical_samples(touchpad);
        let pmp_samples = physical_samples(pmp);
        let surface = &mut self.pfp.surface;
        let active = surface.active;
        let x = surface.x.sample.filter(|_| active).map(|(value, _)| value.round() as u8);
        let y = surface.y.sample.filter(|_| active).map(|(value, _)| value.round() as u8);
        let speed = active.then_some(surface.smoothed_pressure.round().clamp(0.0, 127.0) as u8);
        let distance = surface.multitouch_values[0].and(surface.multitouch_distance);
        let area = surface.multitouch_values[1].and(surface.multitouch_area);
        let modulation = (active && self.pfp.vibrato && !self.bow_mode.is_speed_bow()).then_some(surface.modulation);
        let mut samples = [None; MappingSource::ALL.len()];
        samples[..8].copy_from_slice(&[x, y, active.then_some(surface.onset_y), speed,
            active.then_some(surface.pressure), modulation, distance, area]);
        samples[8..14].copy_from_slice(&touchpad_samples);
        samples[14..20].copy_from_slice(&pmp_samples);
        if self.pfp.hold_mapping_multitouch {
            surface.mapping.update_with_hold(&cards, samples, true);
        } else {
            surface.mapping.update(&cards, samples);
        }
        if self.mapping_library_active {
            use crate::midi::OutputDestination;
            use crate::surface_mapping::MappingTarget;
            let pressure = surface.mapping.resolved.iter().find_map(|&(target, value, active, _)| {
                (active && matches!(target, MappingTarget::Midi(OutputDestination::ChannelPressure | OutputDestination::Cc(11))))
                    .then_some(value)
            }).unwrap_or(0);
            surface.pressure = pressure;
            self.pressure = if self.multiplayer.active_player.is_some() { pressure }
                else { pressure.max(self.pfp.other_surface.pressure) };
        }
        let controls: Vec<_> = surface.mapping.resolved.iter().filter_map(|&(target, value, active, index)| {
            if let crate::surface_mapping::MappingTarget::Midi(destination) = target {
                let card = &cards[index];
                Some(crate::midi::SurfaceControl { destination, value, active,
                    source: card.source.physical_source(self.pfp.source, self.multiplayer.active_player == Some(1), swapped),
                    reset_default: (card.source.is_multitouch() && card.release.send_default
                        && destination != crate::midi::OutputDestination::PitchBend)
                        .then_some(card.release.default_value) })
            } else { None }
        }).collect();
        self.midi_port.set_surface_controls(&controls);
        self.sync_arp_notes();
    }

    fn update_pfp_modulation(&mut self) {
        if !self.bow_mode.is_touch_gated() {
            return;
        }
        let active = self.pfp.vibrato && !self.bow_mode.is_speed_bow()
            && (self.pfp.surface.touch_note.is_some() || self.pfp.surface.active);
        if !active {
            if !self.pfp.surface.modulation_reset {
                self.midi_port.reset_modulation();
            }
            self.pfp.surface.modulation = 0;
            self.pfp.surface.modulation_reset = true;
            return;
        }
        let Some((x, _)) = self.pfp.surface.x.sample else { return };
        let value = x.round() as u8;
        if self.pfp.surface.modulation != value || self.pfp.surface.modulation_reset
        {
            self.midi_port.set_modulation(value);
            self.pfp.surface.modulation = value;
            self.pfp.surface.modulation_reset = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi::MidiPort;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Output {
        Note(u8, u8),
        Pressure(u8),
        Modulation(u8),
        Expression(u8),
    }

    #[derive(Debug, PartialEq, Eq)]
    enum MultitouchOutput {
        Distance(u8),
        Area(u8),
        ResetDistance,
        ResetArea,
    }

    #[derive(Clone, Default)]
    struct RecordingMidi(Arc<Mutex<Vec<Output>>>, Arc<Mutex<Vec<MultitouchOutput>>>);

    impl RecordingMidi {
        fn take(&self) -> Vec<Output> {
            std::mem::take(&mut *self.0.lock().unwrap())
        }

        fn notes(&self) -> Vec<(u8, u8)> {
            self.take().into_iter().filter_map(|event| match event {
                Output::Note(note, velocity) => Some((note, velocity)),
                _ => None,
            }).collect()
        }
        fn multitouch(&self) -> Vec<MultitouchOutput> {
            std::mem::take(&mut *self.1.lock().unwrap())
        }
    }

    impl MidiPort for RecordingMidi {
        fn set_multiplayer_outputs(&mut self, _: bool) -> Result<(), String> { Ok(()) }
        fn set_output_channel(&mut self, _: u8) -> Result<(), String> { Ok(()) }
        fn set_multitouch_distance(&mut self, value: u8) {
            self.1.lock().unwrap().push(MultitouchOutput::Distance(value));
        }
        fn reset_multitouch_distance(&mut self) {
            self.1.lock().unwrap().push(MultitouchOutput::ResetDistance);
        }
        fn set_multitouch_area(&mut self, value: u8) {
            self.1.lock().unwrap().push(MultitouchOutput::Area(value));
        }
        fn reset_multitouch_area(&mut self) {
            self.1.lock().unwrap().push(MultitouchOutput::ResetArea);
        }
        fn note_on(&mut self, note: u8, velocity: u8) {
            self.0.lock().unwrap().push(Output::Note(note, velocity));
        }
        fn note_off(&mut self, note: u8) {
            self.0.lock().unwrap().push(Output::Note(note, 0));
        }
        fn set_pressure(&mut self, value: u8) {
            self.0.lock().unwrap().push(Output::Pressure(value));
        }
        fn set_modulation(&mut self, value: u8) {
            self.0.lock().unwrap().push(Output::Modulation(value));
        }
        fn set_pitch_bend(&mut self, _: i16) {}
        fn set_pitch_no_bend(&mut self) {}
        fn send_message(&mut self, _: u8, _: u8, _: u8) {}
        fn set_expression(&mut self, value: u8) {
            self.0.lock().unwrap().push(Output::Expression(value));
        }
        fn get_interfaces(&self) -> Vec<String> { Vec::new() }
        fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
        fn get_current_device_name(&self) -> Option<String> { None }
        fn set_output_device(&mut self, _: usize) -> bool { false }
    }

    fn setup(mode: BowModeView) -> (Instrument, RecordingMidi) {
        let midi = RecordingMidi::default();
        let mut instrument = Instrument::new(Box::new(midi.clone()));
        instrument.set_primary_device("primary".into());
        instrument.set_secondary_device("secondary".into());
        instrument.set_bow_mode(mode);
        midi.take();
        midi.multitouch();
        (instrument, midi)
    }

    fn key(instrument: &mut Instrument, code: u16, state: KeyPressState) {
        instrument.process_key_event("primary", code, state);
    }

    #[test]
    fn quantizer_cancels_short_live_notes_in_each_play_mode() {
        use crate::arpeggiator::{ArpeggiatorConfig, ClockSource};
        use crate::jack_clock::JackPosition;
        use crate::quantizer::QuantizerConfig;
        use std::time::{Duration, Instant};

        for mode in BowModeView::ALL {
            let (mut instrument, out) = setup(mode);
            instrument.configure_arpeggiator(ArpeggiatorConfig {
                clock: ClockSource::Jack, ..Default::default()
            }).unwrap();
            instrument.configure_quantizer(QuantizerConfig {
                enabled: true, subdivision: 4, quantize_release: true,
            }).unwrap();
            let position = JackPosition {
                rolling: true, frame: 0, frame_rate: 48_000, bbt_offset: 0,
                beat: 1, tick: 1.0, bar_start_tick: 0.0, beats_per_bar: 4.0,
                beat_type: 4.0, ticks_per_beat: 960.0, beats_per_minute: 20.0,
            };
            instrument.arpeggiator_clock_input().jack(position, Instant::now()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(1);
            while instrument.quantizer_status().as_deref() != Some("Active") {
                assert!(Instant::now() < deadline, "{mode}: clock did not start");
                std::thread::yield_now();
            }
            key(&mut instrument, 0x5A, KeyPressState::Down);
            if mode.notes_require_touch() { key(&mut instrument, 0x08, KeyPressState::Down); }
            if mode.notes_require_touch() { key(&mut instrument, 0x08, KeyPressState::Up); }
            key(&mut instrument, 0x5A, KeyPressState::Up);
            instrument.shared_midi.quantizer_suspend(true).unwrap();
            assert!(out.notes().is_empty(), "{mode}: short tap must be cancelled");
        }
    }

    #[test]
    fn octave_pedal_reconciles_held_notes_and_shared_keys_without_repeated_transposition() {
        let (mut instrument, out) = setup(BowModeView::Off);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Down);
        assert_eq!(out.notes(), if cfg!(target_os = "linux") { vec![(60, 127), (60, 127)] } else { vec![(60, 127)] });
        key(&mut instrument, 0x20, KeyPressState::Down);
        key(&mut instrument, 0x20, KeyPressState::Down);
        assert_eq!(out.notes(), if cfg!(target_os = "linux") {
            vec![(60, 0), (48, 127), (60, 0), (48, 127)]
        } else { vec![(60, 0), (48, 127)] });
        key(&mut instrument, 0x58, KeyPressState::Down);
        assert_eq!(out.notes(), [(49, 127)]);
        instrument.process_key_event("secondary", 0x20, KeyPressState::Down);
        key(&mut instrument, 0x20, KeyPressState::Up);
        assert!(out.notes().is_empty());
        instrument.process_key_event("secondary", 0x20, KeyPressState::Up);
        assert_eq!(out.notes(), if cfg!(target_os = "linux") {
            vec![(48, 0), (49, 0), (60, 127), (61, 127), (48, 0), (60, 127)]
        } else { vec![(48, 0), (49, 0), (60, 127), (61, 127)] });
        key(&mut instrument, 0x5A, KeyPressState::Up);
        assert_eq!(out.notes(), if cfg!(target_os = "linux") { vec![(60, 0)] } else { vec![] });
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Up);
        key(&mut instrument, 0x58, KeyPressState::Up);
        assert_eq!(out.notes(), [(60, 0), (61, 0)]);
        assert!(instrument.notes_on.is_empty());
    }

    #[test]
    fn play_mode_shortcut_requires_right_control_and_ignores_repeat() {
        let (mut instrument, _) = setup(BowModeView::Off);
        key(&mut instrument, 0xDC, KeyPressState::Down);
        key(&mut instrument, 0xDC, KeyPressState::Up);
        assert_eq!(instrument.bow_mode, BowModeView::Off);
        key(&mut instrument, 0xA3, KeyPressState::Down);
        key(&mut instrument, 0xDC, KeyPressState::Down);
        key(&mut instrument, 0xDC, KeyPressState::Down);
        assert_eq!(instrument.bow_mode, BowModeView::Bow);
    }

    #[test]
    fn selector_legends_track_each_keyboard_and_hide_while_console_is_open() {
        let (mut instrument, _) = setup(BowModeView::Off);
        instrument.process_key_event("secondary", 0xA3, KeyPressState::Down);
        let view = instrument.view_model();
        assert!(!view.primary_keyboard.selector_active);
        assert!(view.secondary_keyboard.selector_active);
        instrument.set_console_active(true);
        assert!(!instrument.view_model().secondary_keyboard.selector_active);
        instrument.set_console_active(false);
        assert!(instrument.view_model().secondary_keyboard.selector_active);
        instrument.process_key_event("secondary", 0xA3, KeyPressState::Up);
        assert!(!instrument.view_model().secondary_keyboard.selector_active);
    }

    #[test]
    fn selector_sets_effective_key_as_tonic_preserving_scale_mode() {
        use crate::music::{AbsNotes, ScaleCodes};
        let (mut instrument, out) = setup(BowModeView::Off);
        instrument.primary_keyboard.transp = 3;
        instrument.secondary_keyboard.transp = 7;
        instrument.secondary_keyboard.octave = -1;
        instrument.set_scale_selection(Some(AbsNotes::D), ScaleCodes::Dorian);
        for (device, expected) in [("primary", AbsNotes::SD), ("secondary", AbsNotes::G)] {
            instrument.process_key_event(device, 0xA3, KeyPressState::Down);
            let view = instrument.view_model();
            let keyboard = if device == "primary" { &view.primary_keyboard } else { &view.secondary_keyboard };
            assert_eq!(keyboard.rows[0][0].effective_note.unwrap().to_abs_note(), expected);
            instrument.process_key_event(device, 0x5A, KeyPressState::Down);
            assert_eq!(instrument.scale_selection(), (Some(expected), ScaleCodes::Dorian));
            instrument.process_key_event(device, 0x5A, KeyPressState::Up);
            instrument.process_key_event(device, 0xA3, KeyPressState::Up);
        }
        assert!(out.notes().is_empty());
        instrument.set_scale_selection(None, ScaleCodes::Phrygian);
        instrument.process_key_event("primary", 0xA3, KeyPressState::Down);
        instrument.process_key_event("primary", 0x5A, KeyPressState::Down);
        assert_eq!(instrument.scale_selection(), (Some(AbsNotes::SD), ScaleCodes::Phrygian));
    }

    #[test]
    fn selector_m_and_b_select_their_sounding_notes_with_transpose() {
        use crate::music::{AbsNotes, ScaleCodes};
        for (h, v, code, pitch, root) in [
            (1, 3, 0x4D, 67, AbsNotes::G),
            (1, 3, 0x42, 65, AbsNotes::F),
            (2, 5, 0x4D, 73, AbsNotes::SC),
        ] {
            let (mut instrument, out) = setup(BowModeView::Off);
            instrument.set_layout(h, v, [0; 5]).unwrap();
            instrument.primary_keyboard.transp = 1;
            instrument.set_scale_selection(Some(AbsNotes::D), ScaleCodes::Maj);
            key(&mut instrument, code, KeyPressState::Down);
            assert_eq!(out.notes(), [(pitch, 127)]);
            key(&mut instrument, code, KeyPressState::Up);
            out.notes();
            key(&mut instrument, 0xA3, KeyPressState::Down);
            key(&mut instrument, code, KeyPressState::Down);
            assert_eq!(instrument.scale_selection(), (Some(root), ScaleCodes::Maj));
            assert!(!instrument.console_editing());
            assert!(out.notes().is_empty());
        }
    }

    #[test]
    fn selector_respects_player_pedal_and_rejects_unplayable_pitch() {
        use crate::music::{AbsNotes, ScaleCodes};
        let (mut instrument, _) = setup(BowModeView::Off);
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.octave_pedal_rule = 1;
        instrument.process_key_event("secondary", 0x20, KeyPressState::Down);
        instrument.process_key_event("secondary", 0xA3, KeyPressState::Down);
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Down);
        assert_eq!(instrument.scale_selection(), (Some(AbsNotes::SC), ScaleCodes::Maj));
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Up);
        instrument.process_key_event("secondary", 0x20, KeyPressState::Up);
        instrument.secondary_keyboard.octave = 20;
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Down);
        assert_eq!(instrument.scale_selection(), (Some(AbsNotes::SC), ScaleCodes::Maj));
        assert!(instrument.console_view().message.unwrap().contains("no playable note"));
    }

    #[test]
    fn degree_labels_cycle_in_menu_and_follow_effective_pitches_and_tonic() {
        use crate::console::ConsoleKey;
        use crate::music::{AbsNotes, ScaleCodes};
        use crate::view_model::KeyLabels;
        let (mut instrument, _) = setup(BowModeView::Off);
        assert_eq!(instrument.view_model().primary_keyboard.rows[0][0].scale_degree, None);
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(8));
        instrument.console_input(ConsoleKey::Digit(1));
        assert_eq!(instrument.view_model().keyboard_display.labels, KeyLabels::Notes);
        instrument.console_input(ConsoleKey::Right);
        assert_eq!(instrument.view_model().keyboard_display.labels, KeyLabels::Degrees);
        assert_eq!(instrument.view_model().console.preview.entries, ["Physical keys", "Note names", "Scale degrees"]);
        instrument.console_input(ConsoleKey::Minus);
        assert_eq!(instrument.view_model().keyboard_display.labels, KeyLabels::Notes);
        instrument.set_scale_selection(Some(AbsNotes::C), ScaleCodes::Dorian);
        instrument.primary_keyboard.transp = 3;
        instrument.secondary_keyboard.transp = 6;
        let view = instrument.view_model();
        assert_eq!(view.primary_keyboard.rows[0][0].scale_degree, Some("♭3"));
        assert_eq!(view.secondary_keyboard.rows[0][0].scale_degree, Some("♯4"));
        instrument.primary_keyboard.octave = -2;
        assert_eq!(instrument.view_model().primary_keyboard.rows[0][0].scale_degree, Some("♭3"));
        instrument.set_scale_selection(Some(AbsNotes::D), ScaleCodes::Maj);
        assert_eq!(instrument.view_model().primary_keyboard.rows[0][0].scale_degree, Some("♭2"));
        instrument.primary_keyboard.octave = 20;
        assert_eq!(instrument.view_model().primary_keyboard.rows[0][0].scale_degree, None);
    }

    #[test]
    fn octave_pedal_does_not_leave_notes_on_at_pitch_limits_or_disturb_drones() {
        let (mut instrument, out) = setup(BowModeView::Off);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        key(&mut instrument, 0xA2, KeyPressState::Down);
        key(&mut instrument, 0xA2, KeyPressState::Up);
        key(&mut instrument, 0x5A, KeyPressState::Up);
        out.take();
        instrument.primary_keyboard.octave = -4;
        key(&mut instrument, 0x5A, KeyPressState::Down);
        assert_eq!(out.notes(), [(12, 127)]);
        key(&mut instrument, 0x20, KeyPressState::Down);
        assert_eq!(out.notes(), [(12, 0)]);
        key(&mut instrument, 0x20, KeyPressState::Up);
        assert_eq!(out.notes(), [(12, 127)]);
        instrument.primary_keyboard.octave = -5;
        key(&mut instrument, 0x5A, KeyPressState::Up);
        assert_eq!(out.notes(), [(12, 0)]);
        assert_eq!(instrument.drone_notes, vec![MidiNotes::from_pitch_value(60).unwrap()]);
    }

    #[test]
    fn drone_latches_replaces_and_clears_only_on_ctrl_release() {
        let (mut instrument, out) = setup(BowModeView::Off);
        for code in [0x5A, 0x58] {
            key(&mut instrument, code, KeyPressState::Down);
        }
        assert_eq!(out.notes(), [(60, 127), (61, 127)]);
        key(&mut instrument, 0xA2, KeyPressState::Down);
        assert!(instrument.drone_notes.is_empty());
        key(&mut instrument, 0xA2, KeyPressState::Up);
        assert_eq!(instrument.drone_notes.iter().map(|note| note.pitch_value()).collect::<Vec<_>>(), [60, 61]);
        for code in [0x5A, 0x58] {
            key(&mut instrument, code, KeyPressState::Up);
        }
        assert!(out.notes().is_empty());

        key(&mut instrument, 0x43, KeyPressState::Down);
        assert_eq!(out.notes(), [(62, 127)]);
        key(&mut instrument, 0xA2, KeyPressState::Down);
        key(&mut instrument, 0xA2, KeyPressState::Up);
        assert_eq!(out.notes(), [(60, 0), (61, 0)]);
        assert_eq!(instrument.drone_notes, vec![MidiNotes::from_pitch_value(62).unwrap()]);
        key(&mut instrument, 0x43, KeyPressState::Up);
        assert!(out.notes().is_empty());

        key(&mut instrument, 0xA2, KeyPressState::Down);
        key(&mut instrument, 0xA2, KeyPressState::Up);
        assert_eq!(out.notes(), [(62, 0)]);
        assert!(instrument.drone_notes.is_empty() && instrument.notes_on.is_empty());
        key(&mut instrument, 0x43, KeyPressState::Down);
        key(&mut instrument, 0xA2, KeyPressState::Up);
        assert!(instrument.drone_notes.is_empty(), "An orphan Ctrl release must not latch notes");
        key(&mut instrument, 0x43, KeyPressState::Up);
        assert_eq!(out.notes(), [(62, 127), (62, 0)], "Clearing a drone must allow the same pitch to play again");
    }

    #[test]
    fn drone_markers_follow_exact_effective_pitches_not_pitch_classes() {
        let (mut instrument, _) = setup(BowModeView::Off);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        key(&mut instrument, 0xA2, KeyPressState::Down);
        key(&mut instrument, 0xA2, KeyPressState::Up);
        key(&mut instrument, 0x5A, KeyPressState::Up);
        let marked = |keyboard: &crate::view_model::KeyboardView, code| {
            keyboard.rows.iter().flatten().find(|key| key.key_code == code).unwrap().is_drone
        };
        let view = instrument.view_model();
        assert!(marked(&view.primary_keyboard, 0x5A));
        assert!(!marked(&view.primary_keyboard, 0x70), "F1 is C in a different octave");
        assert!(marked(&view.secondary_keyboard, 0x5A));
        instrument.process_key_event("secondary", 0x26, KeyPressState::Down);
        instrument.process_key_event("secondary", 0x26, KeyPressState::Up);
        assert!(!marked(&instrument.view_model().secondary_keyboard, 0x5A));
        key(&mut instrument, 0x20, KeyPressState::Down);
        let view = instrument.view_model();
        assert!(!marked(&view.primary_keyboard, 0x5A));
        assert!(marked(&view.primary_keyboard, 0x70), "The octave pedal moves the actual C4 to F1");
        instrument.process_key_event("secondary", 0x27, KeyPressState::Down);
        instrument.process_key_event("secondary", 0x27, KeyPressState::Up);
        assert!(!marked(&instrument.view_model().secondary_keyboard, 0x5A));
    }

    #[test]
    fn touch_drones_survive_normal_lift_but_not_resets_or_mode_changes() {
        for mode in BowModeView::ALL.into_iter().filter(|mode| mode.notes_require_touch()) {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            let start = |instrument: &mut Instrument, ms| if mode.is_touch_gated() {
                touch(instrument, 90, ms);
            } else {
                pad(instrument, Some((0.5, 1.0 - 90.0 / 127.0)), ms);
            };
            start(&mut instrument, 0);
            assert_eq!(out.notes(), [(60, 90)], "{mode}");
            key(&mut instrument, 0xA2, KeyPressState::Down);
            key(&mut instrument, 0xA2, KeyPressState::Up);
            key(&mut instrument, 0x5A, KeyPressState::Up);
            assert!(out.notes().is_empty(), "{mode}: releasing a latched key must not stop its note");
            key(&mut instrument, 0xA2, KeyPressState::Down);
            key(&mut instrument, 0xA2, KeyPressState::Up);
            assert_eq!(out.notes(), [(60, 0)], "{mode}: clearing a drone must not revive a sustained guitar key");
            assert!(instrument.drone_notes.is_empty() && instrument.notes_on.is_empty());
            key(&mut instrument, 0x5A, KeyPressState::Down);
            assert_eq!(out.notes(), [(60, 90)]);
            key(&mut instrument, 0xA2, KeyPressState::Down);
            key(&mut instrument, 0xA2, KeyPressState::Up);
            key(&mut instrument, 0x5A, KeyPressState::Up);
            assert!(out.notes().is_empty());
            if mode.is_touch_gated() {
                midi(&mut instrument, [0x80, 36, 0], 20);
            } else {
                pad(&mut instrument, None, 20);
            }
            assert_eq!(out.notes(), [(60, 0)]);
            assert_eq!(instrument.drone_notes, vec![MidiNotes::from_pitch_value(60).unwrap()]);
            start(&mut instrument, 30);
            assert_eq!(out.notes(), [(60, 90)], "{mode}: a fresh gesture plays the remembered drone");
            instrument.reset_pfp_touch();
            assert_eq!(out.notes(), [(60, 0)]);
            assert!(instrument.drone_notes.is_empty());
            start(&mut instrument, 60);
            assert!(out.notes().is_empty(), "Reset drones must not revive");
            key(&mut instrument, 0x5A, KeyPressState::Down);
            assert_eq!(out.notes(), [(60, 90)]);
            key(&mut instrument, 0xA2, KeyPressState::Down);
            key(&mut instrument, 0xA2, KeyPressState::Up);
            key(&mut instrument, 0x5A, KeyPressState::Up);
            instrument.set_bow_mode(BowModeView::Off);
            assert_eq!(out.notes(), [(60, 0)]);
            assert!(instrument.drone_notes.is_empty());
        }
    }

    #[test]
    fn scale_shortcuts_show_the_full_context_without_opening_the_console() {
        use crate::music::ScaleCodes;
        let (mut instrument, out) = setup(BowModeView::Off);
        instrument.set_scale_selection(None, *ScaleCodes::ALL.last().unwrap());
        key(&mut instrument, 0xA3, KeyPressState::Down);
        for (code, index) in [(0x6B, 0), (0x6D, ScaleCodes::ALL.len() - 1)] {
            key(&mut instrument, code, KeyPressState::Down);
            key(&mut instrument, code, KeyPressState::Up);
            let view = instrument.view_model();
            assert!(!view.console.active && view.scale.is_none());
            assert_eq!(view.console.preview.title, "SCALE / MODE");
            assert_eq!(view.console.preview.entries,
                ScaleCodes::ALL.iter().map(|code| code.name().to_string()).collect::<Vec<_>>());
            assert_eq!(view.console.preview.selected, index);
        }
        assert!(out.notes().is_empty());
        instrument.set_bow_mode(BowModeView::Pad);
        assert_eq!(instrument.view_model().console.preview.title, "PLAY MODE");
        key(&mut instrument, 0x6B, KeyPressState::Down);
        key(&mut instrument, 0x6B, KeyPressState::Up);
        assert_eq!(instrument.view_model().console.preview.title, "SCALE / MODE");
        instrument.toggle_console();
        assert_eq!(instrument.view_model().console.preview.title, "MENU");
        instrument.toggle_console();
        assert_eq!(instrument.view_model().console.preview.title, "PLAY MODE");
    }

    fn midi(instrument: &mut Instrument, bytes: [u8; 3], ms: u64) {
        instrument.process_pfp_midi(&bytes, Duration::from_millis(ms));
    }

    fn touch(instrument: &mut Instrument, y: u8, ms: u64) {
        midi(instrument, [0x90, 36, 100], ms);
        midi(instrument, [0xB0, 40, 0], ms + 1);
        midi(instrument, [0xB0, 41, y], ms + 2);
    }

    fn pad(instrument: &mut Instrument, position: Option<(f64, f64)>, ms: u64) {
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position, contacts: Vec::new(), at: Duration::from_millis(ms),
        }).unwrap();
    }

    fn identified_pad(instrument: &mut Instrument, contacts: &[(u64, f64)], position: Option<f64>, ms: u64) {
        instrument.process_touchpad(TouchpadFrame {
            position: position.map(|y| (0.5, y)),
            contacts: contacts.iter().map(|(_, y)| (0.5, *y)).collect(),
            contact_ids: contacts.iter().map(|(id, _)| *id).collect(),
            at: Duration::from_millis(ms),
        }).unwrap();
    }

    #[test]
    fn disabled_multitouch_retriggers_new_contacts_and_sustains_through_handoff() {
        for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar] {
            let (mut instrument, out) = setup(mode);
            assert_eq!(instrument.multitouch_enabled(), [true, true]);
            assert!(instrument.set_multitouch_enabled(2, false).is_err());
            instrument.set_multitouch_enabled(1, false).unwrap();
            assert_eq!(instrument.multitouch_enabled(), [true, false]);
            instrument.set_multitouch_enabled(0, false).unwrap();
            key(&mut instrument, 0x5A, KeyPressState::Down);
            identified_pad(&mut instrument, &[(10, 0.75)], Some(0.75), 0);
            assert_eq!(out.notes(), [(60, 32)]);
            identified_pad(&mut instrument, &[(10, 0.5)], Some(0.5), 1);
            assert!(out.notes().is_empty());
            identified_pad(&mut instrument, &[(10, 0.5), (11, 0.25)], Some(0.5), 2);
            assert_eq!(out.notes(), [(60, 0), (60, 95)]);
            identified_pad(&mut instrument, &[(11, 0.25)], None, 3);
            assert!(out.notes().is_empty());
            identified_pad(&mut instrument, &[(12, 1.0)], None, 4);
            assert_eq!(out.notes(), [(60, 0), (60, 1)]);
            identified_pad(&mut instrument, &[], None, 5);
            assert_eq!(out.notes(), [(60, 0)]);
        }
    }

    #[test]
    fn retrigger_velocity_applies_inversion_and_deadzone_and_toggle_is_not_onset() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        instrument.set_touchpad_border_deadzone(10).unwrap();
        instrument.set_axis_inversion(ControlSource::Touchpad, AxisInversion { invert_x: false, invert_y: true });
        key(&mut instrument, 0x5A, KeyPressState::Down);
        identified_pad(&mut instrument, &[(1, 0.5)], Some(0.5), 0);
        assert_eq!(out.notes(), [(60, 64)]);
        instrument.set_multitouch_enabled(0, false).unwrap();
        identified_pad(&mut instrument, &[(1, 0.5)], Some(0.5), 1);
        assert!(out.notes().is_empty());
        identified_pad(&mut instrument, &[(1, 0.5), (2, 0.9)], Some(0.5), 2);
        assert_eq!(out.notes(), [(60, 0), (60, 127)]);
        instrument.set_multitouch_enabled(0, true).unwrap();
        instrument.set_multitouch_enabled(0, false).unwrap();
        identified_pad(&mut instrument, &[(1, 0.5), (2, 0.9)], Some(0.5), 3);
        assert!(out.notes().is_empty());
    }

    #[test]
    fn disabled_multitouch_clears_live_and_pending_values_including_pad_hold() {
        for mode in [BowModeView::Pad, BowModeView::PadHold] {
            let (mut instrument, out) = setup(mode);
            instrument.set_multitouch_guard(0).unwrap();
            identified_pad(&mut instrument, &[(1, 0.1), (2, 0.9)], Some(0.1), 0);
            assert!(out.multitouch().iter().any(|e| matches!(e, MultitouchOutput::Distance(_))));
            instrument.set_multitouch_enabled(0, false).unwrap();
            assert_eq!(out.multitouch(), [MultitouchOutput::ResetDistance, MultitouchOutput::ResetArea]);
            assert_eq!((instrument.multitouch_distance(), instrument.multitouch_area()), (None, None));
            identified_pad(&mut instrument, &[(1, 0.1), (2, 0.9), (3, 0.3)], Some(0.1), 1);
            instrument.tick_pfp(Duration::from_secs(1));
            assert!(out.multitouch().is_empty());
            identified_pad(&mut instrument, &[], None, 2);
            assert!(out.multitouch().is_empty());
        }
        let (mut instrument, out) = setup(BowModeView::Pad);
        identified_pad(&mut instrument, &[(1, 0.1), (2, 0.9)], Some(0.1), 0);
        out.multitouch();
        instrument.set_multitouch_enabled(0, false).unwrap();
        out.multitouch();
        instrument.tick_pfp(Duration::from_secs(1));
        assert!(out.multitouch().is_empty());
    }

    #[test]
    fn disabled_multitouch_never_retriggers_pad_hold_or_drone() {
        let (mut instrument, out) = setup(BowModeView::PadHold);
        instrument.set_multitouch_enabled(0, false).unwrap();
        key(&mut instrument, 0x5A, KeyPressState::Down);
        out.notes();
        identified_pad(&mut instrument, &[(1, 0.5)], Some(0.5), 0);
        identified_pad(&mut instrument, &[(1, 0.5), (2, 0.2)], Some(0.5), 1);
        assert!(out.notes().is_empty());

        let (mut instrument, out) = setup(BowModeView::Pad);
        instrument.set_multitouch_enabled(0, false).unwrap();
        key(&mut instrument, 0x5A, KeyPressState::Down);
        identified_pad(&mut instrument, &[(1, 0.5)], Some(0.5), 0);
        out.notes();
        key(&mut instrument, 0xA2, KeyPressState::Down);
        key(&mut instrument, 0xA2, KeyPressState::Up);
        identified_pad(&mut instrument, &[(1, 0.5), (2, 0.2)], Some(0.5), 1);
        assert!(out.notes().is_empty());
    }

    #[test]
    fn retrigger_preserves_shared_keypad_note_ownership() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        instrument.set_multitouch_enabled(0, false).unwrap();
        key(&mut instrument, 0x5A, KeyPressState::Down);
        identified_pad(&mut instrument, &[(1, 0.5)], Some(0.5), 0);
        out.notes();
        instrument.midi_port.note_on_key(0, 60, 100);
        identified_pad(&mut instrument, &[(1, 0.5), (2, 0.2)], Some(0.5), 1);
        assert!(out.notes().is_empty());
        instrument.midi_port.note_off_key(0, 60);
        assert!(out.notes().is_empty());
        identified_pad(&mut instrument, &[(1, 0.5), (2, 0.2), (3, 0.5)], Some(0.5), 2);
        assert_eq!(out.notes(), [(60, 0), (60, 64)]);
        identified_pad(&mut instrument, &[], None, 3);
        assert_eq!(out.notes(), [(60, 0)]);
    }

    #[test]
    fn pad_hold_lifts_preserve_notes_and_controls_but_panic_stops_notes() {
        for pmp in [false, true] {
            let (mut instrument, out) = setup(BowModeView::PadHold);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            if pmp { touch(&mut instrument, 90, 0); }
            else { pad(&mut instrument, Some((0.3, 0.3)), 0); }
            assert!(out.take().iter().any(|message| matches!(message, Output::Note(60, 127))));
            if pmp { midi(&mut instrument, [0x80, 36, 0], 10); }
            else { pad(&mut instrument, None, 10); }
            assert!(out.take().is_empty());
            assert!(out.multitouch().iter().all(|message| !matches!(message,
                MultitouchOutput::ResetDistance | MultitouchOutput::ResetArea)));
            instrument.midi_panic();
            let events = out.take();
            assert!(events.contains(&Output::Note(60, 0)));
            assert!(events.iter().any(|message| matches!(message, Output::Modulation(0) | Output::Expression(0))));
        }
    }

    #[test]
    fn pad_hold_plays_notes_without_touch_and_does_not_retrigger_on_touch_changes() {
        let (mut instrument, out) = setup(BowModeView::PadHold);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        assert_eq!(out.notes(), [(60, 127)]);
        pad(&mut instrument, Some((0.2, 0.3)), 1);
        pad(&mut instrument, None, 2);
        touch(&mut instrument, 90, 3);
        midi(&mut instrument, [0x80, 36, 0], 10);
        assert!(out.notes().is_empty());
        key(&mut instrument, 0x5A, KeyPressState::Up);
        assert_eq!(out.notes(), [(60, 0)]);
        key(&mut instrument, 0x58, KeyPressState::Down);
        assert_eq!(out.notes(), [(61, 90)]);
        instrument.set_console_active(true);
        assert_eq!(out.notes(), [(61, 0)]);
    }

    #[test]
    fn pad_hold_uses_current_and_retained_y_for_note_velocity() {
        for pmp in [false, true] {
            let (mut instrument, out) = setup(BowModeView::PadHold);
            if pmp { touch(&mut instrument, 32, 0); }
            else { pad(&mut instrument, Some((0.2, 0.75)), 0); }
            key(&mut instrument, 0x5A, KeyPressState::Down);
            assert_eq!(out.notes(), [(60, 32)]);
            key(&mut instrument, 0x5A, KeyPressState::Up);
            if pmp { midi(&mut instrument, [0xB0, 41, 90], 3); }
            else { pad(&mut instrument, Some((0.2, 1.0 - 90.0 / 127.0)), 3); }
            key(&mut instrument, 0x58, KeyPressState::Down);
            assert_eq!(out.notes(), [(60, 0), (61, 90)]);
            if pmp { midi(&mut instrument, [0x80, 36, 0], 10); }
            else { pad(&mut instrument, None, 10); }
            key(&mut instrument, 0x58, KeyPressState::Up);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            assert_eq!(out.notes(), [(61, 0), (60, 90)]);
            key(&mut instrument, 0x5A, KeyPressState::Up);
            if pmp { touch(&mut instrument, 0, 11); }
            else { pad(&mut instrument, Some((0.2, 1.0)), 11); }
            key(&mut instrument, 0x58, KeyPressState::Down);
            assert_eq!(out.notes(), [(60, 0), (61, 1)]);
            key(&mut instrument, 0x58, KeyPressState::Up);
            if pmp { midi(&mut instrument, [0x80, 36, 0], 20); }
            else { pad(&mut instrument, None, 20); }
            if pmp { instrument.reset_pfp_input(); }
            else { instrument.reset_touchpad_touch(); }
            key(&mut instrument, 0x58, KeyPressState::Down);
            assert_eq!(out.notes(), [(61, 0), (61, 127)]);
        }
    }

    #[test]
    fn pad_hold_matches_pad_notes_and_controls_during_touch() {
        for pmp in [false, true] {
            let mut outputs = Vec::new();
            for mode in [BowModeView::Pad, BowModeView::PadHold] {
                let (mut instrument, out) = setup(mode);
                if pmp { touch(&mut instrument, 32, 0); }
                else { pad(&mut instrument, Some((0.2, 0.75)), 0); }
                out.take();
                key(&mut instrument, 0x5A, KeyPressState::Down);
                if pmp { midi(&mut instrument, [0xB0, 41, 90], 3); }
                else { pad(&mut instrument, Some((0.2, 1.0 - 90.0 / 127.0)), 3); }
                key(&mut instrument, 0x58, KeyPressState::Down);
                outputs.push(out.take());
            }
            assert_eq!(outputs[0], outputs[1], "pmp: {pmp}");
        }
    }

    #[test]
    fn pad_hold_drone_is_not_gated_by_controller_contact() {
        let (mut instrument, out) = setup(BowModeView::PadHold);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        assert_eq!(out.notes(), [(60, 127)]);
        key(&mut instrument, 0xA2, KeyPressState::Down);
        key(&mut instrument, 0xA2, KeyPressState::Up);
        key(&mut instrument, 0x5A, KeyPressState::Up);
        pad(&mut instrument, Some((0.3, 0.4)), 1);
        pad(&mut instrument, None, 2);
        assert!(out.notes().is_empty());
        key(&mut instrument, 0xA2, KeyPressState::Down);
        key(&mut instrument, 0xA2, KeyPressState::Up);
        assert_eq!(out.notes(), [(60, 0)]);
    }

    #[test]
    fn all_touch_modes_retain_multitouch_values_when_contact_count_changes() {
        for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar, BowModeView::PadHold] {
            let (mut instrument, out) = setup(mode);
            instrument.set_multitouch_guard(0).unwrap();
            for (ms, contacts) in [
                (0, vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]),
                (1, vec![(0.0, 0.0), (1.0, 0.0)]),
                (2, vec![(0.0, 0.0)]),
            ] {
                instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                    position: Some((0.5, 0.5)), contacts, at: Duration::from_millis(ms),
                }).unwrap();
            }
            pad(&mut instrument, None, 3);
            let events = out.multitouch();
            assert!(events.iter().any(|event| matches!(event, MultitouchOutput::Area(_))));
            assert!(events.iter().any(|event| matches!(event, MultitouchOutput::Distance(_))));
            assert!(!events.iter().any(|event| matches!(event,
                MultitouchOutput::ResetDistance | MultitouchOutput::ResetArea)), "{mode:?}");
            let view = instrument.view_model();
            assert_eq!(view.multitouch_distance, Some(127));
            assert_eq!(view.multitouch_area, Some(64));
            pad(&mut instrument, Some((0.2, 0.3)), 4);
            pad(&mut instrument, None, 5);
            assert!(out.multitouch().is_empty(), "{mode:?}");
            assert_eq!((instrument.multitouch_distance(), instrument.multitouch_area()), (Some(127), Some(64)));
            instrument.reset_touchpad_touch();
            assert_eq!(out.multitouch(), [MultitouchOutput::ResetDistance, MultitouchOutput::ResetArea]);
            let view = instrument.view_model();
            assert_eq!((view.multitouch_distance, view.multitouch_area), (None, None));
        }
    }

    #[test]
    fn short_distance_is_kept_but_area_to_distance_transition_is_guarded() {
        for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar, BowModeView::PadHold] {
            let (mut instrument, out) = setup(mode);
            let frame = |position, contacts, ms| TouchpadFrame {
                position, contacts, contact_ids: Vec::new(), at: Duration::from_millis(ms),
            };
            instrument.process_touchpad(frame(Some((0.0, 0.0)), vec![(0.0, 0.0), (0.3, 0.4)], 0)).unwrap();
            instrument.process_touchpad(frame(Some((0.0, 0.0)), vec![(0.0, 0.0)], 20)).unwrap();
            assert_eq!(out.multitouch(), [MultitouchOutput::Distance(64)], "{mode:?}");
            instrument.process_touchpad(frame(None, Vec::new(), 30)).unwrap();
            instrument.process_touchpad(frame(Some((0.0, 0.0)),
                vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], 40)).unwrap();
            instrument.process_touchpad(frame(None, Vec::new(), 80)).unwrap();
            assert!(out.multitouch().is_empty(), "A transient area must be guarded: {mode:?}");
            instrument.process_touchpad(frame(Some((0.0, 0.0)),
                vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], 100)).unwrap();
            instrument.tick_pfp(Duration::from_millis(250));
            assert_eq!(out.multitouch(), [MultitouchOutput::Area(64)], "{mode:?}");
            instrument.process_touchpad(frame(None, vec![(0.0, 0.0), (1.0, 0.0)], 260)).unwrap();
            instrument.process_touchpad(frame(None, vec![(0.0, 0.0)], 270)).unwrap();
            instrument.process_touchpad(frame(None, Vec::new(), 280)).unwrap();
            instrument.tick_pfp(Duration::from_millis(500));
            assert!(out.multitouch().is_empty(), "{mode:?}");
            assert_eq!((instrument.multitouch_distance(), instrument.multitouch_area()), (Some(64), Some(64)));
            instrument.suspend_touchpad_touch();
            assert!(out.multitouch().is_empty(), "{mode:?}");
            assert_eq!((instrument.multitouch_distance(), instrument.multitouch_area()), (Some(64), Some(64)));
        }
    }

    #[test]
    fn multitouch_guard_rejects_transient_distance_and_tracks_stable_area_without_delaying_notes() {
        for mode in [BowModeView::Pad, BowModeView::PadHold] {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            let frame = |contacts, ms| TouchpadFrame { contact_ids: Vec::new(),
                position: Some((0.0, 0.0)), contacts, at: Duration::from_millis(ms),
            };
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (1.0, 0.0)], 0)).unwrap();
            assert_eq!(out.notes(), [(60, 127)]);
            assert!(out.multitouch().iter().all(|event| matches!(event,
                MultitouchOutput::ResetDistance | MultitouchOutput::ResetArea)));
            instrument.tick_pfp(Duration::from_millis(149));
            assert!(out.multitouch().is_empty());
            instrument.tick_pfp(Duration::from_millis(150));
            assert_eq!(out.multitouch(), [MultitouchOutput::Distance(127)]);
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (0.5, 0.0)], 151)).unwrap();
            assert_eq!(out.multitouch(), [MultitouchOutput::Distance(64)]);
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], 160)).unwrap();
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (0.2, 0.0)], 200)).unwrap();
            assert!(out.multitouch().is_empty());
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], 210)).unwrap();
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)], 300)).unwrap();
            instrument.tick_pfp(Duration::from_millis(359));
            assert!(out.multitouch().is_empty());
            instrument.tick_pfp(Duration::from_millis(360));
            assert_eq!(out.multitouch(), [MultitouchOutput::Area(127)]);
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], 361)).unwrap();
            assert_eq!(out.multitouch(), [MultitouchOutput::Area(64)]);
            assert!(out.notes().is_empty());
            if mode == BowModeView::PadHold {
                assert_eq!(instrument.multitouch_distance(), Some(64));
                instrument.process_touchpad(frame(vec![(0.0, 0.0), (0.1, 0.0)], 370)).unwrap();
                pad(&mut instrument, None, 380);
                instrument.tick_pfp(Duration::from_millis(600));
                assert!(out.multitouch().is_empty());
                assert_eq!(instrument.multitouch_distance(), Some(64));
                assert_eq!(instrument.multitouch_area(), Some(64));
            }
        }
    }

    #[test]
    fn multitouch_guard_is_adjustable_and_commits_short_distance_on_lift() {
        let (mut instrument, out) = setup(BowModeView::PadHold);
        instrument.set_multitouch_guard(250).unwrap();
        let frame = |ms| TouchpadFrame { contact_ids: Vec::new(),
            position: Some((0.0, 0.0)), contacts: vec![(0.0, 0.0), (1.0, 0.0)],
            at: Duration::from_millis(ms),
        };
        instrument.process_touchpad(frame(0)).unwrap();
        instrument.tick_pfp(Duration::from_millis(249));
        assert!(out.multitouch().is_empty());
        instrument.tick_pfp(Duration::from_millis(250));
        assert_eq!(out.multitouch(), [MultitouchOutput::Distance(127)]);
        instrument.reset_touchpad_touch();
        out.multitouch();
        instrument.process_touchpad(frame(300)).unwrap();
        pad(&mut instrument, None, 310);
        assert_eq!(out.multitouch(), [MultitouchOutput::Distance(127)]);
        instrument.tick_pfp(Duration::from_millis(600));
        assert!(out.multitouch().is_empty());
        instrument.process_touchpad(frame(700)).unwrap();
        instrument.reset_touchpad_touch();
        out.multitouch();
        instrument.tick_pfp(Duration::from_millis(1000));
        assert!(out.multitouch().is_empty());
        instrument.process_touchpad(frame(1100)).unwrap();
        instrument.set_multitouch_guard(0).unwrap();
        instrument.tick_pfp(Duration::from_millis(1400));
        assert!(out.multitouch().is_empty());
        instrument.process_touchpad(frame(1401)).unwrap();
        assert_eq!(out.multitouch(), [MultitouchOutput::Distance(127)]);
        assert!(instrument.set_multitouch_guard(501).is_err());
        assert_eq!(instrument.touchpad_settings().multitouch_guard_ms, 0);
    }

    #[test]
    fn pad_hold_retains_last_raw_touchpad_position_until_reset() {
        let (mut instrument, _) = setup(BowModeView::PadHold);
        assert_eq!(instrument.view_model().touchpad_held_position, None);
        pad(&mut instrument, Some((0.2, 0.7)), 1);
        assert_eq!(instrument.view_model().touchpad_held_position, None);
        pad(&mut instrument, None, 2);
        assert_eq!(instrument.view_model().touchpad_held_position, Some((0.2, 0.7)));
        pad(&mut instrument, Some((0.8, 0.3)), 3);
        assert_eq!(instrument.view_model().touchpad_held_position, None);
        pad(&mut instrument, None, 4);
        assert_eq!(instrument.view_model().touchpad_held_position, Some((0.8, 0.3)));
        instrument.midi_panic();
        assert_eq!(instrument.view_model().touchpad_held_position, None);
        pad(&mut instrument, Some((0.4, 0.6)), 5);
        pad(&mut instrument, None, 6);
        instrument.set_bow_mode(BowModeView::Pad);
        pad(&mut instrument, Some((0.2, 0.7)), 7);
        pad(&mut instrument, None, 8);
        assert_eq!(instrument.view_model().touchpad_held_position, None);
    }

    #[test]
    fn virtual_touch_sends_only_full_velocity_notes_and_respects_guitar_rows() {
        for mode in BowModeView::ALL.into_iter().filter(|mode| mode.notes_require_touch()) {
            let (mut instrument, out) = setup(mode);
            for code in [0x5A, 0x58, 0x41] { key(&mut instrument, code, KeyPressState::Down); }
            assert!(out.take().is_empty());
            key(&mut instrument, 0x08, KeyPressState::Down);
            assert_eq!(out.take(), if mode.is_guitar() {
                vec![Output::Note(61, 127), Output::Note(63, 127)]
            } else {
                vec![Output::Note(60, 127), Output::Note(61, 127), Output::Note(63, 127)]
            });
            key(&mut instrument, 0x08, KeyPressState::Down);
            assert!(out.take().is_empty(), "Touch auto-repeat must not retrigger notes");
            key(&mut instrument, 0x58, KeyPressState::Up);
            assert_eq!(out.take(), if mode.is_guitar() {
                vec![Output::Note(61, 0), Output::Note(60, 127)]
            } else { vec![Output::Note(61, 0)] });
            instrument.process_key_event("secondary", 0x08, KeyPressState::Down);
            key(&mut instrument, 0x08, KeyPressState::Up);
            assert!(out.take().is_empty(), "The other keyboard's touch key is still held");
            instrument.process_key_event("secondary", 0x08, KeyPressState::Up);
            let mut stopped = out.take();
            stopped.sort_by_key(|output| match output {
                Output::Note(note, _) => *note,
                _ => panic!("Virtual touch emitted a control message"),
            });
            assert_eq!(stopped, [Output::Note(60, 0), Output::Note(63, 0)]);
        }
        let (mut instrument, out) = setup(BowModeView::Off);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        assert_eq!(out.take(), [Output::Note(60, 127)]);
        key(&mut instrument, 0x08, KeyPressState::Down);
        key(&mut instrument, 0x08, KeyPressState::Up);
        assert!(out.take().is_empty(), "Keyboard remains direct; TOUCH must not emit modulation");
    }

    #[test]
    fn virtual_touch_coexists_with_real_controllers_and_is_reset_by_the_console() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        key(&mut instrument, 0x08, KeyPressState::Down);
        assert_eq!(out.notes(), [(60, 127)]);
        touch(&mut instrument, 80, 0);
        out.take();
        key(&mut instrument, 0x08, KeyPressState::Up);
        assert!(out.take().is_empty(), "PMP still gates the notes; no CC is changed by the virtual key");
        midi(&mut instrument, [0x80, 36, 0], 10);
        assert_eq!(out.notes(), [(60, 0)]);
        key(&mut instrument, 0x08, KeyPressState::Down);
        assert_eq!(out.take(), [Output::Note(60, 127)]);
        instrument.toggle_console();
        assert_eq!(out.notes(), [(60, 0)]);
        key(&mut instrument, 0x08, KeyPressState::Up);
        instrument.toggle_console();
        out.take();
        key(&mut instrument, 0x08, KeyPressState::Down);
        assert_eq!(out.take(), [Output::Note(60, 127)]);
    }

    #[test]
    fn panic_clears_drones_preserves_scale_and_blocks_held_keys_until_release() {
        use crate::music::{AbsNotes, ScaleCodes};
        for mode in BowModeView::ALL {
            let (mut instrument, out) = setup(mode);
            instrument.set_scale_selection(Some(AbsNotes::D), ScaleCodes::Dorian);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            if mode.is_touch_gated() { key(&mut instrument, 0x08, KeyPressState::Down); }
            key(&mut instrument, 0xA2, KeyPressState::Down);
            key(&mut instrument, 0xA2, KeyPressState::Up);
            key(&mut instrument, 0x5A, KeyPressState::Up);
            key(&mut instrument, 0x58, KeyPressState::Down);
            out.take();
            key(&mut instrument, 0xA3, KeyPressState::Down);
            key(&mut instrument, 0x6A, KeyPressState::Down);
            assert_eq!(out.notes(), [(60, 0), (61, 0)]);
            assert!(instrument.notes_on.is_empty() && instrument.drone_notes.is_empty());
            assert_eq!(instrument.scale_selection(), (Some(AbsNotes::D), ScaleCodes::Dorian));
            assert_eq!(instrument.bow_mode, mode);
            key(&mut instrument, 0x6A, KeyPressState::Down);
            key(&mut instrument, 0x58, KeyPressState::Down);
            if mode.is_touch_gated() { key(&mut instrument, 0x08, KeyPressState::Down); }
            assert!(out.take().is_empty(), "Held/repeated keys must not revive a panic-cleared note");
            key(&mut instrument, 0x6A, KeyPressState::Up);
            key(&mut instrument, 0xA3, KeyPressState::Up);
            key(&mut instrument, 0x58, KeyPressState::Up);
            if mode.is_touch_gated() {
                key(&mut instrument, 0x08, KeyPressState::Up);
                key(&mut instrument, 0x08, KeyPressState::Down);
            }
            key(&mut instrument, 0x58, KeyPressState::Down);
            assert_eq!(out.take(), [Output::Note(61, 127)]);
        }
    }

    #[test]
    fn panic_blocks_existing_controller_contacts_until_they_lift() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        pad(&mut instrument, Some((0.5, 0.5)), 0);
        touch(&mut instrument, 80, 10);
        out.take();
        key(&mut instrument, 0xA3, KeyPressState::Down);
        key(&mut instrument, 0x6A, KeyPressState::Down);
        key(&mut instrument, 0xA3, KeyPressState::Up);
        assert_eq!(out.notes(), [(60, 0)]);
        key(&mut instrument, 0x5A, KeyPressState::Up);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        pad(&mut instrument, Some((0.6, 0.4)), 20);
        midi(&mut instrument, [0x90, 36, 100], 20);
        midi(&mut instrument, [0xB0, 41, 100], 21);
        assert!(out.take().is_empty(), "Existing contacts must not restart notes or expression");
        midi(&mut instrument, [0x80, 36, 0], 30);
        pad(&mut instrument, None, 30);
        pad(&mut instrument, Some((0.5, 0.5)), 40);
        assert_eq!(out.notes(), [(60, 64)]);
        touch(&mut instrument, 80, 50);
        assert!(out.notes().is_empty(), "A fresh second controller must not duplicate the note");
    }

    #[test]
    fn concurrent_controllers_keep_notes_until_last_lift_and_isolate_input_failures() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        pad(&mut instrument, Some((0.5, 1.0 - 90.0 / 127.0)), 10);
        assert_eq!(out.notes(), [(60, 90)]);
        touch(&mut instrument, 80, 20);
        assert!(out.notes().is_empty(), "A second controller must not retrigger existing notes");
        pad(&mut instrument, None, 30);
        assert!(out.notes().is_empty(), "PMP is still touched");
        key(&mut instrument, 0x58, KeyPressState::Down);
        assert_eq!(out.notes(), [(61, 80)]);
        midi(&mut instrument, [0x80, 36, 0], 40);
        assert_eq!(out.notes(), [(60, 0), (61, 0)]);
        pad(&mut instrument, Some((0.5, 0.5)), 50);
        assert_eq!(out.notes(), [(60, 64), (61, 64)]);
        instrument.reset_pfp_input();
        midi(&mut instrument, [0x90, 36, 100], 60);
        instrument.tick_pfp(Duration::from_millis(81));
        assert!(instrument.pfp.error.is_some());
        assert!(out.notes().is_empty(), "PMP timeout/disconnect must not stop the touchpad");
        touch(&mut instrument, 80, 90);
        out.take();
        assert!(instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: Some((f64::NAN, 0.0)), contacts: vec![], at: Duration::from_millis(100),
        }).is_err());
        assert!(out.notes().is_empty(), "A touchpad failure must not stop PMP");
        instrument.reset_pfp_touch();
        assert_eq!(out.notes(), [(60, 0), (61, 0)]);
    }

    #[test]
    fn axis_inversions_are_independent_and_zero_onsets_are_real_output_values() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        instrument.set_axis_inversion(ControlSource::Touchpad, AxisInversion { invert_x: true, invert_y: true });
        touch(&mut instrument, 80, 0);
        out.take();
        pad(&mut instrument, Some((0.0, 0.0)), 10);
        assert_eq!(instrument.touchpad_pressure(), 0);
        assert_eq!(instrument.view_model().pressure, 0, "The output display follows the latest controller, not max input");
        assert_eq!(instrument.view_model().modulation, 127);
        assert!(out.take().contains(&Output::Expression(0)), "The new touch must claim even a zero CC value");
        assert_eq!(instrument.surface(ControlSource::Pmp).pressure, 80);
        instrument.set_axis_inversion(ControlSource::Pmp, AxisInversion { invert_x: true, invert_y: true });
        touch(&mut instrument, 80, 20);
        assert_eq!(instrument.surface(ControlSource::Pmp).pressure, 47);
        assert_eq!(instrument.surface(ControlSource::Pmp).modulation, 127);
        assert_eq!(instrument.touchpad_pressure(), 0);
        assert_eq!(instrument.pfp.input.y, Some(80), "Input monitoring remains raw, not inverted");
    }

    #[test]
    fn touchpad_gates_keys_and_latches_onset_velocity_until_lift() {
        let (mut instrument, out) = setup(BowModeView::Bow);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        assert!(out.notes().is_empty());
        pad(&mut instrument, Some((0.2, 0.5)), 0);
        let first = out.notes();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].1, 64);
        pad(&mut instrument, Some((0.3, 0.9)), 20);
        key(&mut instrument, 0x58, KeyPressState::Down);
        assert_eq!(out.notes().iter().map(|note| note.1).collect::<Vec<_>>(), vec![64]);
        key(&mut instrument, 0x58, KeyPressState::Up);
        assert_eq!(out.notes().iter().map(|note| note.1).collect::<Vec<_>>(), vec![0]);
        pad(&mut instrument, None, 30);
        assert_eq!(out.notes(), vec![(first[0].0, 0)]);
        assert!(instrument.notes_on.is_empty());
        assert_eq!(instrument.pressure, 0);
        pad(&mut instrument, Some((0.9, 1.0)), 40);
        assert_eq!(out.notes(), vec![(first[0].0, 1)]);
        assert_eq!(instrument.pressure, 0);
    }

    #[test]
    fn extra_touchpad_contacts_are_visual_only_and_do_not_create_musical_notes() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: Some((0.2, 0.3)),
            contacts: vec![(0.2, 0.3), (0.8, 0.7), (0.4, 0.9)],
            at: Duration::ZERO,
        }).unwrap();
        assert_eq!(out.notes(), [(60, 89)]);
        assert_eq!(instrument.notes_on.len(), 1);
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: None, contacts: Vec::new(), at: Duration::from_millis(10),
        }).unwrap();
        assert_eq!(out.notes(), [(60, 0)]);
    }

    #[test]
    fn multitouch_controls_switch_between_clipped_distance_and_convex_area_without_new_notes() {
        use MultitouchOutput::*;
        for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar] {
            let (mut instrument, out) = setup(mode);
            instrument.set_multitouch_guard(0).unwrap();
            key(&mut instrument, 0x5A, KeyPressState::Down);
            let frame = |contacts: Vec<(f64, f64)>, at| TouchpadFrame { contact_ids: Vec::new(),
                position: Some((0.0, 0.0)), contacts, at: Duration::from_millis(at),
            };
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (0.3, 0.4)], 0)).unwrap();
            assert_eq!(out.notes(), [(60, 127)]);
            assert_eq!(out.multitouch().last(), Some(&Distance(64)));
            assert_eq!((instrument.multitouch_distance(), instrument.multitouch_area()), (Some(64), None));
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (1.0, 1.0)], 10)).unwrap();
            assert_eq!(out.multitouch(), [Distance(127)], "Distances above 1 are clipped");
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (1.0, 1.0), (0.0, 1.0), (1.0, 0.0), (0.5, 0.5)], 20)).unwrap();
            assert_eq!(out.multitouch(), [Area(127)]);
            assert_eq!((instrument.view_model().multitouch_distance, instrument.view_model().multitouch_area), (Some(127), Some(127)));
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], 30)).unwrap();
            assert_eq!(out.multitouch(), [Area(64)]);
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (0.5, 0.5), (1.0, 1.0)], 40)).unwrap();
            assert_eq!(out.multitouch(), [Area(0)], "Zero area is a real control value, not a neutral reset");
            assert!(out.notes().is_empty(), "Extra contacts do not add/retrigger notes");

            instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                position: None, contacts: vec![(0.0, 0.0), (0.3, 0.4)], at: Duration::from_millis(50),
            }).unwrap();
            assert_eq!(out.multitouch(), [Distance(64)]);
            assert_eq!(out.notes(), [(60, 0)], "Losing the musical contact does not transfer note ownership");
            instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                position: None, contacts: Vec::new(), at: Duration::from_millis(60),
            }).unwrap();
            assert!(out.multitouch().is_empty());
            assert_eq!((instrument.multitouch_distance(), instrument.multitouch_area()), (Some(64), Some(0)));
            instrument.process_touchpad(frame(vec![(0.0, 0.0), (0.3, 0.4)], 70)).unwrap();
            out.take();
            out.multitouch();
            assert!(instrument.process_touchpad(frame(vec![(f64::NAN, 0.0), (0.3, 0.4)], 80)).is_err());
            assert_eq!(out.multitouch(), [ResetDistance, ResetArea]);
            assert_eq!((instrument.multitouch_distance(), instrument.multitouch_area()), (None, None));
        }
    }

    #[test]
    fn touchpad_y_is_high_at_top_and_low_at_bottom_in_all_three_modes() {
        for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar] {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            for (y, velocity, expression, time) in [(0.0, 127, 127, 0), (1.0, 1, 0, 20)] {
                pad(&mut instrument, Some((0.5, y)), time);
                assert_eq!(out.notes(), [(60, velocity)], "{mode}");
                assert_eq!(instrument.pressure, if mode.is_speed_bow() { 0 } else { expression });
                pad(&mut instrument, None, time + 10);
                assert_eq!(out.notes(), [(60, 0)]);
            }
        }
    }

    #[test]
    fn console_navigates_with_numpad_keys_and_changes_play_mode_without_playing_scales() {
        use crate::console::ConsoleKey;
        let (mut instrument, out) = setup(BowModeView::Off);
        // Disabled pads leave the scale unchanged.
        instrument.process_key_event("primary", 0x61, KeyPressState::Down);
        instrument.process_key_event("primary", 0x61, KeyPressState::Up);
        assert!(instrument.scale.is_none());

        instrument.toggle_console();
        assert!(instrument.view_model().console.active);
        for code in [0x61, 0x6A, 0x6B] {
            assert!(instrument.process_key_event("primary", code, KeyPressState::Down));
            instrument.process_key_event("primary", code, KeyPressState::Up);
        }

        assert!(instrument.scale.is_none(), "Numpad must not change scale inside the console");
        let view = instrument.view_model().console;
        assert_eq!(view.breadcrumb, "computharp > play mode");
        assert_eq!(view.entries.len(), BowModeView::ALL.len());
        assert!(view.entries[0].current && view.cursor == 0);

        // Digit n selects and activates entry n without needing Enter.
        instrument.process_key_event("primary", 0x63, KeyPressState::Down);
        assert_eq!(instrument.view_model().console.cursor, 2);
        assert_eq!(instrument.bow_mode, BowModeView::Pad);
        let view = instrument.view_model().console;
        assert!(view.entries[2].current);

        // Arrows wrap; Backspace goes back; out of range digits are ignored.
        instrument.process_key_event("primary", 0x26, KeyPressState::Down);
        assert_eq!(instrument.view_model().console.cursor, 1);
        assert_eq!(instrument.bow_mode, BowModeView::Pad, "Arrows only select");
        instrument.console_input(ConsoleKey::Digit(9));
        assert_eq!(instrument.view_model().console.cursor, 1);
        instrument.process_key_event("primary", 0x08, KeyPressState::Down);
        assert_eq!(instrument.view_model().console.breadcrumb, "computharp");
        instrument.process_key_event("primary", 0x26, KeyPressState::Down);
        assert_eq!(instrument.view_model().console.cursor, 9, "Up from the first entry wraps to Transparency");
        instrument.console_input(ConsoleKey::Digit(8));
        assert_eq!(instrument.view_model().console.breadcrumb, "computharp > keyboard");

        // Backspace goes back and the main Return enters, like their numpad equivalents.
        instrument.process_key_event("primary", 0x08, KeyPressState::Down);
        instrument.process_key_event("primary", 0x08, KeyPressState::Up);
        instrument.process_key_event("primary", 0x0D, KeyPressState::Down);
        instrument.process_key_event("primary", 0x0D, KeyPressState::Up);
        assert_eq!(instrument.view_model().console.breadcrumb, "computharp > keyboard", "Return enters the selected entry");
        assert!(!instrument.alt_selector, "Return must not arm the scale selector in the terminal");
        instrument.process_key_event("primary", 0x08, KeyPressState::Down);
        instrument.process_key_event("primary", 0x08, KeyPressState::Up);
        assert_eq!(instrument.view_model().console.breadcrumb, "computharp");

        // Leaving restores normal arrow and numpad behavior.
        instrument.toggle_console();
        assert!(!instrument.view_model().console.active);
        instrument.process_key_event("primary", 0x61, KeyPressState::Down);
        assert!(instrument.scale.is_none());
        assert!(out.notes().is_empty(), "Console navigation must not sound notes");
    }

    #[test]
    fn contextual_console_preview_tracks_long_choice_lists_and_selection() {
        use crate::console::ConsoleKey;
        let (mut instrument, _) = setup(BowModeView::Pad);
        instrument.toggle_console();
        instrument.console_input(ConsoleKey::Digit(6));
        instrument.console_input(ConsoleKey::Digit(2));
        let preview = instrument.console_view().preview;
        assert_eq!(preview.title, "SCALE / MODE");
        assert_eq!(preview.entries.len(), 24);
        assert_eq!(preview.entries[preview.selected], "Major (Ionian)");
    }

    #[test]
    fn music_menu_selects_roots_modes_layouts_and_clamped_rules() {
        use crate::layout::LayoutPreset;
        use crate::music::{AbsNotes, ScaleCodes};
        let (mut instrument, _) = setup(BowModeView::Off);
        instrument.set_console_active(true);
        let press = |instrument: &mut Instrument, code: u16| {
            instrument.process_key_event("primary", code, KeyPressState::Down);
            instrument.process_key_event("primary", code, KeyPressState::Up);
        };
        let (right, minus, down, enter) = (0x27, 0x6D, 0x28, crate::input::NUMPAD_ENTER);
        let view = |instrument: &Instrument| instrument.view_model().console;
        press(&mut instrument, 0x66);
        assert_eq!(view(&instrument).breadcrumb, "computharp > music");
        assert_eq!(view(&instrument).entries[0].value.as_deref(), Some("off"));

        // Choosing a mode while the scale is off is remembered for the next root.
        press(&mut instrument, down);
        press(&mut instrument, right);
        assert!(instrument.scale.is_none());
        assert_eq!(view(&instrument).entries[1].value.as_deref(), Some("Dorian"));
        press(&mut instrument, 0x26);
        press(&mut instrument, right);
        assert_eq!(instrument.scale, Some(crate::music::Scale::new(AbsNotes::C, ScaleCodes::Dorian)));
        press(&mut instrument, right);
        assert_eq!(instrument.view_model().scale.unwrap().name, "C# dorian");
        press(&mut instrument, minus);
        press(&mut instrument, minus);
        assert!(instrument.scale.is_none());
        press(&mut instrument, minus);
        assert_eq!(instrument.scale.unwrap().root, AbsNotes::B, "Minus from off wraps to B");

        // Cycling modes wraps through every scale, ending on chromatic then major again.
        press(&mut instrument, down);
        for _ in 0..ScaleCodes::ALL.len() {
            press(&mut instrument, right);
        }
        assert_eq!(instrument.scale.unwrap().code, ScaleCodes::Dorian);
        press(&mut instrument, minus);
        press(&mut instrument, minus);
        assert_eq!(instrument.scale.unwrap().code, ScaleCodes::Chrom);

        press(&mut instrument, down);
        press(&mut instrument, right);
        assert_eq!(instrument.layout_preset(), LayoutPreset::AccordionC);
        press(&mut instrument, enter);
        assert_eq!(instrument.layout_preset(), LayoutPreset::AccordionB);
        press(&mut instrument, minus);
        press(&mut instrument, minus);
        assert_eq!(instrument.layout_preset(), LayoutPreset::Computharp);

        press(&mut instrument, down);
        let note = |instrument: &Instrument| instrument.view_model().primary_keyboard.rows[0][1].midi_note;
        let before = note(&instrument);
        press(&mut instrument, right);
        assert_eq!((instrument.h_rule, instrument.v_rule), (2, 3));
        assert_ne!(note(&instrument), before, "Interval rules must retune the keys");
        for _ in 0..10 {
            press(&mut instrument, right);
        }
        assert_eq!(instrument.h_rule, 7);
        press(&mut instrument, down);
        for _ in 0..20 {
            press(&mut instrument, right);
        }
        assert_eq!(instrument.v_rule, 12);
        for _ in 0..30 {
            press(&mut instrument, minus);
        }
        assert_eq!(instrument.v_rule, -12);
        assert_eq!(view(&instrument).entries[4].value.as_deref(), Some("-12"));
    }

    #[test]
    fn last_pressed_note_tracks_effective_pitch_without_selectors_or_menu_keys() {
        use crate::music::MidiNotes;
        for mode in [BowModeView::Off, BowModeView::Pad] {
            let (mut instrument, _) = setup(mode);
            assert_eq!(instrument.view_model().last_note, None);
            instrument.primary_keyboard.transp = 2;
            instrument.primary_keyboard.octave = 1;
            key(&mut instrument, 0x20, KeyPressState::Down);
            assert_eq!(instrument.view_model().last_note, None);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            assert_eq!(instrument.view_model().last_note, MidiNotes::from_pitch_value(62));
            key(&mut instrument, 0x5A, KeyPressState::Up);
            assert_eq!(instrument.view_model().last_note, MidiNotes::from_pitch_value(62));
            instrument.process_key_event("secondary", 0x58, KeyPressState::Down);
            instrument.process_key_event("secondary", 0x58, KeyPressState::Up);
            assert_eq!(instrument.view_model().last_note, MidiNotes::from_pitch_value(49));
            key(&mut instrument, 0xA3, KeyPressState::Down);
            key(&mut instrument, 0x43, KeyPressState::Down);
            key(&mut instrument, 0x43, KeyPressState::Up);
            key(&mut instrument, 0xA3, KeyPressState::Up);
            assert_eq!(instrument.view_model().last_note, MidiNotes::from_pitch_value(49));
            instrument.set_console_active(true);
            key(&mut instrument, 0x63, KeyPressState::Down);
            assert_eq!(instrument.view_model().last_note, MidiNotes::from_pitch_value(49));
        }
    }

    #[test]
    fn layout_presets_generate_the_expected_notes_on_both_keyboards() {
        use crate::layout::LayoutPreset;
        let (mut instrument, _) = setup(BowModeView::Off);
        for (preset, pitches) in [
            (LayoutPreset::Computharp, [[60, 61, 62], [63, 64, 65], [66, 67, 68]]),
            (LayoutPreset::AccordionC, [[60, 63, 66], [61, 64, 67], [62, 65, 68]]),
            (LayoutPreset::AccordionB, [[60, 63, 66], [59, 62, 65], [58, 61, 64]]),
            (LayoutPreset::GuitarBass, [[60, 61, 62], [65, 66, 67], [70, 71, 72]]),
            (LayoutPreset::WickiHayden, [[60, 62, 64], [65, 67, 69], [70, 72, 74]]),
            (LayoutPreset::ViolinMandolin, [[60, 61, 62], [67, 68, 69], [74, 75, 76]]),
            (LayoutPreset::Grub, [[60, 64, 68], [59, 63, 67], [58, 62, 66]]),
        ] {
            instrument.set_layout_preset(preset).unwrap();
            assert_eq!(instrument.view_model().layout_preset, preset);
            for keyboard in [&instrument.primary_keyboard, &instrument.secondary_keyboard] {
                for (row, expected) in pitches.into_iter().enumerate() {
                    assert_eq!(keyboard.note_keys[row].iter().take(3)
                        .map(|key| key.midi_note.pitch_value()).collect::<Vec<_>>(), expected);
                }
            }
        }
        instrument.set_rules(-1, -2).unwrap();
        assert_eq!(instrument.layout_preset(), LayoutPreset::Customized);
        assert_eq!(instrument.primary_keyboard.note_keys[0][1].midi_note.pitch_value(), 59);
        assert_eq!(instrument.secondary_keyboard.note_keys[1][0].midi_note.pitch_value(), 58);
    }

    #[test]
    fn row_offsets_change_each_row_and_presets_restore_defaults() {
        use crate::layout::LayoutPreset;
        let (mut instrument, _) = setup(BowModeView::Off);
        let offsets = [-12, 1, -2, 3, 12];
        instrument.set_layout(1, 3, offsets).unwrap();
        for keyboard in [&instrument.primary_keyboard, &instrument.secondary_keyboard] {
            for (row, offset) in offsets.into_iter().enumerate() {
                assert_eq!(keyboard.note_keys[row][0].midi_note.pitch_value(), 60 + row as i32 * 3 + offset);
                assert_eq!(keyboard.note_keys[row][1].midi_note.pitch_value(), 61 + row as i32 * 3 + offset);
            }
        }
        assert_eq!(instrument.layout_preset(), LayoutPreset::Customized);
        assert!(instrument.set_layout(2, 3, [0, 0, 13, 0, 0]).is_err());
        assert_eq!((instrument.h_rule, instrument.row_offsets), (1, offsets));
        instrument.set_rules(2, 3).unwrap();
        assert_eq!(instrument.row_offsets, offsets);
        instrument.set_layout_preset(LayoutPreset::Computharp).unwrap();
        assert_eq!(instrument.row_offsets, [0; 5]);
        assert_eq!(instrument.layout_preset(), LayoutPreset::Computharp);
        instrument.set_layout(1, 3, [0, 1, 0, 0, 0]).unwrap();
        instrument.set_layout_preset(LayoutPreset::Computharp).unwrap();
        assert_eq!(instrument.row_offsets, [0; 5]);
    }

    #[test]
    fn row_offsets_retune_held_notes_in_keyboard_and_pad_modes() {
        for mode in [BowModeView::Off, BowModeView::Pad] {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x41, KeyPressState::Down);
            instrument.process_key_event("secondary", 0x41, KeyPressState::Down);
            if mode == BowModeView::Pad { touch(&mut instrument, 90, 0); }
            out.take();
            instrument.set_layout(1, 3, [0, 2, 0, 0, 0]).unwrap();
            let messages = out.notes();
            assert!(messages.contains(&(63, 0)));
            assert!(messages.iter().any(|&(note, velocity)| note == 65 && velocity > 0));
            key(&mut instrument, 0x41, KeyPressState::Up);
            assert_eq!(out.notes(), if cfg!(target_os = "linux") { vec![(65, 0)] } else { vec![] });
            instrument.process_key_event("secondary", 0x41, KeyPressState::Up);
            assert!(out.notes().contains(&(65, 0)));
        }
    }

    #[test]
    fn row_offset_silences_a_held_note_that_crosses_the_midi_limit() {
        let (mut instrument, out) = setup(BowModeView::Off);
        instrument.master_pitch = 12;
        instrument.set_layout(1, 3, [1, 0, 0, 0, 0]).unwrap();
        key(&mut instrument, 0x5A, KeyPressState::Down);
        assert_eq!(out.notes(), [(13, 127)]);
        instrument.set_layout(1, 3, [-1, 0, 0, 0, 0]).unwrap();
        assert_eq!(out.notes(), [(13, 0)]);
        key(&mut instrument, 0x5A, KeyPressState::Up);
        instrument.set_layout(1, 3, [0; 5]).unwrap();
        assert!(out.notes().is_empty());
    }

    #[test]
    fn changing_interval_presets_retunes_held_keys_without_stuck_notes() {
        use crate::layout::LayoutPreset;
        for mode in [BowModeView::Off, BowModeView::Pad] {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x58, KeyPressState::Down);
            instrument.process_key_event("secondary", 0x41, KeyPressState::Down);
            if mode == BowModeView::Pad {
                touch(&mut instrument, 90, 0);
            }
            instrument.set_layout_preset(LayoutPreset::AccordionB).unwrap();
            assert!(instrument.notes_on.contains(&crate::music::MidiNotes::from_pitch_value(63).unwrap()));
            assert!(instrument.notes_on.contains(&crate::music::MidiNotes::from_pitch_value(59).unwrap()));
            assert!(!instrument.notes_on.contains(&crate::music::MidiNotes::from_pitch_value(61).unwrap()));
            assert!(out.notes().contains(&(61, 0)));
            key(&mut instrument, 0x58, KeyPressState::Up);
            instrument.process_key_event("secondary", 0x41, KeyPressState::Up);
            assert!(instrument.notes_on.is_empty(), "{mode}");
            assert!(out.notes().contains(&(59, 0)));
        }
    }

    #[test]
    fn opening_the_console_stops_touch_and_clears_selector_state() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        touch(&mut instrument, 90, 0);
        assert_eq!(out.notes(), [(60, 90)]);
        key(&mut instrument, 0xA3, KeyPressState::Down);
        assert!(instrument.alt_selector);
        instrument.set_console_active(true);
        assert_eq!(out.notes(), [(60, 0)]);
        assert!(!instrument.alt_selector);
        midi(&mut instrument, [0x80, 36, 0], 10);
        instrument.set_console_active(false);
        assert!(out.take().iter().all(|event| !matches!(event, Output::Note(_, v) if *v > 0)));
    }

    #[test]
    fn equivalent_pfp_and_touchpad_gestures_produce_the_same_notes_and_levels() {
        for (pfp_mode, touchpad_mode) in [
            (BowModeView::Bow, BowModeView::Bow),
            (BowModeView::Pad, BowModeView::Pad),
            (BowModeView::Guitar, BowModeView::Guitar),
        ] {
            for border in [0, 10, 25] {
                let (mut pfp, pfp_out) = setup(pfp_mode);
                let (mut touchpad, touchpad_out) = setup(touchpad_mode);
                let settings = TouchpadSettings {
                    sensitivity: 0.3, smoothing_ms: 300, border_deadzone_percent: border,
                    ..Default::default()
                };
                pfp.configure_touchpad(settings).unwrap();
                touchpad.configure_touchpad(settings).unwrap();
                key(&mut pfp, 0x5A, KeyPressState::Down);
                key(&mut touchpad, 0x5A, KeyPressState::Down);
                let position = |x: u8, y: u8| (f64::from(x) / 127.0, 1.0 - f64::from(y) / 127.0);
                midi(&mut pfp, [0xB0, 40, 64], 0);
                midi(&mut pfp, [0xB0, 41, 80], 0);
                midi(&mut pfp, [0x90, 36, 100], 0);
                pad(&mut touchpad, Some(position(64, 80)), 0);
                assert_eq!(pfp_out.take(), touchpad_out.take(), "{pfp_mode}, border {border}: onset");

                for (x, y, time) in [(65, 81, 20), (66, 82, 40), (70, 87, 70), (6, 120, 90), (120, 6, 110)] {
                    midi(&mut pfp, [0xB0, 40, x], time);
                    midi(&mut pfp, [0xB0, 41, y], time);
                    pad(&mut touchpad, Some(position(x, y)), time);
                    pfp.tick_pfp(Duration::from_millis(time));
                    touchpad.tick_pfp(Duration::from_millis(time));
                    assert_eq!(pfp.pressure, touchpad.pressure, "{pfp_mode}, border {border}, t={time}");
                    assert_eq!(pfp.surface(ControlSource::Pmp).modulation,
                        touchpad.surface(ControlSource::Touchpad).modulation, "{pfp_mode}, border {border}");
                    assert_eq!(pfp_out.notes(), touchpad_out.notes());
                }
                key(&mut pfp, 0x58, KeyPressState::Down);
                key(&mut touchpad, 0x58, KeyPressState::Down);
                assert_eq!(pfp_out.take(), touchpad_out.take(), "New-note velocities and string ownership must match");
                key(&mut pfp, 0x58, KeyPressState::Up);
                key(&mut touchpad, 0x58, KeyPressState::Up);
                assert_eq!(pfp_out.take(), touchpad_out.take(), "Key-release and sustain behavior must match");

                pfp.set_touchpad_border_deadzone(5).unwrap();
                touchpad.set_touchpad_border_deadzone(5).unwrap();
                midi(&mut pfp, [0xB0, 40, 120], 130);
                midi(&mut pfp, [0xB0, 41, 6], 130);
                pad(&mut touchpad, Some(position(120, 6)), 130);
                pfp.tick_pfp(Duration::from_millis(130));
                touchpad.tick_pfp(Duration::from_millis(130));
                assert_eq!(pfp.pressure, touchpad.pressure);
                if pfp_mode.is_speed_bow() {
                    assert_eq!(pfp.pressure, 0, "Live border changes must not create motion");
                }
                assert!(pfp_out.notes().is_empty());
                assert!(touchpad_out.notes().is_empty());
                midi(&mut pfp, [0x80, 36, 0], 140);
                pad(&mut touchpad, None, 140);
                assert_eq!(pfp_out.take(), touchpad_out.take(), "Lift must stop notes and reset controls identically");
            }
        }
    }

    #[test]
    fn pfp_accepts_fresh_coordinates_before_onset_and_repeated_note_on_preserves_touch() {
        for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar] {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            midi(&mut instrument, [0xB0, 40, 32], 0);
            midi(&mut instrument, [0xB0, 41, 90], 0);
            assert!(out.take().is_empty(), "Coordinates alone must not start a touch");
            midi(&mut instrument, [0x90, 36, 100], 20);
            assert_eq!(out.notes(), [(60, 90)], "{mode}");
            midi(&mut instrument, [0x90, 36, 127], 21);
            assert!(out.take().is_empty(), "Repeated Note On must not restart notes or clear expression");
            key(&mut instrument, 0x5A, KeyPressState::Up);
            assert_eq!(out.notes(), vec![(60, 0)]);
            midi(&mut instrument, [0x90, 36, 127], 23);
            assert!(out.take().is_empty(), "Repeated Note On must not restart released keys");
            midi(&mut instrument, [0x80, 37, 0], 24);
            assert!(out.take().is_empty());
            midi(&mut instrument, [0x90, 36, 0], 25);
            assert!(out.notes().is_empty());
            key(&mut instrument, 0x5A, KeyPressState::Down);
            midi(&mut instrument, [0x90, 36, 100], 30);
            assert!(out.notes().is_empty(), "Lift must discard the previous touch's coordinates");
            midi(&mut instrument, [0xB0, 41, 95], 31);
            assert_eq!(out.notes(), [(60, 95)]);
        }
    }

    #[test]
    fn touchpad_border_deadzone_saturates_both_axes_and_rescales_the_interior() {
        for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar] {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            instrument.set_touchpad_border_deadzone(10).unwrap();
            for (position, x, y, time) in [
                ((0.05, 0.05), 0, 127, 0),
                ((0.10, 0.10), 0, 127, 20),
                ((0.90, 0.90), 127, 0, 40),
                ((0.95, 0.95), 127, 0, 60),
                ((0.30, 0.70), 32, 32, 80),
                ((0.50, 0.50), 64, 64, 100),
            ] {
                pad(&mut instrument, Some(position), time);
                let events = out.take();
                assert!(events.contains(&Output::Note(60, y.max(1))), "{mode}: {position:?}: {events:?}");
                if !mode.is_speed_bow() {
                    assert_eq!(instrument.pressure, y);
                    assert_eq!(instrument.pfp.surface.modulation, x);
                }
                pad(&mut instrument, None, time + 10);
                assert_eq!(out.notes(), [(60, 0)]);
            }
            instrument.set_touchpad_border_deadzone(25).unwrap();
            pad(&mut instrument, Some((0.25, 0.25)), 120);
            assert_eq!(out.notes(), [(60, 127)]);
            pad(&mut instrument, None, 130);
            out.take();
            pad(&mut instrument, Some((0.75, 0.75)), 140);
            assert_eq!(out.notes(), [(60, 1)]);
        }
    }

    #[test]
    fn deadzone_borders_and_live_changes_do_not_create_artificial_bow_motion() {
        let (mut instrument, out) = setup(BowModeView::Bow);
        instrument.set_touchpad_border_deadzone(10).unwrap();
        key(&mut instrument, 0x5A, KeyPressState::Down);
        pad(&mut instrument, Some((0.02, 0.02)), 0);
        assert_eq!(out.notes(), [(60, 127)]);
        pad(&mut instrument, Some((0.08, 0.08)), 20);
        instrument.tick_pfp(Duration::from_millis(20));
        assert_eq!(instrument.pressure, 0, "Movement entirely inside a saturated border is not bow motion");
        assert!(out.notes().is_empty());
        pad(&mut instrument, Some((0.30, 0.50)), 40);
        pad(&mut instrument, Some((0.35, 0.50)), 60);
        instrument.tick_pfp(Duration::from_millis(60));
        assert!(instrument.pressure > 0);
        out.take();
        instrument.set_touchpad_border_deadzone(20).unwrap();
        pad(&mut instrument, Some((0.35, 0.50)), 80);
        instrument.tick_pfp(Duration::from_millis(80));
        assert_eq!(instrument.pressure, 0);
        assert!(out.notes().is_empty(), "Changing the border must not retrigger held notes");
        assert_eq!(instrument.notes_on.len(), 1);
        let before = instrument.touchpad_settings();
        assert!(instrument.set_touchpad_border_deadzone(26).is_err());
        assert_eq!(instrument.touchpad_settings(), before);

        let (mut instrument, out) = setup(BowModeView::Pad);
        instrument.set_touchpad_border_deadzone(25).unwrap();
        key(&mut instrument, 0x5A, KeyPressState::Down);
        touch(&mut instrument, 20, 0);
        assert_eq!(out.notes(), [(60, 1)], "PMP must use the shared border saturation");
        instrument.set_touchpad_border_deadzone(10).unwrap();
        midi(&mut instrument, [0xB0, 41, 30], 10);
        assert_eq!(instrument.pressure, 22);
        assert!(out.notes().is_empty(), "Surface setting changes must not reset PMP touch");
    }

    #[test]
    fn touchpad_pad_and_guitar_use_y_expression_and_velocity_with_optional_x_modulation() {
        for mode in [BowModeView::Pad, BowModeView::Guitar] {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            assert!(out.take().is_empty());
            pad(&mut instrument, Some((32.0 / 127.0, 1.0 - 50.0 / 127.0)), 0);
            assert_eq!(out.take(), [
                Output::Modulation(0), Output::Expression(50),
                Output::Modulation(32), Output::Note(60, 50),
            ]);
            pad(&mut instrument, Some((95.0 / 127.0, 1.0 - 100.0 / 127.0)), 10);
            assert_eq!(out.take(), [Output::Expression(100), Output::Modulation(95)]);
            key(&mut instrument, 0x58, KeyPressState::Down);
            let notes = if mode.is_guitar() { vec![(60, 0), (61, 100)] }
                else { vec![(61, 100)] };
            assert_eq!(out.notes(), notes);
            instrument.set_pfp_vibrato(false);
            pad(&mut instrument, Some((1.0, 1.0 - 100.0 / 127.0)), 20);
            assert_eq!(out.take(), [Output::Modulation(0)]);
            instrument.set_pfp_vibrato(true);
            assert_eq!(out.take(), [Output::Modulation(127)]);
            pad(&mut instrument, Some((1.0, 1.0)), 30);
            key(&mut instrument, 0x56, KeyPressState::Down);
            assert!(out.notes().contains(&(63, 1)));
            pad(&mut instrument, None, 40);
            assert!(instrument.notes_on.is_empty());
            assert_eq!(instrument.pressure, 0);
            assert!(out.take().contains(&Output::Modulation(0)));
        }
    }

    #[test]
    fn guitar_has_no_implicit_sustain_even_for_legacy_polyphonic_presets() {
        for source in ControlSource::ALL {
            let (mut instrument, out) = setup(BowModeView::Guitar);
            instrument.set_guitar_voicing(GuitarVoicing::FullPolyphony);
            for code in [0x5A, 0x58, 0x41] {
                key(&mut instrument, code, KeyPressState::Down);
            }
            instrument.process_key_event("secondary", 0x58, KeyPressState::Down);
            assert!(out.notes().is_empty(), "Keys alone must not start notes");
            if source == ControlSource::Pmp { touch(&mut instrument, 80, 0); }
            else { pad(&mut instrument, Some((0.5, 1.0 - 80.0 / 127.0)), 0); }
            assert_eq!(out.notes(), if cfg!(target_os = "linux") {
                vec![(61, 80), (63, 80), (61, 80)]
            } else { vec![(61, 80), (63, 80)] }, "{source}");
            key(&mut instrument, 0x58, KeyPressState::Up);
            assert_eq!(out.notes(), if cfg!(target_os = "linux") {
                vec![(61, 0), (60, 80)]
            } else { vec![(60, 80)] }, "The released row falls back to its still-held key");
            key(&mut instrument, 0x5A, KeyPressState::Up);
            assert_eq!(out.notes(), [(60, 0)]);
            instrument.process_key_event("secondary", 0x58, KeyPressState::Up);
            key(&mut instrument, 0x41, KeyPressState::Up);
            let mut stopped = out.notes();
            stopped.sort();
            assert_eq!(stopped, [(61, 0), (63, 0)]);
            assert!(instrument.notes_on.is_empty());
            key(&mut instrument, 0x5A, KeyPressState::Down);
            key(&mut instrument, 0x5A, KeyPressState::Up);
            assert_eq!(out.notes(), [(60, 80), (60, 0)]);
            key(&mut instrument, 0x42, KeyPressState::Down);
            assert_eq!(out.notes(), [(64, 80)]);
            key(&mut instrument, 0x42, KeyPressState::Up);
            assert_eq!(out.notes(), [(64, 0)]);
            if source == ControlSource::Pmp { midi(&mut instrument, [0x80, 36, 0], 10); }
            else { pad(&mut instrument, None, 10); }
            assert!(out.notes().is_empty());
            assert!(instrument.notes_on.is_empty());
            if source == ControlSource::Pmp { touch(&mut instrument, 80, 20); }
            else { pad(&mut instrument, Some((0.5, 0.5)), 20); }
            assert!(out.notes().is_empty(), "A fresh touch must not revive released keys");
        }
    }

    #[test]
    fn all_touch_modes_use_cc11_and_restore_expression_when_switched_off() {
        for mode in BowModeView::ALL.into_iter().filter(|mode| mode.is_touch_gated()) {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            if mode.is_touch_gated() {
                pad(&mut instrument, Some((0.2, 0.5)), 0);
                pad(&mut instrument, Some((0.3, 0.6)), 20);
            } else {
                touch(&mut instrument, 50, 0);
                midi(&mut instrument, [0xB0, 41, 100], 10);
            }
            instrument.tick_pfp(Duration::from_millis(20));
            let events = out.take();
            assert!(events.iter().any(|event| matches!(event, Output::Expression(1..=127))), "{mode}");
            assert!(!events.iter().any(|event| matches!(event, Output::Pressure(_))), "{mode}");
            instrument.set_bow_mode(BowModeView::Off);
            assert!(instrument.notes_on.is_empty());
            assert!(out.take().contains(&Output::Expression(127)));
        }
    }

    #[test]
    fn touchpad_speed_is_time_based_sensitive_and_does_not_retrigger() {
        for (sensitivity, minimum, maximum) in [(1.0, 63, 64), (2.0, 126, 127)] {
            let (mut instrument, out) = setup(BowModeView::Bow);
            instrument.set_touchpad_sensitivity(sensitivity).unwrap();
            key(&mut instrument, 0x5A, KeyPressState::Down);
            pad(&mut instrument, Some((0.2, 0.5)), 0);
            instrument.tick_pfp(Duration::ZERO);
            assert_eq!(instrument.pressure, 0);
            out.take();
            pad(&mut instrument, Some((0.21, 0.5)), 20);
            instrument.tick_pfp(Duration::from_millis(20));
            assert!((minimum..=maximum).contains(&instrument.pressure), "{}", instrument.pressure);
            // Reverse direction with the same speed; expression changes, not note onset.
            pad(&mut instrument, Some((0.2, 0.5)), 40);
            instrument.tick_pfp(Duration::from_millis(40));
            assert!((minimum..=maximum).contains(&instrument.pressure));
            assert!(out.notes().is_empty());
            instrument.tick_pfp(Duration::from_millis(140));
            assert_eq!(instrument.pressure, 0);
            assert_eq!(instrument.notes_on.len(), 1);
        }
    }

    #[test]
    fn pad_speed_mapping_starts_on_first_movement_and_stops() {
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        for source in ControlSource::ALL {
            let (mut instrument, _) = setup(BowModeView::Pad);
            instrument.configure_mapping_cards(BowModeView::Pad, source, Some(vec![
                MappingCard { source: MappingSource::Speed, target: MappingTarget::Gate,
                    ..MappingCard::default() },
            ])).unwrap();
            if source == ControlSource::Touchpad {
                pad(&mut instrument, Some((0.2, 0.5)), 0);
                pad(&mut instrument, Some((0.21, 0.5)), 20);
            } else {
                touch(&mut instrument, 64, 0);
                midi(&mut instrument, [0xB0, 40, 1], 20);
            }
            assert!(instrument.surface(source).mapping.value(MappingTarget::Gate).unwrap() > 0);
            instrument.tick_pfp(Duration::from_millis(120));
            assert_eq!(instrument.surface(source).mapping.value(MappingTarget::Gate), Some(0));
        }
    }

    #[test]
    fn pad_speed_mapping_matches_bow_for_sub_midi_step_movement() {
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        let speeds = [BowModeView::Bow, BowModeView::Pad].map(|mode| {
            let (mut instrument, _) = setup(mode);
            instrument.configure_mapping_cards(mode, ControlSource::Touchpad, Some(vec![
                MappingCard { source: MappingSource::Speed, target: MappingTarget::Gate,
                    ..MappingCard::default() },
            ])).unwrap();
            pad(&mut instrument, Some((0.2, 0.5)), 0);
            pad(&mut instrument, Some((0.201, 0.5)), 20);
            instrument.surface(ControlSource::Touchpad).mapping.value(MappingTarget::Gate).unwrap()
        });
        assert!(speeds[0] > 0);
        assert_eq!(speeds[0], speeds[1]);
    }

    #[test]
    fn multiplayer_finger_cc_gates_notes_and_blocks_stale_contact_after_panic() {
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        let (mut instrument, out) = setup(BowModeView::Pad);
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.configure_pfp(PfpConfig { fingers_cc: Some(50), distance_cc: Some(51),
            area_cc: Some(52), ..Default::default() }).unwrap();
        instrument.configure_mapping_cards(BowModeView::Pad, ControlSource::Pmp, Some(vec![
            MappingCard { source: MappingSource::Area, target: MappingTarget::Gate, ..Default::default() },
            MappingCard { source: MappingSource::Y, target: MappingTarget::Velocity, ..Default::default() },
        ])).unwrap();
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Down);
        out.take();
        midi(&mut instrument, [0x90, 36, 100], 0);
        midi(&mut instrument, [0xB0, 41, 90], 1);
        assert!(out.notes().is_empty(), "PMP note messages do not gate multiplayer");
        midi(&mut instrument, [0xB0, 50, 1], 2);
        assert_eq!(out.notes(), [(60, 90)]);
        midi(&mut instrument, [0xB0, 50, 2], 3);
        assert!(out.notes().is_empty(), "additional fingers do not retrigger");
        midi(&mut instrument, [0xB0, 50, 3], 3);
        midi(&mut instrument, [0xB0, 52, 0], 3);
        assert_eq!(instrument.surface(ControlSource::Pmp).mapping.value(MappingTarget::Gate), Some(0));
        instrument.midi_panic();
        assert_eq!(out.notes(), [(60, 0)]);
        midi(&mut instrument, [0xB0, 50, 3], 4);
        midi(&mut instrument, [0xB0, 41, 90], 5);
        assert!(out.notes().is_empty());
        midi(&mut instrument, [0xB0, 50, 0], 6);
        assert_eq!(instrument.surface(ControlSource::Pmp).midi_position, [None; 2]);
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Up);
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Down);
        midi(&mut instrument, [0xB0, 41, 80], 7);
        midi(&mut instrument, [0xB0, 50, 1], 7);
        assert_eq!(out.notes(), [(60, 80)]);
        midi(&mut instrument, [0xB0, 50, 0], 9);
        assert_eq!(out.notes(), [(60, 0)]);
    }

    #[test]
    fn multiplayer_reports_missing_finger_cc_without_triggering_notes() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Down);
        out.take();
        midi(&mut instrument, [0xB0, 41, 90], 0);
        midi(&mut instrument, [0x90, 36, 100], 1);
        assert!(out.notes().is_empty());
        assert!(instrument.pfp.error.as_deref().is_some_and(|error| error.contains("Fingers CC")));
    }

    #[test]
    fn pmp_multitouch_samples_require_matching_finger_count_and_accept_zero() {
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        let (mut instrument, _) = setup(BowModeView::Pad);
        instrument.configure_pfp(PfpConfig { fingers_cc: Some(50), distance_cc: Some(51),
            area_cc: Some(52), ..Default::default() }).unwrap();
        instrument.configure_mapping_cards(BowModeView::Pad, ControlSource::Pmp, Some(vec![
            MappingCard { source: MappingSource::Distance, target: MappingTarget::Gate, ..Default::default() },
            MappingCard { source: MappingSource::Area, target: MappingTarget::Velocity, ..Default::default() },
        ])).unwrap();
        touch(&mut instrument, 80, 0);
        midi(&mut instrument, [0xB0, 51, 40], 3);
        assert_eq!(instrument.surface(ControlSource::Pmp).mapping.value(MappingTarget::Gate), None);
        midi(&mut instrument, [0xB0, 50, 2], 4);
        midi(&mut instrument, [0xB0, 51, 0], 5);
        assert_eq!(instrument.surface(ControlSource::Pmp).mapping.value(MappingTarget::Gate), Some(0));
        midi(&mut instrument, [0xB0, 50, 3], 6);
        midi(&mut instrument, [0xB0, 52, 0], 7);
        assert_eq!(instrument.surface(ControlSource::Pmp).mapping.value(MappingTarget::Velocity), Some(0));
        midi(&mut instrument, [0xB0, 50, 2], 8);
        assert_eq!(instrument.pfp.input.distance, None, "distance must be fresh after area");
        midi(&mut instrument, [0xB0, 51, 42], 9);
        midi(&mut instrument, [0x80, 36, 0], 10);
        assert_eq!(instrument.pfp.input.distance, None, "release must discard old geometry");
    }

    #[test]
    fn touchpad_smoothing_rejects_brief_speed_spikes_and_resets_on_lift() {
        let (mut instrument, _) = setup(BowModeView::Bow);
        pad(&mut instrument, Some((0.1, 0.5)), 0);
        for step in 1..=50 {
            pad(&mut instrument, Some((0.1 + step as f64 * 0.005, 0.5)), step * 10);
            instrument.tick_pfp(Duration::from_millis(step * 10));
        }
        let steady = instrument.pressure;
        assert!((62..=64).contains(&steady), "{steady}");
        pad(&mut instrument, Some((0.5, 0.5)), 510);
        instrument.tick_pfp(Duration::from_millis(510));
        assert!(instrument.pressure > steady);
        assert!(instrument.pressure - steady <= 10, "A single speed spike must not jump pressure");
        pad(&mut instrument, None, 511);
        assert_eq!(instrument.pressure, 0);
        pad(&mut instrument, Some((0.9, 0.9)), 520);
        instrument.tick_pfp(Duration::from_millis(520));
        assert_eq!(instrument.pressure, 0, "A new touch must not inherit filtered pressure");
    }

    #[test]
    fn touchpad_smoothing_is_adjustable_during_a_touch_without_retriggering() {
        for (milliseconds, minimum, maximum) in [(10, 55, 57), (500, 8, 10)] {
            let (mut instrument, out) = setup(BowModeView::Bow);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            pad(&mut instrument, Some((0.2, 0.5)), 0);
            pad(&mut instrument, Some((0.201, 0.5)), 20);
            out.take();
            instrument.set_touchpad_smoothing(milliseconds).unwrap();
            pad(&mut instrument, Some((0.211, 0.5)), 40);
            instrument.tick_pfp(Duration::from_millis(40));
            assert!((minimum..=maximum).contains(&instrument.pressure), "{}", instrument.pressure);
            assert!(out.notes().is_empty());
            assert_eq!(instrument.notes_on.len(), 1);
            assert!(instrument.set_touchpad_smoothing(0).is_err());
            assert!(instrument.set_touchpad_smoothing(501).is_err());
            pad(&mut instrument, None, 41);
            assert_eq!(instrument.pressure, 0);
            assert_eq!(out.notes().len(), 1);
        }
    }

    #[test]
    fn touchpad_first_motion_seeds_pressure_even_with_heavy_smoothing() {
        let (mut instrument, _) = setup(BowModeView::Bow);
        instrument.set_touchpad_smoothing(500).unwrap();
        for start in [0, 1000] {
            pad(&mut instrument, Some((0.2, 0.5)), start);
            pad(&mut instrument, Some((0.2, 0.5)), start + 10);
            instrument.tick_pfp(Duration::from_millis(start + 10));
            assert_eq!(instrument.pressure, 0, "Contact alone must not produce pressure");
            pad(&mut instrument, Some((0.22, 0.5)), start + 20);
            assert_eq!(instrument.pressure, 127, "The first fast motion must not ramp from zero");
            pad(&mut instrument, Some((0.2201, 0.5)), start + 30);
            instrument.tick_pfp(Duration::from_millis(start + 30));
            assert!(instrument.pressure >= 120, "Subsequent samples must be smoothed");
            pad(&mut instrument, None, start + 31);
            assert_eq!(instrument.pressure, 0);
        }
    }

    #[test]
    fn touchpad_speed_uses_expression_and_lift_resets_it_without_aftertouch() {
        let (mut instrument, out) = setup(BowModeView::Bow);
        pad(&mut instrument, Some((0.2, 0.5)), 0);
        pad(&mut instrument, Some((0.22, 0.5)), 20);
        let events = out.take();
        assert!(events.contains(&Output::Expression(127)));
        assert!(!events.iter().any(|event| matches!(event, Output::Pressure(_) | Output::Modulation(1..=127))));
        pad(&mut instrument, None, 21);
        assert!(out.take().contains(&Output::Expression(0)));
        instrument.set_bow_mode(BowModeView::Off);
        assert!(out.take().contains(&Output::Expression(127)),
            "Leaving Touchpad bow must not leave the synth muted for other modes");
    }

    #[test]
    fn touchpad_is_independent_of_midi_mapping_and_mode_changes_stop_notes() {
        let (mut instrument, out) = setup(BowModeView::Bow);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        pad(&mut instrument, Some((0.1, 0.8)), 0);
        let onset = out.notes();
        touch(&mut instrument, 20, 1);
        instrument.reset_pfp_input();
        instrument.configure_pfp(PfpConfig { channel: 2, x_cc: 20, y_cc: 21, ..PfpConfig::default() }).unwrap();
        assert!(out.notes().is_empty());
        assert_eq!(instrument.notes_on.len(), 1);
        instrument.set_bow_mode(BowModeView::Pad);
        assert_eq!(out.notes(), vec![(onset[0].0, 0)]);
        assert!(instrument.notes_on.is_empty());
        assert_eq!(instrument.pressure, 0);
        pad(&mut instrument, Some((0.5, 0.5)), 10);
        assert_eq!(out.notes(), [(60, 64)]);
    }

    #[test]
    fn invalid_touchpad_input_stops_the_touch_and_reports_an_error() {
        let (mut instrument, out) = setup(BowModeView::Bow);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        pad(&mut instrument, Some((0.1, 0.8)), 0);
        out.take();
        assert!(instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: Some((f64::NAN, 0.5)), contacts: Vec::new(), at: Duration::from_millis(10),
        }).is_err());
        assert!(instrument.notes_on.is_empty());
        assert_eq!(out.notes().len(), 1);
        assert!(instrument.set_touchpad_sensitivity(f64::NAN).is_err());
        assert!(instrument.set_touchpad_sensitivity(0.0).is_err());
    }

    #[test]
    fn midi_activity_counts_unmapped_and_short_messages_and_flashes_for_250_ms() {
        let (mut instrument, out) = setup(BowModeView::Off);
        assert!(!instrument.view_model().pfp_input.is_receiving(Duration::ZERO));
        midi(&mut instrument, [0xB4, 74, 96], 10);
        midi(&mut instrument, [0xB4, 74, 96], 20);
        let input = instrument.view_model().pfp_input;
        assert_eq!(input.received_count, 2);
        assert_eq!(input.last_message, Some([0xB4, 74, 96]));
        assert_eq!(input.last_message_len, 3);
        assert_eq!((input.x, input.y), (None, None));
        assert!(input.is_receiving(Duration::from_millis(269)));
        assert!(!input.is_receiving(Duration::from_millis(270)));
        instrument.process_pfp_midi(&[0xD2, 99], Duration::from_millis(300));
        assert_eq!(instrument.view_model().pfp_input.last_message_len, 2);
        instrument.process_pfp_midi(&[0xF8], Duration::from_millis(301));
        let input = instrument.view_model().pfp_input;
        assert_eq!(input.received_count, 4);
        assert_eq!(input.last_message, Some([0xF8, 0, 0]));
        assert_eq!(input.last_message_len, 1);
        assert!(out.take().is_empty());
        instrument.reset_pfp_input();
        let input = instrument.view_model().pfp_input;
        assert_eq!(input.received_count, 0);
        assert!(input.last_message.is_none());
        assert!(!input.is_receiving(Duration::from_millis(302)));
    }

    #[test]
    fn raw_monitor_works_without_a_pfp_mode_and_filters_the_applied_mapping() {
        let (mut instrument, out) = setup(BowModeView::Off);
        instrument.configure_pfp(PfpConfig { channel: 3, x_cc: 20, y_cc: 21, ..PfpConfig::default() }).unwrap();
        midi(&mut instrument, [0xB0, 20, 100], 0);
        midi(&mut instrument, [0xB2, 40, 100], 1);
        midi(&mut instrument, [0xB2, 20, 128], 2);
        instrument.process_pfp_midi(&[0xB2, 20], Duration::from_millis(3));
        assert!(instrument.view_model().pfp_input.x.is_none());
        midi(&mut instrument, [0xB2, 20, 0], 4);
        midi(&mut instrument, [0xB2, 21, 127], 5);
        midi(&mut instrument, [0x92, 55, 101], 6);
        let input = instrument.view_model().pfp_input;
        assert_eq!((input.x, input.y, input.note, input.velocity),
            (Some(0), Some(127), Some(55), Some(101)));
        midi(&mut instrument, [0x82, 56, 64], 7);
        assert_eq!(instrument.view_model().pfp_input.note, Some(55));
        midi(&mut instrument, [0x82, 55, 64], 8);
        let input = instrument.view_model().pfp_input;
        assert_eq!((input.x, input.y, input.note, input.velocity),
            (Some(0), Some(127), None, Some(101)));
        midi(&mut instrument, [0x92, 60, 75], 9);
        midi(&mut instrument, [0x92, 60, 0], 10);
        let input = instrument.view_model().pfp_input;
        assert_eq!((input.note, input.velocity), (None, Some(75)));
        assert!(out.take().is_empty());
    }

    #[test]
    fn raw_monitor_is_independent_of_musical_timeout_and_clears_on_input_reset() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        midi(&mut instrument, [0xB0, 41, 90], 0);
        midi(&mut instrument, [0x90, 36, 111], 21);
        instrument.tick_pfp(Duration::from_millis(42));
        midi(&mut instrument, [0xB0, 41, 127], 43);
        let input = instrument.view_model().pfp_input;
        assert_eq!((input.note, input.velocity, input.y),
            (Some(36), Some(111), Some(127)));
        assert!(out.notes().is_empty());
        assert!(instrument.pfp.error.is_some());
        midi(&mut instrument, [0x80, 36, 0], 44);
        midi(&mut instrument, [0x90, 36, 111], 64);
        midi(&mut instrument, [0xB0, 41, 50], 65);
        assert_eq!(out.notes(), [(60, 50)]);
        assert_eq!(instrument.view_model().pfp_input.velocity, Some(111));
        instrument.set_bow_mode(BowModeView::Off);
        assert_eq!(instrument.view_model().pfp_input.y, Some(50));
        instrument.configure_pfp(PfpConfig { channel: 4, x_cc: 30, y_cc: 31, ..PfpConfig::default() }).unwrap();
        let input = instrument.view_model().pfp_input;
        assert_eq!((input.x, input.y, input.note, input.velocity), (None, None, None, None));
        assert_eq!((input.config.channel, input.config.x_cc, input.config.y_cc), (4, 30, 31));
        midi(&mut instrument, [0xB3, 30, 63], 70);
        midi(&mut instrument, [0xB3, 31, 0], 71);
        midi(&mut instrument, [0x93, 36, 99], 72);
        instrument.reset_pfp_input();
        let input = instrument.view_model().pfp_input;
        assert_eq!((input.x, input.y, input.note, input.velocity), (None, None, None, None));
        assert_eq!(input.config.channel, 4);
    }

    #[test]
    fn bow_and_pad_gate_held_notes_and_allow_touch_before_keys() {
        for mode in [BowModeView::Bow, BowModeView::Pad] {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            assert!(out.notes().is_empty());
            touch(&mut instrument, 90, 0);
            assert_eq!(out.notes(), [(60, 90)]);
            key(&mut instrument, 0x5A, KeyPressState::Up);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            key(&mut instrument, 0x58, KeyPressState::Down);
            key(&mut instrument, 0x58, KeyPressState::Down);
            assert_eq!(out.notes(), [(60, 0), (60, 90), (61, 90)]);
            midi(&mut instrument, [0x80, 36, 0], 10);
            assert_eq!(out.notes(), [(60, 0), (61, 0)]);
            key(&mut instrument, 0x5A, KeyPressState::Up);
            key(&mut instrument, 0x58, KeyPressState::Up);
            touch(&mut instrument, 70, 20);
            assert!(out.notes().is_empty());
            key(&mut instrument, 0x56, KeyPressState::Down);
            assert_eq!(out.notes(), [(63, 70)]);
        }
    }

    #[test]
    fn guitar_rows_have_independent_last_key_priority_and_held_key_fallback() {
        for source in ControlSource::ALL {
            let (mut instrument, out) = setup(BowModeView::Guitar);
            for code in [0x5A, 0x58, 0x41, 0x53] {
                key(&mut instrument, code, KeyPressState::Down);
            }
            instrument.process_key_event("secondary", 0x5A, KeyPressState::Down);
            if source == ControlSource::Pmp { touch(&mut instrument, 80, 0); }
            else { pad(&mut instrument, Some((0.5, 1.0 - 80.0 / 127.0)), 0); }
            assert_eq!(out.notes(), [(61, 80), (64, 80), (60, 80)], "{source}");
            key(&mut instrument, 0x5A, KeyPressState::Down);
            assert!(out.notes().is_empty(), "Auto-repeat must not change last-key priority");
            key(&mut instrument, 0x58, KeyPressState::Up);
            assert_eq!(out.notes(), if cfg!(target_os = "linux") {
                vec![(61, 0), (60, 80)]
            } else { vec![(61, 0)] }, "Only KB1's string changes; KB2 retains its own note");
            key(&mut instrument, 0x53, KeyPressState::Up);
            assert_eq!(out.notes(), [(64, 0), (63, 80)], "Only the affected row should change");
            key(&mut instrument, 0x5A, KeyPressState::Up);
            assert_eq!(out.notes(), if cfg!(target_os = "linux") { vec![(60, 0)] } else { vec![] },
                "KB2's string remains on its own output");
            instrument.process_key_event("secondary", 0x5A, KeyPressState::Up);
            key(&mut instrument, 0x41, KeyPressState::Up);
            let mut stopped = out.notes();
            stopped.sort();
            assert_eq!(stopped, [(60, 0), (63, 0)]);
            assert!(instrument.notes_on.is_empty());
            key(&mut instrument, 0x42, KeyPressState::Down);
            assert_eq!(out.notes(), [(64, 80)]);
            key(&mut instrument, 0x42, KeyPressState::Down);
            key(&mut instrument, 0x42, KeyPressState::Up);
            assert_eq!(out.notes(), [(64, 0)], "An empty row stops immediately, even while touching");
            if source == ControlSource::Pmp { midi(&mut instrument, [0x80, 36, 0], 10); }
            else { pad(&mut instrument, None, 10); }
            assert!(out.notes().is_empty());
            if source == ControlSource::Pmp { touch(&mut instrument, 80, 20); }
            else { pad(&mut instrument, Some((0.5, 0.5)), 20); }
            assert!(out.notes().is_empty(), "A fresh touch must start with empty strings");
        }
    }

    #[test]
    fn guitar_priority_survives_mode_changes_and_keyboard_reassignment_clears_old_keys() {
        let (mut instrument, out) = setup(BowModeView::Off);
        key(&mut instrument, 0x58, KeyPressState::Down);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        instrument.set_bow_mode(BowModeView::Pad);
        touch(&mut instrument, 80, 0);
        instrument.set_bow_mode(BowModeView::Guitar);
        out.take();
        touch(&mut instrument, 90, 10);
        assert_eq!(out.notes(), [(60, 90)]);
        instrument.set_primary_device("replacement".into());
        assert_eq!(out.notes(), [(60, 0)]);
        touch(&mut instrument, 100, 20);
        assert!(out.notes().is_empty());
        instrument.process_key_event("replacement", 0x56, KeyPressState::Down);
        assert_eq!(out.notes(), [(63, 100)]);
    }

    #[test]
    fn bow_latches_onset_velocity_and_pressure_tracks_both_axes_then_reaches_zero() {
        for axis in [40, 41] {
            let (mut instrument, out) = setup(BowModeView::Bow);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            touch(&mut instrument, 50, 0);
            assert_eq!(out.notes(), [(60, 50)]);
            let start = if axis == 40 { 0 } else { 50 };
            midi(&mut instrument, [0xB0, axis, start + 10], 12);
            instrument.tick_pfp(Duration::from_millis(12));
            let pressure = instrument.view_model().pressure;
            assert!(pressure > 0 && pressure <= 127);
            assert!(out.take().contains(&Output::Expression(pressure)));
            // Reverse direction: speed, not signed velocity, controls pressure.
            midi(&mut instrument, [0xB0, axis, start], 22);
            instrument.tick_pfp(Duration::from_millis(22));
            assert!(instrument.pressure > 0);
            key(&mut instrument, 0x58, KeyPressState::Down);
            assert_eq!(out.notes(), [(61, 50)]);
            instrument.tick_pfp(Duration::from_millis(122));
            assert_eq!(instrument.view_model().pressure, 0);
            assert!(out.take().contains(&Output::Expression(0)));
        }
    }

    #[test]
    fn pad_and_guitar_use_current_y_and_optional_x_modulation() {
        for mode in [BowModeView::Pad, BowModeView::Guitar] {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            touch(&mut instrument, 50, 0);
            assert_eq!(out.take(), [Output::Modulation(0), Output::Expression(50), Output::Modulation(0), Output::Note(60, 50)]);
            midi(&mut instrument, [0xB0, 41, 100], 10);
            midi(&mut instrument, [0xB0, 40, 95], 11);
            assert_eq!(out.take(), [Output::Expression(100), Output::Modulation(95)]);
            key(&mut instrument, 0x58, KeyPressState::Down);
            let expected = if mode == BowModeView::Guitar {
                vec![(60, 0), (61, 100)]
            } else { vec![(61, 100)] };
            assert_eq!(out.notes(), expected);
            instrument.set_pfp_vibrato(false);
            midi(&mut instrument, [0xB0, 40, 127], 12);
            assert_eq!(out.take(), [Output::Modulation(0)]);
            instrument.set_pfp_vibrato(true);
            assert_eq!(out.take(), [Output::Modulation(127)]);
            midi(&mut instrument, [0xB0, 41, 0], 13);
            key(&mut instrument, 0x56, KeyPressState::Down);
            assert!(out.notes().contains(&(63, 1)));
            assert_eq!(instrument.pressure, 0);
            midi(&mut instrument, [0x90, 36, 0], 14);
            let events = out.take();
            assert!(events.contains(&Output::Modulation(0)));
            assert!(instrument.notes_on.is_empty());
        }
    }

    #[test]
    fn onset_requires_fresh_y_within_twenty_ms_and_recovers_on_next_touch() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        midi(&mut instrument, [0xB0, 41, 120], 0);
        midi(&mut instrument, [0x90, 36, 100], 21);
        midi(&mut instrument, [0xB1, 41, 90], 22);
        instrument.tick_pfp(Duration::from_millis(41));
        assert!(out.notes().is_empty());
        assert!(instrument.pfp.error.is_none());
        // A queued Y received too late must fail even before the next timer tick.
        midi(&mut instrument, [0xB0, 41, 90], 42);
        assert!(out.notes().is_empty());
        assert!(instrument.pfp.error.as_deref().unwrap().contains("20 ms"));
        midi(&mut instrument, [0x90, 36, 100], 50);
        midi(&mut instrument, [0xB0, 41, 0], 70);
        assert_eq!(out.notes(), [(60, 1)]);
        assert!(instrument.pfp.error.is_none());
        midi(&mut instrument, [0x80, 36, 0], 71);
        out.take();
        midi(&mut instrument, [0x90, 36, 100], 80);
        instrument.tick_pfp(Duration::from_millis(101));
        assert!(instrument.pfp.error.is_some());
        assert!(out.notes().is_empty());
    }

    #[test]
    fn configurable_channel_and_ccs_filter_input_and_reject_invalid_mappings() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        for config in [
            PfpConfig { channel: 0, x_cc: 40, y_cc: 41, ..PfpConfig::default() },
            PfpConfig { channel: 17, x_cc: 40, y_cc: 41, ..PfpConfig::default() },
            PfpConfig { channel: 1, x_cc: 128, y_cc: 41, ..PfpConfig::default() },
            PfpConfig { channel: 1, x_cc: 40, y_cc: 40, ..PfpConfig::default() },
            PfpConfig { fingers_cc: Some(40), ..PfpConfig::default() },
            PfpConfig { distance_cc: Some(50), area_cc: Some(50), ..PfpConfig::default() },
            PfpConfig { fingers_cc: Some(128), ..PfpConfig::default() },
        ] {
            assert!(instrument.configure_pfp(config).is_err());
        }
        instrument.configure_pfp(PfpConfig { channel: 3, x_cc: 20, y_cc: 21, ..PfpConfig::default() }).unwrap();
        key(&mut instrument, 0x5A, KeyPressState::Down);
        touch(&mut instrument, 100, 0);
        assert!(out.notes().is_empty());
        instrument.process_pfp_midi(&[0x92], Duration::ZERO);
        midi(&mut instrument, [0x92, 36, 100], 10);
        midi(&mut instrument, [0xB2, 41, 100], 11);
        midi(&mut instrument, [0xB2, 21, 128], 12);
        assert!(out.notes().is_empty());
        midi(&mut instrument, [0xB2, 21, 70], 13);
        assert_eq!(out.notes(), [(60, 70)]);
        midi(&mut instrument, [0x82, 37, 0], 14);
        assert!(out.notes().is_empty());
        midi(&mut instrument, [0x82, 36, 0], 15);
        assert_eq!(out.notes(), [(60, 0)]);
    }

    #[test]
    fn two_keyboards_share_pitches_without_premature_note_off_and_selectors_stay_silent() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Down);
        touch(&mut instrument, 90, 0);
        assert_eq!(out.notes(), if cfg!(target_os = "linux") { vec![(60, 90), (60, 90)] } else { vec![(60, 90)] });
        key(&mut instrument, 0x5A, KeyPressState::Up);
        assert_eq!(out.notes(), if cfg!(target_os = "linux") { vec![(60, 0)] } else { vec![] });
        key(&mut instrument, 0xA3, KeyPressState::Down);
        key(&mut instrument, 0x58, KeyPressState::Down);
        key(&mut instrument, 0xA3, KeyPressState::Up);
        key(&mut instrument, 0x58, KeyPressState::Up);
        assert!(out.notes().is_empty());
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Up);
        assert_eq!(out.notes(), [(60, 0)]);
    }

    #[test]
    fn transposition_and_octave_changes_do_not_leave_stuck_pfp_notes() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        touch(&mut instrument, 90, 0);
        out.take();
        key(&mut instrument, 0x27, KeyPressState::Down);
        key(&mut instrument, 0x20, KeyPressState::Down);
        key(&mut instrument, 0x20, KeyPressState::Up);
        key(&mut instrument, 0x5A, KeyPressState::Up);
        assert_eq!(out.notes(), [(60, 0), (61, 90), (61, 0), (49, 90),
            (49, 0), (61, 90), (61, 0)]);
        assert!(instrument.notes_on.is_empty());
    }

    #[test]
    fn mode_input_and_configuration_changes_stop_notes_and_clear_touch() {
        let (mut instrument, out) = setup(BowModeView::Pad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        touch(&mut instrument, 90, 0);
        midi(&mut instrument, [0xB0, 40, 70], 5);
        out.take();
        instrument.reset_pfp_touch();
        assert_eq!(out.take(), [Output::Modulation(0), Output::Note(60, 0), Output::Expression(0), Output::Modulation(0)]);
        midi(&mut instrument, [0xB0, 41, 100], 10);
        assert!(out.notes().is_empty());
        touch(&mut instrument, 90, 20);
        out.take();
        instrument.configure_pfp(PfpConfig::default()).unwrap();
        assert!(out.notes().contains(&(60, 0)));
        touch(&mut instrument, 90, 30);
        out.take();
        instrument.set_bow_mode(BowModeView::Off);
        assert!(out.notes().contains(&(60, 0)));
        midi(&mut instrument, [0x90, 36, 100], 40);
        midi(&mut instrument, [0xB0, 41, 100], 41);
        assert!(out.notes().is_empty());
        assert_eq!(instrument.pressure, 127);
    }
}
