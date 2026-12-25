use crate::arpeggiator::NoteEvent;
use crate::midi::{MidiOutputSelections, MidiPort, OutputMapping};
use crate::owned_midi::OwnedMidi;
use crate::view_model::ControlSource;
use crate::arp_scheduler::ClockEvent;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone)]
pub(crate) struct SharedMidi(Arc<Mutex<OwnedMidi>>, Arc<Mutex<Option<Sender<ClockEvent>>>>);

impl SharedMidi {
    pub(crate) fn drum_note(&self, player: usize, channel: u8, note: u8, velocity: u8, retrigger: bool)
        -> Result<(), String>
    {
        if player >= 2 || !(1..=16).contains(&channel) || note > 127 || velocity > 127 {
            return Err("Invalid drum MIDI event".into());
        }
        let target = self.1.lock().map_err(|_| "Quantizer MIDI lock poisoned")?;
        if let Some(sender) = target.as_ref() {
            let event = if velocity == 0 { ClockEvent::DrumOff(player, channel, note) }
                else { ClockEvent::DrumOn(player, channel, note, velocity, retrigger) };
            return sender.send(event).map_err(|error| format!("Quantizer stopped: {error}"));
        }
        let mut port = self.0.lock().map_err(|_| "MIDI ownership lock poisoned")?;
        if retrigger { port.send_drum_message(player, [0x90 | (channel - 1), note, 0])?; }
        port.send_drum_message(player, [0x90 | (channel - 1), note, velocity])
    }

    pub(crate) fn clear_quantized_drums(&self, player: usize) -> Result<(), String> {
        if player >= 2 { return Err("Invalid drum player".into()); }
        let target = self.1.lock().map_err(|_| "Quantizer MIDI lock poisoned")?;
        if let Some(sender) = target.as_ref() {
            let (reply, result) = mpsc::channel();
            sender.send(ClockEvent::ClearDrums(player, reply)).map_err(|error| format!("Quantizer stopped: {error}"))?;
            result.recv().map_err(|error| format!("Quantizer did not respond: {error}"))??;
        }
        Ok(())
    }

    pub(crate) fn clear_quantized_notes(&self, source: ControlSource) -> Result<(), String> {
        let target = self.1.lock().map_err(|_| "Quantizer MIDI lock poisoned")?;
        if let Some(sender) = target.as_ref() {
            let (reply, result) = mpsc::channel();
            sender.send(ClockEvent::ClearNotes(source, reply)).map_err(|error| format!("Quantizer stopped: {error}"))?;
            result.recv().map_err(|error| format!("Quantizer did not respond: {error}"))?;
        }
        Ok(())
    }

    pub(crate) fn direct_drum_event(&self, player: usize, channel: u8, note: u8, velocity: u8)
        -> Result<(), String>
    {
        self.0.lock().map_err(|_| "MIDI ownership lock poisoned")?
            .send_drum_message(player, [0x90 | (channel - 1), note, velocity])
    }

    pub(crate) fn new(port: Box<dyn MidiPort>) -> Self {
        Self(Arc::new(Mutex::new(OwnedMidi::new(port))), Arc::new(Mutex::new(None)))
    }

    pub(crate) fn set_quantizer(&self, sender: Option<Sender<ClockEvent>>) -> Result<(), String> {
        *self.1.lock().map_err(|_| "Quantizer MIDI lock poisoned")? = sender;
        Ok(())
    }

    pub(crate) fn quantizer_suspend(&self, suspend: bool) -> Result<(), String> {
        let target = self.1.lock().map_err(|_| "Quantizer MIDI lock poisoned")?;
        if let Some(sender) = target.as_ref() {
            let (reply, result) = mpsc::channel();
            let event = if suspend { ClockEvent::Suspend(reply) } else { ClockEvent::Resume(reply) };
            sender.send(event).map_err(|error| format!("Quantizer stopped: {error}"))?;
            result.recv().map_err(|error| format!("Quantizer did not respond: {error}"))??;
        }
        Ok(())
    }

    pub(crate) fn direct_note_event(&self, source: ControlSource, note: u8, velocity: u8) {
        let mut port = self.0.lock().expect("MIDI ownership lock poisoned");
        let previous = port.source();
        port.set_control_source(source);
        if velocity == 0 { port.note_off(note); } else { port.note_on(note, velocity); }
        port.set_control_source(previous);
    }

    pub(crate) fn drone_note_on(&self, note: u8, velocity: u8) {
        let target = self.1.lock().expect("Quantizer MIDI lock poisoned");
        let mut port = self.0.lock().expect("MIDI ownership lock poisoned");
        if let Some(sender) = target.as_ref() {
            if sender.send(ClockEvent::DroneOn(port.source(), note, velocity)).is_ok() { return; }
            eprintln!("Quantizer stopped unexpectedly; playing drone without quantization");
        }
        port.note_on(note, velocity);
    }

    pub(crate) fn arpeggiator_events(&self, player: usize, events: &[NoteEvent]) -> Result<(), &'static str> {
        self.0.lock().expect("MIDI ownership lock poisoned").arpeggiator_events(player, events)
    }
}

