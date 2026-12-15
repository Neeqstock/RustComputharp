//! Dynamically loaded JACK transport; opening never starts a JACK server.

use libloading::Library;
use std::cell::UnsafeCell;
use std::ffi::{c_char, c_void};
use std::mem::MaybeUninit;
use std::ptr::NonNull;
use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const NO_START_SERVER: u32 = 1;
const POSITION_BBT: u32 = 0x10;
const BBT_FRAME_OFFSET: u32 = 0x40;
const TICK_DOUBLE: u32 = 0x200;

type Open = unsafe extern "C" fn(*const c_char, u32, *mut u32, ...) -> *mut c_void;
type Close = unsafe extern "C" fn(*mut c_void) -> i32;
type Query = unsafe extern "C" fn(*const c_void, *mut JackPosition) -> i32;
type Activate = unsafe extern "C" fn(*mut c_void) -> i32;
type SetProcess = unsafe extern "C" fn(*mut c_void, unsafe extern "C" fn(u32, *mut c_void) -> i32, *mut c_void) -> i32;
type OnShutdown = unsafe extern "C" fn(*mut c_void, unsafe extern "C" fn(*mut c_void), *mut c_void);
type FramesSince = unsafe extern "C" fn(*const c_void) -> u32;

// JACK's public jack_position_t is a packed ABI structure; keep its reserved fields.
#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
struct JackPosition {
    unique_1: u64,
    usecs: u64,
    frame_rate: u32,
    frame: u32,
    valid: u32,
    bar: i32,
    beat: i32,
    tick: i32,
    bar_start_tick: f64,
    beats_per_bar: f32,
    beat_type: f32,
    ticks_per_beat: f64,
    beats_per_minute: f64,
    frame_time: f64,
    next_time: f64,
    bbt_offset: u32,
    audio_frames_per_video_frame: f32,
    video_offset: u32,
    tick_double: f64,
    padding: [i32; 5],
    unique_2: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Snapshot {
    pub rolling: bool,
    pub frame: u32,
    pub frame_rate: u32,
    pub bbt_offset: u32,
    pub bar: i32,
    pub beat: i32,
    pub tick: f64,
    pub bar_start_tick: f64,
    pub beats_per_bar: f32,
    pub beat_type: f32,
    pub ticks_per_beat: f64,
    pub beats_per_minute: f64,
}

impl Snapshot {
    fn from_raw(state: i32, pos: JackPosition) -> Result<Self, String> {
        let rolling = match state {
            0 | 3 | 4 => false,
            1 | 2 => true,
            _ => return Err(format!("Unknown JACK transport state: {state}")),
        };
        if pos.unique_1 != pos.unique_2 { return Err("Inconsistent JACK transport position".into()); }
        if pos.valid & POSITION_BBT == 0 { return Err("JACK transport has no valid BBT position".into()); }
        let tick = if pos.valid & TICK_DOUBLE != 0 { pos.tick_double } else { f64::from(pos.tick) };
        let valid = pos.frame_rate > 0 && pos.bar > 0 && pos.beat > 0
            && pos.beats_per_bar.is_finite() && pos.beats_per_bar > 0.0
            && (pos.beat as f32) <= pos.beats_per_bar
            && pos.beat_type.is_finite() && pos.beat_type > 0.0
            && pos.ticks_per_beat.is_finite() && pos.ticks_per_beat > 0.0
            && pos.beats_per_minute.is_finite() && pos.beats_per_minute > 0.0
            && pos.bar_start_tick.is_finite() && pos.bar_start_tick >= 0.0
            && tick.is_finite() && tick >= 0.0 && tick < pos.ticks_per_beat;
        if !valid { return Err("JACK transport reported invalid BBT or tempo".into()); }
        Ok(Self {
            rolling, frame: pos.frame, frame_rate: pos.frame_rate,
            bbt_offset: if pos.valid & BBT_FRAME_OFFSET != 0 { pos.bbt_offset } else { 0 },
            bar: pos.bar, beat: pos.beat, tick, bar_start_tick: pos.bar_start_tick,
            beats_per_bar: pos.beats_per_bar, beat_type: pos.beat_type,
            ticks_per_beat: pos.ticks_per_beat, beats_per_minute: pos.beats_per_minute,
        })
    }
}

const QUEUE_SIZE: usize = 256;

#[derive(Clone, Copy)]
struct Frame {
    state: i32,
    position: JackPosition,
    at: Instant,
}

struct CallbackState {
    client: usize,
    query: Query,
    frames_since: FramesSince,
    frames: [UnsafeCell<MaybeUninit<Frame>>; QUEUE_SIZE],
    read: AtomicUsize,
    write: AtomicUsize,
    overflow: AtomicBool,
    shutdown: AtomicBool,
    stopping: AtomicBool,
}

// JACK is the sole producer and the bridge worker is the sole consumer.
unsafe impl Sync for CallbackState {}

impl CallbackState {
    fn push(&self, frame: Frame) {
        let write = self.write.load(Ordering::Relaxed);
        let next = (write + 1) % QUEUE_SIZE;
        if next == self.read.load(Ordering::Acquire) {
            self.overflow.store(true, Ordering::Release);
            return;
        }
        // SAFETY: this slot is exclusively owned by the producer until write is published.
        unsafe { (*self.frames[write].get()).write(frame) };
        self.write.store(next, Ordering::Release);
    }

