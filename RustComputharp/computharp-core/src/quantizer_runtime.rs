use crate::arpeggiator::{ArpeggiatorConfig, ClockSource, InternalClock};
use crate::arp_scheduler::{Clock, ClockEvent};
use crate::jack_clock::{JackClock, JackSignal};
use crate::midi_clock::{ClockSignal, MidiClock};
use crate::quantizer::{NoteEvent, NoteState, QuantizerConfig};
use crate::shared_midi::SharedMidi;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Instant;

pub(crate) struct QuantizerRuntime {
    sender: Sender<ClockEvent>,
    worker: Option<JoinHandle<()>>,
    status: Arc<Mutex<String>>,
}

impl QuantizerRuntime {
    pub(crate) fn new(
        midi: SharedMidi, config: QuantizerConfig, clock_config: ArpeggiatorConfig, origin: Instant,
    ) -> Result<Self, String> {
        let state = NoteState::new(config).map_err(str::to_string)?;
        let clock = match clock_config.clock {
            ClockSource::Internal => {
                let mut clock = InternalClock::new(clock_config.bpm, config.subdivision).map_err(str::to_string)?;
                clock.start(Default::default());
                Clock::Internal(clock)
            }
            ClockSource::Midi => Clock::Midi(MidiClock::new(config.subdivision).map_err(str::to_string)?),
            ClockSource::Jack => Clock::Jack(JackClock::new(config.subdivision).map_err(str::to_string)?),
        };
        let running = clock_config.clock == ClockSource::Internal;
        let status = Arc::new(Mutex::new(if running { "Active".into() } else { "Bypass: clock stopped or unavailable".into() }));
        let (sender, receiver) = mpsc::channel();
        let worker_status = status.clone();
        let worker = thread::Builder::new().name("Computharp quantizer".into()).spawn(move || {
            let mut worker = Worker { midi, state, clock, origin, running, suspended: false, status: worker_status };
            worker.set_running(running);
            worker.run(receiver);
        }).map_err(|error| format!("Could not start quantizer: {error}"))?;
        Ok(Self { sender, worker: Some(worker), status })
    }

    pub(crate) fn sender(&self) -> Sender<ClockEvent> { self.sender.clone() }

    pub(crate) fn status(&self) -> Result<String, String> {
        self.status.lock().map(|status| status.clone()).map_err(|_| "Quantizer status lock poisoned".into())
    }
}

impl Drop for QuantizerRuntime {
    fn drop(&mut self) {
        if let Err(error) = self.sender.send(ClockEvent::Shutdown) {
            eprintln!("Could not stop quantizer: {error}");
        }
        if let Some(worker) = self.worker.take() {
            if let Err(error) = worker.join() { eprintln!("Quantizer worker failed: {error:?}"); }
        }
    }
}

struct Worker {
    midi: SharedMidi,
    state: NoteState,
    clock: Clock,
    origin: Instant,
    running: bool,
    suspended: bool,
    status: Arc<Mutex<String>>,
}

impl Worker {
    fn emit(&self, events: impl IntoIterator<Item = NoteEvent>) {
        for event in events {
            match event {
                NoteEvent::On { source, pitch, velocity } => self.midi.direct_note_event(source, pitch, velocity),
                NoteEvent::Off { source, pitch } => self.midi.direct_note_event(source, pitch, 0),
            }

        }
    }

    fn set_running(&mut self, running: bool) {
        self.running = running;
        let events = self.state.set_clock_running(running && !self.suspended);
        self.emit(events);
        match self.status.lock() {
            Ok(mut status) => *status = if running { "Active".into() } else { "Bypass: clock stopped or unavailable".into() },
            Err(error) => eprintln!("Quantizer status lock failed: {error}"),
        }
    }

    fn failed(&mut self, error: &str) {
        eprintln!("Quantizer clock: {error}");
        self.clock.stop();
        self.set_running(false);
        if let Ok(mut status) = self.status.lock() { *status = format!("Bypass: {error}"); }
    }