macro_rules! forward {
    () => {};
    (fn $name:ident(&self $(, $arg:ident: $arg_type:ty)*) $(-> $ret:ty)?; $($rest:tt)*) => {
        fn $name(&self $(, $arg: $arg_type)*) $(-> $ret)? {
            self.0.lock().expect("MIDI ownership lock poisoned").$name($($arg),*)
        }
        forward! { $($rest)* }
    };
    (fn $name:ident(&mut self $(, $arg:ident: $arg_type:ty)*) $(-> $ret:ty)?; $($rest:tt)*) => {
        fn $name(&mut self $(, $arg: $arg_type)*) $(-> $ret)? {
            self.0.lock().expect("MIDI ownership lock poisoned").$name($($arg),*)
        }
        forward! { $($rest)* }
    };
}

impl MidiPort for SharedMidi {
    forward! {
        fn drum_output_choices(&self) -> Vec<String>;
        fn configure_drum_output(&mut self, player: usize, destination: Option<&str>) -> Result<(), String>;
        fn send_drum_message(&mut self, player: usize, message: [u8; 3]) -> Result<(), String>;
        fn set_surface_mapping_enabled(&mut self, enabled: bool);
        fn set_surface_controls(&mut self, controls: &[crate::midi::SurfaceControl]);
        fn clear_surface_controls(&mut self);
        fn numpad_output_choices(&self) -> Vec<String>;
        fn configure_numpad_output(&mut self, player: usize, destination: Option<&str>) -> Result<(), String>;
        fn send_numpad_message(&mut self, player: usize, dedicated: bool, message: [u8; 3]);
        fn numpad_program_change(&mut self, player: usize, dedicated: bool, channel: u8, program: u8);
        fn numpad_note_on(&mut self, owner: u8, note: u8, velocity: u8, channel: u8, dedicated: bool);
        fn numpad_note_off(&mut self, owner: u8, note: u8, channel: u8, dedicated: bool);
        fn numpad_cc_live(&mut self, owner: u8, controller: u8, value: u8, channel: u8, dedicated: bool);
        fn set_control_source(&mut self, source: ControlSource);
        fn separate_control_outputs(&self) -> bool;
        fn set_multiplayer_outputs(&mut self, enabled: bool) -> Result<(), String>;
        fn set_control_touch(&mut self, started_at: Option<Duration>);
        fn end_control_touch_hold(&mut self);
        fn set_output_channel(&mut self, channel: u8) -> Result<(), String>;
        fn restore_keyboard_controls(&mut self);
        fn set_output_mapping(&mut self, mapping: OutputMapping) -> Result<(), String>;
        fn reset_expression(&mut self);
        fn reset_modulation(&mut self);
        fn set_multitouch_distance(&mut self, value: u8);
        fn reset_multitouch_distance(&mut self);
        fn set_multitouch_area(&mut self, value: u8);
        fn reset_multitouch_area(&mut self);
        fn release_multitouch_distance(&mut self, value: u8);
        fn release_multitouch_area(&mut self, value: u8);
        fn set_control_change(&mut self, controller: u8, value: u8);
        fn set_numpad_cc_live(&mut self, owner: u8, controller: u8, value: u8);
        fn cancel_numpad_cc_live(&mut self, owner: u8);
        fn flush_expression(&mut self);
        fn set_expression_rate(&mut self, hz: u16) -> Result<(), String>;
        fn note_on_key(&mut self, owner: u8, note: u8, velocity: u8);
        fn note_off_key(&mut self, owner: u8, note: u8);
        fn set_pressure(&mut self, value: u8);
        fn set_modulation(&mut self, value: u8);
        fn set_pitch_bend(&mut self, value: i16);
        fn set_pitch_no_bend(&mut self);
        fn send_message(&mut self, a: u8, b: u8, c: u8);
        fn set_expression(&mut self, value: u8);
        fn get_interfaces(&self) -> Vec<String>;
        fn refresh_interfaces(&mut self) -> Result<(), String>;
        fn get_current_device_name(&self) -> Option<String>;
        fn get_device_name_for_source(&self, source: ControlSource) -> Option<String>;
        fn output_selections(&self) -> Result<MidiOutputSelections, String>;
        fn restore_output_selections(&mut self, selections: &MidiOutputSelections) -> Result<(), String>;
        fn set_output_device(&mut self, index: usize) -> bool;
    }

    fn note_on(&mut self, note: u8, velocity: u8) {
        self.live_note(note, velocity, false);
    }

    fn note_off(&mut self, note: u8) {
        self.live_note(note, 0, false);
    }

    fn retrigger_note(&mut self, note: u8, velocity: u8) {
        self.live_note(note, velocity, true);
    }
}

impl SharedMidi {
    fn live_note(&self, note: u8, velocity: u8, retrigger: bool) {
        let target = self.1.lock().expect("Quantizer MIDI lock poisoned");
        let mut port = self.0.lock().expect("MIDI ownership lock poisoned");
        if let Some(sender) = target.as_ref() {
            let source = port.source();
            let event = if retrigger { ClockEvent::Retrigger(source, note, velocity) }
                else if velocity == 0 { ClockEvent::NoteOff(source, note) }
                else { ClockEvent::NoteOn(source, note, velocity) };
            if sender.send(event).is_ok() { return; }
            eprintln!("Quantizer stopped unexpectedly; playing note without quantization");
        }
        if retrigger { port.retrigger_note(note, velocity); }
        else if velocity == 0 { port.note_off(note); }
        else { port.note_on(note, velocity); }
    }
}
