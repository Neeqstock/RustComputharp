use crate::midi::{MidiPort, OutputDestination, OutputMapping};
use std::time::{Duration, Instant};

pub const DEFAULT_EXPRESSION_HZ: u16 = 30;

pub fn validate_rate(hz: u16) -> Result<(), String> {
    if !(10..=100).contains(&hz) {
        return Err("Expression output rate must be between 10 and 100 messages/sec".into());
    }
    Ok(())
}

/// Pressure and mapped controls share one budget. Notes and neutral resets are never delayed.
pub struct OutputGuard {
    inner: Box<dyn MidiPort>,
    clock: Instant,
    hz: u16,
    last_sent: Option<Duration>,
    sent: [Option<i16>; 3],
    pending: [Option<i16>; 3],
    next: usize,
    mapping: OutputMapping,
}

impl OutputGuard {
    pub fn new(inner: Box<dyn MidiPort>) -> Self {
        Self {
            inner, clock: Instant::now(), hz: DEFAULT_EXPRESSION_HZ,
            last_sent: None, sent: [None; 3], pending: [None; 3], next: 0,
            mapping: OutputMapping::default(),
        }
    }

    fn send(&mut self, kind: usize, value: i16, at: Duration) {
        let level = value.max(0) as u8;
        match kind {
            0 => self.inner.set_pressure(level),
            _ => {
                let destination = if kind == 1 { self.mapping.modulation } else { self.mapping.expression };
                match destination {
                    OutputDestination::Cc(1) => self.inner.set_modulation(level),
                    OutputDestination::Cc(11) => self.inner.set_expression(level),
                    OutputDestination::Cc(cc) => self.inner.set_control_change(cc, level),
                    OutputDestination::ChannelPressure => self.inner.set_pressure(level),
                    OutputDestination::PitchBend => {
                        // Level 64 is neutral; both ends reach the full MIDI bend range.
                        let bend = if value < 0 { 0 } else if level <= 64 {
                            i32::from(level) * 128 - 8192
                        } else {
                            (i32::from(level) - 64) * 8191 / 63
                        };
                        self.inner.set_pitch_bend(bend as i16);
                    }
                    OutputDestination::Disabled => {}
                }
            }
        }
        self.sent[kind] = Some(value);
        self.last_sent = Some(at);
        self.next = (kind + 1) % 3;
    }

    fn request(&mut self, kind: usize, value: u8, at: Duration) {
        self.request_value(kind, i16::from(value), at);
    }

    fn request_value(&mut self, kind: usize, value: i16, at: Duration) {
        let destination = match kind {
            0 => OutputDestination::ChannelPressure,
            1 => self.mapping.modulation,
            _ => self.mapping.expression,
        };
        if kind != 0 && destination == OutputDestination::Disabled {
            self.pending[kind] = None;
            return;
        }
        let value = if value < 0 && destination != OutputDestination::PitchBend { 0 } else { value };
        self.pending[kind] = (self.sent[kind] != Some(value)).then_some(value);
        if value < 0 || (value == 0 && destination != OutputDestination::PitchBend) {
            self.pending[kind] = None;
            if self.sent[kind] != Some(value) {
                self.send(kind, value, at);
            }
        } else {
            self.flush_at(at);
        }
    }

    fn flush_at(&mut self, at: Duration) {
        if self.last_sent.is_some_and(|last| {
            at.saturating_sub(last) < Duration::from_secs_f64(1.0 / f64::from(self.hz))
        }) {
            return;
        }
        for offset in 0..3 {
            let kind = (self.next + offset) % 3;
            if let Some(value) = self.pending[kind].take() {
                self.send(kind, value, at);
                break;
            }
        }
    }
}

