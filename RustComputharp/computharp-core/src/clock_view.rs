//! Read-only bar position and transport status shared with the clock input.

use std::time::Instant;
use crate::arpeggiator::{ArpeggiatorConfig, ClockSource};
use crate::jack_clock::{JackClock, JackPosition};
use crate::midi_clock::{ClockSignal, MidiClock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockMeter {
    pub numerator: u8,
    pub denominator: u8,
}

impl Default for ClockMeter {
    fn default() -> Self { Self { numerator: 4, denominator: 4 } }
}

impl ClockMeter {
    pub fn validate(&self) -> Result<(), String> {
        if self.numerator == 0 || !self.denominator.is_power_of_two() {
            return Err("Clock meter requires a positive numerator and power-of-two denominator".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockViewState { Running, Stopped, Waiting, Lost, Estimated, Error }

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockView {
    pub source: ClockSource,
    pub phase: Option<f64>,
    pub meter: ClockMeter,
    pub state: ClockViewState,
}

pub(crate) struct ClockObserver {
    source: ClockSource,
    bpm: u16,
    meter: ClockMeter,
    origin: Instant,
    state: ClockViewState,
    midi: MidiClock,
    jack: JackClock,
}

impl ClockObserver {
    pub(crate) fn new(origin: Instant) -> Self {
        Self {
            source: ClockSource::Internal, bpm: 120, meter: ClockMeter::default(), origin,
            state: ClockViewState::Running,
            midi: MidiClock::new(16).expect("valid subdivision"),
            jack: JackClock::new(16).expect("valid subdivision"),
        }


    }

    pub(crate) fn origin(&self) -> Instant { self.origin }
    pub(crate) fn meter(&self) -> ClockMeter { self.meter }
    pub(crate) fn set_meter(&mut self, meter: ClockMeter) { self.meter = meter; }

    pub(crate) fn configure(&mut self, config: ArpeggiatorConfig) {
        if self.source != config.clock {
            self.midi = MidiClock::new(16).expect("valid subdivision");
            self.jack = JackClock::new(16).expect("valid subdivision");
            self.state = if config.clock == ClockSource::Internal { ClockViewState::Running } else { ClockViewState::Waiting };
        }
        self.source = config.clock;
        self.bpm = config.bpm;
    }

    pub(crate) fn midi(&mut self, message: &[u8], at: Instant) {
        if self.source != ClockSource::Midi { return; }
        let Some(at) = at.checked_duration_since(self.origin) else { return };
        match self.midi.receive(message, at) {
            Err(_) => { self.midi.stop(); self.state = ClockViewState::Error; }
            Ok(signal) => match signal {
                ClockSignal::Start | ClockSignal::Continue => self.state = ClockViewState::Waiting,
                ClockSignal::Stop => self.state = ClockViewState::Stopped,
                ClockSignal::Lost => self.state = ClockViewState::Lost,
                ClockSignal::None if message == [0xF8] && self.midi.is_running() => self.state = ClockViewState::Running,
                _ => {}
            }
        }
    }

    pub(crate) fn jack(&mut self, position: JackPosition, at: Instant) {
        if self.source != ClockSource::Jack { return; }
        let Some(at) = at.checked_duration_since(self.origin) else { return };
        self.state = match self.jack.receive(position, at) {
            Err(_) => ClockViewState::Error,
            Ok(_) if position.rolling => ClockViewState::Running,
            Ok(_) => ClockViewState::Stopped,
        };
    }

    pub(crate) fn failure(&mut self, source: ClockSource) {
        if self.source == source {
            self.midi.stop();
            self.jack.stop();
            self.state = ClockViewState::Error;
        }
    }

    pub(crate) fn view(&self, at: Instant) -> ClockView {
        let mut view = ClockView { source: self.source, phase: None, meter: self.meter, state: self.state };
        let Some(elapsed) = at.checked_duration_since(self.origin) else { return view };
        match self.source {
            ClockSource::Internal => {
                let beats = elapsed.as_secs_f64() * f64::from(self.bpm) / 60.0;
                let bar = f64::from(self.meter.numerator) * 4.0 / f64::from(self.meter.denominator);
                view.phase = Some((beats / bar).rem_euclid(1.0));
            }
            ClockSource::Midi => {
                match self.midi.view_position(elapsed) {
                    Ok((true, _)) => view.state = ClockViewState::Lost,
                    Ok((false, pulses)) if matches!(view.state, ClockViewState::Running | ClockViewState::Stopped) => {
                        let pulses_per_bar = 96.0 * f64::from(self.meter.numerator) / f64::from(self.meter.denominator);
                        view.phase = Some((pulses / pulses_per_bar).rem_euclid(1.0));
                    }
                    Err(_) => view.state = ClockViewState::Error,
                    _ => {}
                }
            }
            ClockSource::Jack if !matches!(view.state, ClockViewState::Waiting | ClockViewState::Error) => {
                if let Some((lost, estimated, phase, meter)) = self.jack.view_position(elapsed) {
                    if let Some((numerator, denominator)) = meter {
                        view.meter = ClockMeter { numerator, denominator };
                        if lost { view.state = ClockViewState::Lost; }
                        else {
                            if estimated { view.state = ClockViewState::Estimated; }
                            view.phase = Some(phase);
                        }
                    } else { view.state = ClockViewState::Error; }
                } else { view.state = ClockViewState::Error; }
            }
            ClockSource::Jack => {}
        }
        view
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use crate::ClockInput;

    fn near(actual: Option<f64>, expected: f64) {
        assert!((actual.unwrap() - expected).abs() < 1e-8, "{actual:?} != {expected}");
    }

    #[test]
    fn internal_and_midi_wrap_at_bar_boundaries_for_each_meter() {
        for (meter, bar_ms, pulses) in [
            (ClockMeter { numerator: 4, denominator: 4 }, 2000, 96),
            (ClockMeter { numerator: 3, denominator: 4 }, 1500, 72),
            (ClockMeter { numerator: 6, denominator: 8 }, 1500, 72),
        ] {
            let origin = Instant::now();
            let mut observer = ClockObserver::new(origin);
            observer.set_meter(meter);
            near(observer.view(origin + Duration::from_millis(bar_ms / 2)).phase, 0.5);
            near(observer.view(origin + Duration::from_millis(bar_ms)).phase, 0.0);
            observer.configure(ArpeggiatorConfig { clock: ClockSource::Midi, ..Default::default() });
            observer.midi(&[0xFA], origin);
            for pulse in 0..=pulses {
                let at = origin + Duration::from_millis(pulse * 10);
                observer.midi(&[0xF8], at);
                if pulse == pulses / 2 { near(observer.view(at).phase, 0.5); }
                if pulse == pulses { near(observer.view(at).phase, 0.0); }
            }
        }
        assert!(ClockMeter { numerator: 0, denominator: 4 }.validate().is_err());
        assert!(ClockMeter { numerator: 3, denominator: 3 }.validate().is_err());
    }

    #[test]
    fn midi_transport_seek_loss_and_recovery_are_read_only() {
        let origin = Instant::now();
        let mut observer = ClockObserver::new(origin);
        observer.configure(ArpeggiatorConfig { clock: ClockSource::Midi, ..Default::default() });
        assert_eq!(observer.view(origin).state, ClockViewState::Waiting);
        observer.midi(&[0xFA], origin);
        assert_eq!(observer.view(origin).state, ClockViewState::Waiting);
        observer.midi(&[0xF8], origin);
        observer.midi(&[0xF8], origin + Duration::from_millis(20));
        near(observer.view(origin + Duration::from_millis(30)).phase, 1.5 / 96.0);
        observer.midi(&[0xFC], origin + Duration::from_millis(31));
        near(observer.view(origin + Duration::from_secs(9)).phase, 1.0 / 96.0);
        observer.midi(&[0xF2, 8, 0], origin + Duration::from_secs(9));
        near(observer.view(origin + Duration::from_secs(9)).phase, 0.5);
        observer.midi(&[0xFB], origin + Duration::from_secs(9));
        observer.midi(&[0xF8], origin + Duration::from_millis(9010));
        near(observer.view(origin + Duration::from_millis(9010)).phase, 0.5);
        let lost = observer.view(origin + Duration::from_millis(9510));
        assert_eq!(lost.state, ClockViewState::Lost);
        assert_eq!(lost.phase, None);
        assert_eq!(observer.view(origin + Duration::from_millis(9510)), lost);
        observer.midi(&[0xF8], origin + Duration::from_millis(9510));
        assert_eq!(observer.view(origin + Duration::from_millis(9510)).state, ClockViewState::Lost);
        observer.midi(&[0xFA], origin + Duration::from_millis(9520));
        observer.midi(&[0xF8], origin + Duration::from_millis(9530));
        near(observer.view(origin + Duration::from_millis(9530)).phase, 0.0);
    }

    fn position() -> JackPosition {
        JackPosition { rolling: true, frame: 0, frame_rate: 48_000, bbt_offset: 0,
            beat: 1, tick: 0.0, bar_start_tick: 0.0, beats_per_bar: 3.0, beat_type: 4.0,
            ticks_per_beat: 960.0, beats_per_minute: 120.0 }
    }

    #[test]
    fn jack_bbt_seek_estimation_stop_loss_and_recovery() {
        let origin = Instant::now();
        let mut observer = ClockObserver::new(origin);
        observer.configure(ArpeggiatorConfig { clock: ClockSource::Jack, ..Default::default() });
        let mut pos = position();
        observer.jack(pos, origin);
        assert_eq!(observer.view(origin).meter, ClockMeter { numerator: 3, denominator: 4 });
        near(observer.view(origin).phase, 0.0);
        for n in 1..=5 {
            pos.frame = n * 4800;
            observer.jack(pos, origin + Duration::from_millis(u64::from(n) * 100));
        }
        let now = origin + Duration::from_millis(500);
        assert_eq!(observer.view(now).state, ClockViewState::Estimated);
        near(observer.view(now).phase, 1.0 / 3.0);
        pos.frame = 28800;
        pos.beat = 2;
        pos.tick = 192.0;
        observer.jack(pos, origin + Duration::from_millis(600));
        assert_eq!(observer.view(origin + Duration::from_millis(600)).state, ClockViewState::Running);
        near(observer.view(origin + Duration::from_millis(600)).phase, 0.4);
        pos.frame = 0;
        pos.beat = 1;
        pos.tick = 0.0;
        observer.jack(pos, origin + Duration::from_millis(700));
        near(observer.view(origin + Duration::from_millis(700)).phase, 0.0);
        assert_eq!(observer.view(origin + Duration::from_millis(1200)).state, ClockViewState::Lost);
        pos.rolling = false;
        pos.beat = 2;
        observer.jack(pos, origin + Duration::from_millis(1300));
        let stopped = observer.view(origin + Duration::from_secs(5));
        assert_eq!(stopped.state, ClockViewState::Stopped);
        near(stopped.phase, 1.0 / 3.0);
        pos.rolling = true;
        observer.jack(pos, origin + Duration::from_secs(5));
        assert_eq!(observer.view(origin + Duration::from_secs(5)).state, ClockViewState::Running);
        pos.tick = f64::NAN;
        observer.jack(pos, origin + Duration::from_millis(5100));
        assert_eq!(observer.view(origin + Duration::from_millis(5100)).state, ClockViewState::Error);
    }

    #[test]
    fn clock_input_observes_without_consumers_and_ignores_paused_backends() {
        let input = ClockInput::default();
        let origin = input.internal_origin().unwrap();
        input.configure_view(ArpeggiatorConfig { clock: ClockSource::Midi, ..Default::default() }).unwrap();
        let paused = input.paused();
        paused.midi(&[0xFA], origin).unwrap();
        assert_eq!(input.view(origin).state, ClockViewState::Waiting);
        input.midi(&[0xFA], origin).unwrap();
        input.midi(&[0xF8], origin).unwrap();
        assert_eq!(input.view(origin).state, ClockViewState::Running);
        paused.midi(&[0xFC], origin).unwrap();
        assert_eq!(input.view(origin).state, ClockViewState::Running);
        input.set_enabled(false).unwrap();
        input.failure(ClockSource::Midi, "old backend".into()).unwrap();
        assert_eq!(input.view(origin).state, ClockViewState::Running);
        paused.set_enabled(true).unwrap();
        paused.failure(ClockSource::Midi, "disconnected".into()).unwrap();
        assert_eq!(input.view(origin).state, ClockViewState::Error);
        paused.midi(&[0xFA], origin + Duration::from_millis(10)).unwrap();
        paused.midi(&[0xF8], origin + Duration::from_millis(20)).unwrap();
        assert_eq!(input.view(origin + Duration::from_millis(20)).state, ClockViewState::Running);
    }
}
