use alsa::poll::{self, Descriptors};
use alsa::nix::Error as AlsaErrno;
use alsa::seq::{Addr, ClientIter, EventType, MidiEvent, PortCap, PortIter, PortSubscribe, PortType};
use alsa::{Direction, Seq};
use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use super::MidiInputEvent;

pub struct AlsaInput {
    receiver: mpsc::Receiver<Result<MidiInputEvent, String>>,
    stopping: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    #[cfg(test)]
    destination: Addr,
}

impl AlsaInput {
    pub fn create_virtual(clock: Instant) -> Result<Self, String> {
        Self::open(clock, None)
    }

    pub fn connect(name: &str, clock: Instant) -> Result<Self, String> {
        Self::open(clock, Some(name))
    }

    pub fn port_names() -> Result<Vec<String>, String> {
        let seq = Seq::open(None, Some(Direction::Capture), true)
            .map_err(|error| error.to_string())?;
        seq.set_client_name(c"Computharp input scan").map_err(|error| error.to_string())?;
        Ok(sources(&seq)?.into_iter().map(|(_, name)| name).collect())
    }

    fn open(clock: Instant, source_name: Option<&str>) -> Result<Self, String> {
        let (client_name, port_name): (&CStr, &CStr) = if source_name.is_some() {
            (c"Computharp input", c"Computharp PMP input")
        } else {
            (c"Computharp", c"PMP input")
        };
        let (seq, _destination) = open_port(client_name, port_name, source_name)?;
        let (sender, receiver) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let worker_stopping = stopping.clone();
        let worker = thread::Builder::new().name("Computharp ALSA MIDI input".into())
            .spawn(move || {
                if let Err(error) = receive(seq, clock, &worker_stopping, &sender) {
                    eprintln!("ALSA MIDI input: {error}");
                    if let Err(delivery_error) = sender.send(Err(error)) {
                        eprintln!("ALSA MIDI error delivery failed: {delivery_error}");
                    }
                }
            }).map_err(|error| error.to_string())?;
        Ok(Self {
            receiver, stopping, worker: Some(worker),
            #[cfg(test)]
            destination: _destination,
        })
    }

    pub fn poll_events(&mut self) -> Result<Vec<MidiInputEvent>, String> {
        let mut events = Vec::new();
        loop {
            match self.receiver.try_recv() {
                Ok(Ok(event)) => events.push(event),
                Ok(Err(error)) => return Err(error),
                Err(mpsc::TryRecvError::Empty) => return Ok(events),
                Err(mpsc::TryRecvError::Disconnected) => return Err("ALSA MIDI input stopped".into()),
            }
        }
    }
}

