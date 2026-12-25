use crate::arpeggiator::{ClockSource, HeldNote, InternalClock, NoteMode, Pattern, Player};
use crate::jack_clock::{JackClock, JackPosition, JackSignal};
use crate::midi_clock::{ClockSignal, MidiClock};
use crate::shared_midi::SharedMidi;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

enum Action {
    #[cfg(test)]
    Start,
    StartAt(Instant),
    Stop,
    Pattern(usize, Pattern, bool),
    Press(usize, HeldNote),
    Update(usize, HeldNote),
    LatchDrone(usize, Sender<Vec<HeldNote>>),
    ClearDrone(usize),
    Release(usize, u16),
    Touch(usize, bool),
    Gate(usize, u8),
    NoteMode(usize, NoteMode),
    Clear(usize),
    Midi(Vec<u8>, Instant),
    Jack(JackPosition, Instant),
    ClockFailure(String),
    Shutdown,
}

struct Command {
    action: Action,
    reply: Option<Sender<Result<(), String>>>,
}

#[derive(Clone)]
pub struct ClockInput {
    target: Arc<Mutex<Option<(ClockSource, Sender<Command>)>>>,
    quantizer: Arc<Mutex<Option<(ClockSource, Sender<ClockEvent>)>>>,
    observer: Arc<Mutex<crate::clock_view::ClockObserver>>,
    enabled: Arc<AtomicBool>,
}

pub(crate) enum ClockEvent {
    Midi(Vec<u8>, Instant),
    Jack(JackPosition, Instant),
    Failure(String),
    NoteOn(crate::view_model::ControlSource, u8, u8),
    NoteOff(crate::view_model::ControlSource, u8),
    Retrigger(crate::view_model::ControlSource, u8, u8),
    DroneOn(crate::view_model::ControlSource, u8, u8),
    DrumOn(usize, u8, u8, u8, bool),
    DrumOff(usize, u8, u8),
    ClearDrums(usize, Sender<Result<(), String>>),
    ClearNotes(crate::view_model::ControlSource, Sender<()>),
    Suspend(Sender<Result<(), String>>),
    Resume(Sender<Result<(), String>>),
    Shutdown,
}

impl Default for ClockInput {
    fn default() -> Self {
        Self {
            target: Arc::new(Mutex::new(None)),
            quantizer: Arc::new(Mutex::new(None)),
            observer: Arc::new(Mutex::new(crate::clock_view::ClockObserver::new(Instant::now()))),
            enabled: Arc::new(AtomicBool::new(true)),
        }
    }
}

impl ClockInput {
    pub fn paused(&self) -> Self {
        Self { target: self.target.clone(), quantizer: self.quantizer.clone(), observer: self.observer.clone(), enabled: Arc::new(AtomicBool::new(false)) }
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        let _target = self.target.lock().map_err(|_| "Arpeggiator clock lock poisoned")?;
        self.enabled.store(enabled, Ordering::Release);
        Ok(())
    }

    pub(crate) fn attach(&self, source: ClockSource, scheduler: &Scheduler) -> Result<(), String> {
        *self.target.lock().map_err(|_| "Arpeggiator clock lock poisoned")? =
            Some((source, scheduler.sender.clone()));
        Ok(())
    }

    pub(crate) fn detach(&self) -> Result<(), String> {
        *self.target.lock().map_err(|_| "Arpeggiator clock lock poisoned")? = None;
        Ok(())
    }

    pub(crate) fn attach_quantizer(&self, source: ClockSource, sender: Sender<ClockEvent>) -> Result<(), String> {
        *self.quantizer.lock().map_err(|_| "Quantizer clock lock poisoned")? = Some((source, sender));
        Ok(())
    }

    pub(crate) fn detach_quantizer(&self) -> Result<(), String> {
        *self.quantizer.lock().map_err(|_| "Quantizer clock lock poisoned")? = None;
        Ok(())
    }

    pub(crate) fn configure_view(&self, config: crate::arpeggiator::ArpeggiatorConfig) -> Result<(), String> {
        self.observer.lock().map_err(|_| "Clock view lock poisoned")?.configure(config);
        Ok(())
    }

    pub fn internal_origin(&self) -> Result<Instant, String> {
        Ok(self.observer.lock().map_err(|_| "Clock view lock poisoned")?.origin())
    }

    pub(crate) fn meter(&self) -> crate::clock_view::ClockMeter {
        self.observer.lock().map(|observer| observer.meter()).unwrap_or_default()
    }

    pub(crate) fn set_meter(&self, meter: crate::clock_view::ClockMeter) -> Result<(), String> {
        self.observer.lock().map_err(|_| "Clock view lock poisoned")?.set_meter(meter);
        Ok(())
    }

    pub(crate) fn view(&self, at: Instant) -> crate::clock_view::ClockView {
        self.observer.lock().map(|observer| observer.view(at)).unwrap_or(crate::clock_view::ClockView {
            source: ClockSource::Internal, phase: None, meter: Default::default(),
            state: crate::clock_view::ClockViewState::Error,
        })
    }

    fn send(&self, source: ClockSource, action: Action, event: ClockEvent) -> Result<(), String> {
        let target = self.target.lock().map_err(|_| "Arpeggiator clock lock poisoned")?;
        if !self.enabled.load(Ordering::Acquire) { return Ok(()); }
        {
            let mut observer = self.observer.lock().map_err(|_| "Clock view lock poisoned")?;
            match &action {
                Action::Midi(message, at) => observer.midi(message, *at),
                Action::Jack(position, at) => observer.jack(*position, *at),
                Action::ClockFailure(_) => observer.failure(source),
                _ => {}
            }
        }
        if let Some((_, sender)) = target.as_ref().filter(|(current, _)| *current == source) {
            sender.send(Command { action, reply: None }).map_err(|error| format!("Arpeggiator clock delivery failed: {error}"))?;
        }
        let target = self.quantizer.lock().map_err(|_| "Quantizer clock lock poisoned")?;
        if let Some((_, sender)) = target.as_ref().filter(|(current, _)| *current == source) {
            sender.send(event).map_err(|error| format!("Quantizer clock delivery failed: {error}"))?;
        }
        Ok(())
    }

    pub fn midi(&self, message: &[u8], at: Instant) -> Result<(), String> {
        self.send(ClockSource::Midi, Action::Midi(message.to_vec(), at), ClockEvent::Midi(message.to_vec(), at))
    }

    pub fn jack(&self, position: JackPosition, at: Instant) -> Result<(), String> {
        self.send(ClockSource::Jack, Action::Jack(position, at), ClockEvent::Jack(position, at))
    }

    pub fn failure(&self, source: ClockSource, error: String) -> Result<(), String> {
        self.send(source, Action::ClockFailure(error.clone()), ClockEvent::Failure(error))
    }
}

pub(crate) struct Scheduler {
    sender: Sender<Command>,
    worker: Option<JoinHandle<()>>,
    positions: Arc<[AtomicUsize; 2]>,
    status: Arc<Mutex<Option<String>>>,
}

impl Scheduler {
    #[cfg(test)]
    pub(crate) fn new(midi: SharedMidi, bpm: u16, subdivision: u16) -> Result<Self, String> {
        let clock = Clock::Internal(InternalClock::new(bpm, subdivision).map_err(str::to_string)?);
        Self::spawn(midi, clock)
    }

    pub(crate) fn new_internal_at(midi: SharedMidi, bpm: u16, subdivision: u16, origin: Instant) -> Result<Self, String> {
        let clock = Clock::Internal(InternalClock::new(bpm, subdivision).map_err(str::to_string)?);
        Self::spawn_at(midi, clock, origin)
    }

    pub(crate) fn midi_clock(midi: SharedMidi, subdivision: u16) -> Result<Self, String> {
        let clock = Clock::Midi(MidiClock::new(subdivision).map_err(str::to_string)?);
        Self::spawn(midi, clock)
    }

    pub(crate) fn jack_clock(midi: SharedMidi, subdivision: u16) -> Result<Self, String> {
        let clock = Clock::Jack(JackClock::new(subdivision).map_err(str::to_string)?);
        Self::spawn(midi, clock)
    }

    fn spawn(midi: SharedMidi, clock: Clock) -> Result<Self, String> {
        Self::spawn_at(midi, clock, Instant::now())
    }

    fn spawn_at(midi: SharedMidi, clock: Clock, origin: Instant) -> Result<Self, String> {
        let (sender, receiver) = mpsc::channel();
        let worker = Worker::new(midi, clock, origin);
        let positions = worker.positions.clone();
        let status = worker.status.clone();
        let worker = thread::Builder::new().name("Computharp arpeggiator".into())
            .spawn(move || worker.run(receiver))
            .map_err(|error| format!("Could not start arpeggiator scheduler: {error}"))?;
        Ok(Self { sender, worker: Some(worker), positions, status })
    }

    fn send(&self, action: Action) -> Result<(), String> {
        let (reply, result) = mpsc::channel();
        self.sender.send(Command { action, reply: Some(reply) }).map_err(|error| format!("Arpeggiator stopped: {error}"))?;
        result.recv().map_err(|error| format!("Arpeggiator stopped before responding: {error}"))?
    }

