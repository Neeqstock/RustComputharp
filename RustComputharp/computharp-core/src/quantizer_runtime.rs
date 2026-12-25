use crate::arpeggiator::{ArpeggiatorConfig, ClockSource, InternalClock};
use crate::arp_scheduler::{Clock, ClockEvent};
use crate::jack_clock::{JackClock, JackSignal};
use crate::midi_clock::{ClockSignal, MidiClock};
use crate::quantizer::{NoteEvent, NoteState, QuantizerConfig};
use crate::shared_midi::SharedMidi;
use crate::view_model::ControlSource;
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
            let drum_state = NoteState::new(config).expect("validated quantizer configuration");
            let mut worker = Worker { midi, state, drum_state, drum_channels: [1, 1],
                clock, origin, running, suspended: false, status: worker_status };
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
    drum_state: NoteState,
    drum_channels: [u8; 2],
    clock: Clock,
    origin: Instant,
    running: bool,
    suspended: bool,
    status: Arc<Mutex<String>>,
}

impl Worker {
    fn try_emit_drums(&self, events: impl IntoIterator<Item = NoteEvent>) -> Result<(), String> {
        let mut failure = None;
        for event in events {
            let (source, pitch, velocity) = match event {
                NoteEvent::On { source, pitch, velocity } => (source, pitch, velocity),
                NoteEvent::Off { source, pitch } => (source, pitch, 0),
            };
            if let Err(error) = self.midi.direct_drum_event(source.index(), self.drum_channels[source.index()], pitch, velocity) {
                eprintln!("Drum MIDI output: {error}");
                if let Ok(mut status) = self.status.lock() { *status = format!("Drum MIDI output: {error}"); }
                if failure.is_none() { failure = Some(error); }
            }
        }
        failure.map_or(Ok(()), Err)
    }

    fn emit_drums(&mut self, events: impl IntoIterator<Item = NoteEvent>) {
        let mut failed_offs = Vec::new();
        for event in events {
            if let NoteEvent::On { source, pitch, .. } = event {
                if failed_offs.contains(&(source, pitch)) { continue; }
            }
            if self.try_emit_drums([event]).is_err() {
                match event {
                    NoteEvent::Off { source, pitch } => {
                        self.drum_state.restore_failed_off(source, pitch);
                        failed_offs.push((source, pitch));
                    }
                    NoteEvent::On { source, pitch, .. } => self.drum_state.forget_failed_on(source, pitch),
                }
            }
        }
    }