fn open_port(client_name: &CStr, port_name: &CStr, source_name: Option<&str>) -> Result<(Seq, Addr), String> {
        let seq = Seq::open(None, Some(Direction::Capture), true).map_err(|error| error.to_string())?;
        seq.set_client_name(client_name).map_err(|error| error.to_string())?;
        let port = seq.create_simple_port(
            port_name, PortCap::WRITE | PortCap::SUBS_WRITE,
            PortType::MIDI_GENERIC | PortType::APPLICATION,
        ).map_err(|error| error.to_string())?;
        let destination = Addr { client: seq.client_id().map_err(|error| error.to_string())?, port };
        if let Some(name) = source_name {
            let source = sources(&seq)?.into_iter().find(|(_, candidate)| candidate == name)
                .ok_or_else(|| format!("MIDI input '{name}' was not found"))?.0;
            let subscription = PortSubscribe::empty().map_err(|error| error.to_string())?;
            subscription.set_sender(source);
            subscription.set_dest(destination);
            seq.subscribe_port(&subscription).map_err(|error| error.to_string())?;
        }
        Ok((seq, destination))
    }

    pub struct AlsaClockInput {
        stopping: Arc<AtomicBool>,
        worker: Option<JoinHandle<()>>,
        errors: mpsc::Receiver<String>,
    }

    impl AlsaClockInput {
        pub fn open(source_name: Option<&str>, sink: computharp_core::ClockInput) -> Result<Self, String> {
            let (seq, _) = open_port(c"Computharp clock", c"MIDI Clock input", source_name)?;
            let stopping = Arc::new(AtomicBool::new(false));
            let worker_stopping = stopping.clone();
            let (errors_tx, errors) = mpsc::channel();
            let worker = thread::Builder::new().name("Computharp MIDI Clock input".into())
                .spawn(move || {
                    let result = receive_messages(seq, &worker_stopping, |message, at| {
                        if matches!(message.first(), Some(0xF8 | 0xFA | 0xFB | 0xFC | 0xF2)) {
                            sink.midi(message, at)?;
                        }
                        Ok(())
                    });
                    if let Err(error) = result {
                        if let Err(delivery_error) = sink.failure(computharp_core::arpeggiator::ClockSource::Midi, error.clone()) {
                            eprintln!("MIDI clock failure delivery: {delivery_error}");
                        }
                        if let Err(delivery_error) = errors_tx.send(error) {
                            eprintln!("MIDI clock error delivery: {delivery_error}");
                        }
                    }
                }).map_err(|error| error.to_string())?;
            Ok(Self { stopping, worker: Some(worker), errors })
        }

        pub fn poll_error(&mut self) -> Option<String> { self.errors.try_recv().ok() }
    }

    impl Drop for AlsaClockInput {
        fn drop(&mut self) {
            self.stopping.store(true, Ordering::Relaxed);
            if let Some(worker) = self.worker.take() {
                if let Err(error) = worker.join() { eprintln!("MIDI clock input worker failed: {error:?}"); }
            }
        }
    }

impl Drop for AlsaInput {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            if let Err(error) = worker.join() {
                eprintln!("ALSA MIDI input worker failed: {error:?}");
            }
        }
    }
}

fn sources(seq: &Seq) -> Result<Vec<(Addr, String)>, String> {
    let mut ports = Vec::new();
    for client in ClientIter::new(seq) {
        if client.get_client() == 0 {
            continue;
        }
        for port in PortIter::new(seq, client.get_client()) {
            if port.get_capability().contains(PortCap::READ | PortCap::SUBS_READ) {
                let address = port.addr();
                let name = format!("{}:{} {}:{}", client.get_name().map_err(|e| e.to_string())?,
                    port.get_name().map_err(|e| e.to_string())?, address.client, address.port);
                ports.push((address, name));
            }
        }
    }
    Ok(ports)
}

fn receive(
    seq: Seq,
    clock: Instant,
    stopping: &AtomicBool,
    sender: &mpsc::Sender<Result<MidiInputEvent, String>>,
) -> Result<(), String> {
    receive_messages(seq, stopping, |message, at| {
        if let Some(message) = MidiInputEvent::from_message(message, at.saturating_duration_since(clock)) {
            sender.send(Ok(message)).map_err(|error| error.to_string())?;
        }
        Ok(())
    })
}