    #[cfg(test)]
    pub(crate) fn start(&self) -> Result<(), String> { self.start_at(Instant::now()) }
    pub(crate) fn start_at(&self, at: Instant) -> Result<(), String> {
        self.send(Action::StartAt(at))
    }
    pub(crate) fn stop(&self) -> Result<(), String> { self.send(Action::Stop) }
    pub(crate) fn pattern(&self, player: usize, pattern: Pattern) -> Result<(), String> {
        self.send(Action::Pattern(player, pattern, true))
    }
    pub(crate) fn edit_pattern(&self, player: usize, pattern: Pattern) -> Result<(), String> {
        self.send(Action::Pattern(player, pattern, false))
    }
    pub(crate) fn press(&self, player: usize, note: HeldNote) -> Result<(), String> {
        self.send(Action::Press(player, note))
    }
    pub(crate) fn release(&self, player: usize, key: u16) -> Result<(), String> {
        self.send(Action::Release(player, key))
    }
    pub(crate) fn update(&self, player: usize, note: HeldNote) -> Result<(), String> {
        self.send(Action::Update(player, note))
    }
    pub(crate) fn latch_drone(&self, player: usize) -> Result<Vec<HeldNote>, String> {
        let (sender, receiver) = mpsc::channel();
        self.send(Action::LatchDrone(player, sender))?;
        receiver.recv().map_err(|error| format!("Could not retrieve arpeggiator drone: {error}"))
    }
    pub(crate) fn clear_drone(&self, player: usize) -> Result<(), String> {
        self.send(Action::ClearDrone(player))
    }
    pub(crate) fn touch(&self, player: usize, active: bool) -> Result<(), String> {
        self.send(Action::Touch(player, active))
    }
    pub(crate) fn gate(&self, player: usize, percent: u8) -> Result<(), String> {
        self.send(Action::Gate(player, percent))
    }
    pub(crate) fn note_mode(&self, player: usize, mode: NoteMode) -> Result<(), String> {
        self.send(Action::NoteMode(player, mode))
    }
    pub(crate) fn clear(&self, player: usize) -> Result<(), String> { self.send(Action::Clear(player)) }
    pub(crate) fn midi(&self, message: &[u8], at: Instant) -> Result<(), String> {
        self.send(Action::Midi(message.to_vec(), at))
    }
    pub(crate) fn jack(&self, position: JackPosition, at: Instant) -> Result<(), String> {
        self.send(Action::Jack(position, at))
    }
    pub(crate) fn clock_failure(&self, error: String) -> Result<(), String> {
        self.send(Action::ClockFailure(error))
    }
    pub(crate) fn position(&self, player: usize) -> Option<usize> {
        self.positions.get(player).map(|position| position.load(Ordering::Relaxed))
            .filter(|position| *position != usize::MAX)
    }

    pub(crate) fn take_error(&self) -> Result<Option<String>, String> {
        Ok(self.status.lock().map_err(|_| "Arpeggiator status lock poisoned")?.take())
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        if let Err(error) = self.send(Action::Shutdown) { eprintln!("{error}"); }
        if let Some(worker) = self.worker.take() {
            if let Err(error) = worker.join() { eprintln!("Arpeggiator worker failed: {error:?}"); }
        }
    }
}

pub(crate) enum Clock {
    Internal(InternalClock),
    Midi(MidiClock),
    Jack(JackClock),
}

pub(crate) struct ScheduledStep {
    index: u64,
    at: Duration,
    duration: Option<Duration>,
}

impl Clock {
    pub(crate) fn stop(&mut self) {
        match self { Self::Internal(clock) => clock.stop(), Self::Midi(clock) => clock.stop(), Self::Jack(clock) => clock.stop() }
    }

    pub(crate) fn next_deadline(&self) -> Result<Option<Duration>, &'static str> {
        match self {
            Self::Internal(clock) => clock.next_deadline(),
            Self::Midi(clock) => clock.next_deadline(),
            Self::Jack(clock) => clock.next_deadline(),
        }
    }

    pub(crate) fn poll(&mut self, now: Duration) -> Result<(ClockSignal, Option<ScheduledStep>), &'static str> {
        match self {
            Self::Internal(clock) => Ok((ClockSignal::None, clock.poll(now)?
                .map(|step| ScheduledStep { index: step.index, at: step.at, duration: Some(step.duration) }))),
            Self::Midi(clock) => {
                let (signal, step) = clock.poll(now)?;
                Ok((signal, step.map(|step| ScheduledStep { index: step.index, at: step.at, duration: step.duration })))
            }
            Self::Jack(clock) => {
                let (signal, step) = clock.poll(now)?;
                Ok((if signal == JackSignal::Lost { ClockSignal::Lost } else { ClockSignal::None },
                    step.map(|step| ScheduledStep { index: step.index, at: step.at, duration: Some(step.duration) })))
            }
        }
    }
}

struct Worker {
    midi: SharedMidi,
    clock: Clock,
    origin: Instant,
    players: [Player; 2],
    patterns: [Pattern; 2],
    pending: [Option<(Pattern, bool)>; 2],
    pattern_origin: [u64; 2],
    restart_next: [bool; 2],
    touch: [bool; 2],
    gate: [u8; 2],
    unmeasured_gate: [Option<(Duration, u8)>; 2],
    running: bool,
    positions: Arc<[AtomicUsize; 2]>,
    status: Arc<Mutex<Option<String>>>,
}

impl Worker {
    fn report_error(&self, error: String) {
        eprintln!("{error}");
        match self.status.lock() {
            Ok(mut status) => *status = Some(error),
            Err(error) => eprintln!("Arpeggiator status lock failed: {error}"),
        }
    }