    fn tick(&mut self) -> Result<(), String> {
        let (signal, step) = self.clock.poll(self.origin.elapsed()).map_err(str::to_string)?;
        if signal == ClockSignal::Lost { self.failed("clock lost"); }
        if step.is_some() && self.running && !self.suspended {
            let events = self.state.boundary();
            self.emit(events);
        }
        Ok(())
    }

    fn receive(&mut self, event: ClockEvent) -> Result<bool, String> {
        match event {
            ClockEvent::Midi(data, at) => {
                let Some(at) = at.checked_duration_since(self.origin) else { return Ok(true) };
                let Clock::Midi(clock) = &mut self.clock else { return Err("Unexpected MIDI clock".into()) };
                let signal = clock.receive(&data, at).map_err(str::to_string)?;
                match signal {
                    ClockSignal::Start | ClockSignal::Continue => self.set_running(false),
                    ClockSignal::Stop | ClockSignal::Lost => self.set_running(false),
                    ClockSignal::Seek => {
                        let running = self.running;
                        self.set_running(false);
                        self.set_running(running);
                    }
                    ClockSignal::None if data == [0xF8] && clock.is_running() => self.set_running(true),
                    ClockSignal::None => {}
                }
            }
            ClockEvent::Jack(position, at) => {
                let Some(at) = at.checked_duration_since(self.origin) else { return Ok(true) };
                let Clock::Jack(clock) = &mut self.clock else { return Err("Unexpected JACK clock".into()) };
                let signal = clock.receive(position, at).map_err(str::to_string)?;
                match signal {
                    JackSignal::Start => self.set_running(true),
                    JackSignal::Stop | JackSignal::Lost => self.set_running(false),
                    JackSignal::Seek | JackSignal::Recovered => {
                        let running = self.running;
                        self.set_running(false);
                        self.set_running(running);
                    }
                    JackSignal::Estimated => {
                        if let Ok(mut status) = self.status.lock() {
                            *status = "Active: JACK BBT estimated (approximate)".into();
                        } else {
                            eprintln!("Quantizer status lock poisoned");
                        }
                    }
                    JackSignal::None => {}
                }
            }
            ClockEvent::Failure(error) => self.failed(&error),
            ClockEvent::NoteOn(source, note, velocity) => {
                let event = self.state.note_on(source, note, velocity);
                self.emit(event);
            }
            ClockEvent::NoteOff(source, note) => {
                let event = self.state.note_off(source, note);
                self.emit(event);
            }
            ClockEvent::Retrigger(source, note, velocity) => {
                let events = self.state.retrigger(source, note, velocity, true);
                self.emit(events);
            }
            ClockEvent::DroneOn(source, note, velocity) => {
                let event = self.state.drone_on(source, note, velocity);
                self.emit(event);
            }
            ClockEvent::Suspend(reply) => {
                self.suspended = true;
                let events = self.state.clear();
                self.emit(events);
                self.state.set_clock_running(false);
                reply.send(()).map_err(|error| format!("Quantizer suspend response failed: {error}"))?;
            }
            ClockEvent::Resume(reply) => {
                self.suspended = false;
                let events = self.state.set_clock_running(self.running);
                self.emit(events);
                reply.send(()).map_err(|error| format!("Quantizer resume response failed: {error}"))?;
            }
            ClockEvent::Shutdown => {
                let events = self.state.clear();
                self.emit(events);
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn run(&mut self, receiver: Receiver<ClockEvent>) {
        loop {
            if let Err(error) = self.tick() { self.failed(&error); }
            let event = match self.clock.next_deadline() {
                Ok(Some(deadline)) => match receiver.recv_timeout(deadline.saturating_sub(self.origin.elapsed())) {
                    Ok(event) => event,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                },
                Ok(None) => match receiver.recv() {
                    Ok(event) => event,
                    Err(_) => break,
                },
                Err(error) => { self.failed(error); break; }
            };
            match self.receive(event) {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => self.failed(&error),
            }
        }
        let events = self.state.clear();
        self.emit(events);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jack_clock::JackPosition;
    use crate::midi::MidiPort;
    use crate::view_model::ControlSource;
    use std::time::Duration;

    struct Output(Sender<(u8, u8)>);
    impl MidiPort for Output {
        fn note_on(&mut self, pitch: u8, velocity: u8) { self.0.send((pitch, velocity)).unwrap(); }
        fn note_off(&mut self, pitch: u8) { self.note_on(pitch, 0); }
        fn set_pressure(&mut self, _: u8) {}
        fn set_modulation(&mut self, _: u8) {}
        fn set_pitch_bend(&mut self, _: i16) {}
        fn set_pitch_no_bend(&mut self) {}
        fn send_message(&mut self, _: u8, _: u8, _: u8) {}
        fn set_expression(&mut self, _: u8) {}
        fn get_interfaces(&self) -> Vec<String> { Vec::new() }
        fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
        fn get_current_device_name(&self) -> Option<String> { None }
        fn set_output_device(&mut self, _: usize) -> bool { false }
    }

    #[test]
    fn jack_boundaries_stop_and_panic_reconcile_live_notes() {
        let (sender, events) = mpsc::channel();
        let origin = Instant::now() - Duration::from_millis(100);
        let mut worker = Worker {
            midi: SharedMidi::new(Box::new(Output(sender))),
            state: NoteState::new(QuantizerConfig { enabled: true, subdivision: 16, quantize_release: true }).unwrap(),
            clock: Clock::Jack(JackClock::new(16).unwrap()), origin,
            running: false, suspended: false, status: Arc::new(Mutex::new(String::new())),
        };
        let mut position = JackPosition {
            rolling: true, frame: 0, frame_rate: 48_000, bbt_offset: 0,
            beat: 1, tick: 0.0, bar_start_tick: 0.0, beats_per_bar: 4.0,
            beat_type: 4.0, ticks_per_beat: 960.0, beats_per_minute: 120.0,
        };
        worker.receive(ClockEvent::Jack(position, origin)).unwrap();
        worker.receive(ClockEvent::NoteOn(ControlSource::Touchpad, 60, 100)).unwrap();
        assert!(events.try_recv().is_err());
        worker.tick().unwrap();
        assert_eq!(events.try_recv().unwrap(), (60, 100));
        worker.receive(ClockEvent::NoteOff(ControlSource::Touchpad, 60)).unwrap();
        worker.receive(ClockEvent::NoteOn(ControlSource::Touchpad, 61, 90)).unwrap();
        assert!(events.try_recv().is_err());
        position.rolling = false;
        worker.receive(ClockEvent::Jack(position, origin + Duration::from_millis(100))).unwrap();
        assert_eq!(events.try_recv().unwrap(), (60, 0));
        worker.receive(ClockEvent::NoteOn(ControlSource::Touchpad, 62, 80)).unwrap();
        assert_eq!(events.try_recv().unwrap(), (62, 80));
        let (reply, acknowledged) = mpsc::channel();
        worker.receive(ClockEvent::Suspend(reply)).unwrap();
        acknowledged.recv().unwrap();
        assert_eq!(events.try_recv().unwrap(), (62, 0));
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn shared_midi_cancels_short_taps_and_latches_drone_immediately() {
        let (sender, events) = mpsc::channel();
        let mut midi = SharedMidi::new(Box::new(Output(sender)));
        let runtime = QuantizerRuntime::new(
            midi.clone(),
            QuantizerConfig { enabled: true, subdivision: 4, quantize_release: true },
            ArpeggiatorConfig { bpm: 20, ..Default::default() },
            Instant::now() - Duration::from_millis(100),
        ).unwrap();
        midi.set_quantizer(Some(runtime.sender())).unwrap();
        midi.note_on(60, 75);
        midi.note_off(60);
        midi.note_on(61, 90);
        midi.drone_note_on(61, 127);
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (61, 90));
        midi.note_off(61);
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (61, 0));
        midi.quantizer_suspend(true).unwrap();
        assert!(events.try_recv().is_err());
        midi.set_quantizer(None).unwrap();
        drop(runtime);
    }
}