impl MidiPort for OutputGuard {
    fn set_output_mapping(&mut self, mapping: OutputMapping) -> Result<(), String> {
        mapping.validate()?;
        if mapping == self.mapping {
            return Ok(());
        }
        self.reset_expression();
        self.reset_modulation();
        if self.mapping.expression == OutputDestination::Cc(11)
            && mapping.expression != OutputDestination::Cc(11)
            && mapping.modulation != OutputDestination::Cc(11)
        {
            self.inner.set_expression(127);
        }
        self.mapping = mapping;
        self.pending = [None; 3];
        self.sent = [None; 3];
        self.last_sent = None;
        self.reset_expression();
        self.reset_modulation();
        Ok(())
    }
    fn reset_expression(&mut self) { self.request_value(2, -1, self.clock.elapsed()); }
    fn reset_modulation(&mut self) { self.request_value(1, -1, self.clock.elapsed()); }
    fn set_control_change(&mut self, controller: u8, value: u8) {
        self.inner.set_control_change(controller, value);
    }
    fn flush_expression(&mut self) { self.flush_at(self.clock.elapsed()); }
    fn set_expression_rate(&mut self, hz: u16) -> Result<(), String> {
        validate_rate(hz)?;
        self.hz = hz;
        Ok(())
    }
    fn set_pressure(&mut self, value: u8) { self.request(0, value, self.clock.elapsed()); }
    fn set_modulation(&mut self, value: u8) { self.request(1, value, self.clock.elapsed()); }
    fn note_on(&mut self, note: u8, velocity: u8) { self.inner.note_on(note, velocity); }
    fn note_off(&mut self, note: u8) { self.inner.note_off(note); }
    fn set_pitch_bend(&mut self, value: i16) { self.inner.set_pitch_bend(value); }
    fn set_pitch_no_bend(&mut self) { self.inner.set_pitch_no_bend(); }
    fn send_message(&mut self, a: u8, b: u8, c: u8) { self.inner.send_message(a, b, c); }
    fn set_expression(&mut self, value: u8) { self.request(2, value, self.clock.elapsed()); }
    fn get_interfaces(&self) -> Vec<String> { self.inner.get_interfaces() }
    fn refresh_interfaces(&mut self) -> Result<(), String> { self.inner.refresh_interfaces() }
    fn get_current_device_name(&self) -> Option<String> { self.inner.get_current_device_name() }
    fn set_output_device(&mut self, index: usize) -> bool {
        if !self.inner.set_output_device(index) { return false; }
        self.pending = [None; 3];
        self.sent = [None; 3];
        self.last_sent = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Default, Clone)]
    struct Recorder(Arc<Mutex<Vec<(u8, u8)>>>, Arc<Mutex<Vec<Vec<u8>>>>);
    impl MidiPort for Recorder {
        fn set_pressure(&mut self, value: u8) {
            self.0.lock().unwrap().push((0, value));
            self.1.lock().unwrap().push(vec![0xD0, value]);
        }
        fn set_modulation(&mut self, value: u8) {
            self.0.lock().unwrap().push((1, value));
            self.1.lock().unwrap().push(vec![0xB0, 1, value]);
        }
        fn note_on(&mut self, note: u8, _: u8) { self.0.lock().unwrap().push((2, note)); }
        fn note_off(&mut self, note: u8) { self.0.lock().unwrap().push((3, note)); }
        fn set_pitch_bend(&mut self, value: i16) {
            let bend = (i32::from(value) + 8192).clamp(0, 16383) as u16;
            self.1.lock().unwrap().push(vec![0xE0, (bend & 0x7F) as u8, (bend >> 7) as u8]);
        }
        fn set_pitch_no_bend(&mut self) { self.set_pitch_bend(0); }
        fn send_message(&mut self, a: u8, b: u8, c: u8) { self.1.lock().unwrap().push(vec![a, b, c]); }
        fn set_expression(&mut self, value: u8) {
            self.0.lock().unwrap().push((4, value));
            self.1.lock().unwrap().push(vec![0xB0, 11, value]);
        }
        fn get_interfaces(&self) -> Vec<String> { vec![] }
        fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
        fn get_current_device_name(&self) -> Option<String> { None }
        fn set_output_device(&mut self, _: usize) -> bool { true }
    }

    #[test]
    fn shared_budget_coalesces_latest_values_without_starving_either_stream() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_expression_rate(20).unwrap();
        for ms in 0..1000 {
            guard.request(0, (ms % 126 + 1) as u8, Duration::from_millis(ms));
            guard.request(1, (ms % 125 + 1) as u8, Duration::from_millis(ms));
        }
        let messages = out.0.lock().unwrap().clone();
        assert_eq!(messages.len(), 20);
        assert_eq!(messages.iter().filter(|(kind, _)| *kind == 0).count(), 10);
        assert_eq!(messages.iter().filter(|(kind, _)| *kind == 1).count(), 10);
        guard.flush_at(Duration::from_millis(1000));
        assert_eq!(out.0.lock().unwrap().last(), Some(&(0, (999 % 126 + 1) as u8)));
        guard.flush_at(Duration::from_millis(1050));
        assert_eq!(out.0.lock().unwrap().last(), Some(&(1, (999 % 125 + 1) as u8)));
    }

    #[test]
    fn notes_and_zero_resets_bypass_guard_and_cancel_stale_values() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.request(0, 100, Duration::ZERO);
        guard.request(0, 110, Duration::from_millis(1));
        guard.request(1, 120, Duration::from_millis(1));
        guard.note_on(60, 127);
        guard.note_off(60);
        guard.request(0, 0, Duration::from_millis(2));
        guard.request(1, 0, Duration::from_millis(2));
        guard.request(0, 0, Duration::from_millis(3));
        guard.flush_at(Duration::from_secs(1));
        assert_eq!(*out.0.lock().unwrap(), vec![(0, 100), (2, 60), (3, 60), (0, 0), (1, 0)]);
        assert!(guard.set_expression_rate(0).is_err());
        assert!(guard.set_expression_rate(101).is_err());
    }

    #[test]
    fn rate_changes_apply_live_and_switching_ports_discards_pending_output() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_expression_rate(10).unwrap();
        guard.request(0, 10, Duration::ZERO);
        guard.request(0, 20, Duration::from_millis(10));
        guard.flush_at(Duration::from_millis(20));
        assert_eq!(out.0.lock().unwrap().len(), 1);
        guard.set_expression_rate(100).unwrap();
        guard.flush_at(Duration::from_millis(20));
        assert_eq!(out.0.lock().unwrap().last(), Some(&(0, 20)));
        guard.request(1, 30, Duration::from_millis(21));
        assert!(guard.set_output_device(1));
        guard.flush_at(Duration::from_secs(1));
        assert_eq!(out.0.lock().unwrap().len(), 2);
    }

    #[test]
    fn expression_cc11_is_coalesced_in_the_shared_budget_and_zero_is_immediate() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_expression_rate(20).unwrap();
        guard.request(2, 60, Duration::ZERO);
        guard.request(2, 80, Duration::from_millis(1));
        guard.request(2, 100, Duration::from_millis(2));
        guard.request(0, 40, Duration::from_millis(3));
        guard.request(1, 50, Duration::from_millis(4));
        for ms in [50, 100, 150] {
            guard.flush_at(Duration::from_millis(ms));
        }
        assert_eq!(*out.0.lock().unwrap(), vec![(4, 60), (0, 40), (1, 50), (4, 100)]);
        guard.request(2, 110, Duration::from_millis(151));
        guard.request(2, 0, Duration::from_millis(152));
        guard.flush_at(Duration::from_millis(300));
        assert_eq!(out.0.lock().unwrap().last(), Some(&(4, 0)));
        assert_eq!(out.0.lock().unwrap().len(), 5);
    }

    #[test]
    fn mapped_bend_and_pressure_have_correct_bytes_share_budget_and_reset_without_stale_output() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_output_mapping(OutputMapping {
            expression: OutputDestination::PitchBend, modulation: OutputDestination::ChannelPressure,
        }).unwrap();
        assert!(out.1.lock().unwrap().contains(&vec![0xB0, 11, 127]), "Leaving CC11 must not leave expression muted");
        out.1.lock().unwrap().clear();
        guard.last_sent = None;
        guard.request(2, 0, Duration::ZERO);
        guard.request(2, 64, Duration::from_millis(1));
        guard.request(1, 96, Duration::from_millis(2));
        assert_eq!(*out.1.lock().unwrap(), [vec![0xE0, 0, 0]]);
        guard.flush_at(Duration::from_millis(40));
        guard.flush_at(Duration::from_millis(80));
        guard.request(2, 127, Duration::from_millis(120));
        assert_eq!(*out.1.lock().unwrap(), [
            vec![0xE0, 0, 0], vec![0xD0, 96], vec![0xE0, 0, 64], vec![0xE0, 127, 127],
        ]);
        guard.request(2, 10, Duration::from_millis(121));
        guard.request(1, 50, Duration::from_millis(122));
        guard.reset_expression();
        guard.reset_modulation();
        guard.flush_at(Duration::from_secs(1));
        assert_eq!(&out.1.lock().unwrap()[4..], [vec![0xE0, 0, 64], vec![0xD0, 0]]);
        let before = out.1.lock().unwrap().len();
        assert!(guard.set_output_mapping(OutputMapping {
            expression: OutputDestination::PitchBend, modulation: OutputDestination::PitchBend,
        }).is_err());
        assert_eq!(out.1.lock().unwrap().len(), before);
    }

    #[test]
    fn touch_modes_map_real_axes_and_lift_disable_and_mode_changes_center_pitch() {
        use crate::input::TouchpadFrame;
        use crate::view_model::BowModeView;
        use crate::Instrument;

        let out = Recorder::default();
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(out.clone()))));
        let mode = BowModeView::TouchpadPad;
        instrument.configure_output_mapping(mode, OutputMapping {
            expression: OutputDestination::ChannelPressure, modulation: OutputDestination::PitchBend,
        }).unwrap();
        instrument.set_bow_mode(mode);
        out.1.lock().unwrap().clear();
        instrument.process_touchpad(TouchpadFrame {
            position: Some((0.0, 0.0)), at: Duration::ZERO,
        }).unwrap();
        std::thread::sleep(Duration::from_millis(75));
        instrument.midi_port.flush_expression();
        std::thread::sleep(Duration::from_millis(40));
        instrument.midi_port.flush_expression();
        assert!(out.1.lock().unwrap().contains(&vec![0xD0, 127]));
        assert!(out.1.lock().unwrap().contains(&vec![0xE0, 0, 0]), "X=0 must bend down, not remain neutral after reset");
        instrument.set_pfp_vibrato(false);
        assert_eq!(out.1.lock().unwrap().last(), Some(&vec![0xE0, 0, 64]));
        instrument.process_touchpad(TouchpadFrame { position: None, at: Duration::from_millis(130) }).unwrap();
        assert!(out.1.lock().unwrap().contains(&vec![0xD0, 0]));
        instrument.configure_output_mapping(mode, OutputMapping {
            expression: OutputDestination::PitchBend, modulation: OutputDestination::Disabled,
        }).unwrap();
        out.1.lock().unwrap().clear();
        instrument.process_touchpad(TouchpadFrame {
            position: Some((0.0, 1.0)), at: Duration::from_millis(140),
        }).unwrap();
        std::thread::sleep(Duration::from_millis(40));
        instrument.midi_port.flush_expression();
        assert_eq!(out.1.lock().unwrap().last(), Some(&vec![0xE0, 0, 0]));
        instrument.process_touchpad(TouchpadFrame { position: None, at: Duration::from_millis(150) }).unwrap();
        assert_eq!(out.1.lock().unwrap().last(), Some(&vec![0xE0, 0, 64]));
        instrument.set_bow_mode(BowModeView::Off);
        std::thread::sleep(Duration::from_millis(40));
        instrument.midi_port.flush_expression();
        assert_eq!(out.1.lock().unwrap().last(), Some(&vec![0xB0, 11, 127]));
    }

    #[test]
    fn custom_cc_and_disabled_destinations_do_not_send_the_original_controls() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_output_mapping(OutputMapping {
            expression: OutputDestination::Cc(74), modulation: OutputDestination::Disabled,
        }).unwrap();
        out.1.lock().unwrap().clear();
        guard.last_sent = None;
        guard.request(2, 100, Duration::ZERO);
        guard.request(1, 127, Duration::from_millis(50));
        guard.flush_at(Duration::from_secs(1));
        assert_eq!(*out.1.lock().unwrap(), [vec![0xB0, 74, 100]]);
    }
}