    fn new(midi: SharedMidi, clock: Clock, origin: Instant) -> Self {
        Self {
            midi, clock, origin, players: Default::default(),
            patterns: [Pattern::default(); 2], pending: [None; 2], pattern_origin: [0; 2], restart_next: [false; 2],
            touch: [true; 2], gate: [80; 2], running: false,
            unmeasured_gate: [None; 2],
            positions: Arc::new(std::array::from_fn(|_| AtomicUsize::new(usize::MAX))),
            status: Arc::new(Mutex::new(None)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi::MidiPort;
    use crate::view_model::ControlSource;

    #[test]
    fn clock_input_sends_to_quantizer_when_arpeggiator_is_absent() {
        let input = ClockInput::default();
        let (sender, receiver) = mpsc::channel();
        input.attach_quantizer(ClockSource::Midi, sender).unwrap();
        let at = Instant::now();
        input.midi(&[0xF8], at).unwrap();
        assert!(matches!(receiver.try_recv(), Ok(ClockEvent::Midi(data, received))
            if data == [0xF8] && received == at));
        input.paused().midi(&[0xF8], at).unwrap();
        assert!(receiver.try_recv().is_err());
        input.detach_quantizer().unwrap();
        input.midi(&[0xF8], at).unwrap();
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn clock_input_fans_out_to_arpeggiator_and_quantizer() {
        let input = ClockInput::default();
        let (arp_sender, arp_receiver) = mpsc::channel();
        let (quantizer_sender, quantizer_receiver) = mpsc::channel();
        *input.target.lock().unwrap() = Some((ClockSource::Midi, arp_sender));
        input.attach_quantizer(ClockSource::Midi, quantizer_sender).unwrap();
        let at = Instant::now();
        input.midi(&[0xF8], at).unwrap();
        assert!(matches!(arp_receiver.try_recv(), Ok(Command { action: Action::Midi(data, received), .. })
            if data == [0xF8] && received == at));
        assert!(matches!(quantizer_receiver.try_recv(), Ok(ClockEvent::Midi(data, received))
            if data == [0xF8] && received == at));
    }

    struct FakeMidi {
        source: ControlSource,
        events: Sender<(ControlSource, u8, u8)>,
    }

    impl MidiPort for FakeMidi {
        fn set_control_source(&mut self, source: ControlSource) { self.source = source; }
        fn note_on(&mut self, pitch: u8, velocity: u8) {
            self.events.send((self.source, pitch, velocity)).unwrap();
        }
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

    fn fake() -> (SharedMidi, Receiver<(ControlSource, u8, u8)>) {
        let (events, receiver) = mpsc::channel();
        (SharedMidi::new(Box::new(FakeMidi { source: ControlSource::Touchpad, events })), receiver)
    }

    #[test]
    fn scheduler_releases_on_touch_stop_and_drop() {
        let (midi, events) = fake();
        let scheduler = Scheduler::new(midi, 300, 4).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        scheduler.pattern(0, pattern).unwrap();
        scheduler.press(0, HeldNote { key: 1, pitch: 60, velocity: 100 }).unwrap();
        scheduler.start().unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 100));
        assert_eq!(scheduler.position(0), Some(0));
        assert_eq!(scheduler.position(1), None);
        scheduler.touch(0, false).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 0));
        scheduler.touch(0, true).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 100));
        scheduler.stop().unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 0));
        assert_eq!(scheduler.position(0), None);
        scheduler.start().unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 100));
        drop(scheduler);
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 0));
    }

    #[test]
    fn shared_midi_preserves_other_note_owners_and_selected_source() {
        use crate::arpeggiator::NoteEvent;
        let (midi, events) = fake();
        let mut gui = midi.clone();
        gui.note_on(60, 100);
        midi.arpeggiator_events(0, &[NoteEvent::On { pitch: 60, velocity: 80 }]).unwrap();
        gui.note_off(60);
        assert_eq!(events.try_iter().collect::<Vec<_>>(), vec![(ControlSource::Touchpad, 60, 100)]);
        midi.arpeggiator_events(0, &[NoteEvent::Off { pitch: 60 }]).unwrap();
        assert_eq!(events.recv().unwrap(), (ControlSource::Touchpad, 60, 0));
        gui.set_control_source(ControlSource::Pmp);
        midi.arpeggiator_events(0, &[NoteEvent::On { pitch: 61, velocity: 80 }]).unwrap();
        gui.note_on(62, 100);
        assert_eq!(events.recv().unwrap(), (ControlSource::Touchpad, 61, 80));
        assert_eq!(events.recv().unwrap(), (ControlSource::Pmp, 62, 100));
        assert!(midi.arpeggiator_events(2, &[]).is_err());
    }

    #[test]
    fn instrument_and_scheduler_share_note_ownership() {
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        let scheduler = Scheduler::new(instrument.shared_midi.clone(), 20, 4).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        instrument.midi_port.note_on(60, 100);
        scheduler.pattern(0, pattern).unwrap();
        scheduler.gate(0, 100).unwrap();
        scheduler.press(0, HeldNote { key: 1, pitch: 60, velocity: 80 }).unwrap();
        scheduler.start().unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 100));
        // Wait until the scheduler has processed the step before releasing the instrument owner.
        scheduler.gate(0, 100).unwrap();
        instrument.midi_port.note_off(60);
        assert!(events.try_recv().is_err());
        scheduler.stop().unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 0));
    }

    #[test]
    fn instrument_panic_clears_scheduler_notes_and_held_keys() {
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        let scheduler = Scheduler::new(instrument.shared_midi.clone(), 20, 4).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        for player in 0..2 {
            scheduler.pattern(player, pattern).unwrap();
            scheduler.gate(player, 100).unwrap();
            scheduler.press(player, HeldNote { key: 1, pitch: 60 + player as u8, velocity: 100 }).unwrap();
        }
        scheduler.start().unwrap();
        instrument.arp_scheduler = Some(scheduler);
        instrument.arp_enabled_players = [true; 2];
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 100));
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Pmp, 61, 100));
        instrument.midi_panic();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 0));
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Pmp, 61, 0));
        assert!(events.recv_timeout(Duration::from_millis(50)).is_err());
    }

    #[test]
    fn instrument_keys_feed_scheduler_and_release_immediately() {
        use crate::keyboard::KeyPressState;
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("keyboard".into());
        let scheduler = Scheduler::new(instrument.shared_midi.clone(), 20, 4).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        scheduler.pattern(0, pattern).unwrap();
        scheduler.gate(0, 100).unwrap();
        instrument.arp_scheduler = Some(scheduler);
        instrument.arp_enabled_players = [true; 2];
        let key = crate::ROW_KEY_CODES[1][0];
        assert!(instrument.process_key_event("keyboard", key, KeyPressState::Down));
        assert!(events.try_recv().is_err());
        let pitch = instrument.arp_held[0][0].pitch;
        instrument.arp_scheduler.as_ref().unwrap().start().unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, pitch, 127));
        instrument.process_key_event("keyboard", key, KeyPressState::Up);
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, pitch, 0));
    }

    #[test]
    fn shared_arp_combines_keyboard_keys_and_uses_the_activator_route() {
        use crate::arpeggiator::ArpeggiatorConfig;
        use crate::keyboard::KeyPressState::{Down, Up};
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.configure_arpeggiator(ArpeggiatorConfig {
            clock: ClockSource::Midi, gate: 100, ..Default::default()
        }).unwrap();
        instrument.set_arpeggiator_pattern(1, Pattern::from_rows([1, 0, 0, 0, 0]), true).unwrap();
        instrument.set_arpeggiator_shared(true).unwrap();
        instrument.set_arpeggiator_player_enabled(1, true).unwrap();
        let key = crate::ROW_KEY_CODES[0][0];
        instrument.process_key_event("first", key, Down);
        instrument.process_key_event("second", key, Down);
        assert_eq!(instrument.arp_held[1].len(), 2);
        assert_ne!(instrument.arp_held[1][0].key, instrument.arp_held[1][1].key);
        instrument.arpeggiator_midi_clock(&[0xFA], Instant::now()).unwrap();
        instrument.arpeggiator_midi_clock(&[0xF8], Instant::now()).unwrap();
        let (source, pitch, velocity) = events.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(source, ControlSource::Pmp);
        assert!(velocity > 0);
        instrument.process_key_event("first", key, Up);
        assert!(events.try_recv().is_err());
        instrument.process_key_event("second", key, Up);
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (source, pitch, 0));
    }

    #[test]
    fn shared_pattern_selection_restores_individual_selections() {
        use crate::arpeggiator::SavedPattern;
        let (output, _events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        let patterns: Vec<_> = (1..=3).map(|id| SavedPattern {
            id, name: format!("Pattern {id}"), pattern: Pattern::from_rows([id, 0, 0, 0, 0]),
        }).collect();
        instrument.set_saved_patterns(patterns).unwrap();
        instrument.restore_arpeggiator_selections([Some(1), Some(2)]).unwrap();
        instrument.set_arpeggiator_shared(true).unwrap();
        instrument.set_arpeggiator_player_enabled(1, true).unwrap();
        instrument.select_arpeggiator_pattern(0, 3).unwrap();
        assert_eq!(instrument.arpeggiator_pattern_id(0), Some(3));
        assert_eq!(instrument.arpeggiator_pattern(1), Some(Pattern::from_rows([3, 0, 0, 0, 0])));
        assert_eq!(instrument.saved_arpeggiator_selections(), [Some(1), Some(2)]);
        instrument.set_arpeggiator_shared(false).unwrap();
        assert_eq!(instrument.saved_arpeggiator_selections(), [Some(1), Some(2)]);
        assert_eq!(instrument.arpeggiator_pattern(1), Some(Pattern::from_rows([2, 0, 0, 0, 0])));
    }

    #[test]
    fn shared_drone_from_either_keyboard_latches_the_owner_pattern() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.configure_arpeggiator(crate::arpeggiator::ArpeggiatorConfig {
            clock: ClockSource::Midi, gate: 100, ..Default::default()
        }).unwrap();
        instrument.set_arpeggiator_pattern(1, Pattern::from_rows([1, 0, 0, 0, 0]), true).unwrap();
        instrument.set_arpeggiator_shared(true).unwrap();
        instrument.set_arpeggiator_player_enabled(1, true).unwrap();
        let key = crate::ROW_KEY_CODES[0][0];
        instrument.process_key_event("first", key, Down);
        instrument.arpeggiator_midi_clock(&[0xFA], Instant::now()).unwrap();
        instrument.arpeggiator_midi_clock(&[0xF8], Instant::now()).unwrap();
        let (source, pitch, _) = events.recv_timeout(Duration::from_secs(1)).unwrap();
        instrument.process_key_event("first", 0xA2, Down);
        instrument.process_key_event("first", 0xA2, Up);
        instrument.process_key_event("first", key, Up);
        assert!(events.recv_timeout(Duration::from_millis(50)).is_err());
        instrument.arpeggiator_midi_clock(&[0xFC], Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (source, pitch, 0));
    }

    #[test]
    fn changing_one_multiplayer_mode_preserves_other_quantized_notes() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::view_model::BowModeView;
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.multiplayer.enabled = true;
        instrument.configure_arpeggiator(crate::arpeggiator::ArpeggiatorConfig {
            clock: ClockSource::Midi, ..Default::default()
        }).unwrap();
        let mut quantizer = instrument.quantizer_config();
        quantizer.enabled = true;
        instrument.configure_quantizer(quantizer).unwrap();
        let key = crate::ROW_KEY_CODES[0][0];
        instrument.process_key_event("first", key, Down);
        instrument.process_key_event("second", key, Down);
        let first = events.recv_timeout(Duration::from_secs(1)).unwrap();
        let second = events.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!((first.0, second.0), (ControlSource::Touchpad, ControlSource::Pmp));
        instrument.set_player_mode(0, BowModeView::Pad).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (first.0, first.1, 0));
        assert!(events.recv_timeout(Duration::from_millis(50)).is_err());
        instrument.process_key_event("second", key, Up);
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (second.0, second.1, 0));
    }

    #[test]
    fn changing_other_player_mode_preserves_shared_arpeggio() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::view_model::BowModeView;
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.multiplayer.enabled = true;
        instrument.configure_arpeggiator(crate::arpeggiator::ArpeggiatorConfig {
            clock: ClockSource::Midi, gate: 100, ..Default::default()
        }).unwrap();
        instrument.set_arpeggiator_pattern(1, Pattern::from_rows([1, 0, 0, 0, 0]), true).unwrap();
        instrument.set_arpeggiator_shared(true).unwrap();
        instrument.set_arpeggiator_player_enabled(1, true).unwrap();
        let key = crate::ROW_KEY_CODES[0][0];
        instrument.process_key_event("first", key, Down);
        instrument.process_key_event("second", key, Down);
        instrument.arpeggiator_midi_clock(&[0xFA], Instant::now()).unwrap();
        instrument.arpeggiator_midi_clock(&[0xF8], Instant::now()).unwrap();
        let (source, pitch, _) = events.recv_timeout(Duration::from_secs(1)).unwrap();
        instrument.set_player_mode(0, BowModeView::Pad).unwrap();
        assert!(events.recv_timeout(Duration::from_millis(50)).is_err());
        instrument.process_key_event("second", key, Up);
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (source, pitch, 0));
    }

    #[test]
    fn instrument_touch_gates_scheduler_and_supplies_velocity() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState;
        use crate::view_model::BowModeView;
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("keyboard".into());
        instrument.set_bow_mode(BowModeView::Pad);
        let scheduler = Scheduler::new(instrument.shared_midi.clone(), 20, 4).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        scheduler.pattern(0, pattern).unwrap();
        scheduler.gate(0, 100).unwrap();
        instrument.arp_scheduler = Some(scheduler);
        instrument.arp_enabled_players = [true; 2];
        let key = crate::ROW_KEY_CODES[1][0];
        instrument.process_key_event("keyboard", key, KeyPressState::Down);
        instrument.process_touchpad(TouchpadFrame {
            position: Some((0.5, 0.0)), contacts: vec![(0.5, 0.0)],
            contact_ids: Vec::new(), at: Duration::ZERO,
        }).unwrap();
        let note = instrument.arp_held[0][0];
        instrument.arp_scheduler.as_ref().unwrap().start().unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, note.pitch, 127));
        instrument.process_touchpad(TouchpadFrame {
            position: None, contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::from_millis(1),
        }).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, note.pitch, 0));
    }

    #[test]
    fn touch_modes_stop_steps_on_release_and_pad_hold_keeps_playing() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState;
        use crate::view_model::BowModeView;
        for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar, BowModeView::PadHold] {
            let (output, events) = mpsc::channel();
            let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
                source: ControlSource::Touchpad, events: output,
            }));
            instrument.set_primary_device("keyboard".into());
            instrument.set_bow_mode(mode);
            let scheduler = Scheduler::new(instrument.shared_midi.clone(), 20, 4).unwrap();
            scheduler.pattern(0, Pattern::from_rows([1, 0, 0, 0, 0])).unwrap();
            scheduler.gate(0, 100).unwrap();
            instrument.arp_scheduler = Some(scheduler);
            instrument.arp_enabled_players = [true; 2];
            instrument.process_key_event("keyboard", crate::ROW_KEY_CODES[1][0], KeyPressState::Down);
            instrument.process_touchpad(TouchpadFrame {
                position: Some((0.5, 0.0)), contacts: vec![(0.5, 0.0)],
                contact_ids: Vec::new(), at: Duration::ZERO,
            }).unwrap();
            instrument.arp_scheduler.as_ref().unwrap().start().unwrap();
            let (source, pitch, velocity) = events.recv_timeout(Duration::from_secs(2)).unwrap();
            assert!(velocity > 0, "{mode}");
            instrument.process_touchpad(TouchpadFrame {
                position: None, contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::from_millis(1),
            }).unwrap();
            if mode == BowModeView::PadHold {
                assert!(events.recv_timeout(Duration::from_millis(40)).is_err(), "{mode}");
            } else {
                assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (source, pitch, 0), "{mode}");
            }
            instrument.midi_panic();
            if mode == BowModeView::PadHold {
                assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (source, pitch, 0));
            }
        }
    }

    #[test]
    fn gate_source_tracks_axis_and_controls_note_duration() {
        use crate::arpeggiator::{ArpeggiatorConfig, GateSource};
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState;
        use crate::view_model::BowModeView;

        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("keyboard".into());
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.configure_arpeggiator(ArpeggiatorConfig {
            bpm: 20, subdivision: 4, gate: 80, ..Default::default()
        }).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        instrument.set_arpeggiator_pattern(0, pattern, true).unwrap();
        instrument.set_arpeggiator_gate_source(0, GateSource::X).unwrap();
        instrument.set_arpeggiator_enabled(true).unwrap();
        instrument.process_key_event("keyboard", crate::ROW_KEY_CODES[1][0], KeyPressState::Down);
        instrument.process_touchpad(TouchpadFrame {
            position: Some((0.0, 0.5)), contacts: vec![(0.0, 0.5)],
            contact_ids: Vec::new(), at: Duration::ZERO,
        }).unwrap();
        assert_eq!(instrument.arp_gate_values[0], Some(1));
        let (_, pitch, velocity) = events.recv_timeout(Duration::from_secs(4)).unwrap();
        assert!(velocity > 0);
        let started = Instant::now();
        assert_eq!(events.recv_timeout(Duration::from_millis(500)).unwrap(), (ControlSource::Touchpad, pitch, 0));
        assert!(started.elapsed() < Duration::from_millis(500));
        instrument.process_touchpad(TouchpadFrame {
            position: Some((1.0, 0.5)), contacts: vec![(1.0, 0.5)],
            contact_ids: Vec::new(), at: Duration::from_millis(1),
        }).unwrap();
        assert_eq!(instrument.arp_gate_values[0], Some(100));
        instrument.set_arpeggiator_gate_source(0, GateSource::XInverted).unwrap();
        assert_eq!(instrument.arp_gate_values[0], Some(1));
        instrument.process_touchpad(TouchpadFrame {
            position: Some((0.0, 0.5)), contacts: vec![(0.0, 0.5)],
            contact_ids: Vec::new(), at: Duration::from_millis(2),
        }).unwrap();
        assert_eq!(instrument.arp_gate_values[0], Some(100));
        instrument.set_arpeggiator_gate_source(0, GateSource::Y).unwrap();
        let normal_y = instrument.arp_gate_values[0].unwrap();
        instrument.set_arpeggiator_gate_source(0, GateSource::YInverted).unwrap();
        assert_eq!(instrument.arp_gate_values[0], Some(101 - normal_y));
        assert_eq!(instrument.arpeggiator_gate_sources()[1], GateSource::Fixed);
        instrument.process_touchpad(TouchpadFrame {
            position: None, contacts: Vec::new(), contact_ids: Vec::new(),
            at: Duration::from_millis(3),
        }).unwrap();
        assert_eq!(instrument.arp_gate_values[0], Some(80));
        instrument.set_arpeggiator_gate_source(0, GateSource::Fixed).unwrap();
        assert_eq!(instrument.arp_gate_values[0], Some(80));
    }

    #[test]
    fn instrument_enable_and_disable_reconcile_live_notes() {
        use crate::arpeggiator::ArpeggiatorConfig;
        use crate::keyboard::KeyPressState;
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("keyboard".into());
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        instrument.set_arpeggiator_pattern(0, pattern, true).unwrap();
        instrument.configure_arpeggiator(ArpeggiatorConfig {
            clock: ClockSource::Midi, bpm: 20, subdivision: 4, gate: 100, ..Default::default()
        }).unwrap();
        let key = crate::ROW_KEY_CODES[0][0];
        instrument.process_key_event("keyboard", key, KeyPressState::Down);
        let (_, pitch, _) = events.recv_timeout(Duration::from_secs(2)).unwrap();
        instrument.set_arpeggiator_enabled(true).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, pitch, 0));
        assert!(instrument.arpeggiator_enabled());
        assert!(matches!(instrument.view_model().playback, crate::view_model::PlaybackView::Arpeggiator { .. }));
        assert!(instrument.configure_arpeggiator(ArpeggiatorConfig {
            gate: 0, ..instrument.arpeggiator_config()
        }).is_err());
        assert!(instrument.arpeggiator_enabled());
        instrument.process_key_event("keyboard", key, KeyPressState::Up);
        instrument.process_key_event("keyboard", key, KeyPressState::Down);
        instrument.set_arpeggiator_enabled(false).unwrap();
        assert!(!instrument.arpeggiator_enabled());
        assert_eq!(instrument.view_model().playback, crate::view_model::PlaybackView::Normal);
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (ControlSource::Touchpad, pitch, 127));
        instrument.process_key_event("keyboard", key, KeyPressState::Up);
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (ControlSource::Touchpad, pitch, 0));
    }

    #[test]
    fn drone_latches_arpeggiator_chord_before_playback_and_follows_transport() {
        use crate::arpeggiator::ArpeggiatorConfig;
        use crate::keyboard::KeyPressState::{Down, Up};
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("keyboard".into());
        instrument.configure_arpeggiator(ArpeggiatorConfig {
            clock: ClockSource::Midi, gate: 100, ..Default::default()
        }).unwrap();
        instrument.set_arpeggiator_pattern(0, Pattern::from_rows([1, 1, 0, 0, 0]), true).unwrap();
        instrument.set_arpeggiator_enabled(true).unwrap();
        for key in crate::ROW_KEY_CODES[0].iter().take(2) {
            instrument.process_key_event("keyboard", *key, Down);
        }
        instrument.process_key_event("keyboard", 0xA2, Down);
        instrument.process_key_event("keyboard", 0xA2, Up);
        assert_eq!(instrument.drone_notes.len(), 2);
        let pitches: Vec<_> = instrument.drone_notes.iter().map(|note| note.pitch_value() as u8).collect();
        for key in crate::ROW_KEY_CODES[0].iter().take(2) {
            instrument.process_key_event("keyboard", *key, Up);
        }
        assert!(events.try_recv().is_err());
        instrument.arpeggiator_midi_clock(&[0xFA], Instant::now()).unwrap();
        instrument.arpeggiator_midi_clock(&[0xF8], Instant::now()).unwrap();
        for pitch in &pitches {
            assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (ControlSource::Touchpad, *pitch, 127));
        }
        instrument.arpeggiator_midi_clock(&[0xFC], Instant::now()).unwrap();
        for pitch in &pitches {
            assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (ControlSource::Touchpad, *pitch, 0));
        }
        instrument.arpeggiator_midi_clock(&[0xFA], Instant::now()).unwrap();
        instrument.arpeggiator_midi_clock(&[0xF8], Instant::now()).unwrap();
        for pitch in &pitches {
            assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (ControlSource::Touchpad, *pitch, 127));
        }
        instrument.midi_panic();
        for pitch in &pitches {
            assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (ControlSource::Touchpad, *pitch, 0));
        }
        assert!(instrument.drone_notes.is_empty());
        instrument.arpeggiator_midi_clock(&[0xFA], Instant::now()).unwrap();
        instrument.arpeggiator_midi_clock(&[0xF8], Instant::now()).unwrap();
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn drone_touch_lift_and_return_follow_arp_steps_for_either_keyboard() {
        use crate::arpeggiator::ArpeggiatorConfig;
        use crate::keyboard::KeyPressState::{Down, Up};
        for player in 0..2 {
            let (output, events) = mpsc::channel();
            let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
                source: ControlSource::Touchpad, events: output,
            }));
            if player == 0 { instrument.set_primary_device("keyboard".into()); }
            else { instrument.set_secondary_device("keyboard".into()); }
            instrument.set_bow_mode(crate::view_model::BowModeView::Pad);
            instrument.configure_arpeggiator(ArpeggiatorConfig {
                clock: ClockSource::Midi, ..Default::default()
            }).unwrap();
            instrument.set_arpeggiator_pattern(player, Pattern::from_rows([1, 0, 0, 0, 0]), true).unwrap();
            instrument.set_arpeggiator_enabled(true).unwrap();
            instrument.process_key_event("keyboard", 0x08, Down);
            let key = crate::ROW_KEY_CODES[0][0];
            instrument.process_key_event("keyboard", key, Down);
            instrument.process_key_event("keyboard", 0xA2, Down);
            instrument.process_key_event("keyboard", 0xA2, Up);
            instrument.process_key_event("keyboard", key, Up);
            let pitch = instrument.drone_notes[0].pitch_value() as u8;
            let source = crate::Instrument::player_source(player);
            instrument.arpeggiator_midi_clock(&[0xFA], Instant::now()).unwrap();
            instrument.arpeggiator_midi_clock(&[0xF8], Instant::now()).unwrap();
            assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (source, pitch, 127));
            instrument.process_key_event("keyboard", 0x08, Up);
            assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (source, pitch, 0));
            instrument.process_key_event("keyboard", 0x08, Down);
            assert!(events.try_recv().is_err(), "Touch onset must not play an unsequenced drone");
            instrument.arpeggiator_midi_clock(&[0xFA], Instant::now()).unwrap();
            instrument.arpeggiator_midi_clock(&[0xF8], Instant::now()).unwrap();
            assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (source, pitch, 127));
            instrument.reset_pfp_touch();
            assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (source, pitch, 0));
            assert!(instrument.drone_notes.is_empty());
        }
    }

    #[test]
    fn editor_live_changes_survive_failed_save_and_can_be_discarded() {
        use crate::arpeggiator::{EditorTransition, UnsavedDecision};
        let (output, _) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.open_arpeggiator_editor(0).unwrap();
        let key = crate::ROW_KEY_CODES[0][0];
        instrument.arpeggiator_editor_key(0, key, true).unwrap();
        instrument.arpeggiator_editor_key(0, key, true).unwrap();
        assert_eq!(instrument.arpeggiator_pattern(0).unwrap().get(0, 0), Some(true));
        let view = instrument.view_model();
        assert!(view.primary_keyboard.rows[0][0].arp_cell.unwrap().enabled);
        assert!(view.secondary_keyboard.rows[0][0].arp_cell.unwrap().enabled);
        assert!(view.primary_keyboard.rows[1][10].arp_cell.is_none());
        instrument.scroll_arpeggiator_editor(1).unwrap();
        assert!(!instrument.view_model().primary_keyboard.rows[0][0].arp_cell.unwrap().enabled);
        assert!(!instrument.request_arpeggiator_transition(EditorTransition::Close).unwrap());
        assert!(instrument.resolve_arpeggiator_transition(UnsavedDecision::Save,
            |_, _| Err("write failed".into())).is_err());
        assert_eq!(instrument.arpeggiator_pattern(0).unwrap().get(0, 0), Some(true));
        assert!(!instrument.resolve_arpeggiator_transition(UnsavedDecision::Cancel,
            |_, _| unreachable!()).unwrap());
        assert!(!instrument.request_arpeggiator_transition(EditorTransition::Close).unwrap());
        assert!(instrument.resolve_arpeggiator_transition(UnsavedDecision::Discard,
            |_, _| unreachable!()).unwrap());
        assert!(!instrument.arpeggiator_editor_open());
        assert_eq!(instrument.arpeggiator_pattern(0).unwrap().get(0, 0), Some(false));
        instrument.open_arpeggiator_editor(0).unwrap();
    }

    #[test]
    fn selector_edits_muted_cells_without_retriggering_held_keys() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let (output, _) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("keyboard".into());
        instrument.open_arpeggiator_editor(0).unwrap();
        let key = crate::ROW_KEY_CODES[0][0];
        instrument.process_key_event("keyboard", 0xA3, Down);
        instrument.process_key_event("keyboard", key, Down);
        instrument.process_key_event("keyboard", key, Down);
        let cell = instrument.view_model().primary_keyboard.rows[0][0].arp_cell.unwrap();
        assert!(cell.muted && !cell.enabled);
        instrument.process_key_event("keyboard", 0xA3, Up);
        instrument.process_key_event("keyboard", key, Up);
        instrument.process_key_event("keyboard", 0xA3, Down);
        instrument.process_key_event("keyboard", key, Down);
        let cell = instrument.view_model().primary_keyboard.rows[0][0].arp_cell.unwrap();
        assert!(cell.enabled && !cell.muted);
        instrument.process_key_event("keyboard", key, Up);
        instrument.process_key_event("keyboard", key, Down);
        assert!(instrument.view_model().primary_keyboard.rows[0][0].arp_cell.unwrap().muted);
        instrument.process_key_event("keyboard", key, Up);
        instrument.process_key_event("keyboard", 0xA3, Up);
        instrument.process_key_event("keyboard", key, Down);
        assert!(instrument.arpeggiator_pattern(0).unwrap().is_empty());
        instrument.process_key_event("keyboard", key, Up);
        instrument.scroll_arpeggiator_editor(12).unwrap();
        instrument.process_key_event("keyboard", 0xA3, Down);
        instrument.process_key_event("keyboard", key, Down);
        instrument.process_key_event("keyboard", key, Up);
        instrument.process_key_event("keyboard", 0xA3, Up);
        instrument.scroll_arpeggiator_editor(-12).unwrap();
        let view = instrument.arpeggiator_editor_view().unwrap();
        assert_eq!((view.length, view.hidden_right), (13, true));
        instrument.scroll_arpeggiator_editor(13).unwrap();
        assert!(instrument.arpeggiator_editor_view().unwrap().hidden_left);
    }

    #[test]
    fn menu_view_shortcuts_do_not_play_notes_or_conflict_with_releases() {
        use crate::arpeggiator::UnsavedDecision;
        use crate::keyboard::KeyPressState::{Down, Up};
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("keyboard".into());
        instrument.process_key_event("keyboard", 0x5D, Down);
        instrument.process_key_event("keyboard", 0x41, Down);
        instrument.process_key_event("keyboard", 0x41, Down);
        instrument.process_key_event("keyboard", 0x5D, Up);
        instrument.process_key_event("keyboard", 0x41, Up);
        assert!(instrument.arpeggiator_editor_open());
        assert!(events.try_recv().is_err());
        instrument.arpeggiator_editor_key(0, crate::ROW_KEY_CODES[0][0], true).unwrap();
        instrument.arpeggiator_editor_key(0, crate::ROW_KEY_CODES[0][0], false).unwrap();
        instrument.process_key_event("keyboard", 0x5D, Down);
        instrument.process_key_event("keyboard", 0x49, Down);
        instrument.process_key_event("keyboard", 0x5D, Up);
        instrument.process_key_event("keyboard", 0x49, Up);
        assert!(instrument.arpeggiator_editor_pending().is_some());
        instrument.resolve_arpeggiator_transition(UnsavedDecision::Discard, |_, _| unreachable!()).unwrap();
        assert!(!instrument.arpeggiator_editor_open());
        instrument.process_key_event("keyboard", 0xA3, Down);
        instrument.process_key_event("keyboard", 0xA2, Down);
        instrument.process_key_event("keyboard", 0xA2, Down);
        instrument.process_key_event("keyboard", 0xA2, Up);
        instrument.process_key_event("keyboard", 0xA3, Up);
        assert!(instrument.arpeggiator_enabled());
        assert!(!instrument.quantizer_config().enabled);
        instrument.process_key_event("keyboard", 0xA3, Down);
        instrument.process_key_event("keyboard", 0xA2, Down);
        instrument.process_key_event("keyboard", 0xA2, Up);
        instrument.process_key_event("keyboard", 0xA3, Up);
        assert!(!instrument.arpeggiator_enabled());
        assert!(!instrument.quantizer_config().enabled);
        instrument.process_key_event("keyboard", 0xA3, Down);
        instrument.process_key_event("keyboard", 0xA2, Down);
        instrument.process_key_event("keyboard", 0xA2, Down);
        instrument.process_key_event("keyboard", 0xA2, Up);
        instrument.process_key_event("keyboard", 0xA3, Up);
        assert!(instrument.arpeggiator_enabled());
        assert!(!instrument.quantizer_config().enabled);
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn menu_shortcuts_are_per_keyboard_and_preserve_held_notes() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.process_key_event("first", 0x41, Down);
        let (source, pitch, velocity) = events.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(velocity > 0);
        instrument.process_key_event("first", 0x5D, Down);
        instrument.process_key_event("first", 0x41, Down);
        instrument.process_key_event("first", 0x5D, Up);
        instrument.process_key_event("first", 0x41, Up);
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (source, pitch, 0));
        assert!(!instrument.arpeggiator_editor_open());

        instrument.process_key_event("first", 0x5D, Down);
        instrument.process_key_event("second", 0x41, Down);
        assert!(!instrument.arpeggiator_editor_open());
        instrument.process_key_event("second", 0x41, Up);
        instrument.process_key_event("first", 0x5D, Up);
        while events.try_recv().is_ok() {}
        instrument.process_key_event("second", 0x5D, Down);
        instrument.process_key_event("second", 0x41, Down);
        instrument.process_key_event("second", 0x41, Up);
        instrument.process_key_event("second", 0x5D, Up);
        assert!(instrument.arpeggiator_editor_open());
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn clock_shortcut_respects_both_keyboards_prompts_and_editor() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::console::ConsoleKey;
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        for keyboard in ["first", "second"] {
            instrument.process_key_event(keyboard, 0x5D, Down);
            instrument.process_key_event(keyboard, 0x43, Down);
            assert!(instrument.console_active());
            assert!(instrument.console_view().breadcrumb.to_lowercase().contains("clock"));
            let view = instrument.console_view();
            instrument.process_key_event(keyboard, 0x43, Down);
            assert_eq!(instrument.console_view(), view);
            instrument.process_key_event(keyboard, 0x43, Up);
            instrument.process_key_event(keyboard, 0x5D, Up);
            instrument.set_console_active(false);
            assert!(!instrument.shortcut_keys.contains(&(if keyboard == "first" {
                crate::keyboard::KeyboardId::Primary
            } else { crate::keyboard::KeyboardId::Secondary }, 0x43)));
        }
        assert!(events.try_recv().is_err());
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(7));
        instrument.console_input(ConsoleKey::Digit(3));
        assert!(instrument.console_editing());
        let prompt = instrument.console_view().edit;
        instrument.process_key_event("first", 0x5D, Down);
        instrument.process_key_event("first", 0x43, Down);
        instrument.process_key_event("first", 0x43, Up);
        instrument.process_key_event("first", 0x5D, Up);
        assert_eq!(instrument.console_view().edit, prompt);
        instrument.console_edit_key(crate::console::EditKey::Cancel);
        instrument.set_console_active(false);
        instrument.open_arpeggiator_editor(0).unwrap();
        instrument.process_key_event("second", 0x5D, Down);
        instrument.process_key_event("second", 0x43, Down);
        assert!(instrument.arpeggiator_editor_open());
        assert!(!instrument.console_active());
        assert!(instrument.console_view().message.unwrap().contains("Close the arpeggiator editor"));
        instrument.process_key_event("second", 0x43, Up);
        instrument.process_key_event("second", 0x5D, Up);
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn quantizer_shortcut_is_independent_while_arp_plays() {
        use crate::arpeggiator::ArpeggiatorConfig;
        use crate::keyboard::KeyPressState::{Down, Up};
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.configure_arpeggiator(ArpeggiatorConfig {
            clock: ClockSource::Midi, gate: 100, ..Default::default()
        }).unwrap();
        let shortcut = |instrument: &mut crate::Instrument, keyboard| {
            for (key, state) in [(0x5D, Down), (0x51, Down), (0x51, Down), (0x51, Up), (0x5D, Up)] {
                instrument.process_key_event(keyboard, key, state);
            }
        };
        shortcut(&mut instrument, "first");
        assert!(instrument.quantizer_config().enabled);
        assert!(instrument.quantizer_runtime.is_some());
        assert!(instrument.take_console_events().contains(&crate::console::ConsoleEvent::SettingsChanged));
        instrument.set_arpeggiator_pattern(0, Pattern::from_rows([1, 0, 0, 0, 0]), true).unwrap();
        instrument.set_arpeggiator_enabled(true).unwrap();
        assert!(instrument.quantizer_config().enabled);
        assert!(instrument.quantizer_runtime.is_some());
        assert_eq!(instrument.quantizer_status().as_deref(), Some("Bypass: clock stopped or unavailable"));
        instrument.process_key_event("first", crate::ROW_KEY_CODES[0][0], Down);
        instrument.arpeggiator_midi_clock(&[0xFA], Instant::now()).unwrap();
        instrument.arpeggiator_midi_clock(&[0xF8], Instant::now()).unwrap();
        let (source, pitch, velocity) = events.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(velocity > 0);
        shortcut(&mut instrument, "second");
        assert!(!instrument.quantizer_config().enabled);
        assert!(instrument.arpeggiator_enabled());
        assert!(events.try_recv().is_err(), "toggling the bypassed quantizer must not interrupt the arp");
        shortcut(&mut instrument, "second");
        assert!(instrument.quantizer_config().enabled);
        assert!(instrument.quantizer_runtime.is_some());
        assert!(events.try_recv().is_err());
        instrument.arpeggiator_midi_clock(&[0xFC], Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (source, pitch, 0));
        instrument.set_arpeggiator_enabled(false).unwrap();
        assert!(instrument.quantizer_config().enabled);
        assert!(instrument.quantizer_runtime.is_some());
        instrument.set_arpeggiator_enabled(true).unwrap();
        shortcut(&mut instrument, "second");
        instrument.set_arpeggiator_enabled(false).unwrap();
        assert!(!instrument.quantizer_config().enabled);
        assert!(instrument.quantizer_runtime.is_none());
        shortcut(&mut instrument, "first");
        assert!(instrument.quantizer_config().enabled);
        assert!(instrument.quantizer_runtime.is_some());
    }

    #[test]
    fn quantizer_shortcut_follows_the_displayed_french_q_key() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let (output, _events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("keyboard".into());
        let mut display = instrument.keyboard_display();
        display.legends = crate::view_model::KeyboardLegends::French;
        instrument.set_keyboard_display(display);
        for (code, state) in [(0x5D, Down), (0x41, Down), (0x41, Up), (0x5D, Up)] {
            instrument.process_key_event("keyboard", code, state);
        }
        assert!(instrument.quantizer_config().enabled);
        assert!(!instrument.arpeggiator_editor_open());
    }

    #[test]
    fn music_playback_view_tracks_modes_selected_patterns_and_unsaved_names() {
        use crate::arpeggiator::{EditorTransition, SavedPattern};
        use crate::view_model::PlaybackView;
        let (output, _events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        assert_eq!(instrument.view_model().playback, PlaybackView::Normal);
        instrument.set_saved_patterns(vec![
            SavedPattern { id: 1, name: "First".into(), pattern: Pattern::default() },
            SavedPattern { id: 2, name: "Second".into(), pattern: Pattern::default() },
        ]).unwrap();
        instrument.select_arpeggiator_pattern(0, 1).unwrap();
        instrument.select_arpeggiator_pattern(1, 2).unwrap();
        instrument.set_arpeggiator_enabled(true).unwrap();
        assert_eq!(instrument.view_model().playback, PlaybackView::Arpeggiator { pattern: "First".into() });
        instrument.console.arp_player = 1;
        assert_eq!(instrument.view_model().playback, PlaybackView::Arpeggiator { pattern: "Second".into() });
        instrument.open_arpeggiator_editor(0).unwrap();
        assert_eq!(instrument.view_model().playback, PlaybackView::Arpeggiator { pattern: "First".into() });
        instrument.request_arpeggiator_transition(EditorTransition::Close).unwrap();
        assert_eq!(instrument.view_model().playback, PlaybackView::Arpeggiator { pattern: "Second".into() });
        instrument.configure_quantizer(crate::quantizer::QuantizerConfig {
            enabled: true, ..Default::default()
        }).unwrap();
        assert_eq!(instrument.view_model().playback, PlaybackView::Arpeggiator { pattern: "Second".into() });
        instrument.set_arpeggiator_enabled(false).unwrap();
        assert_eq!(instrument.view_model().playback, PlaybackView::Quantizer { subdivision: 16 });
        instrument.configure_quantizer(crate::quantizer::QuantizerConfig {
            enabled: true, subdivision: 32, ..Default::default()
        }).unwrap();
        assert_eq!(instrument.view_model().playback, PlaybackView::Quantizer { subdivision: 32 });
        instrument.configure_quantizer(crate::quantizer::QuantizerConfig::default()).unwrap();
        assert_eq!(instrument.view_model().playback, PlaybackView::Normal);
        instrument.set_arpeggiator_enabled(true).unwrap();
        instrument.create_arpeggiator_pattern(1, "Unsaved".into()).unwrap();
        assert_eq!(instrument.view_model().playback, PlaybackView::Arpeggiator { pattern: "Unsaved".into() });
    }

    #[test]
    fn internal_view_keeps_origin_when_runtimes_toggle() {
        let (output, _) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        let at = instrument.arp_clock_input.internal_origin().unwrap() + Duration::from_millis(750);
        let before = instrument.clock_view_at(at);
        instrument.set_arpeggiator_enabled(true).unwrap();
        assert_eq!(instrument.clock_view_at(at), before);
        instrument.configure_quantizer(crate::quantizer::QuantizerConfig {
            enabled: true, ..Default::default()
        }).unwrap();
        assert_eq!(instrument.clock_view_at(at), before);
        instrument.set_arpeggiator_enabled(false).unwrap();
        instrument.configure_quantizer(crate::quantizer::QuantizerConfig::default()).unwrap();
        assert_eq!(instrument.clock_view_at(at), before);
    }

    #[test]
    fn scheduler_rejects_bad_commands_and_releases_keys_independently() {
        let (midi, events) = fake();
        let scheduler = Scheduler::new(midi, 300, 4).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        for player in 0..2 {
            scheduler.pattern(player, pattern).unwrap();
            scheduler.press(player, HeldNote { key: 1, pitch: 60 + player as u8, velocity: 100 }).unwrap();
        }
        scheduler.update(1, HeldNote { key: 1, pitch: 61, velocity: 90 }).unwrap();
        assert!(scheduler.gate(0, 0).is_err());
        assert!(scheduler.pattern(2, pattern).is_err());
        scheduler.gate(0, 100).unwrap();
        scheduler.start().unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 100));
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Pmp, 61, 90));
        scheduler.release(0, 1).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 0));
        scheduler.clear(1).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Pmp, 61, 0));
        scheduler.stop().unwrap();
    }

    #[test]
    fn midi_transport_and_clock_loss_release_sounding_notes() {
        let (midi, events) = fake();
        let scheduler = Scheduler::midi_clock(midi, 4).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        scheduler.pattern(0, pattern).unwrap();
        scheduler.gate(0, 100).unwrap();
        scheduler.press(0, HeldNote { key: 1, pitch: 60, velocity: 100 }).unwrap();
        assert!(scheduler.start().is_err());
        scheduler.midi(&[0xF8], Instant::now()).unwrap();
        thread::sleep(Duration::from_millis(30));
        scheduler.midi(&[0xFA], Instant::now()).unwrap();
        scheduler.midi(&[0xF8], Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 100));
        scheduler.midi(&[0xF2, 1, 0], Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 0));
        scheduler.midi(&[0xFC], Instant::now()).unwrap();
        thread::sleep(Duration::from_millis(30));
        scheduler.midi(&[0xFA], Instant::now()).unwrap();
        scheduler.midi(&[0xF8], Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 100));
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 0));
    }

    #[test]
    fn note_modes_are_independent_and_change_without_restarting_transport() {
        let (midi, events) = fake();
        let scheduler = Scheduler::midi_clock(midi, 16).unwrap();
        let pattern = Pattern::from_rows([0, 1, 0, 0, 0]);
        for player in 0..2 {
            scheduler.pattern(player, pattern).unwrap();
            scheduler.press(player, HeldNote { key: 1, pitch: 60 + player as u8, velocity: 100 }).unwrap();
        }
        scheduler.note_mode(1, NoteMode::Cyclic).unwrap();
        scheduler.midi(&[0xFA], Instant::now()).unwrap();
        scheduler.midi(&[0xF8], Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_millis(500)).unwrap(), (ControlSource::Pmp, 61, 100));
        assert!(events.try_recv().is_err());
        scheduler.note_mode(0, NoteMode::Cyclic).unwrap();
        scheduler.midi(&[0xF2, 1, 0], Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_millis(500)).unwrap(), (ControlSource::Pmp, 61, 0));
        thread::sleep(Duration::from_millis(10));
        scheduler.midi(&[0xF8], Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_millis(500)).unwrap(), (ControlSource::Touchpad, 60, 100));
        assert_eq!(events.recv_timeout(Duration::from_millis(500)).unwrap(), (ControlSource::Pmp, 61, 100));
        scheduler.midi(&[0xFC], Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_millis(500)).unwrap(), (ControlSource::Touchpad, 60, 0));
        assert_eq!(events.recv_timeout(Duration::from_millis(500)).unwrap(), (ControlSource::Pmp, 61, 0));
    }

    #[test]
    fn midi_first_pulse_plays_without_preroll_and_arms_gate_after_second_pulse() {
        let (midi, events) = fake();
        let scheduler = Scheduler::midi_clock(midi, 16).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        scheduler.pattern(0, pattern).unwrap();
        scheduler.press(0, HeldNote { key: 1, pitch: 60, velocity: 100 }).unwrap();
        scheduler.midi(&[0xFA], Instant::now()).unwrap();
        scheduler.midi(&[0xF8], Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_millis(100)).unwrap(), (ControlSource::Touchpad, 60, 100));
        thread::sleep(Duration::from_millis(20));
        scheduler.midi(&[0xF8], Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_millis(300)).unwrap(), (ControlSource::Touchpad, 60, 0));
        scheduler.stop().unwrap();
    }

    #[test]
    fn clock_input_ignores_paused_backends_and_stops_on_failure() {
        use crate::arpeggiator::{ArpeggiatorConfig, ClockSource};
        use crate::keyboard::KeyPressState;
        let (output, events) = mpsc::channel();
        let mut instrument = crate::Instrument::new(Box::new(FakeMidi {
            source: ControlSource::Touchpad, events: output,
        }));
        instrument.set_primary_device("keyboard".into());
        instrument.configure_arpeggiator(ArpeggiatorConfig {
            clock: ClockSource::Midi, gate: 100, ..Default::default()
        }).unwrap();
        instrument.set_arpeggiator_pattern(0, Pattern::from_rows([1, 0, 0, 0, 0]), true).unwrap();
        instrument.set_arpeggiator_enabled(true).unwrap();
        instrument.process_key_event("keyboard", crate::ROW_KEY_CODES[0][0], KeyPressState::Down);
        let sink = instrument.arpeggiator_clock_input().paused();
        sink.midi(&[0xFA], Instant::now()).unwrap();
        sink.midi(&[0xF8], Instant::now()).unwrap();
        assert!(events.recv_timeout(Duration::from_millis(30)).is_err());
        sink.set_enabled(true).unwrap();
        sink.midi(&[0xFA], Instant::now()).unwrap();
        sink.midi(&[0xF8], Instant::now()).unwrap();
        let (source, pitch, velocity) = events.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(velocity > 0);
        sink.failure(ClockSource::Midi, "test disconnect".into()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(1)).unwrap(), (source, pitch, 0));
        let start = Instant::now();
        loop {
            if let Some(error) = instrument.take_arpeggiator_error().unwrap() {
                assert!(error.contains("test disconnect"));
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(1));
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn malformed_midi_clock_releases_both_players() {
        let (midi, events) = fake();
        let scheduler = Scheduler::midi_clock(midi, 4).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        for player in 0..2 {
            scheduler.pattern(player, pattern).unwrap();
            scheduler.gate(player, 100).unwrap();
            scheduler.press(player, HeldNote { key: 1, pitch: 60 + player as u8, velocity: 100 }).unwrap();
        }
        scheduler.midi(&[0xF8], Instant::now()).unwrap();
        thread::sleep(Duration::from_millis(30));
        scheduler.midi(&[0xFA], Instant::now()).unwrap();
        scheduler.midi(&[0xF8], Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 100));
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Pmp, 61, 100));
        assert!(scheduler.midi(&[0xF2, 128, 0], Instant::now()).is_err());
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 0));
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Pmp, 61, 0));
    }

    #[test]
    fn jack_invalid_position_and_backend_failure_release_sounding_notes() {
        let (midi, events) = fake();
        let scheduler = Scheduler::jack_clock(midi, 4).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        scheduler.pattern(0, pattern).unwrap();
        scheduler.gate(0, 100).unwrap();
        scheduler.press(0, HeldNote { key: 1, pitch: 60, velocity: 100 }).unwrap();
        let mut pos = JackPosition {
            rolling: true, frame: 48_000, frame_rate: 48_000, bbt_offset: 0,
            beat: 1, tick: 0.0, bar_start_tick: 0.0, beats_per_bar: 4.0,
            beat_type: 4.0, ticks_per_beat: 960.0, beats_per_minute: 120.0,
        };
        scheduler.jack(pos, Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 100));
        pos.beats_per_minute = f64::NAN;
        assert!(scheduler.jack(pos, Instant::now()).is_err());
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 0));
        pos.beats_per_minute = 120.0;
        scheduler.jack(pos, Instant::now()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 100));
        assert!(scheduler.clock_failure("JACK disconnected".into()).is_err());
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (ControlSource::Touchpad, 60, 0));
    }

    #[test]
    fn stalled_jack_fallback_warns_plays_and_releases_on_stop() {
        let (midi, events) = fake();
        let origin = Instant::now() - Duration::from_millis(600);
        let mut worker = Worker::new(midi, Clock::Jack(JackClock::new(4).unwrap()), origin);
        worker.action(Action::Pattern(0, Pattern::from_rows([1, 0, 0, 0, 0]), true)).unwrap();
        worker.action(Action::Press(0, HeldNote { key: 1, pitch: 60, velocity: 100 })).unwrap();
        worker.action(Action::Gate(0, 100)).unwrap();
        let mut pos = JackPosition {
            rolling: true, frame: 0, frame_rate: 48_000, bbt_offset: 0,
            beat: 1, tick: 0.0, bar_start_tick: 0.0, beats_per_bar: 4.0,
            beat_type: 4.0, ticks_per_beat: 48.0, beats_per_minute: 120.0,
        };
        for n in 0..=5 {
            pos.frame = n * 4_800;
            worker.action(Action::Jack(pos, origin + Duration::from_millis(50 + u64::from(n) * 100))).unwrap();
        }

        assert!(worker.status.lock().unwrap().as_ref().unwrap().contains("approximate"));
        worker.tick().unwrap();
        assert_eq!(events.try_recv().unwrap(), (ControlSource::Touchpad, 60, 100));
        worker.tick().unwrap();
        assert!(events.try_recv().is_err());
        pos.rolling = false;
        worker.action(Action::Jack(pos, Instant::now())).unwrap();
        assert_eq!(events.try_recv().unwrap(), (ControlSource::Touchpad, 60, 0));
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn jack_bbt_loop_releases_and_restarts_without_reenabling() {
        let (midi, events) = fake();
        let origin = Instant::now() - Duration::from_millis(100);
        let mut worker = Worker::new(midi, Clock::Jack(JackClock::new(4).unwrap()), origin);
        let pattern = Pattern::from_rows([1, 0, 0, 0, 0]);
        worker.action(Action::Pattern(0, pattern, false)).unwrap();
        worker.action(Action::Press(0, HeldNote { key: 1, pitch: 60, velocity: 100 })).unwrap();
        worker.action(Action::Gate(0, 100)).unwrap();
        let mut pos = JackPosition {
            rolling: true, frame: 11_261_952, frame_rate: 48_000, bbt_offset: 0,
            beat: 1, tick: 0.0, bar_start_tick: 0.0, beats_per_bar: 8.0,
            beat_type: 4.0, ticks_per_beat: 48.0, beats_per_minute: 135.0,
        };
        worker.action(Action::Jack(pos, origin + Duration::from_millis(10))).unwrap();
        worker.tick().unwrap();
        assert_eq!(events.try_recv().unwrap(), (ControlSource::Touchpad, 60, 100));
        for sample in 0..2 {
            pos.frame += 1_024;
            pos.beat = 8;
            pos.tick = 45.0;
            pos.bar_start_tick = 3_840.0;
            let at = Duration::from_micros(10_000 + (sample * 2 + 1) * 21_333);
            worker.action(Action::Jack(pos, origin + at)).unwrap();
            pos.frame += 1_024;
            pos.beat = 1;
            pos.tick = 0.0;
            pos.bar_start_tick = 0.0;
            worker.action(Action::Jack(pos, origin + at + Duration::from_micros(21_333))).unwrap();
            assert_eq!(events.try_recv().unwrap(), (ControlSource::Touchpad, 60, 0));
            assert!(worker.running);
            worker.tick().unwrap();
            assert_eq!(events.try_recv().unwrap(), (ControlSource::Touchpad, 60, 100));
            worker.tick().unwrap();
            assert!(events.try_recv().is_err());
        }
        worker.action(Action::Stop).unwrap();
        assert_eq!(events.try_recv().unwrap(), (ControlSource::Touchpad, 60, 0));
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn pattern_switch_starts_at_first_step_but_live_edits_keep_phase() {
        let (midi, events) = fake();
        let origin = Instant::now().checked_sub(Duration::from_secs(30)).unwrap();
        let mut clock = InternalClock::new(20, 4).unwrap();
        clock.start(Duration::ZERO);
        let mut worker = Worker::new(midi, Clock::Internal(clock), origin);
        worker.running = true;
        worker.action(Action::Press(0, HeldNote { key: 1, pitch: 60, velocity: 100 })).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        pattern.toggle(0, 2).unwrap();
        worker.action(Action::Pattern(0, pattern, true)).unwrap();
        worker.action(Action::Pattern(0, pattern, false)).unwrap();
        worker.tick().unwrap();
        assert_eq!(events.recv().unwrap(), (ControlSource::Touchpad, 60, 100));
        worker.action(Action::Pattern(0, pattern, false)).unwrap();
        worker.origin = Instant::now().checked_sub(Duration::from_secs(33)).unwrap();
        worker.tick().unwrap();
        assert_eq!(events.recv().unwrap(), (ControlSource::Touchpad, 60, 0));
        assert!(events.try_recv().is_err());
    }

    #[test]
    #[ignore = "local timing measurement; sensitive to system load"]
    fn measure_internal_scheduler_timing() {
        struct TimedMidi(Sender<Instant>);
        impl MidiPort for TimedMidi {
            fn note_on(&mut self, _: u8, _: u8) { self.0.send(Instant::now()).unwrap(); }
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

        let (output, events) = mpsc::channel();
        let midi = SharedMidi::new(Box::new(TimedMidi(output)));
        let mut worker = Worker::new(midi, Clock::Internal(InternalClock::new(300, 64).unwrap()), Instant::now());
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        worker.action(Action::Pattern(0, pattern, true)).unwrap();
        worker.action(Action::Press(0, HeldNote { key: 1, pitch: 60, velocity: 100 })).unwrap();
        worker.action(Action::Start).unwrap();
        let first = worker.origin + worker.clock.next_deadline().unwrap().unwrap();
        let (sender, receiver) = mpsc::channel();
        let positions = worker.positions.clone();
        let status = worker.status.clone();
        let handle = thread::spawn(move || worker.run(receiver));
        let scheduler = Scheduler { sender, worker: Some(handle), positions, status };
        let mut errors = Vec::new();
        for index in 0..200u64 {
            let actual = events.recv_timeout(Duration::from_secs(3)).unwrap();
            let expected = first + Duration::from_nanos(index * 12_500_000);
            errors.push(if actual >= expected { actual.duration_since(expected) } else { expected.duration_since(actual) });
        }
        scheduler.stop().unwrap();
        errors.sort_unstable();
        let within = errors.iter().filter(|error| **error <= Duration::from_millis(5)).count();
        eprintln!("Internal scheduler: {within}/200 within 5 ms, p99 {:?}, max {:?}", errors[197], errors[199]);
        assert!(within >= 198, "fewer than 99% of events were within 5 ms");
    }
}

impl Worker {
    fn send_events(&self, player: usize, events: &[crate::arpeggiator::NoteEvent]) -> Result<(), String> {
        self.midi.arpeggiator_events(player, events).map_err(str::to_string)
    }

    fn silence(&mut self) -> Result<(), String> {
        self.running = false;
        self.clock.stop();
        self.release_sounding(true)
    }

    fn release_sounding(&mut self, apply_pending: bool) -> Result<(), String> {
        self.unmeasured_gate = [None; 2];
        for player in 0..2 {
            let events = self.players[player].stop();
            self.send_events(player, &events)?;
            self.positions[player].store(usize::MAX, Ordering::Relaxed);
            if apply_pending {
                if let Some((pattern, restart)) = self.pending[player].take() {
                    self.patterns[player] = pattern;
                    self.restart_next[player] |= restart;
                }
            }
        }
        Ok(())
    }

    fn action(&mut self, action: Action) -> Result<bool, String> {
        let valid_player = |player| if player < 2 { Ok(player) } else { Err("Invalid arpeggiator player".to_string()) };
        match action {
            #[cfg(test)]
            Action::Start => {
                if !matches!(self.clock, Clock::Internal(_)) {
                    return Err("External transport must be started by its source".into());
                }
                self.silence()?;
                if let Clock::Internal(clock) = &mut self.clock { clock.start(self.origin.elapsed()); }
                self.pattern_origin = [0; 2];
                self.running = true;
            }
            Action::StartAt(at) => {
                if !matches!(self.clock, Clock::Internal(_)) {
                    return Err("External transport must be started by its source".into());
                }
                let at = at.checked_duration_since(self.origin).ok_or("Invalid internal clock origin")?;
                self.silence()?;
                if let Clock::Internal(clock) = &mut self.clock { clock.start(at); }
                self.pattern_origin = [0; 2];
                self.running = true;
            }
            Action::Stop => self.silence()?,
            Action::Pattern(player, pattern, restart) => {
                let player = valid_player(player)?;
                if self.running {
                    let restart = restart || self.pending[player].is_some_and(|(_, restart)| restart);
                    self.pending[player] = Some((pattern, restart));
                } else {
                    self.patterns[player] = pattern;
                    self.pattern_origin[player] = 0;
                    self.restart_next[player] |= restart;
                }
            }
            Action::Press(player, note) => {
                let player = valid_player(player)?;
                self.players[player].press(note).map_err(str::to_string)?;
            }
            Action::Update(player, note) => {
                let player = valid_player(player)?;
                let events = self.players[player].update(note).map_err(str::to_string)?;
                self.send_events(player, &events)?;
            }
            Action::LatchDrone(player, reply) => {
                let player = valid_player(player)?;
                let events = self.players[player].latch_drone();
                self.send_events(player, &events)?;
                reply.send(self.players[player].drone().to_vec())
                    .map_err(|error| format!("Could not return arpeggiator drone: {error}"))?;
            }
            Action::ClearDrone(player) => {
                let player = valid_player(player)?;
                let events = self.players[player].clear_drone();
                self.send_events(player, &events)?;
            }
            Action::Release(player, key) => {
                let player = valid_player(player)?;
                let events = self.players[player].release(key);
                self.send_events(player, &events)?;
            }
            Action::Touch(player, active) => {
                let player = valid_player(player)?;
                self.touch[player] = active;
                if !active {
                    let events = self.players[player].stop();
                    self.send_events(player, &events)?;
                }
            }
            Action::Gate(player, gate) => {
                let player = valid_player(player)?;
                if !(1..=100).contains(&gate) { return Err("Gate must be 1-100%".into()); }
                self.gate[player] = gate;
            }
            Action::NoteMode(player, mode) => {
                let player = valid_player(player)?;
                self.players[player].set_note_mode(mode);
            }
            Action::Clear(player) => {
                let player = valid_player(player)?;
                let events = self.players[player].clear();
                self.send_events(player, &events)?;
            }
            Action::Midi(message, at) => {
                let Some(at) = at.checked_duration_since(self.origin) else { return Ok(true) };
                let Clock::Midi(clock) = &mut self.clock else { return Err("MIDI Clock is not selected".into()) };
                let signal = match clock.receive(&message, at) {
                    Ok(signal) => signal,
                    Err(error) => {
                        self.silence()?;
                        return Err(error.into());
                    }
                };
                let measured = clock.step_duration().map_err(str::to_string)?;
                if let Some(duration) = measured {
                    for player in 0..2 {
                        if let Some((started, gate)) = self.unmeasured_gate[player].take() {
                            self.players[player].arm_gate(started, duration, gate);
                            let events = self.players[player].advance(self.origin.elapsed());
                            self.send_events(player, &events)?;
                        }
                    }
                }
                match signal {
                    ClockSignal::Start | ClockSignal::Continue => {
                        self.release_sounding(false)?;
                        if signal == ClockSignal::Start { self.pattern_origin = [0; 2]; }
                        self.running = true;
                    }
                    ClockSignal::Stop | ClockSignal::Lost => {
                        if signal == ClockSignal::Lost { self.report_error("MIDI Clock lost".into()); }
                        self.running = false;
                        self.release_sounding(true)?;
                    }
                    ClockSignal::Seek => {
                        self.release_sounding(false)?;
                        self.pattern_origin = [0; 2];
                    }
                    ClockSignal::None => {}
                }
            }
            Action::Jack(position, at) => {
                let Some(at) = at.checked_duration_since(self.origin) else { return Ok(true) };
                let Clock::Jack(clock) = &mut self.clock else { return Err("JACK transport is not selected".into()) };
                let signal = match clock.receive(position, at) {
                    Ok(signal) => signal,
                    Err(error) => {
                        self.silence()?;
                        return Err(error.into());
                    }
                };
                match signal {
                    JackSignal::Start => {
                        self.release_sounding(false)?;
                        self.running = true;
                        self.pattern_origin = [0; 2];
                    }
                    JackSignal::Stop | JackSignal::Lost => {
                        self.running = false;
                        self.release_sounding(true)?;
                    }
                    JackSignal::Seek => {
                        self.release_sounding(false)?;
                        self.pattern_origin = [0; 2];
                    }
                    JackSignal::Recovered => {
                        self.release_sounding(false)?;
                        self.pattern_origin = [0; 2];
                        self.report_error("JACK BBT recovered; transport realigned".into());
                    }
                    JackSignal::Estimated => self.report_error(
                        "JACK BBT stalled; using frame-based timing (bar alignment is approximate)".into()),
                    JackSignal::None => {}
                }
            }
            Action::ClockFailure(error) => {
                self.silence()?;
                return Err(error);
            }
            Action::Shutdown => {
                self.silence()?;
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn tick(&mut self) -> Result<(), String> {
        let now = self.origin.elapsed();
        for player in 0..2 {
            let events = self.players[player].advance(now);
            self.send_events(player, &events)?;
        }
        let (signal, step) = self.clock.poll(now).map_err(str::to_string)?;
        if signal == ClockSignal::Lost {
            self.report_error("External transport clock lost".into());
            self.running = false;
            self.release_sounding(true)?;
        }
        if let Some(step) = step {
            for player in 0..2 {
                if let Some((pattern, restart)) = self.pending[player].take() {
                    self.patterns[player] = pattern;
                    self.restart_next[player] |= restart;
                }
                if self.restart_next[player] {
                    self.pattern_origin[player] = step.index;
                    self.restart_next[player] = false;
                }
                let index = (step.index.saturating_sub(self.pattern_origin[player])
                    % self.patterns[player].len().max(1) as u64) as usize;
                let position = if self.patterns[player].is_empty() { usize::MAX } else { index };
                self.positions[player].store(position, Ordering::Relaxed);
                let audible = self.touch[player] && step.duration.map_or(true, |duration| {
                    let gate_end = step.at.saturating_add(duration.mul_f64(f64::from(self.gate[player]) / 100.0));
                    now < gate_end
                });
                let events = self.players[player].step_with_duration(self.patterns[player], index, step.at, step.duration,
                    self.gate[player], audible).map_err(str::to_string)?;
                self.unmeasured_gate[player] = step.duration.is_none().then_some((step.at, self.gate[player]));
                self.send_events(player, &events)?;
                let events = self.players[player].advance(now);
                self.send_events(player, &events)?;
            }
        }
        Ok(())
    }

    fn wait(&self) -> Result<Option<Duration>, String> {
        let mut deadline = self.clock.next_deadline().map_err(str::to_string)?;
        for player in &self.players {
            if let Some(gate) = player.gate_deadline() {
                deadline = Some(deadline.map_or(gate, |clock| clock.min(gate)));
            }
        }
        Ok(deadline.map(|deadline| deadline.saturating_sub(self.origin.elapsed())))
    }

    fn run(mut self, receiver: Receiver<Command>) {
        loop {
            let command = match self.tick().and_then(|()| self.wait()) {
                Ok(Some(wait)) => match receiver.recv_timeout(wait) {
                    Ok(command) => command,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                },
                Ok(None) => match receiver.recv() {
                    Ok(command) => command,
                    Err(_) => break,
                },
                Err(error) => {
                    self.report_error(format!("Arpeggiator scheduler failed: {error}"));
                    break;
                }
            };
            let result = self.action(command.action);
            let keep_running = !matches!(result, Ok(false));
            match command.reply {
                Some(reply) => if let Err(error) = reply.send(result.map(|_| ())) {
                    eprintln!("Arpeggiator command response failed: {error}");
                },
                None => if let Err(error) = result { self.report_error(format!("Arpeggiator clock: {error}")); },
            }
            if !keep_running { break; }
        }
        if let Err(error) = self.silence() { eprintln!("Could not silence arpeggiator: {error}"); }
    }
}
