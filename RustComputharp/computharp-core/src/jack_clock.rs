//! Deterministic JACK BBT timeline, independent of the JACK client.

use crate::arpeggiator::ClockStep;
use std::time::Duration;

const LOSS_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy)]
pub struct JackPosition {
    pub rolling: bool,
    pub frame: u32,
    pub frame_rate: u32,
    pub bbt_offset: u32,
    pub beat: u32,
    pub tick: f64,
    pub bar_start_tick: f64,
    pub beats_per_bar: f64,
    pub beat_type: f64,
    pub ticks_per_beat: f64,
    pub beats_per_minute: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JackSignal { None, Start, Stop, Seek, Estimated, Recovered, Lost }

#[derive(Debug, Clone, Copy)]
struct Anchor {
    at: Duration,
    frame: u32,
    frame_rate: u32,
    phase: f64,
    reported_phase: f64,
    bbt_unchanged_since: Duration,
    estimated: bool,
    step_duration: Duration,
    bar_start: f64,
    meter: Option<(u8, u8)>,
}

#[derive(Debug)]
pub struct JackClock {
    subdivision: u16,
    anchor: Option<Anchor>,
    last_step: Option<u64>,
    running: bool,
    stopped_position: Option<(f64, Option<(u8, u8)>)>,
}

impl JackClock {
    pub fn new(subdivision: u16) -> Result<Self, &'static str> {
        if !matches!(subdivision, 4 | 8 | 16 | 32 | 64) {
            return Err("JACK subdivision must be 1/4, 1/8, 1/16, 1/32 or 1/64");
        }
        Ok(Self { subdivision, anchor: None, last_step: None, running: false, stopped_position: None })
    }

    pub fn stop(&mut self) {
        self.running = false;
        self.anchor = None;
        self.last_step = None;
    }