    fn pop(&self) -> Option<Frame> {
        let read = self.read.load(Ordering::Relaxed);
        if read == self.write.load(Ordering::Acquire) { return None; }
        // SAFETY: the published slot cannot be reused until read advances.
        let frame = unsafe { (*self.frames[read].get()).assume_init_read() };
        self.read.store((read + 1) % QUEUE_SIZE, Ordering::Release);
        Some(frame)
    }
}

unsafe extern "C" fn process(_: u32, arg: *mut c_void) -> i32 {
    // SAFETY: arg points to CallbackState until JACK has deactivated the client.
    let shared = unsafe { &*arg.cast::<CallbackState>() };
    let client = shared.client as *mut c_void;
    let mut position = JackPosition::default();
    // SAFETY: JACK invokes this callback with a live client and position is correctly sized.
    let state = unsafe { (shared.query)(client, &mut position) };
    let at = Instant::now();
    // SAFETY: this function is called from the JACK process callback.
    let elapsed_frames = unsafe { (shared.frames_since)(client) };
    let at = if position.frame_rate == 0 { at } else {
        at.checked_sub(Duration::from_secs_f64(f64::from(elapsed_frames) / f64::from(position.frame_rate)))
            .unwrap_or(at)
    };
    shared.push(Frame { state, position, at });
    0
}

unsafe extern "C" fn shutdown(arg: *mut c_void) {
    // SAFETY: JACK retains arg only while the client is alive.
    unsafe { &*arg.cast::<CallbackState>() }.shutdown.store(true, Ordering::Release);
}

pub(crate) struct JackTransport {
    client: NonNull<c_void>,
    close: Close,
    deactivate: Activate,
    shared: Arc<CallbackState>,
    worker: Option<JoinHandle<()>>,
    errors: mpsc::Receiver<String>,
    _library: Library,
}

impl JackTransport {
    pub(crate) fn open(sink: computharp_core::ClockInput) -> Result<Self, String> {
        // SAFETY: symbols are loaded from JACK's stable C ABI and the library is kept alive.
        let library = unsafe { Library::new("libjack.so.0") }
            .map_err(|error| format!("JACK library is unavailable: {error}"))?;
        // SAFETY: the declarations match JACK's public client and transport APIs.
        let (open, close, query, activate, deactivate, set_process, on_shutdown, frames_since) = unsafe {
            let open = *library.get::<Open>(b"jack_client_open\0").map_err(|error| error.to_string())?;
            let close = *library.get::<Close>(b"jack_client_close\0").map_err(|error| error.to_string())?;
            let query = *library.get::<Query>(b"jack_transport_query\0").map_err(|error| error.to_string())?;
            let activate = *library.get::<Activate>(b"jack_activate\0").map_err(|error| error.to_string())?;
            let deactivate = *library.get::<Activate>(b"jack_deactivate\0").map_err(|error| error.to_string())?;
            let set_process = *library.get::<SetProcess>(b"jack_set_process_callback\0").map_err(|error| error.to_string())?;
            let on_shutdown = *library.get::<OnShutdown>(b"jack_on_shutdown\0").map_err(|error| error.to_string())?;
            let frames_since = *library.get::<FramesSince>(b"jack_frames_since_cycle_start\0").map_err(|error| error.to_string())?;
            (open, close, query, activate, deactivate, set_process, on_shutdown, frames_since)
        };
        let mut status = 0;
        // SAFETY: no optional arguments are required with JackNoStartServer.
        let client = unsafe { open(c"Computharp".as_ptr(), NO_START_SERVER, &mut status) };
        let client = NonNull::new(client).ok_or_else(|| format!("Cannot connect to JACK (status 0x{status:x})"))?;
        let shared = Arc::new(CallbackState {
            client: client.as_ptr() as usize, query, frames_since,
            frames: std::array::from_fn(|_| UnsafeCell::new(MaybeUninit::uninit())),
            read: AtomicUsize::new(0), write: AtomicUsize::new(0),
            overflow: AtomicBool::new(false), shutdown: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
        });
        let arg = Arc::as_ptr(&shared).cast_mut().cast::<c_void>();
        // SAFETY: callbacks and shared state outlive the activated JACK client.
        let registered = unsafe { set_process(client.as_ptr(), process, arg) };
        if registered != 0 {
            unsafe { close(client.as_ptr()) };
            return Err(format!("Could not register JACK process callback: {registered}"));
        }
        unsafe { on_shutdown(client.as_ptr(), shutdown, arg) };
        let (errors_tx, errors) = mpsc::channel();
        let worker_shared = shared.clone();
        let worker = match thread::Builder::new().name("Computharp JACK transport".into())
            .spawn(move || bridge(worker_shared, sink, errors_tx)) {
            Ok(worker) => worker,
            Err(error) => {
                unsafe { close(client.as_ptr()) };
                return Err(format!("Could not start JACK transport worker: {error}"));
            }
        };
        // SAFETY: the client, callbacks and bridge worker are initialized.
        let active = unsafe { activate(client.as_ptr()) };
        if active != 0 {
            shared.stopping.store(true, Ordering::Release);
            if let Err(error) = worker.join() { eprintln!("JACK transport worker failed: {error:?}"); }
            unsafe { close(client.as_ptr()) };
            return Err(format!("Could not activate JACK client: {active}"));
        }
        Ok(Self { client, close, deactivate, shared, worker: Some(worker), errors, _library: library })
    }

