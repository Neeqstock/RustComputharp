use std::time::Duration;

use crate::keyboard::{KeyboardId, KeyPressState};
use crate::music::MidiNotes;
use crate::view_model::{BowModeView, GuitarVoicing};
use crate::Instrument;
use crate::input::TouchpadFrame;

const ONSET_TIMEOUT: Duration = Duration::from_millis(20);
const STOP_TIMEOUT: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchpadSettings {
    pub sensitivity: f64,
    pub smoothing_ms: u16,
    pub border_deadzone_percent: u16,
}

impl Default for TouchpadSettings {
    fn default() -> Self {
        Self { sensitivity: 1.0, smoothing_ms: 80, border_deadzone_percent: 0 }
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
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PfpConfig {
    pub channel: u8,
    pub x_cc: u8,
    pub y_cc: u8,
}

impl Default for PfpConfig {
    fn default() -> Self {
        Self { channel: 1, x_cc: 40, y_cc: 41 }
    }
}

impl PfpConfig {
    pub fn validate(self) -> Result<(), String> {
        if !(1..=16).contains(&self.channel) {
            return Err("PFP MIDI channel must be between 1 and 16".into());
        }
        if self.x_cc > 127 || self.y_cc > 127 || self.x_cc == self.y_cc {
            return Err("PFP X/Y CCs must be distinct numbers between 0 and 127".into());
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
    guitar_latched: Vec<(KeyboardId, u16)>,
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
    touchpad_settings: TouchpadSettings,
    bow_seeded_at: Option<Duration>,
    expression_reset: bool,
    modulation_reset: bool,
    guitar_voicing: GuitarVoicing,
}

impl Default for PfpState {
    fn default() -> Self {
        Self {
            input: PfpInputMonitor::default(),
            vibrato: true,
            error: None,
            held: Vec::new(),
            guitar_latched: Vec::new(),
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
            touchpad_settings: TouchpadSettings::default(),
            bow_seeded_at: None,
            expression_reset: true,
            modulation_reset: true,
            guitar_voicing: GuitarVoicing::default(),
        }
    }
}

impl Instrument {
    pub fn guitar_voicing(&self) -> GuitarVoicing {
        self.pfp.guitar_voicing
    }

    pub fn set_guitar_voicing(&mut self, voicing: GuitarVoicing) {
        if self.pfp.guitar_voicing != voicing {
            self.pfp.guitar_voicing = voicing;
            if self.bow_mode.is_guitar() {
                self.sync_pfp_notes();
            }
        }
    }

    pub fn output_mapping(&self, mode: BowModeView) -> crate::midi::OutputMapping {
        mode.output_mapping_index().map_or_else(Default::default, |index| self.output_mappings[index])
    }

    pub fn output_mappings(&self) -> [crate::midi::OutputMapping; 6] {
        self.output_mappings
    }

    pub fn configure_output_mapping(
        &mut self, mode: BowModeView, mapping: crate::midi::OutputMapping,
    ) -> Result<(), String> {
        mapping.validate()?;
        let index = mode.output_mapping_index()
            .ok_or("Select a PFP or touchpad play mode to map MIDI output")?;
        if mode == self.bow_mode {
            self.reset_pfp_touch();
            self.midi_port.set_output_mapping(mapping)?;
        }
        self.output_mappings[index] = mapping;
        Ok(())
    }

    pub fn set_bow_mode(&mut self, mode: BowModeView) {
        if mode == self.bow_mode {
            return;
        }
        let pfp_transition = mode.is_touch_gated() || self.bow_mode.is_touch_gated();
        if pfp_transition {
            self.reset_pfp_touch();
            for note in self.notes_on.drain(..) {
                self.midi_port.note_off(note.pitch_value() as u8);
            }
            for note in self.drone_notes.drain(..) {
                self.midi_port.note_off(note.pitch_value() as u8);
            }
        }
        if let Err(error) = self.midi_port.set_output_mapping(self.output_mapping(mode)) {
            eprintln!("{error}");
            self.pfp.error = Some(error);
            return;
        }
        self.bow_mode = mode;
        self.pressure = if mode == BowModeView::Off { 127 } else { 0 };
        if pfp_transition {
            if mode == BowModeView::Off {
                self.midi_port.set_expression(127);
            } else {
                self.midi_port.reset_expression();
            }
            self.midi_port.reset_modulation();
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
        if self.bow_mode.is_pfp() {
            self.reset_pfp_touch();
        }
        self.pfp.input = PfpInputMonitor {
            config: self.pfp.input.config,
            ..PfpInputMonitor::default()
        };
    }

    pub fn set_pfp_vibrato(&mut self, enabled: bool) {
        self.pfp.vibrato = enabled;
        self.update_pfp_modulation();
    }

    /// Also used when changing or losing the MIDI input.
    pub fn reset_pfp_touch(&mut self) {
        if self.bow_mode.is_touch_gated() {
            for note in self.notes_on.drain(..) {
                self.midi_port.note_off(note.pitch_value() as u8);
            }
            if self.pressure != 0 || self.output_mapping(self.bow_mode).expression
                == crate::midi::OutputDestination::PitchBend
            {
                self.midi_port.reset_expression();
            }
            self.pressure = 0;
            self.midi_port.reset_modulation();
        }
        self.pfp.touch_note = None;
        self.pfp.pending_since = None;
        self.pfp.midi_position = [None; 2];
        self.pfp.active = false;
        self.pfp.guitar_latched.clear();
        self.pfp.x = Axis::default();
        self.pfp.y = Axis::default();
        self.pfp.smoothed_pressure = 0.0;
        self.pfp.bow_seeded_at = None;
        self.pfp.last_tick = None;
        self.pfp.modulation = 0;
        self.pfp.expression_reset = true;
        self.pfp.modulation_reset = true;
    }

    pub(crate) fn pfp_key(&mut self, id: KeyboardId, code: u16, state: KeyPressState) {
        let key = (id, code);
        match state {
            KeyPressState::Down if !self.pfp.held.contains(&key) => {
                self.pfp.held.push(key);
                if self.pfp.active && self.bow_mode.is_guitar() {
                    self.pfp.guitar_latched.retain(|latched| *latched != key);
                    self.pfp.guitar_latched.push(key);
                }
            }
            KeyPressState::Up => self.pfp.held.retain(|held| *held != key),
            _ => {}
        }
    }

    pub(crate) fn pfp_keyboard_changed(&mut self, id: KeyboardId) {
        if self.bow_mode.is_touch_gated() {
            self.reset_pfp_touch();
        }
        self.pfp.held.retain(|(keyboard, _)| *keyboard != id);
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
            + if self.octave_pedal { self.octave_pedal_rule } else { 0 }).map(|note| (note, row))
    }

    pub(crate) fn sync_pfp_notes(&mut self) {
        if !self.pfp.active {
            return;
        }
        let mut desired = Vec::new();
        let mut strings: Vec<(KeyboardId, usize, u16, MidiNotes)> = Vec::new();
        let mut latched = Vec::new();
        let guitar = self.bow_mode.is_guitar();
        let row_monophony = guitar
            && self.pfp.guitar_voicing == GuitarVoicing::RowMonophony;
        // Held keys override a string's sustained key; empty strings keep their last selection.
        for &(id, code) in self.pfp.guitar_latched.iter().filter(|_| guitar).chain(&self.pfp.held) {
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
                    if !desired.contains(&note) {
                        desired.push(note);
                    }
                    if guitar && !latched.contains(&(id, code)) {
                        latched.push((id, code));
                    }
                }
            }
        }
        for (id, _, code, note) in strings {
            latched.push((id, code));
            if !desired.contains(&note) {
                desired.push(note);
            }
        }
        if guitar {
            self.pfp.guitar_latched = latched;
        }
        self.notes_on.retain(|note| {
            if desired.contains(note) { true } else {
                self.midi_port.note_off(note.pitch_value() as u8);
                false
            }
        });
        let velocity = if self.bow_mode.is_speed_bow() {
            self.pfp.onset_velocity
        } else {
            self.pfp.y.sample.map_or(self.pfp.onset_velocity, |(y, _)| (y as u8).max(1))
        };
        for note in desired {
            if !self.notes_on.contains(&note) {
                self.midi_port.note_on(note.pitch_value() as u8, velocity);
                self.notes_on.push(note);
            }
        }
    }

    /// `at` is the event's receive time on the same monotonic clock as `tick_pfp`.
    pub fn process_pfp_midi(&mut self, message: &[u8], at: Duration) {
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
        let [status, data1, data2] = *message else { return };
        let config = self.pfp.input.config;
        if status & 0x0F != config.channel - 1
            || data1 > 127 || data2 > 127
        {
            return;
        }
        let input = &mut self.pfp.input;
        match status & 0xF0 {
            0x90 if data2 > 0 => {
                input.note = Some(data1);
                input.velocity = Some(data2);
            }
            0x80 | 0x90 if input.note == Some(data1) => input.note = None,
            0xB0 if data1 == config.x_cc => input.x = Some(data2),
            0xB0 if data1 == config.y_cc => input.y = Some(data2),
            _ => {}
        }
        if !self.bow_mode.is_pfp() {
            return;
        }
        if self.check_pfp_onset_timeout(at) && status & 0xF0 != 0x90 {
            return;
        }
        match status & 0xF0 {
            0x90 if data2 > 0 => {
                if self.pfp.touch_note == Some(data1) {
                    return;
                }
                let position = self.pfp.midi_position.map(|sample| {
                    sample.filter(|(_, time)| at.saturating_sub(*time) <= ONSET_TIMEOUT)
                });
                self.reset_pfp_touch();
                self.pfp.error = None;
                self.pfp.touch_note = Some(data1);
                self.pfp.pending_since = Some(at);
                self.pfp.midi_position = position;
                self.process_surface_position(
                    position[0].map(|(x, _)| x), position[1].map(|(y, _)| y), at,
                );
            }
            0x80 | 0x90 if self.pfp.touch_note == Some(data1) => self.reset_pfp_touch(),
            0xB0 if data1 == config.x_cc || data1 == config.y_cc => {
                let x_axis = data1 == config.x_cc;
                let value = f64::from(data2) / 127.0;
                // Preserve PFP's musical-Y convention in the shared top-to-bottom surface.
                let value = if x_axis { value } else { 1.0 - value };
                self.pfp.midi_position[if x_axis { 0 } else { 1 }] = Some((value, at));
                if self.pfp.touch_note.is_some() {
                    self.process_surface_position(
                        x_axis.then_some(value), (!x_axis).then_some(value), at,
                    );
                }
            }
            _ => {}
        }
    }

    fn check_pfp_onset_timeout(&mut self, at: Duration) -> bool {
        if self.pfp.pending_since.is_some_and(|start| at.saturating_sub(start) > ONSET_TIMEOUT) {
            self.reset_pfp_touch();
            let error = "PFP: no fresh Y within 20 ms of touch onset; check the Y CC and channel";
            eprintln!("{error}");
            self.pfp.error = Some(error.into());
            return true;
        }
        false
    }

    pub fn tick_pfp(&mut self, at: Duration) {
        if !self.bow_mode.is_touch_gated() {
            return;
        }
        self.check_pfp_onset_timeout(at);
        if !self.pfp.active || !self.bow_mode.is_speed_bow() {
            return;
        }
        let elapsed = self.pfp.last_tick.map_or(0.0, |last| at.saturating_sub(last).as_secs_f64());
        self.pfp.last_tick = Some(at);
        let sensitivity = self.pfp.touchpad_settings.sensitivity;
        let target = (self.pfp.x.decayed_speed(at).hypot(self.pfp.y.decayed_speed(at))
            * sensitivity).min(127.0);
        let smoothing_seconds = f64::from(self.pfp.touchpad_settings.smoothing_ms) / 1000.0;
        self.pfp.smoothed_pressure += (target - self.pfp.smoothed_pressure)
            * (1.0 - (-elapsed / smoothing_seconds).exp());
        let stopped = [&self.pfp.x, &self.pfp.y].iter().all(|axis| {
            axis.moved_at.is_none_or(|last| at.saturating_sub(last) >= STOP_TIMEOUT)
        });
        if stopped {
            self.pfp.smoothed_pressure = 0.0;
        }
        self.set_pfp_pressure(self.pfp.smoothed_pressure.round().clamp(0.0, 127.0) as u8);
    }

    fn set_pfp_pressure(&mut self, pressure: u8) {
        if self.pressure != pressure || (self.pfp.expression_reset
            && self.output_mapping(self.bow_mode).expression == crate::midi::OutputDestination::PitchBend)
        {
            self.pressure = pressure;
            self.midi_port.set_expression(pressure);
            self.pfp.expression_reset = false;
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

    pub fn touchpad_settings(&self) -> TouchpadSettings {
        self.pfp.touchpad_settings
    }

    pub fn configure_touchpad(&mut self, settings: TouchpadSettings) -> Result<(), String> {
        settings.validate()?;
        if self.bow_mode.is_touch_gated()
            && self.pfp.touchpad_settings.border_deadzone_percent != settings.border_deadzone_percent
        {
            // Changing the coordinate scale must not be interpreted as bow motion.
            self.pfp.x = Axis::default();
            self.pfp.y = Axis::default();
            self.pfp.bow_seeded_at = None;
            self.pfp.smoothed_pressure = 0.0;
            self.pfp.last_tick = None;
        }
        self.pfp.touchpad_settings = settings;
        Ok(())
    }

    pub fn process_touchpad(&mut self, frame: TouchpadFrame) -> Result<(), String> {
        if !self.bow_mode.is_touchpad() {
            return Ok(());
        }
        let Some((x, y)) = frame.position else {
            if self.pfp.active {
                self.reset_pfp_touch();
            }
            return Ok(());
        };
        if !x.is_finite() || !y.is_finite() || !(0.0..=1.0).contains(&x)
            || !(0.0..=1.0).contains(&y)
        {
            self.reset_pfp_touch();
            return Err("Touchpad supplied invalid coordinates".into());
        }
        if !self.pfp.active {
            self.reset_pfp_touch();
        }
        self.process_surface_position(Some(x), Some(y), frame.at);
        Ok(())
    }

    fn process_surface_position(&mut self, x: Option<f64>, y: Option<f64>, at: Duration) {
        let border = f64::from(self.pfp.touchpad_settings.border_deadzone_percent) / 100.0;
        let normalize = |position: f64| ((position - border) / (1.0 - 2.0 * border)).clamp(0.0, 1.0);
        let x = x.map(normalize);
        let y = y.map(|position| 1.0 - normalize(position));
        if !self.pfp.active {
            if let Some(y) = y {
                self.pfp.onset_velocity = (y * 127.0).round().max(1.0) as u8;
                self.pfp.active = true;
                self.pfp.pending_since = None;
                self.pfp.last_tick = Some(at);
            }
        }
        let bow = self.bow_mode.is_speed_bow();
        let value = |position: f64| if bow { position * 127.0 } else { (position * 127.0).round() };
        if let Some(x) = x {
            self.pfp.x.update(value(x), at);
        }
        if let Some(y) = y {
            self.pfp.y.update(value(y), at);
        }
        if !self.pfp.active {
            return;
        }
        if !bow {
            if let Some(y) = y {
                self.set_pfp_pressure(value(y) as u8);
            }
            self.update_pfp_modulation();
        } else if (self.pfp.bow_seeded_at.is_none()
            || self.pfp.bow_seeded_at == Some(at))
            && (self.pfp.x.moved_at.is_some() || self.pfp.y.moved_at.is_some())
        {
            // MIDI can deliver the two axes separately at the same frame timestamp.
            let pressure = (self.pfp.x.speed.hypot(self.pfp.y.speed)
                * self.pfp.touchpad_settings.sensitivity).min(127.0);
            self.pfp.smoothed_pressure = pressure;
            self.pfp.bow_seeded_at = Some(at);
            self.pfp.last_tick = Some(at);
            self.set_pfp_pressure(pressure.round() as u8);
        }
        self.sync_pfp_notes();
    }

    fn update_pfp_modulation(&mut self) {
        if !self.bow_mode.is_touch_gated() {
            return;
        }
        let active = self.pfp.vibrato && !self.bow_mode.is_speed_bow()
            && (self.pfp.touch_note.is_some() || self.pfp.active);
        if !active {
            if !self.pfp.modulation_reset {
                self.midi_port.reset_modulation();
            }
            self.pfp.modulation = 0;
            self.pfp.modulation_reset = true;
            return;
        }
        let Some((x, _)) = self.pfp.x.sample else { return };
        let value = x as u8;
        if self.pfp.modulation != value || (self.pfp.modulation_reset
            && self.output_mapping(self.bow_mode).modulation == crate::midi::OutputDestination::PitchBend)
        {
            self.midi_port.set_modulation(value);
            self.pfp.modulation = value;
            self.pfp.modulation_reset = false;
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

    #[derive(Clone, Default)]
    struct RecordingMidi(Arc<Mutex<Vec<Output>>>);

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
    }

    impl MidiPort for RecordingMidi {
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
        (instrument, midi)
    }

    fn key(instrument: &mut Instrument, code: u16, state: KeyPressState) {
        instrument.process_key_event("primary", code, state);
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
        instrument.process_touchpad(TouchpadFrame {
            position, at: Duration::from_millis(ms),
        }).unwrap();
    }

    #[test]
    fn touchpad_gates_keys_and_latches_onset_velocity_until_lift() {
        let (mut instrument, out) = setup(BowModeView::Touchpad);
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
    fn touchpad_y_is_high_at_top_and_low_at_bottom_in_all_three_modes() {
        for mode in [BowModeView::Touchpad, BowModeView::TouchpadPad, BowModeView::TouchpadGuitar] {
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
    fn equivalent_pfp_and_touchpad_gestures_produce_the_same_notes_and_levels() {
        for (pfp_mode, touchpad_mode) in [
            (BowModeView::PfpBow, BowModeView::Touchpad),
            (BowModeView::PfpPad, BowModeView::TouchpadPad),
            (BowModeView::PfpGuitar, BowModeView::TouchpadGuitar),
        ] {
            for border in [0, 10, 25] {
                let (mut pfp, pfp_out) = setup(pfp_mode);
                let (mut touchpad, touchpad_out) = setup(touchpad_mode);
                let settings = TouchpadSettings {
                    sensitivity: 0.3, smoothing_ms: 300, border_deadzone_percent: border,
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
                    assert_eq!(pfp.pfp.modulation, touchpad.pfp.modulation, "{pfp_mode}, border {border}");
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
        for mode in [BowModeView::PfpBow, BowModeView::PfpPad, BowModeView::PfpGuitar] {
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
            assert_eq!(out.notes(), if mode.is_guitar() { vec![] } else { vec![(60, 0)] });
            midi(&mut instrument, [0x90, 36, 127], 23);
            assert!(out.take().is_empty(), "Repeated Note On must not interrupt guitar sustain");
            midi(&mut instrument, [0x80, 37, 0], 24);
            assert!(out.take().is_empty());
            midi(&mut instrument, [0x90, 36, 0], 25);
            assert_eq!(out.notes(), if mode.is_guitar() { vec![(60, 0)] } else { vec![] });
            key(&mut instrument, 0x5A, KeyPressState::Down);
            midi(&mut instrument, [0x90, 36, 100], 30);
            assert!(out.notes().is_empty(), "Lift must discard the previous touch's coordinates");
            midi(&mut instrument, [0xB0, 41, 95], 31);
            assert_eq!(out.notes(), [(60, 95)]);
        }
    }

    #[test]
    fn touchpad_border_deadzone_saturates_both_axes_and_rescales_the_interior() {
        for mode in [BowModeView::Touchpad, BowModeView::TouchpadPad, BowModeView::TouchpadGuitar] {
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
                    assert_eq!(instrument.pfp.modulation, x);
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
        let (mut instrument, out) = setup(BowModeView::Touchpad);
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

        let (mut instrument, out) = setup(BowModeView::PfpPad);
        instrument.set_touchpad_border_deadzone(25).unwrap();
        key(&mut instrument, 0x5A, KeyPressState::Down);
        touch(&mut instrument, 20, 0);
        assert_eq!(out.notes(), [(60, 1)], "PFP must use the shared border saturation");
        instrument.set_touchpad_border_deadzone(10).unwrap();
        midi(&mut instrument, [0xB0, 41, 30], 10);
        assert_eq!(instrument.pressure, 22);
        assert!(out.notes().is_empty(), "Surface setting changes must not reset PFP touch");
    }

    #[test]
    fn touchpad_pad_and_guitar_use_y_expression_and_velocity_with_optional_x_modulation() {
        for mode in [BowModeView::TouchpadPad, BowModeView::TouchpadGuitar] {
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
    fn guitar_full_polyphony_sustains_all_played_notes_until_touch_lifts() {
        for mode in [BowModeView::PfpGuitar, BowModeView::TouchpadGuitar] {
            let (mut instrument, out) = setup(mode);
            instrument.set_guitar_voicing(GuitarVoicing::FullPolyphony);
            for code in [0x5A, 0x58, 0x41] {
                key(&mut instrument, code, KeyPressState::Down);
            }
            instrument.process_key_event("secondary", 0x58, KeyPressState::Down);
            assert!(out.notes().is_empty(), "Keys alone must not start notes");
            if mode.is_pfp() { touch(&mut instrument, 80, 0); }
            else { pad(&mut instrument, Some((0.5, 1.0 - 80.0 / 127.0)), 0); }
            assert_eq!(out.notes(), [(60, 80), (61, 80), (63, 80)], "{mode}");
            key(&mut instrument, 0x58, KeyPressState::Up);
            assert!(out.notes().is_empty(), "Secondary keyboard still owns 61");
            key(&mut instrument, 0x5A, KeyPressState::Up);
            assert!(out.notes().is_empty(), "Released notes must sustain");
            instrument.process_key_event("secondary", 0x58, KeyPressState::Up);
            key(&mut instrument, 0x41, KeyPressState::Up);
            assert!(out.notes().is_empty());
            assert_eq!(instrument.notes_on.len(), 3);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            key(&mut instrument, 0x5A, KeyPressState::Up);
            assert!(out.notes().is_empty(), "A sustained pitch must not be retriggered");
            key(&mut instrument, 0x42, KeyPressState::Down);
            assert_eq!(out.notes(), [(64, 80)], "New keys must add to the sustained chord");
            key(&mut instrument, 0x42, KeyPressState::Up);
            assert!(out.notes().is_empty());
            if mode.is_pfp() { midi(&mut instrument, [0x80, 36, 0], 10); }
            else { pad(&mut instrument, None, 10); }
            assert_eq!(out.notes(), [(60, 0), (61, 0), (63, 0), (64, 0)]);
            assert!(instrument.notes_on.is_empty());
            if mode.is_pfp() { touch(&mut instrument, 80, 20); }
            else { pad(&mut instrument, Some((0.5, 0.5)), 20); }
            assert!(out.notes().is_empty(), "A fresh touch must not revive released keys");
        }
    }

    #[test]
    fn all_touch_modes_use_cc11_and_restore_expression_when_switched_off() {
        for mode in BowModeView::ALL.into_iter().filter(|mode| mode.is_touch_gated()) {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            if mode.is_touchpad() {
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
            let (mut instrument, out) = setup(BowModeView::Touchpad);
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
    fn touchpad_smoothing_rejects_brief_speed_spikes_and_resets_on_lift() {
        let (mut instrument, _) = setup(BowModeView::Touchpad);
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
            let (mut instrument, out) = setup(BowModeView::Touchpad);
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
        let (mut instrument, _) = setup(BowModeView::Touchpad);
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
        let (mut instrument, out) = setup(BowModeView::Touchpad);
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
        let (mut instrument, out) = setup(BowModeView::Touchpad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        pad(&mut instrument, Some((0.1, 0.8)), 0);
        let onset = out.notes();
        touch(&mut instrument, 20, 1);
        instrument.reset_pfp_input();
        instrument.configure_pfp(PfpConfig { channel: 2, x_cc: 20, y_cc: 21 }).unwrap();
        assert!(out.notes().is_empty());
        assert_eq!(instrument.notes_on.len(), 1);
        instrument.set_bow_mode(BowModeView::PfpBow);
        assert_eq!(out.notes(), vec![(onset[0].0, 0)]);
        assert!(instrument.notes_on.is_empty());
        assert_eq!(instrument.pressure, 0);
        pad(&mut instrument, Some((0.5, 0.5)), 10);
        assert!(out.notes().is_empty());
    }

    #[test]
    fn invalid_touchpad_input_stops_the_touch_and_reports_an_error() {
        let (mut instrument, out) = setup(BowModeView::Touchpad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        pad(&mut instrument, Some((0.1, 0.8)), 0);
        out.take();
        assert!(instrument.process_touchpad(TouchpadFrame {
            position: Some((f64::NAN, 0.5)), at: Duration::from_millis(10),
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
        instrument.configure_pfp(PfpConfig { channel: 3, x_cc: 20, y_cc: 21 }).unwrap();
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
        let (mut instrument, out) = setup(BowModeView::PfpPad);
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
        instrument.configure_pfp(PfpConfig { channel: 4, x_cc: 30, y_cc: 31 }).unwrap();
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
        for mode in [BowModeView::PfpBow, BowModeView::PfpPad] {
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
    fn guitar_rows_have_independent_last_key_priority_fallback_and_sustain() {
        for mode in [BowModeView::PfpGuitar, BowModeView::TouchpadGuitar] {
            let (mut instrument, out) = setup(mode);
            for code in [0x5A, 0x58, 0x41, 0x53] {
                key(&mut instrument, code, KeyPressState::Down);
            }
            instrument.process_key_event("secondary", 0x5A, KeyPressState::Down);
            if mode.is_pfp() { touch(&mut instrument, 80, 0); }
            else { pad(&mut instrument, Some((0.5, 1.0 - 80.0 / 127.0)), 0); }
            assert_eq!(out.notes(), [(61, 80), (64, 80), (60, 80)], "{mode}");
            key(&mut instrument, 0x5A, KeyPressState::Down);
            assert!(out.notes().is_empty(), "Auto-repeat must not change last-key priority");
            key(&mut instrument, 0x58, KeyPressState::Up);
            assert_eq!(out.notes(), [(61, 0)], "Fallback to 60 must not retrigger its other owner");
            key(&mut instrument, 0x53, KeyPressState::Up);
            assert_eq!(out.notes(), [(64, 0), (63, 80)], "Only the affected row should change");
            key(&mut instrument, 0x5A, KeyPressState::Up);
            assert!(out.notes().is_empty(), "Another keyboard's string still owns 60");
            instrument.process_key_event("secondary", 0x5A, KeyPressState::Up);
            key(&mut instrument, 0x41, KeyPressState::Up);
            assert!(out.notes().is_empty(), "Each empty string must sustain its last note");
            assert_eq!(instrument.notes_on.len(), 2);
            key(&mut instrument, 0x42, KeyPressState::Down);
            assert_eq!(out.notes(), [(64, 80)], "Replacing one string must not silence another owner of 60");
            key(&mut instrument, 0x42, KeyPressState::Down);
            key(&mut instrument, 0x42, KeyPressState::Up);
            assert!(out.notes().is_empty(), "Released string must sustain its new selection");
            if mode.is_pfp() { midi(&mut instrument, [0x80, 36, 0], 10); }
            else { pad(&mut instrument, None, 10); }
            assert_eq!(out.notes(), [(60, 0), (63, 0), (64, 0)]);
            if mode.is_pfp() { touch(&mut instrument, 80, 20); }
            else { pad(&mut instrument, Some((0.5, 0.5)), 20); }
            assert!(out.notes().is_empty(), "A fresh touch must start with empty strings");
        }
    }

    #[test]
    fn guitar_sustained_chords_reconcile_voicing_and_clear_on_touch_resets() {
        for mode in [BowModeView::PfpGuitar, BowModeView::TouchpadGuitar] {
            let (mut instrument, out) = setup(mode);
            instrument.set_guitar_voicing(GuitarVoicing::FullPolyphony);
            for code in [0x5A, 0x58, 0x41] {
                key(&mut instrument, code, KeyPressState::Down);
            }
            if mode.is_pfp() { touch(&mut instrument, 90, 0); }
            else { pad(&mut instrument, Some((0.5, 1.0 - 90.0 / 127.0)), 0); }
            assert_eq!(out.notes(), [(60, 90), (61, 90), (63, 90)]);
            for code in [0x5A, 0x58, 0x41] {
                key(&mut instrument, code, KeyPressState::Up);
            }
            assert!(out.notes().is_empty());
            instrument.set_guitar_voicing(GuitarVoicing::RowMonophony);
            assert_eq!(out.notes(), [(60, 0)], "An empty row keeps its last played key");
            instrument.set_guitar_voicing(GuitarVoicing::FullPolyphony);
            assert!(out.notes().is_empty(), "Discarded string selections must not revive on mode change");
            instrument.reset_pfp_touch();
            assert_eq!(out.notes(), [(61, 0), (63, 0)]);
            if mode.is_pfp() { touch(&mut instrument, 90, 20); }
            else { pad(&mut instrument, Some((0.5, 0.5)), 20); }
            assert!(out.notes().is_empty());
            key(&mut instrument, 0x56, KeyPressState::Down);
            key(&mut instrument, 0x56, KeyPressState::Up);
            assert_eq!(out.notes().len(), 1);
            instrument.set_bow_mode(BowModeView::Off);
            assert_eq!(out.notes(), [(63, 0)]);
            instrument.set_bow_mode(mode);
            if mode.is_pfp() { touch(&mut instrument, 90, 40); }
            else { pad(&mut instrument, Some((0.5, 0.5)), 40); }
            assert!(out.notes().is_empty(), "Changing play modes must clear sustain");
        }
    }

    #[test]
    fn changing_guitar_voicing_live_reconciles_chords_without_resetting_touch_or_other_modes() {
        for mode in [BowModeView::PfpGuitar, BowModeView::TouchpadGuitar] {
            let (mut instrument, out) = setup(mode);
            for code in [0x5A, 0x58, 0x41] {
                key(&mut instrument, code, KeyPressState::Down);
            }
            if mode.is_pfp() { touch(&mut instrument, 90, 0); }
            else { pad(&mut instrument, Some((0.5, 1.0 - 90.0 / 127.0)), 0); }
            assert_eq!(out.notes(), [(61, 90), (63, 90)]);
            instrument.set_guitar_voicing(GuitarVoicing::FullPolyphony);
            assert_eq!(out.take(), [Output::Note(60, 90)]);
            instrument.set_guitar_voicing(GuitarVoicing::RowMonophony);
            assert_eq!(out.take(), [Output::Note(60, 0)]);
            instrument.set_guitar_voicing(GuitarVoicing::RowMonophony);
            assert!(out.take().is_empty());
            instrument.set_bow_mode(BowModeView::PfpPad);
            assert_eq!(out.notes(), [(61, 0), (63, 0)]);
            touch(&mut instrument, 100, 20);
            assert_eq!(out.notes(), [(60, 100), (61, 100), (63, 100)]);
            instrument.set_guitar_voicing(GuitarVoicing::FullPolyphony);
            assert!(out.take().is_empty(), "The selector must not change pad mode");
        }
    }

    #[test]
    fn guitar_priority_survives_mode_changes_and_keyboard_reassignment_clears_old_keys() {
        let (mut instrument, out) = setup(BowModeView::Off);
        key(&mut instrument, 0x58, KeyPressState::Down);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        instrument.set_bow_mode(BowModeView::PfpPad);
        touch(&mut instrument, 80, 0);
        instrument.set_bow_mode(BowModeView::PfpGuitar);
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
            let (mut instrument, out) = setup(BowModeView::PfpBow);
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
        for mode in [BowModeView::PfpPad, BowModeView::PfpGuitar] {
            let (mut instrument, out) = setup(mode);
            key(&mut instrument, 0x5A, KeyPressState::Down);
            touch(&mut instrument, 50, 0);
            assert_eq!(out.take(), [Output::Modulation(0), Output::Expression(50), Output::Note(60, 50)]);
            midi(&mut instrument, [0xB0, 41, 100], 10);
            midi(&mut instrument, [0xB0, 40, 95], 11);
            assert_eq!(out.take(), [Output::Expression(100), Output::Modulation(95)]);
            key(&mut instrument, 0x58, KeyPressState::Down);
            let expected = if mode == BowModeView::PfpGuitar {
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
        let (mut instrument, out) = setup(BowModeView::PfpPad);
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
        let (mut instrument, out) = setup(BowModeView::PfpPad);
        for config in [
            PfpConfig { channel: 0, x_cc: 40, y_cc: 41 },
            PfpConfig { channel: 17, x_cc: 40, y_cc: 41 },
            PfpConfig { channel: 1, x_cc: 128, y_cc: 41 },
            PfpConfig { channel: 1, x_cc: 40, y_cc: 40 },
        ] {
            assert!(instrument.configure_pfp(config).is_err());
        }
        instrument.configure_pfp(PfpConfig { channel: 3, x_cc: 20, y_cc: 21 }).unwrap();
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
        let (mut instrument, out) = setup(BowModeView::PfpPad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Down);
        touch(&mut instrument, 90, 0);
        assert_eq!(out.notes(), [(60, 90)]);
        key(&mut instrument, 0x5A, KeyPressState::Up);
        assert!(out.notes().is_empty());
        key(&mut instrument, 0x0D, KeyPressState::Down);
        key(&mut instrument, 0x58, KeyPressState::Down);
        key(&mut instrument, 0x0D, KeyPressState::Up);
        key(&mut instrument, 0x58, KeyPressState::Up);
        assert!(out.notes().is_empty());
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Up);
        assert_eq!(out.notes(), [(60, 0)]);
    }

    #[test]
    fn transposition_and_octave_changes_do_not_leave_stuck_pfp_notes() {
        let (mut instrument, out) = setup(BowModeView::PfpPad);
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
        let (mut instrument, out) = setup(BowModeView::PfpPad);
        key(&mut instrument, 0x5A, KeyPressState::Down);
        touch(&mut instrument, 90, 0);
        midi(&mut instrument, [0xB0, 40, 70], 5);
        out.take();
        instrument.reset_pfp_touch();
        assert_eq!(out.take(), [Output::Note(60, 0), Output::Expression(0), Output::Modulation(0)]);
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