    pub fn receive(&mut self, pos: JackPosition, at: Duration) -> Result<JackSignal, &'static str> {
        let result = self.receive_position(pos, at);
        if result.is_err() { self.stop(); }
        result
    }

    pub(crate) fn view_position(&self, now: Duration) -> Option<(bool, bool, f64, Option<(u8, u8)>)> {
        if let Some(anchor) = self.anchor.filter(|_| self.running) {
            let lost = now.saturating_sub(anchor.at) >= LOSS_TIMEOUT;
            let phase = anchor.phase + if lost { 0.0 } else {
                now.saturating_sub(anchor.at).as_secs_f64() / anchor.step_duration.as_secs_f64()
            };
            let (numerator, denominator) = anchor.meter?;
            let bar_steps = f64::from(numerator) * f64::from(self.subdivision) / f64::from(denominator);
            Some((lost, anchor.estimated, ((phase - anchor.bar_start) / bar_steps).rem_euclid(1.0), anchor.meter))
        } else {
            self.stopped_position.map(|(phase, meter)| (false, false, phase, meter))
        }
    }

    fn receive_position(&mut self, pos: JackPosition, at: Duration) -> Result<JackSignal, &'static str> {
        if pos.frame_rate == 0 || pos.beat == 0
            || !pos.beats_per_bar.is_finite() || pos.beats_per_bar <= 0.0 || f64::from(pos.beat) > pos.beats_per_bar
            || !pos.beat_type.is_finite() || pos.beat_type <= 0.0
            || !pos.ticks_per_beat.is_finite() || pos.ticks_per_beat <= 0.0
            || !pos.beats_per_minute.is_finite() || pos.beats_per_minute <= 0.0
            || !pos.bar_start_tick.is_finite() || pos.bar_start_tick < 0.0
            || !pos.tick.is_finite() || pos.tick < 0.0 || pos.tick >= pos.ticks_per_beat
        {
            self.stop();
            return Err("JACK transport reported invalid BBT or tempo");
        }
        let meter = if pos.beats_per_bar <= 255.0 && pos.beats_per_bar.fract() == 0.0
            && pos.beat_type <= 128.0 && pos.beat_type.fract() == 0.0
            && (pos.beat_type as u8).is_power_of_two()
        { Some((pos.beats_per_bar as u8, pos.beat_type as u8)) } else { None };
        if !pos.rolling {
            let phase = (f64::from(pos.beat - 1) + pos.tick / pos.ticks_per_beat) / pos.beats_per_bar;
            self.stopped_position = Some((phase.rem_euclid(1.0), meter));
            let signal = if self.running { JackSignal::Stop } else { JackSignal::None };
            self.stop();
            return Ok(signal);
        }
        let seconds = 60.0 * pos.beat_type / (pos.beats_per_minute * f64::from(self.subdivision));
        let duration = Duration::try_from_secs_f64(seconds).map_err(|_| "Invalid JACK step duration")?;
        if duration.is_zero() {
            self.stop();
            return Err("Invalid JACK step duration");
        }
        let beat = pos.bar_start_tick / pos.ticks_per_beat + f64::from(pos.beat - 1)
            + pos.tick / pos.ticks_per_beat;
        let bbt_phase = beat * f64::from(self.subdivision) / pos.beat_type;
        let reported_phase = bbt_phase + f64::from(pos.bbt_offset) / f64::from(pos.frame_rate) / seconds;
        if !reported_phase.is_finite() || reported_phase < 0.0 || reported_phase >= u64::MAX as f64 {
            self.stop();
            return Err("JACK BBT position is out of range");
        }
        let mut phase = reported_phase;
        let mut bbt_unchanged_since = at;
        let mut estimated = false;
        let signal = if !self.running {
            self.last_step = None;
            JackSignal::Start
        } else if let Some(previous) = self.anchor {
            let elapsed = at.checked_sub(previous.at).ok_or("JACK timestamps must not move backwards")?;
            let delta = pos.frame.wrapping_sub(previous.frame) as i32;
            let expected = elapsed.as_secs_f64() * f64::from(previous.frame_rate);
            let tolerance = (f64::from(previous.frame_rate) * 0.010).max(2.0);
            if previous.frame_rate != pos.frame_rate || delta < 0
                || (f64::from(delta) - expected).abs() > tolerance
            {
                self.last_step = None;
                if previous.estimated && (bbt_phase - previous.reported_phase).abs() < 1e-9 {
                    estimated = true;
                    bbt_unchanged_since = previous.bbt_unchanged_since;
                    phase = f64::from(pos.frame) / f64::from(pos.frame_rate) / seconds;
                }
                JackSignal::Seek
            } else if (bbt_phase - previous.reported_phase).abs() < 1e-9 {
                bbt_unchanged_since = previous.bbt_unchanged_since;
                let tick_seconds = 60.0 / (pos.beats_per_minute * pos.ticks_per_beat);
                let timeout = Duration::try_from_secs_f64(tick_seconds * 2.0)
                    .map_err(|_| "Invalid JACK BBT tick duration")?.max(LOSS_TIMEOUT);
                if previous.estimated || at.saturating_sub(bbt_unchanged_since) >= timeout {
                    estimated = true;
                    phase = if previous.estimated {
                        previous.phase + f64::from(delta) / f64::from(pos.frame_rate)
                            / previous.step_duration.as_secs_f64()
                    } else if bbt_phase.abs() < 1e-9 {
                        f64::from(pos.frame) / f64::from(pos.frame_rate) / seconds
                    } else {
                        reported_phase + at.saturating_sub(bbt_unchanged_since).as_secs_f64() / seconds
                    };
                    if previous.estimated { JackSignal::None } else { JackSignal::Estimated }
                } else { JackSignal::None }
            } else if previous.estimated {
                self.last_step = None;
                JackSignal::Recovered
            } else if bbt_phase + 2.0 * f64::from(self.subdivision)
                / (pos.beat_type * pos.ticks_per_beat) < previous.reported_phase
            {
                self.last_step = None;
                JackSignal::Seek
            } else { JackSignal::None }
        } else { JackSignal::Start };
        if !phase.is_finite() || phase < 0.0 || phase >= u64::MAX as f64 {
            return Err("JACK estimated position is out of range");
        }
        self.anchor = Some(Anchor {
            at, frame: pos.frame, frame_rate: pos.frame_rate, phase, reported_phase: bbt_phase,
            bbt_unchanged_since, estimated, step_duration: duration,
            bar_start: pos.bar_start_tick / pos.ticks_per_beat * f64::from(self.subdivision) / pos.beat_type,
            meter,
        });
        self.running = true;
        Ok(signal)
    }

    fn step_deadline(&self) -> Result<Option<(u64, Duration, Duration)>, &'static str> {
        let Some(anchor) = self.anchor.filter(|_| self.running) else { return Ok(None) };
        let index = ((anchor.phase - 1e-9).ceil().max(0.0) as u64)
            .max(self.last_step.map_or(0, |step| step.saturating_add(1)));
        let remaining = (index as f64 - anchor.phase).max(0.0);
        let offset = Duration::try_from_secs_f64(remaining * anchor.step_duration.as_secs_f64())
            .map_err(|_| "JACK step deadline overflow")?;
        let at = anchor.at.checked_add(offset).ok_or("JACK step deadline overflow")?;
        Ok(Some((index, at, anchor.step_duration)))
    }

    pub fn next_deadline(&self) -> Result<Option<Duration>, &'static str> {
        let Some(anchor) = self.anchor.filter(|_| self.running) else { return Ok(None) };
        let loss = anchor.at.checked_add(LOSS_TIMEOUT).ok_or("JACK timeout overflow")?;
        Ok(Some(self.step_deadline()?.map_or(loss, |(_, at, _)| at.min(loss))))
    }

    pub fn poll(&mut self, now: Duration) -> Result<(JackSignal, Option<ClockStep>), &'static str> {
        let Some(anchor) = self.anchor.filter(|_| self.running) else { return Ok((JackSignal::None, None)) };
        if now >= anchor.at.checked_add(LOSS_TIMEOUT).ok_or("JACK timeout overflow")? {
            self.stop();
            return Ok((JackSignal::Lost, None));
        }
        let Some((index, at, duration)) = self.step_deadline()? else { return Ok((JackSignal::None, None)) };
        if now < at { return Ok((JackSignal::None, None)); }
        self.last_step = Some(index);
        Ok((JackSignal::None, Some(ClockStep { index, at, duration })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position() -> JackPosition {
        JackPosition {
            rolling: true, frame: 48_000, frame_rate: 48_000, bbt_offset: 0,
            beat: 1, tick: 0.0, bar_start_tick: 0.0, beats_per_bar: 4.0,
            beat_type: 4.0, ticks_per_beat: 960.0, beats_per_minute: 120.0,
        }
    }

    #[test]
    fn follows_bbt_steps_tempo_and_seek() {
        let mut clock = JackClock::new(16).unwrap();
        let mut pos = position();
        assert_eq!(clock.receive(pos, Duration::from_secs(1)).unwrap(), JackSignal::Start);
        assert_eq!(clock.poll(Duration::from_secs(1)).unwrap().1.unwrap().index, 0);
        pos.frame += 4_800;
        pos.tick = 192.0;
        assert_eq!(clock.receive(pos, Duration::from_millis(1100)).unwrap(), JackSignal::None);
        assert_eq!(clock.next_deadline().unwrap(), Some(Duration::from_millis(1125)));
        assert_eq!(clock.poll(Duration::from_millis(1125)).unwrap().1.unwrap().index, 1);
        pos.frame = 1_000;
        pos.tick = 0.0;
        assert_eq!(clock.receive(pos, Duration::from_millis(1150)).unwrap(), JackSignal::Seek);
        assert_eq!(clock.poll(Duration::from_millis(1150)).unwrap().1.unwrap().index, 0);
        pos.rolling = false;
        assert_eq!(clock.receive(pos, Duration::from_millis(1200)).unwrap(), JackSignal::Stop);
        assert_eq!(clock.next_deadline().unwrap(), None);
    }

    #[test]
    fn invalid_bbt_and_missing_updates_stop_the_clock() {
        let mut clock = JackClock::new(16).unwrap();
        let mut pos = position();
        clock.receive(pos, Duration::ZERO).unwrap();
        pos.beats_per_minute = f64::NAN;
        assert!(clock.receive(pos, Duration::from_millis(1)).is_err());
        assert_eq!(clock.next_deadline().unwrap(), None);
        clock.receive(position(), Duration::from_secs(1)).unwrap();
        assert_eq!(clock.poll(Duration::from_millis(1500)).unwrap(), (JackSignal::Lost, None));
        assert_eq!(clock.next_deadline().unwrap(), None);
    }

    #[test]
    fn backwards_timestamp_stops_the_clock() {
        let mut clock = JackClock::new(16).unwrap();
        clock.receive(position(), Duration::from_secs(2)).unwrap();
        assert!(clock.receive(position(), Duration::from_secs(1)).is_err());
        assert_eq!(clock.next_deadline().unwrap(), None);
        assert_eq!(clock.poll(Duration::from_secs(2)).unwrap(), (JackSignal::None, None));
    }

    #[test]
    fn bbt_offset_advances_the_position_to_the_cycle_start() {
        let mut clock = JackClock::new(16).unwrap();
        let mut pos = position();
        pos.bbt_offset = 2_400;
        clock.receive(pos, Duration::from_secs(1)).unwrap();
        assert_eq!(clock.next_deadline().unwrap(), Some(Duration::from_millis(1075)));
        assert_eq!(clock.poll(Duration::from_millis(1075)).unwrap().1.unwrap().index, 1);
    }

    #[test]
    fn song_loop_realigns_when_bbt_wraps_but_frames_keep_advancing() {
        let mut clock = JackClock::new(16).unwrap();
        let mut pos = position();
        pos.frame = 0;
        pos.ticks_per_beat = 48.0;
        clock.receive(pos, Duration::ZERO).unwrap();
        assert_eq!(clock.poll(Duration::ZERO).unwrap().1.unwrap().index, 0);
        pos.frame = 42_000;
        pos.beat = 2;
        pos.tick = 36.0;
        clock.receive(pos, Duration::from_millis(875)).unwrap();
        assert_eq!(clock.poll(Duration::from_millis(875)).unwrap().1.unwrap().index, 7);
        pos.frame = 48_000;
        pos.beat = 1;
        pos.tick = 0.0;
        assert_eq!(clock.receive(pos, Duration::from_secs(1)).unwrap(), JackSignal::Seek);
        assert_eq!(clock.poll(Duration::from_secs(1)).unwrap().1.unwrap().index, 0);
    }

    #[test]
    fn small_bbt_tick_jitter_does_not_trigger_a_seek() {
        let mut clock = JackClock::new(16).unwrap();
        let mut pos = position();
        pos.ticks_per_beat = 48.0;
        pos.beat = 2;
        pos.tick = 10.0;
        clock.receive(pos, Duration::ZERO).unwrap();
        pos.frame += 4_800;
        pos.tick = 9.0;
        assert_eq!(clock.receive(pos, Duration::from_millis(100)).unwrap(), JackSignal::None);
    }

    #[test]
    fn stalled_bbt_estimates_frames_and_recovers_after_seek_tempo_and_bbt() {
        let mut clock = JackClock::new(16).unwrap();
        let mut pos = position();
        pos.frame = 0;
        clock.receive(pos, Duration::ZERO).unwrap();
        assert_eq!(clock.poll(Duration::ZERO).unwrap().1.unwrap().index, 0);
        for n in 1..=5 {
            pos.frame = n * 4_800;
            pos.bbt_offset = n;
            let signal = clock.receive(pos, Duration::from_millis(u64::from(n) * 100)).unwrap();
            assert_eq!(signal, if n == 5 { JackSignal::Estimated } else { JackSignal::None });
        }
        assert_eq!(clock.poll(Duration::from_millis(500)).unwrap().1.unwrap().index, 4);
        pos.frame = 28_800;
        pos.bbt_offset = 0;
        clock.receive(pos, Duration::from_millis(600)).unwrap();
        assert_eq!(clock.poll(Duration::from_millis(625)).unwrap().1.unwrap().index, 5);
        pos.frame = 33_600;
        pos.beats_per_minute = 240.0;
        clock.receive(pos, Duration::from_millis(700)).unwrap();
        pos.frame = 36_000;
        clock.receive(pos, Duration::from_millis(750)).unwrap();
        assert_eq!(clock.next_deadline().unwrap(), Some(Duration::from_micros(787_500)));
        assert_eq!(clock.poll(Duration::from_micros(787_500)).unwrap().1.unwrap().index, 7);
        pos.frame = 9_600;
        assert_eq!(clock.receive(pos, Duration::from_millis(800)).unwrap(), JackSignal::Seek);
        assert_eq!(clock.poll(Duration::from_millis(850)).unwrap().1.unwrap().index, 4);
        pos.frame += 4_800;
        pos.tick = 192.0;
        assert_eq!(clock.receive(pos, Duration::from_millis(900)).unwrap(), JackSignal::Recovered);
        assert_eq!(clock.next_deadline().unwrap(), Some(Duration::from_micros(912_500)));
        pos.rolling = false;
        assert_eq!(clock.receive(pos, Duration::from_millis(910)).unwrap(), JackSignal::Stop);
        assert_eq!(clock.next_deadline().unwrap(), None);
    }

    #[test]
    fn coarse_bbt_is_not_mistaken_for_stalled_and_frame_wrap_is_continuous() {
        let mut clock = JackClock::new(16).unwrap();
        let mut pos = position();
        pos.frame = u32::MAX - 23_999;
        pos.beats_per_minute = 60.0;
        pos.ticks_per_beat = 1.0;
        clock.receive(pos, Duration::ZERO).unwrap();
        for n in 1..=20 {
            pos.frame = pos.frame.wrapping_add(4_800);
            let signal = clock.receive(pos, Duration::from_millis(n * 100)).unwrap();
            assert_eq!(signal, if n == 20 { JackSignal::Estimated } else { JackSignal::None });
        }
        let before = clock.anchor.unwrap().phase;
        pos.frame = pos.frame.wrapping_add(4_800);
        assert_eq!(clock.receive(pos, Duration::from_millis(2100)).unwrap(), JackSignal::None);
        assert!((clock.anchor.unwrap().phase - before - 0.4).abs() < 1e-6);
    }
}
