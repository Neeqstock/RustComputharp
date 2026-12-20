use computharp_core::clock_view::ClockMeter;
use computharp_midi_midir::MidirClockOutput;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ClockConfig {
    pub origin: Instant,
    pub bpm: u16,
    pub meter: ClockMeter,
}

enum Command {
    Configure(Option<ClockConfig>),
    Shutdown,
}

pub struct ClockOutput {
    sender: Sender<Command>,
    errors: Receiver<String>,
    worker: Option<JoinHandle<()>>,
    config: Option<ClockConfig>,
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 { (a, b) = (b, a % b); }
    a
}

fn pulse_at(config: ClockConfig, index: u64) -> Option<Instant> {
    let nanos = u128::from(index) * 60_000_000_000 / (u128::from(config.bpm) * 24);
    let seconds = u64::try_from(nanos / 1_000_000_000).ok()?;
    config.origin.checked_add(Duration::new(seconds, (nanos % 1_000_000_000) as u32))
}

fn next_boundary(config: ClockConfig, now: Instant) -> Option<u64> {
    let elapsed = now.checked_duration_since(config.origin).unwrap_or_default();
    let tick = u64::try_from(elapsed.as_nanos() * u128::from(config.bpm) * 24 / 60_000_000_000).ok()?;
    let beats = u64::from(config.meter.numerator) * 96;
    let period = beats / gcd(beats, u64::from(config.meter.denominator));
    tick.checked_div(period)?.checked_add(1)?.checked_mul(period)
}

impl ClockOutput {
    pub fn open(destination: Option<String>) -> Result<Self, String> {
        let (sender, commands) = mpsc::channel();
        let (ready, result) = mpsc::sync_channel(1);
        let (errors_tx, errors) = mpsc::channel();
        let worker = thread::Builder::new().name("midi-clock-output".into()).spawn(move || {
            let mut output = match MidirClockOutput::open(destination.as_deref()) {
                Ok(output) => { let _ = ready.send(Ok(())); output }
                Err(error) => { let _ = ready.send(Err(error)); return; }
            };
            if let Err(error) = run(|byte| output.send(byte), commands) {
                eprintln!("MIDI clock output: {error}");
                let _ = errors_tx.send(error);
            }
        }).map_err(|error| error.to_string())?;
        match result.recv().map_err(|error| error.to_string())? {
            Ok(()) => Ok(Self { sender, errors, worker: Some(worker), config: None }),
            Err(error) => { let _ = worker.join(); Err(error) }
        }
    }

    pub fn configure(&mut self, config: Option<ClockConfig>) -> Result<(), String> {
        if self.config != config {
            self.sender.send(Command::Configure(config)).map_err(|error| error.to_string())?;
            self.config = config;
        }
        Ok(())
    }

    pub fn poll_error(&self) -> Option<String> { self.errors.try_recv().ok() }
}

impl Drop for ClockOutput {
    fn drop(&mut self) {
        let _ = self.sender.send(Command::Shutdown);
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

fn run(mut send: impl FnMut(u8) -> Result<(), String>, commands: Receiver<Command>) -> Result<(), String> {
    let mut next: Option<(ClockConfig, u64)> = None;
    let mut running = false;
    loop {
        let timeout = match next {
            Some((config, index)) => pulse_at(config, index).ok_or("MIDI clock deadline overflow")?
                .saturating_duration_since(Instant::now()),
            None => Duration::from_secs(3600),
        };
        match commands.recv_timeout(timeout) {
            Ok(Command::Configure(config)) => {
                if running { send(0xFC)?; running = false; }
                next = config.map(|config| next_boundary(config, Instant::now())
                    .map(|index| (config, index)).ok_or("MIDI clock boundary overflow")).transpose()?;
            }
            Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                if running { send(0xFC)?; }
                return Ok(());
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some((config, index)) = next {
                    let elapsed = Instant::now().saturating_duration_since(config.origin);
                    let current = u64::try_from(elapsed.as_nanos() * u128::from(config.bpm) * 24
                        / 60_000_000_000).map_err(|_| "MIDI clock index overflow")?;
                    if !running && Instant::now().saturating_duration_since(
                        pulse_at(config, index).ok_or("MIDI clock deadline overflow")?)
                        >= Duration::from_nanos(60_000_000_000 / (u64::from(config.bpm) * 24))
                    {
                        next = Some((config, next_boundary(config, Instant::now())
                            .ok_or("MIDI clock boundary overflow")?));
                        continue;
                    }
                    if running && current > index {
                        send(0xFC)?;
                        return Err("MIDI clock output missed a pulse; restart it to resynchronize".into());
                    }
                    if !running {
                        send(0xFA)?;
                        running = true;
                    }
                    send(0xF8)?;
                    next = Some((config, current.max(index).checked_add(1).ok_or("MIDI clock index overflow")?));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulses_follow_shared_origin_and_start_at_the_next_bar() {
        let origin = Instant::now();
        let config = ClockConfig { origin, bpm: 120, meter: ClockMeter::default() };
        assert_eq!(next_boundary(config, origin + Duration::from_millis(250)), Some(96));
        assert_eq!(pulse_at(config, 96), Some(origin + Duration::from_secs(2)));
        assert_eq!(pulse_at(config, 24), Some(origin + Duration::from_millis(500)));
        let six_eight = ClockConfig { meter: ClockMeter { numerator: 6, denominator: 8 }, ..config };
        assert_eq!(next_boundary(six_eight, origin), Some(72));
        assert_eq!(pulse_at(six_eight, 72), Some(origin + Duration::from_millis(1500)));
    }

    #[test]
    fn emits_start_clock_stop_and_suspends_without_real_midi() {
        let (commands_tx, commands) = mpsc::channel();
        let (messages, received) = mpsc::channel();
        let worker = thread::spawn(move || run(|byte| messages.send(byte).map_err(|error| error.to_string()), commands));
        let config = ClockConfig {
            origin: Instant::now(), bpm: 300, meter: ClockMeter { numerator: 1, denominator: 128 },
        };
        commands_tx.send(Command::Configure(Some(config))).unwrap();
        assert_eq!(received.recv_timeout(Duration::from_secs(2)).unwrap(), 0xFA);
        assert_eq!(received.recv_timeout(Duration::from_secs(2)).unwrap(), 0xF8);
        commands_tx.send(Command::Configure(None)).unwrap();
        loop {
            if received.recv_timeout(Duration::from_secs(2)).unwrap() == 0xFC { break; }
        }
        assert!(received.recv_timeout(Duration::from_millis(40)).is_err());
        commands_tx.send(Command::Shutdown).unwrap();
        worker.join().unwrap().unwrap();
    }
}