    pub(crate) fn poll_error(&mut self) -> Option<String> { self.errors.try_recv().ok() }
}

fn bridge(shared: Arc<CallbackState>, sink: computharp_core::ClockInput, errors: mpsc::Sender<String>) {
    let mut last_error: Option<String> = None;
    while !shared.stopping.load(Ordering::Acquire) {
        let failure = if shared.shutdown.load(Ordering::Acquire) {
            Some("JACK server disconnected".to_string())
        } else if shared.overflow.swap(false, Ordering::AcqRel) {
            while shared.pop().is_some() {}
            Some("JACK transport queue overflow".to_string())
        } else { None };
        if let Some(error) = failure {
            if let Err(delivery_error) = sink.failure(computharp_core::arpeggiator::ClockSource::Jack, error.clone()) {
                eprintln!("JACK failure delivery: {delivery_error}");
            }
            if errors.send(error).is_err() { eprintln!("Could not report JACK transport failure"); }
            if shared.shutdown.load(Ordering::Acquire) { break; }
        }
        while let Some(frame) = shared.pop() {
            let snapshot = Snapshot::from_raw(frame.state, frame.position).map(|pos| computharp_core::jack_clock::JackPosition {
                rolling: pos.rolling, frame: pos.frame, frame_rate: pos.frame_rate, bbt_offset: pos.bbt_offset,
                beat: pos.beat as u32, tick: pos.tick, bar_start_tick: pos.bar_start_tick,
                beats_per_bar: f64::from(pos.beats_per_bar), beat_type: f64::from(pos.beat_type),
                ticks_per_beat: pos.ticks_per_beat, beats_per_minute: pos.beats_per_minute,
            });
            let result = snapshot.and_then(|pos| sink.jack(pos, frame.at));
            match result {
                Ok(()) => last_error = None,
                Err(error) if last_error.as_ref() != Some(&error) => {
                    if let Err(delivery_error) = sink.failure(computharp_core::arpeggiator::ClockSource::Jack, error.clone()) {
                        eprintln!("JACK failure delivery: {delivery_error}");
                    }
                    if errors.send(error.clone()).is_err() { eprintln!("Could not report JACK transport failure"); }
                    last_error = Some(error);
                }
                Err(_) => {}
            }
        }
        thread::sleep(Duration::from_millis(1));
    }
}

impl Drop for JackTransport {
    fn drop(&mut self) {
        // SAFETY: deactivate waits until JACK stops invoking the callback.
        let result = unsafe { (self.deactivate)(self.client.as_ptr()) };
        if result != 0 && !self.shared.shutdown.load(Ordering::Acquire) {
            eprintln!("Could not deactivate JACK client: {result}");
        }
        self.shared.stopping.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            if let Err(error) = worker.join() { eprintln!("JACK transport worker failed: {error:?}"); }
        }
        // SAFETY: this is the unique owner of the JACK client, and the library is still loaded.
        let result = unsafe { (self.close)(self.client.as_ptr()) };
        if result != 0 { eprintln!("Could not close JACK client: {result}"); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn fake_query(_: *const c_void, position_out: *mut JackPosition) -> i32 {
        unsafe { position_out.write(position()) };
        1
    }

    unsafe extern "C" fn fake_frames_since(_: *const c_void) -> u32 { 48 }

    fn callback_state() -> Arc<CallbackState> {
        Arc::new(CallbackState {
            client: 0, query: fake_query, frames_since: fake_frames_since,
            frames: std::array::from_fn(|_| UnsafeCell::new(MaybeUninit::uninit())),
            read: AtomicUsize::new(0), write: AtomicUsize::new(0),
            overflow: AtomicBool::new(false), shutdown: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
        })
    }

    fn position() -> JackPosition {
        JackPosition {
            unique_1: 1, unique_2: 1, frame_rate: 48_000, frame: 96_000,
            valid: POSITION_BBT, bar: 2, beat: 1, tick: 240,
            bar_start_tick: 7680.0, beats_per_bar: 4.0, beat_type: 4.0,
            ticks_per_beat: 1920.0, beats_per_minute: 120.0,
            ..Default::default()
        }
    }

    #[test]
    fn validates_bbt_and_preserves_optional_high_resolution_fields() {
        assert_eq!(std::mem::size_of::<JackPosition>(), 136);
        assert_eq!(std::mem::offset_of!(JackPosition, beats_per_minute), 64);
        assert_eq!(std::mem::offset_of!(JackPosition, tick_double), 100);
        assert_eq!(std::mem::offset_of!(JackPosition, unique_2), 128);
        let mut pos = position();
        let snapshot = Snapshot::from_raw(1, pos).unwrap();
        assert!(snapshot.rolling);
        assert_eq!(snapshot.tick, 240.0);
        assert_eq!(snapshot.bbt_offset, 0);
        pos.valid |= BBT_FRAME_OFFSET | TICK_DOUBLE;
        pos.bbt_offset = 32;
        pos.tick_double = 240.5;
        let snapshot = Snapshot::from_raw(1, pos).unwrap();
        assert_eq!((snapshot.tick, snapshot.bbt_offset), (240.5, 32));
        pos.valid = 0;
        assert!(Snapshot::from_raw(1, pos).unwrap_err().contains("BBT"));
        pos = position();
        pos.beats_per_minute = f64::NAN;
        assert!(Snapshot::from_raw(1, pos).is_err());
        pos = position();
        pos.unique_2 = 2;
        assert!(Snapshot::from_raw(1, pos).is_err());
        assert!(Snapshot::from_raw(99, position()).is_err());
    }

    #[test]
    fn callback_captures_cycle_position_and_queue_reports_overflow() {
        let shared = callback_state();
        let before = Instant::now();
        unsafe { process(256, Arc::as_ptr(&shared).cast_mut().cast()) };
        let frame = shared.pop().unwrap();
        assert_eq!(frame.state, 1);
        assert_eq!(Snapshot::from_raw(frame.state, frame.position).unwrap().frame, 96_000);
        assert!(frame.at <= before + Duration::from_millis(10));
        assert!(frame.at >= before - Duration::from_millis(2));
        for _ in 0..QUEUE_SIZE {
            shared.push(frame);
        }
        assert!(shared.overflow.load(Ordering::Acquire));
        assert_eq!(std::iter::from_fn(|| shared.pop()).count(), QUEUE_SIZE - 1);
    }

    #[test]
    fn bridge_delivers_transport_and_stops_notes_when_bbt_is_lost() {
        use computharp_core::arpeggiator::{ArpeggiatorConfig, ClockSource, Pattern};
        use computharp_core::keyboard::KeyPressState;
        use computharp_core::midi::MidiPort;

        struct Output(mpsc::Sender<(u8, u8)>);
        impl MidiPort for Output {
            fn note_on(&mut self, pitch: u8, velocity: u8) { self.0.send((pitch, velocity)).unwrap(); }
            fn note_off(&mut self, pitch: u8) { self.0.send((pitch, 0)).unwrap(); }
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
        let mut instrument = computharp_core::Instrument::new(Box::new(Output(output)));
        instrument.set_primary_device("keyboard".into());
        instrument.configure_arpeggiator(ArpeggiatorConfig {
            clock: ClockSource::Jack, subdivision: 4, gate: 100, ..Default::default()
        }).unwrap();
        instrument.set_arpeggiator_pattern(0, Pattern::from_rows([1, 0, 0, 0, 0]), true).unwrap();
        instrument.set_arpeggiator_enabled(true).unwrap();
        instrument.process_key_event("keyboard", 0x5A, KeyPressState::Down);
        let shared = callback_state();
        let (error_tx, errors) = mpsc::channel();
        let worker_shared = shared.clone();
        let sink = instrument.arpeggiator_clock_input();
        let worker = thread::spawn(move || bridge(worker_shared, sink, error_tx));
        let mut pos = position();
        pos.bar = 1;
        pos.tick = 0;
        pos.bar_start_tick = 0.0;
        let mut invalid = pos;
        invalid.valid = 0;
        shared.push(Frame { state: 1, position: invalid, at: Instant::now() });
        assert!(errors.recv_timeout(Duration::from_secs(2)).unwrap().contains("BBT"));
        assert!(events.try_recv().is_err());
        shared.push(Frame { state: 1, position: pos, at: Instant::now() });
        let (pitch, velocity) = events.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(velocity > 0);
        pos.valid = 0;
        shared.push(Frame { state: 1, position: pos, at: Instant::now() });
        assert!(errors.recv_timeout(Duration::from_secs(2)).unwrap().contains("BBT"));
        assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), (pitch, 0));
        shared.stopping.store(true, Ordering::Release);
        worker.join().unwrap();
    }
}