    fn clear_drum_source(&mut self, source: ControlSource) -> Result<(), String> {
        let mut failure = None;
        for event in self.drum_state.clear_source(source) {
            if let Err(error) = self.try_emit_drums([event]) {
                if let NoteEvent::Off { source, pitch } = event {
                    self.drum_state.restore_failed_off(source, pitch);
                }
                if failure.is_none() { failure = Some(error); }
            }
        }
        failure.map_or(Ok(()), Err)
    }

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
        let events = self.drum_state.set_clock_running(running && !self.suspended);
        self.emit_drums(events);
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
            let events = self.drum_state.boundary();
            self.emit_drums(events);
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
            ClockEvent::DrumOn(player, channel, note, velocity, retrigger) => {
                let source = ControlSource::ALL[player];
                if self.drum_channels[player] != channel {
                    self.clear_drum_source(source)?;
                    self.drum_channels[player] = channel;
                }
                let events = if retrigger { self.drum_state.retrigger_or_on(source, note, velocity) }
                    else { self.drum_state.note_on(source, note, velocity).into_iter().collect() };
                self.emit_drums(events);
            }
            ClockEvent::DrumOff(player, channel, note) => {
                if self.drum_channels[player] == channel {
                    let event = self.drum_state.note_off(ControlSource::ALL[player], note);
                    self.emit_drums(event);
                }
            }
            ClockEvent::ClearDrums(player, reply) => {
                let result = self.clear_drum_source(ControlSource::ALL[player]);
                reply.send(result).map_err(|error| format!("Quantizer drum clear response failed: {error}"))?;
            }
            ClockEvent::ClearNotes(source, reply) => {
                let events = self.state.clear_source(source);
                self.emit(events);
                reply.send(()).map_err(|error| format!("Quantizer clear response failed: {error}"))?;
            }
            ClockEvent::Suspend(reply) => {
                let result = ControlSource::ALL.into_iter()
                    .try_for_each(|source| self.clear_drum_source(source));
                if let Err(error) = result {
                    reply.send(Err(error)).map_err(|error| format!("Quantizer suspend response failed: {error}"))?;
                    return Ok(true);
                }
                self.suspended = true;
                let events = self.state.clear();
                self.emit(events);
                self.state.set_clock_running(false);
                self.drum_state.set_clock_running(false);
                reply.send(Ok(())).map_err(|error| format!("Quantizer suspend response failed: {error}"))?;
            }
            ClockEvent::Resume(reply) => {
                self.suspended = false;
                let events = self.state.set_clock_running(self.running);
                self.emit(events);
                let events = self.drum_state.set_clock_running(self.running);
                self.emit_drums(events);
                reply.send(Ok(())).map_err(|error| format!("Quantizer resume response failed: {error}"))?;
            }
            ClockEvent::Shutdown => {
                let events = self.state.clear();
                self.emit(events);
                let events = self.drum_state.clear();
                self.emit_drums(events);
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
        let events = self.drum_state.clear();
        self.emit_drums(events);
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

    struct DrumOutput {
        events: Sender<(usize, [u8; 3])>,
        fail_off: bool,
    }

    impl MidiPort for DrumOutput {
        fn send_drum_message(&mut self, player: usize, message: [u8; 3]) -> Result<(), String> {
            if self.fail_off && message[2] == 0 { return Err("drum output failed".into()); }
            self.events.send((player, message)).map_err(|error| error.to_string())
        }
        fn note_on(&mut self, _: u8, _: u8) {}
        fn note_off(&mut self, _: u8) {}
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

    fn drum_worker(fail_off: bool) -> (Worker, Receiver<(usize, [u8; 3])>) {
        let (sender, events) = mpsc::channel();
        let config = QuantizerConfig { enabled: true, subdivision: 16, quantize_release: true };
        let worker = Worker {
            midi: SharedMidi::new(Box::new(DrumOutput { events: sender, fail_off })),
            state: NoteState::new(config).unwrap(),
            drum_state: NoteState::new(config).unwrap(),
            drum_channels: [1, 1],
            clock: Clock::Jack(JackClock::new(16).unwrap()),
            origin: Instant::now(),
            running: false,
            suspended: false,
            status: Arc::new(Mutex::new(String::new())),
        };
        (worker, events)
    }

    #[test]
    fn drums_keep_player_and_channel_on_retrigger_and_clear() {
        let (mut worker, events) = drum_worker(false);
        worker.set_running(true);
        worker.receive(ClockEvent::DrumOn(0, 3, 36, 90, false)).unwrap();
        worker.receive(ClockEvent::DrumOn(1, 5, 36, 80, false)).unwrap();
        worker.receive(ClockEvent::DrumOn(0, 3, 36, 100, true)).unwrap();
        assert!(events.try_recv().is_err());
        let boundary = worker.drum_state.boundary();
        worker.emit_drums(boundary);
        assert_eq!(events.try_recv().unwrap(), (0, [0x92, 36, 100]));
        assert_eq!(events.try_recv().unwrap(), (1, [0x94, 36, 80]));
        worker.receive(ClockEvent::DrumOn(0, 3, 36, 110, true)).unwrap();
        let boundary = worker.drum_state.boundary();
        worker.emit_drums(boundary);
        assert_eq!(events.try_recv().unwrap(), (0, [0x92, 36, 0]));
        assert_eq!(events.try_recv().unwrap(), (0, [0x92, 36, 110]));
        let (reply, result) = mpsc::channel();
        worker.receive(ClockEvent::ClearDrums(0, reply)).unwrap();
        result.recv().unwrap().unwrap();
        assert_eq!(events.try_recv().unwrap(), (0, [0x92, 36, 0]));
        assert!(events.try_recv().is_err());
        worker.receive(ClockEvent::DrumOff(1, 5, 36)).unwrap();
        let boundary = worker.drum_state.boundary();
        worker.emit_drums(boundary);
        assert_eq!(events.try_recv().unwrap(), (1, [0x94, 36, 0]));
    }

    #[test]
    fn drum_channel_changes_release_old_channel_and_ignore_stale_offs() {
        let (mut worker, events) = drum_worker(false);
        worker.receive(ClockEvent::DrumOn(0, 2, 36, 90, false)).unwrap();
        worker.receive(ClockEvent::DrumOn(0, 4, 36, 100, false)).unwrap();
        worker.receive(ClockEvent::DrumOff(0, 2, 36)).unwrap();
        assert_eq!(events.try_recv().unwrap(), (0, [0x91, 36, 90]));
        assert_eq!(events.try_recv().unwrap(), (0, [0x91, 36, 0]));
        assert_eq!(events.try_recv().unwrap(), (0, [0x93, 36, 100]));
        assert!(events.try_recv().is_err());
        worker.receive(ClockEvent::DrumOff(0, 4, 36)).unwrap();
        assert_eq!(events.try_recv().unwrap(), (0, [0x93, 36, 0]));
    }

    #[test]
    fn clearing_drums_reports_output_failures() {
        let (mut worker, _events) = drum_worker(true);
        worker.receive(ClockEvent::DrumOn(0, 1, 36, 90, false)).unwrap();
        let (reply, result) = mpsc::channel();
        worker.receive(ClockEvent::ClearDrums(0, reply)).unwrap();
        assert_eq!(result.recv().unwrap().unwrap_err(), "drum output failed");
        let (reply, result) = mpsc::channel();
        worker.receive(ClockEvent::ClearDrums(0, reply)).unwrap();
        assert_eq!(result.recv().unwrap().unwrap_err(), "drum output failed");
    }

    #[test]
    fn failed_quantized_drum_off_is_retained_and_suspend_reports_failure() {
        let (mut worker, events) = drum_worker(true);
        worker.set_running(true);
        worker.receive(ClockEvent::DrumOn(0, 1, 36, 90, false)).unwrap();
        let boundary = worker.drum_state.boundary();
        worker.emit_drums(boundary);
        assert_eq!(events.try_recv().unwrap(), (0, [0x90, 36, 90]));
        worker.receive(ClockEvent::DrumOff(0, 1, 36)).unwrap();
        let boundary = worker.drum_state.boundary();
        worker.emit_drums(boundary);
        let (reply, result) = mpsc::channel();
        worker.receive(ClockEvent::Suspend(reply)).unwrap();
        assert_eq!(result.recv().unwrap().unwrap_err(), "drum output failed");
        assert!(!worker.suspended);
        assert_eq!(worker.clear_drum_source(ControlSource::Touchpad).unwrap_err(), "drum output failed");
    }

    #[test]
    fn drum_retrigger_after_clock_loss_starts_a_note_in_bypass() {
        let (mut worker, events) = drum_worker(false);
        worker.set_running(true);
        worker.receive(ClockEvent::DrumOn(0, 1, 36, 90, false)).unwrap();
        worker.set_running(false);
        worker.receive(ClockEvent::DrumOn(0, 1, 36, 110, true)).unwrap();
        assert_eq!(events.try_recv().unwrap(), (0, [0x90, 36, 110]));
        worker.receive(ClockEvent::DrumOff(0, 1, 36)).unwrap();
        assert_eq!(events.try_recv().unwrap(), (0, [0x90, 36, 0]));
    }

    #[test]
    fn drum_channel_change_does_not_send_new_notes_when_old_release_fails() {
        let (mut worker, events) = drum_worker(true);
        worker.receive(ClockEvent::DrumOn(0, 1, 36, 90, false)).unwrap();
        assert!(worker.receive(ClockEvent::DrumOn(0, 2, 36, 100, false)).is_err());
        assert_eq!(events.try_recv().unwrap(), (0, [0x90, 36, 90]));
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn shared_drum_midi_validates_and_clears_the_requested_player() {
        let (sender, events) = mpsc::channel();
        let midi = SharedMidi::new(Box::new(DrumOutput { events: sender, fail_off: false }));
        let runtime = QuantizerRuntime::new(
            midi.clone(),
            QuantizerConfig { enabled: true, subdivision: 16, quantize_release: true },
            ArpeggiatorConfig { clock: ClockSource::Midi, ..Default::default() },
            Instant::now(),
        ).unwrap();
        midi.set_quantizer(Some(runtime.sender())).unwrap();
        assert!(midi.drum_note(2, 1, 36, 90, false).is_err());
        assert!(midi.drum_note(0, 0, 36, 90, false).is_err());
        assert!(midi.drum_note(0, 1, 128, 90, false).is_err());
        midi.drum_note(0, 2, 36, 90, false).unwrap();
        midi.drum_note(1, 4, 36, 100, false).unwrap();
        midi.clear_quantized_drums(0).unwrap();
        assert_eq!(events.try_recv().unwrap(), (0, [0x91, 36, 90]));
        assert_eq!(events.try_recv().unwrap(), (1, [0x93, 36, 100]));
        assert_eq!(events.try_recv().unwrap(), (0, [0x91, 36, 0]));
        assert!(events.try_recv().is_err());
        midi.clear_quantized_drums(1).unwrap();
        assert_eq!(events.try_recv().unwrap(), (1, [0x93, 36, 0]));
        midi.set_quantizer(None).unwrap();
        drop(runtime);
    }

    #[test]
    fn shared_drum_midi_propagates_a_clear_failure() {
        let (sender, _events) = mpsc::channel();
        let midi = SharedMidi::new(Box::new(DrumOutput { events: sender, fail_off: true }));
        let runtime = QuantizerRuntime::new(
            midi.clone(),
            QuantizerConfig { enabled: true, subdivision: 16, quantize_release: true },
            ArpeggiatorConfig { clock: ClockSource::Midi, ..Default::default() },
            Instant::now(),
        ).unwrap();
        midi.set_quantizer(Some(runtime.sender())).unwrap();
        midi.drum_note(0, 1, 36, 90, false).unwrap();
        assert_eq!(midi.clear_quantized_drums(0).unwrap_err(), "drum output failed");
        midi.set_quantizer(None).unwrap();
        drop(runtime);
    }

    #[test]
    fn jack_boundaries_stop_and_panic_reconcile_live_notes() {
        let (sender, events) = mpsc::channel();
        let origin = Instant::now() - Duration::from_millis(100);
        let mut worker = Worker {
            midi: SharedMidi::new(Box::new(Output(sender))),
            state: NoteState::new(QuantizerConfig { enabled: true, subdivision: 16, quantize_release: true }).unwrap(),
            drum_state: NoteState::new(QuantizerConfig { enabled: true, subdivision: 16, quantize_release: true }).unwrap(),
            drum_channels: [1, 1],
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
        acknowledged.recv().unwrap().unwrap();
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
