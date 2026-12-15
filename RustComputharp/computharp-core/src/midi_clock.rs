//! MIDI Clock transport and interpolated musical deadlines.

use std::time::Duration;

const LOSS_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockSignal {
    None,
    Start,
    Continue,
    Stop,
    Seek,
    Lost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiStep {
    pub index: u64,
    pub at: Duration,
    pub duration: Option<Duration>,
}

#[derive(Debug)]
pub struct MidiClock {
    half_clocks_per_step: u64,
    running: bool,
    last_seen: Option<Duration>,
    last_pulse: Option<Duration>,
    pulse_period: Option<Duration>,
    next_pulse: u64,
    anchor: Option<(u64, Duration)>,
    next_step: u64,
    position: u64,
}

impl MidiClock {
    pub fn new(subdivision: u16) -> Result<Self, &'static str> {
        if !matches!(subdivision, 4 | 8 | 16 | 32 | 64) {
            return Err("MIDI subdivision must be 1/4, 1/8, 1/16, 1/32 or 1/64");
        }
        Ok(Self {
            half_clocks_per_step: 192 / u64::from(subdivision),
            running: false, last_seen: None, last_pulse: None, pulse_period: None,
            next_pulse: 0, anchor: None, next_step: 0,
            position: 0,
        })
    }

    pub fn is_running(&self) -> bool { self.running }

    pub fn step_duration(&self) -> Result<Option<Duration>, &'static str> {
        self.pulse_period.map(|period| period.checked_mul(self.half_clocks_per_step as u32)
            .map(|duration| duration / 2).ok_or("MIDI step duration overflow")).transpose()
    }

    pub fn stop(&mut self) {
        self.running = false;
        self.anchor = None;
    }

    fn loss_deadline(&self) -> Result<Option<Duration>, &'static str> {
        if !self.running { return Ok(None); }
        let period_timeout = self.pulse_period.and_then(|period| period.checked_mul(4)).unwrap_or(LOSS_TIMEOUT);
        self.last_seen.map(|last| last.checked_add(LOSS_TIMEOUT.max(period_timeout))
            .ok_or("MIDI clock timeout overflow")).transpose()
    }

    pub(crate) fn view_position(&self, now: Duration) -> Result<(bool, f64), &'static str> {
        let lost = self.loss_deadline()?.is_some_and(|deadline| now >= deadline);
        let mut position = self.position as f64;
        if self.running && !lost {
            if let (Some((_, at)), Some(period)) = (self.anchor, self.pulse_period) {
                position += (now.saturating_sub(at).as_secs_f64() / period.as_secs_f64()).clamp(0.0, 1.0);
            }
        }
        Ok((lost, position))
    }

    fn set_position(&mut self, pulses: u64) -> Result<(), &'static str> {
        let half = pulses.checked_mul(2).ok_or("MIDI clock position overflow")?;
        self.next_step = half.div_ceil(self.half_clocks_per_step);
        self.next_pulse = pulses;
        self.position = pulses;
        self.anchor = None;
        Ok(())
    }

    pub fn receive(&mut self, message: &[u8], at: Duration) -> Result<ClockSignal, &'static str> {
        match message {
            [0xFA] => {
                self.set_position(0)?;
                if self.last_pulse.is_none_or(|last| at.saturating_sub(last) >= LOSS_TIMEOUT) {
                    self.last_pulse = None;
                    self.pulse_period = None;
                }
                self.running = true;
                self.last_seen = Some(at);
                Ok(ClockSignal::Start)
            }
            [0xFB] => {
                self.anchor = None;
                if self.last_pulse.is_none_or(|last| at.saturating_sub(last) >= LOSS_TIMEOUT) {
                    self.last_pulse = None;
                    self.pulse_period = None;
                }
                self.running = true;
                self.last_seen = Some(at);
                Ok(ClockSignal::Continue)
            }
            [0xFC] => {
                self.stop();
                Ok(ClockSignal::Stop)
            }
            [0xF2, low, high] if *low < 128 && *high < 128 => {
                let position = u64::from(*low) | (u64::from(*high) << 7);
                self.set_position(position * 6)?;
                if self.running { self.last_seen = Some(at); }
                Ok(ClockSignal::Seek)
            }
            [0xF8] => {
                if self.loss_deadline()?.is_some_and(|deadline| at >= deadline) {
                    self.stop();
                    self.last_pulse = Some(at);
                    self.pulse_period = None;
                    return Ok(ClockSignal::Lost);
                }
                if let Some(last) = self.last_pulse {
                    let elapsed = at.checked_sub(last).filter(|elapsed| !elapsed.is_zero())
                        .ok_or("MIDI clock timestamps must increase")?;
                    self.pulse_period = (elapsed < LOSS_TIMEOUT).then_some(elapsed);
                }
                self.last_pulse = Some(at);
                if self.running {
                    self.last_seen = Some(at);
                    let half = self.next_pulse.checked_mul(2).ok_or("MIDI clock position overflow")?;
                    self.next_step = self.next_step.max(half.div_ceil(self.half_clocks_per_step));
                    self.anchor = Some((self.next_pulse, at));
                    self.position = self.next_pulse;
                    self.next_pulse = self.next_pulse.checked_add(1).ok_or("MIDI clock position overflow")?;
                }
                Ok(ClockSignal::None)
            }
            [0xFA | 0xFB | 0xFC | 0xF2 | 0xF8, ..] => Err("Invalid MIDI clock transport message"),
            _ => Ok(ClockSignal::None),
        }
    }

    fn step_deadline(&self) -> Result<Option<Duration>, &'static str> {
        if !self.running { return Ok(None); }
        let Some((pulse, at)) = self.anchor else { return Ok(None) };
        let target = self.next_step.checked_mul(self.half_clocks_per_step).ok_or("MIDI clock position overflow")?;
        let current = pulse.checked_mul(2).ok_or("MIDI clock position overflow")?;
        match target.checked_sub(current) {
            Some(0) => Ok(Some(at)),
            Some(1) => match self.pulse_period {
                Some(period) => at.checked_add(period / 2).map(Some).ok_or("MIDI clock deadline overflow"),
                None => Ok(None),
            },
            _ => Ok(None),
        }
    }

    pub fn next_deadline(&self) -> Result<Option<Duration>, &'static str> {
        Ok(match (self.step_deadline()?, self.loss_deadline()?) {
            (Some(step), Some(loss)) => Some(step.min(loss)),
            (step, loss) => step.or(loss),
        })
    }

    pub fn poll(&mut self, now: Duration) -> Result<(ClockSignal, Option<MidiStep>), &'static str> {
        if self.loss_deadline()?.is_some_and(|deadline| now >= deadline) {
            self.stop();
            return Ok((ClockSignal::Lost, None));
        }
        let Some(at) = self.step_deadline()? else { return Ok((ClockSignal::None, None)) };
        if now < at { return Ok((ClockSignal::None, None)); }
        let duration = self.step_duration()?;
        let index = self.next_step;
        self.next_step = self.next_step.checked_add(1).ok_or("MIDI clock position overflow")?;
        Ok((ClockSignal::None, Some(MidiStep { index, at, duration })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: u64) -> Duration { Duration::from_millis(value) }

    #[test]
    fn interpolates_64th_notes_and_tracks_song_position() {
        let mut clock = MidiClock::new(64).unwrap();
        assert_eq!(clock.receive(&[0xFA], ms(0)), Ok(ClockSignal::Start));
        clock.receive(&[0xF8], ms(0)).unwrap();
        assert_eq!(clock.poll(ms(0)).unwrap().1,
            Some(MidiStep { index: 0, at: ms(0), duration: None }));
        clock.receive(&[0xF8], ms(20)).unwrap();
        assert_eq!(clock.next_deadline().unwrap(), Some(ms(30)));
        assert_eq!(clock.poll(ms(29)).unwrap().1, None);
        assert_eq!(clock.poll(ms(30)).unwrap().1,
            Some(MidiStep { index: 1, at: ms(30), duration: Some(ms(30)) }));
        assert!(clock.poll(ms(30)).unwrap().1.is_none());
        clock.receive(&[0xF8], ms(40)).unwrap();
        clock.receive(&[0xF8], ms(60)).unwrap();
        assert_eq!(clock.poll(ms(60)).unwrap().1.unwrap().index, 2);
        assert_eq!(clock.receive(&[0xFC], ms(61)), Ok(ClockSignal::Stop));
        assert_eq!(clock.receive(&[0xF2, 1, 0], ms(62)), Ok(ClockSignal::Seek));
        assert_eq!(clock.receive(&[0xFB], ms(63)), Ok(ClockSignal::Continue));
        clock.receive(&[0xF8], ms(80)).unwrap();
        assert_eq!(clock.poll(ms(80)).unwrap().1.unwrap().index, 4);
    }

    #[test]
    fn stops_on_clock_loss_and_does_not_replay_stale_interpolation() {
        let mut clock = MidiClock::new(64).unwrap();
        clock.receive(&[0xFA], ms(0)).unwrap();
        clock.receive(&[0xF8], ms(0)).unwrap();
        clock.receive(&[0xF8], ms(20)).unwrap();
        clock.receive(&[0xF8], ms(40)).unwrap();
        assert!(clock.poll(ms(40)).unwrap().1.is_none());
        assert_eq!(clock.poll(ms(540)).unwrap(), (ClockSignal::Lost, None));
        assert!(!clock.is_running());
        assert_eq!(clock.next_deadline().unwrap(), None);
        assert!(clock.receive(&[0xF2, 128, 0], ms(550)).is_err());
        assert!(clock.receive(&[0xFA, 0], ms(550)).is_err());
    }

    #[test]
    fn start_uses_preroll_tempo_and_late_clock_reports_loss() {
        let mut clock = MidiClock::new(16).unwrap();
        clock.receive(&[0xF8], ms(0)).unwrap();
        clock.receive(&[0xF8], ms(20)).unwrap();
        clock.receive(&[0xFA], ms(25)).unwrap();
        clock.receive(&[0xF8], ms(40)).unwrap();
        assert_eq!(clock.poll(ms(40)).unwrap().1,
            Some(MidiStep { index: 0, at: ms(40), duration: Some(ms(120)) }));
        assert_eq!(clock.receive(&[0xF8], ms(540)), Ok(ClockSignal::Lost));
        assert!(!clock.is_running());
        assert_eq!(clock.poll(ms(540)).unwrap(), (ClockSignal::None, None));
    }

    #[test]
    fn tempo_change_updates_future_interpolated_deadlines() {
        let mut clock = MidiClock::new(64).unwrap();
        clock.receive(&[0xF8], ms(0)).unwrap();
        clock.receive(&[0xFA], ms(1)).unwrap();
        clock.receive(&[0xF8], ms(20)).unwrap();
        assert_eq!(clock.poll(ms(20)).unwrap().1.unwrap().index, 0);
        clock.receive(&[0xF8], ms(50)).unwrap();
        assert_eq!(clock.next_deadline().unwrap(), Some(ms(65)));
        assert_eq!(clock.poll(ms(65)).unwrap().1.unwrap().duration, Some(ms(45)));
        assert!(clock.receive(&[0xF8], ms(49)).is_err());
    }
}