fn receive_messages(
    seq: Seq,
    stopping: &AtomicBool,
    mut forward: impl FnMut(&[u8], Instant) -> Result<(), String>,
) -> Result<(), String> {
    let decoder = MidiEvent::new(0).map_err(|error| error.to_string())?;
    decoder.enable_running_status(false);
    let descriptors = (&seq, Some(Direction::Capture));
    let mut fds = descriptors.get().map_err(|error| error.to_string())?;
    let mut input = seq.input();
    while !stopping.load(Ordering::Relaxed) {
        let mut event = match input.event_input() {
            Ok(event) => event,
            Err(error) => {
                match error.errno() {
                    AlsaErrno::EINTR => continue,
                    AlsaErrno::EAGAIN => {
                        if let Err(error) = poll::poll(&mut fds, 10) {
                            if error.errno() == AlsaErrno::EINTR {
                                continue;
                            }
                            return Err(error.to_string());
                        }
                        let flags = descriptors.revents(&fds).map_err(|error| error.to_string())?;
                        if flags.intersects(poll::Flags::ERR | poll::Flags::HUP | poll::Flags::NVAL) {
                            return Err(format!("ALSA MIDI input poll failed: {flags:?}"));
                        }
                        continue;
                    }
                    _ => return Err(error.to_string()),
                }
            }
        };
        // Direct ALSA events may have no real-time timestamp. Use our receive clock.
        let at = Instant::now();
        let mut bytes = [0; 32];
        let message = match event.get_type() {
            EventType::Sysex => event.get_ext().ok_or("ALSA SysEx event has no payload")?,
            EventType::Noteon | EventType::Noteoff | EventType::Keypress |
            EventType::Controller | EventType::Control14 | EventType::Nonregparam |
            EventType::Regparam | EventType::Pgmchange | EventType::Chanpress |
            EventType::Pitchbend | EventType::Songpos | EventType::Songsel |
            EventType::Qframe | EventType::Start | EventType::Continue | EventType::Stop |
            EventType::Clock | EventType::Tick | EventType::TuneRequest |
            EventType::Reset | EventType::Sensing => {
                let len = decoder.decode(&mut bytes, &mut event).map_err(|error| error.to_string())?;
                &bytes[..len]
            }
            _ => continue,
        };
        forward(message, at)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alsa::seq::{EvCtrl, EvNote, EvQueueControl, Event};
    use std::time::Duration;

    #[test]
    #[ignore = "requires an ALSA sequencer"]
    fn receives_direct_and_tick_stamped_events_without_real_timestamps() {
        let clock = Instant::now();
        let source = Seq::open(None, None, false).unwrap();
        source.set_client_name(c"Computharp untimestamped regression").unwrap();
        let source_port = source.create_simple_port(
            c"source", PortCap::READ | PortCap::SUBS_READ,
            PortType::MIDI_GENERIC | PortType::APPLICATION,
        ).unwrap();
        let source_addr = Addr { client: source.client_id().unwrap(), port: source_port };
        let source_name = sources(&source).unwrap().into_iter()
            .find(|(address, _)| *address == source_addr).unwrap().1;
        for subscribed in [false, true] {
            let mut input = if subscribed {
                AlsaInput::connect(&source_name, clock).unwrap()
            } else {
                AlsaInput::create_virtual(clock).unwrap()
            };
            let note = EvNote { channel: 0, note: 36, velocity: 100, off_velocity: 0, duration: 0 };
            for (mut event, expected) in [
                (Event::new(EventType::Noteon, &note), vec![0x90, 36, 100]),
                (Event::new(EventType::Controller,
                    &EvCtrl { channel: 0, param: 40, value: 64 }), vec![0xB0, 40, 64]),
                (Event::new(EventType::Chanpress,
                    &EvCtrl { channel: 0, param: 0, value: 77 }), vec![0xD0, 77]),
                (Event::new(EventType::Clock, &EvQueueControl { queue: 0, value: () }), vec![0xF8]),
                (Event::new(EventType::Noteoff,
                    &EvNote { velocity: 0, ..note }), vec![0x80, 36, 0]),
            ] {
                event.set_source(source_port);
                if subscribed {
                    event.set_subs();
                } else {
                    event.set_dest(input.destination);
                }
                event.schedule_tick(0, false, 42);
                event.set_direct();
                assert!(event.get_time().is_none());
                let before_send = clock.elapsed();
                source.event_output_direct(&mut event).unwrap();
                let deadline = Instant::now() + Duration::from_secs(3);
                loop {
                    let received = input.poll_events().unwrap();
                    if !received.is_empty() {
                        assert_eq!(received.len(), 1);
                        assert_eq!(received[0].message(), expected);
                        assert!(received[0].at >= before_send && received[0].at <= clock.elapsed());
                        break;
                    }
                    assert!(Instant::now() < deadline, "Untimestamped ALSA MIDI was not delivered");
                    thread::sleep(Duration::from_millis(1));
                }
            }
            drop(input);
        }
    }
}
