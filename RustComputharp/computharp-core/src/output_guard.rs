use crate::midi::{MidiOutputSelections, MidiPort, OutputDestination, OutputMapping};
use crate::view_model::ControlSource;
use std::time::{Duration, Instant};

pub const DEFAULT_EXPRESSION_HZ: u16 = 30;

pub fn validate_rate(hz: u16) -> Result<(), String> {
    if !(10..=100).contains(&hz) {
        return Err("Expression output rate must be between 10 and 100 messages/sec".into());
    }
    Ok(())
}

/// Pressure and mapped controls share one budget. Notes and neutral resets are never delayed.
pub struct OutputGuard {
    inner: Box<dyn MidiPort>,
    clock: Instant,
    hz: u16,
    last_sent: Option<Duration>,
    sent: Vec<Option<i16>>,
    pending: Vec<Option<i16>>,
    numpad_pending: [Option<(ControlSource, u8, u8, u8, Option<(usize, bool)>)>; 2 * crate::numpad::NUMPAD_KEYS],
    values: Vec<Option<i16>>,
    surface_streams: Vec<(ControlSource, OutputDestination, bool, ControlSource, Option<u8>)>,
    surface_enabled: [bool; 2],
    next: usize,
    mappings: [OutputMapping; 2],
    source: ControlSource,
    channels: [u8; 2],
    touches: [Option<(Duration, u64)>; 2],
    touch_sequence: u64,
}

impl OutputGuard {
    pub fn new(inner: Box<dyn MidiPort>) -> Self {
        Self {
            inner, clock: Instant::now(), hz: DEFAULT_EXPRESSION_HZ,
            last_sent: None, sent: vec![None; 10], pending: vec![None; 10], numpad_pending: [None; 2 * crate::numpad::NUMPAD_KEYS],
            values: vec![None; 10], next: 0,
            surface_streams: Vec::new(), surface_enabled: [false; 2],
            mappings: [OutputMapping::default(); 2], source: ControlSource::Touchpad,
            channels: [1, 1],
            touches: [None; 2], touch_sequence: 0,
        }
    }

    fn select_inner_channel(&mut self) -> bool {
        self.inner.set_control_source(self.source);
        let channel = self.channels[self.source.index()];
        match self.inner.set_output_channel(channel) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("Could not select MIDI channel {channel}: {error}");
                false
            }
        }
    }

    fn send(&mut self, kind: usize, value: i16, at: Duration) {
        let source = self.stream_source(kind);
        self.inner.set_control_source(source);
        let channel = self.stream_channel(kind);
        if let Err(error) = self.inner.set_output_channel(channel) {
            eprintln!("Could not select MIDI channel {channel}: {error}");
            self.inner.set_control_source(self.source);
            return;
        }
        let level = value.max(0) as u8;
        match kind {
            0 | 9 => self.inner.set_pressure(level),
            _ => {
                let destination = self.destination(kind);
                match destination {
                    OutputDestination::Cc(1) => self.inner.set_modulation(level),
                    OutputDestination::Cc(11) => self.inner.set_expression(level),
                    OutputDestination::Cc(cc) => self.inner.set_control_change(cc, level),
                    OutputDestination::ChannelPressure => self.inner.set_pressure(level),
                    OutputDestination::PitchBend => {
                        // Level 64 is neutral; both ends reach the full MIDI bend range.
                        let bend = if value < 0 { 0 } else { crate::midi::normalized_bend(level) };
                        self.inner.set_pitch_bend(bend);
                    }
                    OutputDestination::Disabled => {}
                }
            }
        }
        self.sent[kind] = Some(value);
        self.inner.set_control_source(self.source);
        self.last_sent = Some(at);
        self.next = (kind + 1) % (self.pending.len() + self.numpad_pending.len());
    }

    fn destination(&self, kind: usize) -> OutputDestination {
        if kind >= 10 { return self.surface_streams[kind - 10].1; }
        if kind == 0 || kind == 9 { return OutputDestination::ChannelPressure; }
        let mapping = self.mappings[(kind - 1) / 4];
        match (kind - 1) % 4 {
            0 => mapping.modulation,
            1 => mapping.expression,
            2 => mapping.multitouch_distance,
            _ => mapping.multitouch_area,
        }
    }

    fn kind(&self, control: usize) -> usize {
        control + self.source.index() * 4
    }

    fn stream_source(&self, kind: usize) -> ControlSource {
        if kind >= 10 { self.surface_streams[kind - 10].0 }
        else if kind == 0 || (kind != 9 && (kind - 1) / 4 == 0) { ControlSource::Touchpad }
        else { ControlSource::Pmp }
    }

    fn stream_channel(&self, kind: usize) -> u8 {
        self.channels[self.stream_source(kind).index()]
    }

    fn same_route(&self, first: usize, second: usize) -> bool {
        self.stream_channel(first) == self.stream_channel(second)
            && (!self.inner.separate_control_outputs() || self.stream_source(first) == self.stream_source(second))
    }

    fn owner(&self, destination: OutputDestination, route: usize) -> Option<usize> {
        (1..self.values.len()).filter(|&kind| kind != 9 && self.same_route(kind, route)
            && self.destination(kind) == destination && self.values[kind].is_some())
            .filter_map(|kind| {
                let source = if kind >= 10 {
                    let (_, _, active, source, _) = self.surface_streams[kind - 10];
                    if !active { return None; }
                    source.index()
                } else { (kind - 1) / 4 };
                self.touches[source].map(|order| (order, kind))
            })
            .max().map(|(_, kind)| kind)
    }

    fn request(&mut self, kind: usize, value: u8, at: Duration) {
        self.request_value(kind, i16::from(value), at);
    }

    fn request_value(&mut self, kind: usize, value: i16, at: Duration) {
        if kind < 10 {
            let source = if kind == 0 { 0 } else if kind == 9 { 1 } else { (kind - 1) / 4 };
            if self.surface_enabled[source] { return; }
        }
        let destination = self.destination(kind);
        let mapped = kind != 0 && kind != 9;
        if mapped && destination == OutputDestination::Disabled {
            self.pending[kind] = None;
            return;
        }
        let previous_owner = self.owner(destination, kind);
        self.values[kind] = (value >= 0).then_some(value);
        if mapped {
            let owner = self.owner(destination, kind);
            if owner != previous_owner {
                for other in (1..self.values.len()).filter(|kind| *kind != 9) {
                    if self.same_route(other, kind) && self.destination(other) == destination {
                        self.pending[other] = None;
                        self.sent[other] = None;
                    }
                }
            }
            if let Some(owner) = owner {
                if owner != kind {
                    self.pending[kind] = None;
                    if previous_owner == Some(kind) {
                        // Releasing the winner restores the still-held controller, not neutral.
                        self.send(owner, self.values[owner].expect("owner has a value"), at);
                    }
                    return;
                }
            }
        }
        let value = if value < 0 && destination != OutputDestination::PitchBend { 0 } else { value };
        self.pending[kind] = (self.sent[kind] != Some(value)).then_some(value);
        if value < 0 || (value == 0 && destination != OutputDestination::PitchBend) {
            self.pending[kind] = None;
            if self.sent[kind] != Some(value) {
                self.send(kind, value, at);
            }
        } else {
            self.flush_at(at);
        }
    }

    fn flush_at(&mut self, at: Duration) {
        if self.last_sent.is_some_and(|last| {
            at.saturating_sub(last) < Duration::from_secs_f64(1.0 / f64::from(self.hz))
        }) {
            return;
        }

        let total = self.pending.len() + self.numpad_pending.len();
        for offset in 0..total {
            let kind = (self.next + offset) % total;
            if kind < self.pending.len() {
                if let Some(value) = self.pending[kind].take() {
                    self.send(kind, value, at);
                    break;
                }
            } else if let Some((source, channel, cc, value, route)) = self.numpad_pending[kind - self.pending.len()].take() {
                self.inner.set_control_source(source);
                if let Some((player, dedicated)) = route {
                    self.inner.send_numpad_message(player, dedicated, [0xB0 | (channel - 1), cc, value]);
                    self.last_sent = Some(at);
                } else if let Err(error) = self.inner.set_output_channel(channel) {
                    eprintln!("Could not select MIDI channel {channel}: {error}");
                } else {
                    self.inner.set_control_change(cc, value);
                    self.last_sent = Some(at);
                }
                self.inner.set_control_source(self.source);
                self.next = (kind + 1) % total;
                break;
            }
        }
    }
    fn clear_surface_stream(&mut self, index: usize, at: Duration) {
        let (_, destination, _, _, reset_default) = self.surface_streams[index];
        let kind = index + 10;
        let had_value = self.values[kind].take().is_some();
        self.surface_streams[index].2 = false;
        self.pending[kind] = None;
        self.sent[kind] = None;
        if !had_value { return; }
        if let Some(owner) = self.owner(destination, kind) {
            self.send(owner, self.values[owner].expect("owner value"), at);
        } else {
            self.send(kind, reset_default.map_or(-1, i16::from), at);
        }
    }

    fn release_multitouch(&mut self, control: usize, value: u8) {
        let kind = self.kind(control);
        self.pending[kind] = None;
        self.values[kind] = None;
        let destination = self.destination(kind);
        if destination == OutputDestination::Disabled { return; }
        let at = self.clock.elapsed();
        if let Some(owner) = self.owner(destination, kind) {
            self.send(owner, self.values[owner].expect("owner has a value"), at);
        } else {
            self.send(kind, i16::from(value), at);
        }
    }
}

impl MidiPort for OutputGuard {
    fn drum_output_choices(&self) -> Vec<String> { self.inner.drum_output_choices() }
    fn configure_drum_output(&mut self, player: usize, destination: Option<&str>) -> Result<(), String> {
        self.inner.configure_drum_output(player, destination)
    }
    fn send_drum_message(&mut self, player: usize, message: [u8; 3]) -> Result<(), String> {
        self.inner.send_drum_message(player, message)
    }
    fn set_surface_mapping_enabled(&mut self, enabled: bool) {
        let source = self.source.index();
        if self.surface_enabled[source] == enabled { return; }
        self.clear_surface_controls();
        for kind in [1 + source * 4, 2 + source * 4, 3 + source * 4, 4 + source * 4,
            if source == 0 { 0 } else { 9 }]
        {
            self.pending[kind] = None;
            self.values[kind] = None;
            self.sent[kind] = None;
        }
        self.surface_enabled[source] = enabled;
    }

    fn set_surface_controls(&mut self, controls: &[crate::midi::SurfaceControl]) {
        let at = self.clock.elapsed();
        for index in 0..self.surface_streams.len() {
            let (source, destination, _, _, _) = self.surface_streams[index];
            if source != self.source || controls.iter().any(|control| control.destination == destination) { continue; }
            self.clear_surface_stream(index, at);
        }
        for control in controls.iter().filter(|control| control.destination != OutputDestination::Disabled) {
            let index = self.surface_streams.iter().position(|&(source, destination, _, _, _)|
                source == self.source && destination == control.destination).unwrap_or_else(|| {
                    self.surface_streams.push((self.source, control.destination, false, control.source, control.reset_default));
                    self.sent.push(None);
                    self.pending.push(None);
                    self.values.push(None);
                    self.surface_streams.len() - 1
                });
            let kind = index + 10;
            let previous_active = self.surface_streams[index].2;
            let previous_source = self.surface_streams[index].3;
            let previous_owner = self.owner(control.destination, kind);
            self.surface_streams[index].2 = control.active;
            self.surface_streams[index].3 = control.source;
            self.surface_streams[index].4 = control.reset_default;
            self.values[kind] = Some(i16::from(control.value));
            let owner = self.owner(control.destination, kind);
            if owner != previous_owner {
                for other in (1..self.values.len()).filter(|other| *other != 9) {
                    if self.same_route(other, kind) && self.destination(other) == control.destination {
                        self.pending[other] = None;
                        self.sent[other] = None;
                    }
                }
            }
            for other in (1..self.values.len()).filter(|other| *other != 9) {
                if self.same_route(other, kind) && self.destination(other) == control.destination
                    && Some(other) != owner
                {
                    self.pending[other] = None;
                }
            }
            if let Some(owner) = owner.filter(|owner| *owner != kind) {
                self.pending[kind] = None;
                if previous_owner != Some(owner) {
                    self.send(owner, self.values[owner].expect("owner value"), at);
                }
                continue;
            }
            if control.active && owner.is_none() {
                self.pending[kind] = None;
                continue;
            }
            let changed = self.sent[kind] != Some(i16::from(control.value));
            if changed || previous_active != control.active || previous_source != control.source {
                self.sent[kind] = None;
                if !control.active {
                    self.pending[kind] = None;
                    self.send(kind, i16::from(control.value), at);
                } else {
                    self.pending[kind] = Some(i16::from(control.value));
                }
            }
        }
        self.flush_at(at);
    }

    fn clear_surface_controls(&mut self) {
        let at = self.clock.elapsed();
        for index in 0..self.surface_streams.len() {
            let (source, _, _, _, _) = self.surface_streams[index];
            if source != self.source { continue; }
            self.clear_surface_stream(index, at);
        }
    }
    fn numpad_output_choices(&self) -> Vec<String> { self.inner.numpad_output_choices() }
    fn configure_numpad_output(&mut self, player: usize, destination: Option<&str>) -> Result<(), String> {
        self.inner.configure_numpad_output(player, destination)
    }
    fn send_numpad_message(&mut self, player: usize, dedicated: bool, message: [u8; 3]) {
        self.inner.set_control_source(self.source);
        self.inner.send_numpad_message(player, dedicated, message);
    }
    fn numpad_program_change(&mut self, player: usize, dedicated: bool, channel: u8, program: u8) {
        self.inner.set_control_source(self.source);
        self.inner.numpad_program_change(player, dedicated, channel, program);
    }
    fn numpad_cc_live(&mut self, owner: u8, controller: u8, value: u8, channel: u8, dedicated: bool) {
        let player = usize::from(owner) / crate::numpad::NUMPAD_KEYS;
        self.numpad_pending[usize::from(owner)] =
            Some((self.source, channel, controller, value, Some((player, dedicated))));
        self.flush_at(self.clock.elapsed());
    }
    fn restore_keyboard_controls(&mut self) {
        self.clear_surface_controls();
        let route = self.kind(1);
        for kind in 0..self.pending.len() {
            if self.same_route(kind, route) {
                self.pending[kind] = None;
                self.sent[kind] = None;
                self.values[kind] = None;
            }
        }
        for index in 0..2 {
            if self.same_route(1 + index * 4, route) { self.touches[index] = None; }
        }
        if self.select_inner_channel() { self.inner.restore_keyboard_controls(); }
        self.last_sent = Some(self.clock.elapsed());
    }
    fn set_control_source(&mut self, source: ControlSource) {
        self.source = source;
        self.inner.set_control_source(source);
    }
    fn separate_control_outputs(&self) -> bool { self.inner.separate_control_outputs() }
    fn set_multiplayer_outputs(&mut self, enabled: bool) -> Result<(), String> {
        self.inner.set_multiplayer_outputs(enabled)
    }
    fn set_output_channel(&mut self, channel: u8) -> Result<(), String> {
        if !(1..=16).contains(&channel) {
            return Err("MIDI output channel must be between 1 and 16".into());
        }
        let source = self.source.index();
        if self.channels[source] == channel { return Ok(()); }
        let start = 1 + source * 4;
        if self.touches[source].is_some() || (start..start + 4).any(|kind| self.values[kind].is_some()) {
            return Err("Release the controller before changing its MIDI channel".into());
        }
        self.clear_surface_controls();
        self.inner.set_control_source(self.source);
        self.inner.set_output_channel(channel)?;
        for kind in start..start + 4 {
            self.pending[kind] = None;
            self.sent[kind] = None;
            self.values[kind] = None;
        }
        let pressure = if source == 0 { 0 } else { 9 };
        self.pending[pressure] = None;
        self.sent[pressure] = None;
        self.values[pressure] = None;
        self.channels[source] = channel;
        Ok(())
    }
    fn set_control_touch(&mut self, started_at: Option<Duration>) {
        if let Some(at) = started_at {
            self.touch_sequence += 1;
            self.touches[self.source.index()] = Some((at, self.touch_sequence));
        } else {
            for control in 1..=4 {
                self.request_value(self.kind(control), -1, self.clock.elapsed());
            }
            self.touches[self.source.index()] = None;
        }
    }
    fn end_control_touch_hold(&mut self) {
        let at = self.clock.elapsed();
        let source = self.source.index();
        for control in 1..=4 {
            let kind = self.kind(control);
            let destination = self.destination(kind);
            if self.pending[kind].is_some() && self.owner(destination, kind) == Some(kind) {
                self.send(kind, self.pending[kind].expect("pending value"), at);
            }
            self.pending[kind] = None;
            self.values[kind] = None;
        }
        self.touches[source] = None;
    }
    fn set_output_mapping(&mut self, mapping: OutputMapping) -> Result<(), String> {
        mapping.validate()?;
        let previous = self.mappings[self.source.index()];
        if mapping == previous {
            return Ok(());
        }
        self.reset_expression();
        self.reset_modulation();
        self.reset_multitouch_distance();
        self.reset_multitouch_area();
        if [previous.expression, previous.modulation, previous.multitouch_distance, previous.multitouch_area]
            .contains(&OutputDestination::Cc(11))
            && ![mapping.expression, mapping.modulation, mapping.multitouch_distance, mapping.multitouch_area]
                .contains(&OutputDestination::Cc(11))
            && self.owner(OutputDestination::Cc(11), self.kind(2)).is_none()
        {
            if self.select_inner_channel() { self.inner.set_expression(127); }
        }
        self.mappings[self.source.index()] = mapping;
        for control in 1..=4 {
            let kind = self.kind(control);
            self.pending[kind] = None;
            self.sent[kind] = None;
            self.values[kind] = None;
        }
        self.reset_expression();
        self.reset_modulation();
        self.reset_multitouch_distance();
        self.reset_multitouch_area();
        Ok(())
    }
    fn reset_expression(&mut self) { self.request_value(self.kind(2), -1, self.clock.elapsed()); }
    fn reset_modulation(&mut self) { self.request_value(self.kind(1), -1, self.clock.elapsed()); }
    fn reset_multitouch_distance(&mut self) { self.request_value(self.kind(3), -1, self.clock.elapsed()); }
    fn set_multitouch_distance(&mut self, value: u8) { self.request(self.kind(3), value, self.clock.elapsed()); }
    fn reset_multitouch_area(&mut self) { self.request_value(self.kind(4), -1, self.clock.elapsed()); }
    fn release_multitouch_distance(&mut self, value: u8) { self.release_multitouch(3, value); }
    fn release_multitouch_area(&mut self, value: u8) { self.release_multitouch(4, value); }
    fn set_multitouch_area(&mut self, value: u8) { self.request(self.kind(4), value, self.clock.elapsed()); }
    fn set_control_change(&mut self, controller: u8, value: u8) {
        if self.select_inner_channel() { self.inner.set_control_change(controller, value); }
    }
    fn set_numpad_cc_live(&mut self, owner: u8, controller: u8, value: u8) {
        self.numpad_pending[usize::from(owner)] =
            Some((self.source, self.channels[self.source.index()], controller, value, None));
        self.flush_at(self.clock.elapsed());
    }
    fn cancel_numpad_cc_live(&mut self, owner: u8) {
        self.numpad_pending[usize::from(owner)] = None;
    }
    fn flush_expression(&mut self) { self.flush_at(self.clock.elapsed()); }
    fn set_expression_rate(&mut self, hz: u16) -> Result<(), String> {
        validate_rate(hz)?;
        self.hz = hz;
        Ok(())
    }
    fn set_pressure(&mut self, value: u8) {
        self.request(if self.source == ControlSource::Touchpad { 0 } else { 9 }, value, self.clock.elapsed());
    }
    fn set_modulation(&mut self, value: u8) { self.request(self.kind(1), value, self.clock.elapsed()); }
    fn note_on(&mut self, note: u8, velocity: u8) {
        if self.select_inner_channel() { self.inner.note_on(note, velocity); }
    }
    fn note_off(&mut self, note: u8) {
        if self.select_inner_channel() { self.inner.note_off(note); }
    }
    fn set_pitch_bend(&mut self, value: i16) {
        if self.select_inner_channel() { self.inner.set_pitch_bend(value); }
    }
    fn set_pitch_no_bend(&mut self) {
        if self.select_inner_channel() { self.inner.set_pitch_no_bend(); }
    }
    fn send_message(&mut self, a: u8, b: u8, c: u8) {
        self.inner.set_control_source(self.source);
        self.inner.send_message(a, b, c);
    }
    fn set_expression(&mut self, value: u8) { self.request(self.kind(2), value, self.clock.elapsed()); }
    fn get_interfaces(&self) -> Vec<String> { self.inner.get_interfaces() }
    fn refresh_interfaces(&mut self) -> Result<(), String> { self.inner.refresh_interfaces() }
    fn get_current_device_name(&self) -> Option<String> { self.inner.get_current_device_name() }
    fn get_device_name_for_source(&self, source: ControlSource) -> Option<String> {
        self.inner.get_device_name_for_source(source)
    }
    fn output_selections(&self) -> Result<MidiOutputSelections, String> { self.inner.output_selections() }
    fn restore_output_selections(&mut self, selections: &MidiOutputSelections) -> Result<(), String> {
        self.inner.restore_output_selections(selections)?;
        self.pending.fill(None);
        self.numpad_pending = [None; 2 * crate::numpad::NUMPAD_KEYS];
        self.sent.fill(None);
        self.values.fill(None);
        self.touches = [None; 2];
        self.last_sent = None;
        Ok(())
    }
    fn set_output_device(&mut self, index: usize) -> bool {
        if !self.inner.set_output_device(index) { return false; }
        self.pending.fill(None);
        self.numpad_pending = [None; 2 * crate::numpad::NUMPAD_KEYS];
        self.sent.fill(None);
        self.values.fill(None);
        self.touches = [None; 2];
        self.last_sent = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct SelectionState {
        selections: MidiOutputSelections,
        available: Vec<String>,
        source: ControlSource,
        separated: bool,
        events: Vec<String>,
    }

    struct SelectionPort(Arc<Mutex<SelectionState>>);

    impl MidiPort for SelectionPort {
        fn set_control_source(&mut self, source: ControlSource) { self.0.lock().unwrap().source = source; }
        fn set_multiplayer_outputs(&mut self, enabled: bool) -> Result<(), String> {
            self.0.lock().unwrap().separated = enabled;
            Ok(())
        }
        fn set_output_channel(&mut self, _: u8) -> Result<(), String> { Ok(()) }
        fn note_on(&mut self, note: u8, velocity: u8) {
            let mut state = self.0.lock().unwrap();
            let source = state.source;
            state.events.push(format!("{source:?}:note:{note}:{velocity}"));
        }
        fn note_off(&mut self, note: u8) { self.note_on(note, 0); }
        fn set_pressure(&mut self, _: u8) {}
        fn set_modulation(&mut self, _: u8) {}
        fn set_pitch_bend(&mut self, _: i16) {}
        fn set_pitch_no_bend(&mut self) {}
        fn send_message(&mut self, _: u8, _: u8, _: u8) {}
        fn set_expression(&mut self, _: u8) {}
        fn get_interfaces(&self) -> Vec<String> { self.0.lock().unwrap().available.clone() }
        fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
        fn get_current_device_name(&self) -> Option<String> { self.0.lock().unwrap().selections.shared.clone() }
        fn set_output_device(&mut self, _: usize) -> bool { false }
        fn output_selections(&self) -> Result<MidiOutputSelections, String> {
            Ok(self.0.lock().unwrap().selections.clone())
        }
        fn restore_output_selections(&mut self, selections: &MidiOutputSelections) -> Result<(), String> {
            let mut state = self.0.lock().unwrap();
            for name in selections.shared.iter().chain(selections.players.iter().flatten()) {
                if !state.available.contains(name) { return Err(format!("missing {name}")); }
            }
            state.events.push("restore".into());
            state.selections = selections.clone();
            Ok(())
        }
    }

    fn selection_instrument() -> (crate::Instrument, Arc<Mutex<SelectionState>>) {
        let state = Arc::new(Mutex::new(SelectionState {
            selections: MidiOutputSelections {
                shared: Some("shared".into()), players: Some(["one".into(), "two".into()]),
            },
            available: ["shared", "one", "two", "other"].into_iter().map(String::from).collect(),
            source: ControlSource::Touchpad, separated: false, events: Vec::new(),
        }));
        let port = SelectionPort(state.clone());
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        (instrument, state)
    }

    #[test]
    fn restore_selections_panics_both_routes_before_switch_and_preserves_source() {
        use crate::keyboard::KeyPressState::Down;
        let (mut instrument, state) = selection_instrument();
        instrument.set_multiplayer_enabled(true).unwrap();
        let old = instrument.midi_output_selections().unwrap();
        instrument.process_key_event("first", 0x5A, Down);
        instrument.process_key_event("second", 0x5A, Down);
        instrument.select_surface(ControlSource::Touchpad);
        state.lock().unwrap().events.clear();
        let new = MidiOutputSelections { shared: Some("other".into()), players: Some(["two".into(), "one".into()]) };
        instrument.restore_midi_output_selections(&new).unwrap();
        let state_lock = state.lock().unwrap();
        let events = &state_lock.events;
        let switched = events.iter().position(|event| event == "restore").unwrap();
        assert!(events[..switched].contains(&"Touchpad:note:60:0".to_string()));
        assert!(events[..switched].contains(&"Pmp:note:60:0".to_string()));
        assert_eq!(state_lock.source, ControlSource::Touchpad);
        drop(state_lock);
        assert_eq!(instrument.midi_output_selections().unwrap(), new);
        instrument.restore_midi_output_selections(&old).unwrap();
        assert_eq!(instrument.midi_output_selections().unwrap(), old);
    }

    #[test]
    fn missing_destination_leaves_selections_unchanged_after_panic() {
        use crate::keyboard::KeyPressState::Down;
        let (mut instrument, state) = selection_instrument();
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.select_surface(ControlSource::Pmp);
        let old = instrument.midi_output_selections().unwrap();
        instrument.process_key_event("second", 0x5A, Down);
        state.lock().unwrap().events.clear();
        let missing = MidiOutputSelections { shared: Some("other".into()), players: Some(["one".into(), "missing".into()]) };
        assert!(instrument.restore_midi_output_selections(&missing).unwrap_err().contains("missing"));
        assert_eq!(instrument.midi_output_selections().unwrap(), old);
        let state = state.lock().unwrap();
        assert!(state.events.contains(&"Pmp:note:60:0".into()));
        assert!(!state.events.contains(&"restore".into()));
        assert_eq!(state.source, ControlSource::Pmp);
    }

    #[test]
    fn rollback_reports_a_missing_original_destination_without_changing_current_selection() {
        let (mut instrument, state) = selection_instrument();
        let original = instrument.midi_output_selections().unwrap();
        let changed = MidiOutputSelections { shared: Some("other".into()), players: original.players.clone() };
        instrument.restore_midi_output_selections(&changed).unwrap();
        state.lock().unwrap().available.retain(|name| name != "shared");
        assert!(instrument.restore_midi_output_selections(&original).unwrap_err().contains("shared"));
        assert_eq!(instrument.midi_output_selections().unwrap(), changed);
    }

    struct RouteRecorder {
        source: ControlSource,
        channel: u8,
        separated: bool,
        reject_channel: Option<u8>,
        messages: Arc<Mutex<Vec<(Option<ControlSource>, Vec<u8>)>>>,
    }

    impl RouteRecorder {
        fn record(&self, bytes: Vec<u8>) {
            self.messages.lock().unwrap().push((self.separated.then_some(self.source), bytes));
        }
    }

    #[test]
    fn retrigger_respects_keypad_owner_and_isolates_routes_and_channels() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut midi = crate::owned_midi::OwnedMidi::new(Box::new(OutputGuard::new(Box::new(port))));
        midi.set_multiplayer_outputs(true).unwrap();
        midi.note_on(60, 90);
        midi.numpad_note_on(0, 60, 100, 1, false);
        messages.lock().unwrap().clear();
        midi.retrigger_note(60, 70);
        assert!(messages.lock().unwrap().is_empty());
        midi.set_control_source(ControlSource::Pmp);
        midi.set_output_channel(2).unwrap();
        midi.note_on(60, 90);
        messages.lock().unwrap().clear();
        midi.retrigger_note(60, 70);
        assert_eq!(*messages.lock().unwrap(), [
            (Some(ControlSource::Pmp), vec![0x91, 60, 0]),
            (Some(ControlSource::Pmp), vec![0x91, 60, 70]),
        ]);
        midi.set_control_source(ControlSource::Touchpad);
        messages.lock().unwrap().clear();
        midi.note_off(60);
        assert!(messages.lock().unwrap().is_empty());
        midi.numpad_note_off(0, 60, 1, false);
        assert_eq!(*messages.lock().unwrap(), [(Some(ControlSource::Touchpad), vec![0x90, 60, 0])]);
    }

    #[test]
    fn mapping_cards_share_budget_restore_owner_and_cancel_stale_values() {
        use crate::midi::SurfaceControl;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut guard = OutputGuard::new(Box::new(port));
        guard.set_surface_mapping_enabled(true);
        guard.set_control_touch(Some(Duration::ZERO));
        let controls: Vec<_> = (20..40).map(|cc| SurfaceControl {
            destination: OutputDestination::Cc(cc), value: 100, active: true, source: ControlSource::Touchpad, reset_default: None,
        }).collect();
        let now = guard.clock.elapsed();
        guard.last_sent = Some(now);
        guard.set_surface_controls(&controls);
        assert!(messages.lock().unwrap().is_empty());
        for step in 1..=20 { guard.flush_at(now + Duration::from_secs(step)); }
        assert_eq!(messages.lock().unwrap().len(), 20);
        guard.set_control_source(ControlSource::Pmp);
        guard.set_surface_mapping_enabled(true);
        guard.set_control_touch(Some(Duration::from_secs(1)));
        let control = |value, active| SurfaceControl { destination: OutputDestination::Cc(20), value, active,
            source: ControlSource::Pmp, reset_default: None };
        guard.set_surface_controls(&[control(80, true)]);
        guard.flush_at(now + Duration::from_secs(21));
        assert_eq!(messages.lock().unwrap().last().unwrap().1, [0xB0, 20, 80]);
        guard.set_surface_controls(&[control(7, false)]);
        assert_eq!(messages.lock().unwrap().last().unwrap().1, [0xB0, 20, 100]);
        guard.set_surface_controls(&[control(90, true)]);
        guard.clear_surface_controls();
        messages.lock().unwrap().clear();
        guard.flush_at(now + Duration::from_secs(22));
        assert!(messages.lock().unwrap().is_empty(), "old queued value must not escape after reset");
        guard.set_control_source(ControlSource::Touchpad);
        guard.clear_surface_controls();
        assert!(messages.lock().unwrap().iter().any(|(_, message)| message == &[0xB0, 20, 0]));
    }

    #[test]
    fn mapping_controls_on_separate_outputs_do_not_compete() {
        use crate::midi::SurfaceControl;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: true,
            reject_channel: None, messages: messages.clone() };
        let mut guard = OutputGuard::new(Box::new(port));
        guard.set_control_touch(Some(Duration::ZERO));
        let control = |value, active| SurfaceControl {
            destination: OutputDestination::ChannelPressure, value, active, source: ControlSource::Touchpad, reset_default: None,
        };
        guard.set_surface_controls(&[control(30, true)]);
        guard.set_control_source(ControlSource::Pmp);
        guard.set_surface_controls(&[control(30, true)]);
        let now = guard.clock.elapsed();
        guard.flush_at(now + Duration::from_secs(1));
        guard.set_control_source(ControlSource::Touchpad);
        guard.set_surface_controls(&[control(90, true)]);
        guard.set_control_source(ControlSource::Pmp);
        guard.set_surface_controls(&[control(90, true)]);
        guard.flush_at(now + Duration::from_secs(2));
        guard.flush_at(now + Duration::from_secs(3));
        for source in ControlSource::ALL {
            assert!(messages.lock().unwrap().contains(&(Some(source), vec![0xD0, 30])));
            assert!(messages.lock().unwrap().contains(&(Some(source), vec![0xD0, 90])));
        }
        guard.set_surface_controls(&[control(0, false)]);
        assert_eq!(messages.lock().unwrap().last().unwrap(), &(Some(ControlSource::Pmp), vec![0xD0, 0]));
        guard.set_control_source(ControlSource::Touchpad);
        guard.set_surface_controls(&[control(0, false)]);
        assert_eq!(messages.lock().unwrap().last().unwrap(), &(Some(ControlSource::Touchpad), vec![0xD0, 0]));
    }

    #[test]
    fn keyboard_reset_preserves_pending_controls_on_the_other_output() {
        use crate::midi::SurfaceControl;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: true,
            reject_channel: None, messages: messages.clone() };
        let mut guard = OutputGuard::new(Box::new(port));
        guard.set_control_source(ControlSource::Pmp);
        guard.set_control_touch(Some(Duration::ZERO));
        guard.last_sent = Some(guard.clock.elapsed());
        guard.set_surface_controls(&[SurfaceControl { destination: OutputDestination::ChannelPressure,
            value: 90, active: true, source: ControlSource::Pmp, reset_default: None }]);
        guard.set_control_source(ControlSource::Touchpad);
        guard.restore_keyboard_controls();
        messages.lock().unwrap().clear();
        guard.flush_at(guard.clock.elapsed() + Duration::from_secs(1));
        assert_eq!(*messages.lock().unwrap(), [(Some(ControlSource::Pmp), vec![0xD0, 90])]);
    }

    #[test]
    fn solo_pad_modes_send_live_touchpad_pressure_to_both_keyboard_ports() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::Down;
        use crate::surface_mapping::{MappingSource, MappingTarget};
        for bank_id in [3, 4] {
            let messages = Arc::new(Mutex::new(Vec::new()));
            let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: true,
                reject_channel: None, messages: messages.clone() };
            let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
            let mut library = instrument.mapping_library().clone();
            let bank = library.banks.iter_mut().find(|bank| bank.id == bank_id).unwrap();
            for card in &mut bank.cards {
                card.enabled = matches!((card.source, card.target),
                    (MappingSource::TouchpadY, MappingTarget::Velocity)
                    | (MappingSource::TouchpadX, _));
                if card.source == MappingSource::TouchpadX {
                    card.target = MappingTarget::Midi(OutputDestination::ChannelPressure);
                }
            }
            instrument.configure_mapping_library(library).unwrap();
            instrument.select_mapping_bank(0, bank_id).unwrap();
            instrument.set_primary_device("first".into());
            messages.lock().unwrap().clear();
            instrument.process_key_event("first", 0x5A, Down);
            instrument.process_touchpad(TouchpadFrame { position: Some((0.25, 0.75)),
                contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::ZERO }).unwrap();
            instrument.tick_pfp(Duration::from_millis(10));
            for _ in 0..50 {
                instrument.midi_port.flush_expression();
                if ControlSource::ALL.iter().all(|source| messages.lock().unwrap().contains(
                    &(Some(*source), vec![0xD0, 32]))) { break; }
                std::thread::sleep(Duration::from_millis(5));
            }
            instrument.process_touchpad(TouchpadFrame { position: Some((0.75, 0.75)),
                contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::from_millis(20) }).unwrap();
            instrument.tick_pfp(Duration::from_millis(20));
            for _ in 0..50 {
                instrument.midi_port.flush_expression();
                if ControlSource::ALL.iter().all(|source| messages.lock().unwrap().contains(
                    &(Some(*source), vec![0xD0, 95]))) { break; }
                std::thread::sleep(Duration::from_millis(5));
            }
            let wire = messages.lock().unwrap().clone();
            for source in ControlSource::ALL {
                assert!(wire.contains(&(Some(source), vec![0xD0, 32])), "bank {bank_id}: {wire:?}");
                assert!(wire.contains(&(Some(source), vec![0xD0, 95])), "bank {bank_id}: {wire:?}");
            }
            assert!(wire.iter().any(|(source, event)| *source == Some(ControlSource::Touchpad)
                && event[0] == 0x90 && event[1] == 60 && event[2] > 0), "bank {bank_id}: {wire:?}");
            messages.lock().unwrap().clear();
            instrument.process_touchpad(TouchpadFrame { position: None, contacts: Vec::new(),
                contact_ids: Vec::new(), at: Duration::from_millis(30) }).unwrap();
            let wire = messages.lock().unwrap().clone();
            assert_eq!(wire.contains(&(Some(ControlSource::Touchpad), vec![0x90, 60, 0])), bank_id == 3,
                "bank {bank_id}: {wire:?}");
            for source in ControlSource::ALL {
                assert_eq!(wire.contains(&(Some(source), vec![0xD0, 0])), bank_id == 3,
                    "bank {bank_id}: {wire:?}");
            }
        }
    }

    #[test]
    fn multiplayer_routes_same_physical_mapping_to_both_outputs_on_same_channel() {
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        let mut library = instrument.mapping_library().clone();
        let bank = library.banks.iter_mut().find(|bank| bank.id == 3).unwrap();
        bank.cards = vec![MappingCard { source: MappingSource::PmpX,
            target: MappingTarget::Midi(OutputDestination::ChannelPressure),
            release: crate::midi::MultitouchRelease { send_default: true, default_value: 0 },
            ..Default::default() }];
        instrument.configure_mapping_library(library).unwrap();
        instrument.select_mapping_bank(1, 3).unwrap();
        instrument.select_mapping_bank(2, 3).unwrap();
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.set_player_channels([1, 1]).unwrap();
        instrument.configure_pfp(crate::pfp::PfpConfig { fingers_cc: Some(50), ..Default::default() }).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_pfp_midi(&[0xB0, 50, 1], Duration::ZERO);
        instrument.process_pfp_midi(&[0xB0, 40, 100], Duration::from_millis(1));
        instrument.process_pfp_midi(&[0xB0, 41, 64], Duration::from_millis(2));
        instrument.tick_pfp(Duration::from_millis(3));
        for _ in 0..50 {
            instrument.midi_port.flush_expression();
            if ControlSource::ALL.iter().all(|source| messages.lock().unwrap().contains(
                &(Some(*source), vec![0xD0, 100]))) { break; }
            std::thread::sleep(Duration::from_millis(5));
        }
        let wire = messages.lock().unwrap().clone();
        for source in ControlSource::ALL {
            assert!(wire.contains(&(Some(source), vec![0xD0, 100])), "{wire:?}");
        }
        messages.lock().unwrap().clear();
        instrument.process_pfp_midi(&[0xB0, 50, 0], Duration::from_millis(4));
        let wire = messages.lock().unwrap().clone();
        for source in ControlSource::ALL {
            assert!(wire.contains(&(Some(source), vec![0xD0, 0])), "{wire:?}");
        }
    }

    #[test]
    fn mapping_card_uses_physical_touch_for_ownership_and_player_for_output() {
        use crate::midi::SurfaceControl;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: true,
            reject_channel: None, messages: messages.clone() };
        let mut guard = OutputGuard::new(Box::new(port));
        guard.set_control_source(ControlSource::Pmp);
        guard.set_control_touch(Some(Duration::ZERO));
        guard.set_control_source(ControlSource::Touchpad);
        guard.set_surface_mapping_enabled(true);
        guard.set_surface_controls(&[SurfaceControl {
            destination: OutputDestination::Cc(20), value: 83, active: true,
            source: ControlSource::Pmp, reset_default: None,
        }]);
        guard.flush_at(guard.clock.elapsed() + Duration::from_secs(1));
        assert!(messages.lock().unwrap().iter().any(|(source, message)|
            *source == Some(ControlSource::Touchpad) && message == &[0xB0, 20, 83]));
    }

    #[test]
    fn multiplayer_pmp_updates_primary_mapping_without_touchpad_contact() {
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.set_player_mode(0, BowModeView::Pad).unwrap();
        instrument.set_player_mode(1, BowModeView::Pad).unwrap();
        instrument.configure_pfp(crate::pfp::PfpConfig { fingers_cc: Some(50), ..Default::default() }).unwrap();
        instrument.configure_mapping_cards(BowModeView::Pad, ControlSource::Touchpad, Some(vec![
            MappingCard { source: MappingSource::PmpX, target: MappingTarget::Midi(OutputDestination::Cc(20)),
                release: crate::midi::MultitouchRelease { send_default: true, default_value: 0 },
                ..Default::default() },
        ])).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_pfp_midi(&[0xB0, 50, 1], Duration::ZERO);
        instrument.process_pfp_midi(&[0xB0, 40, 100], Duration::from_millis(1));
        instrument.process_pfp_midi(&[0xB0, 41, 64], Duration::from_millis(2));
        for _ in 0..50 {
            instrument.midi_port.flush_expression();
            if messages.lock().unwrap().contains(&vec![0xB0, 20, 100]) { break; }
            std::thread::sleep(Duration::from_millis(5));
        }

        assert!(messages.lock().unwrap().contains(&vec![0xB0, 20, 100]));
        instrument.process_pfp_midi(&[0xB0, 50, 0], Duration::from_millis(3));
        assert!(messages.lock().unwrap().contains(&vec![0xB0, 20, 0]));
    }

    #[test]
    fn primary_pmp_card_tracks_contact_when_secondary_is_keyboard() {
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.set_player_mode(0, BowModeView::Pad).unwrap();
        instrument.configure_pfp(crate::pfp::PfpConfig { fingers_cc: Some(50), ..Default::default() }).unwrap();
        instrument.configure_mapping_cards(BowModeView::Pad, ControlSource::Touchpad, Some(vec![
            MappingCard { source: MappingSource::PmpY, target: MappingTarget::Midi(OutputDestination::Cc(20)),
                release: crate::midi::MultitouchRelease { send_default: true, default_value: 0 },
                ..Default::default() },
        ])).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_pfp_midi(&[0xB0, 50, 1], Duration::ZERO);
        instrument.process_pfp_midi(&[0xB0, 41, 90], Duration::from_millis(1));
        for _ in 0..50 {
            instrument.midi_port.flush_expression();
            if messages.lock().unwrap().contains(&vec![0xB0, 20, 90]) { break; }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(messages.lock().unwrap().contains(&vec![0xB0, 20, 90]));
        assert!(!messages.lock().unwrap().iter().any(|message| message[0] == 0x91));
        instrument.reset_pfp_input();
        assert!(messages.lock().unwrap().contains(&vec![0xB0, 20, 0]));
    }

    #[test]
    fn piano_bank_can_map_touchpad_without_gating_direct_notes() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState;
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        let mut library = instrument.mapping_library().clone();
        library.banks[0].cards.push(MappingCard { source: MappingSource::TouchpadY,
            target: MappingTarget::Midi(OutputDestination::Cc(20)),
            release: crate::midi::MultitouchRelease { send_default: true, default_value: 0 },
            ..Default::default() });
        instrument.configure_mapping_library(library).unwrap();
        instrument.select_mapping_bank(0, 1).unwrap();
        assert!(instrument.touchpad_required());
        instrument.set_primary_device("keyboard".into());
        instrument.process_key_event("keyboard", 0x5A, KeyPressState::Down);
        instrument.process_touchpad(TouchpadFrame { position: Some((0.5, 0.25)),
            contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::ZERO }).unwrap();
        for _ in 0..50 {
            instrument.midi_port.flush_expression();
            if messages.lock().unwrap().contains(&vec![0xB0, 20, 95]) { break; }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(messages.lock().unwrap().contains(&vec![0xB0, 20, 95]));
        instrument.process_touchpad(TouchpadFrame { position: None, contacts: Vec::new(),
            contact_ids: Vec::new(), at: Duration::from_millis(1) }).unwrap();
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&vec![0x90, 60, 127]), "{wire:?}");
        assert!(!wire.contains(&vec![0x90, 60, 0]), "{wire:?}");
        assert!(wire.contains(&vec![0xB0, 20, 0]), "{wire:?}");
        instrument.process_key_event("keyboard", 0x5A, KeyPressState::Up);
        assert!(messages.lock().unwrap().contains(&vec![0x90, 60, 0]));
    }

    #[test]
    fn selected_pad_bank_maps_touch_velocity_and_expression() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("keyboard".into());
        instrument.select_mapping_bank(0, 3).unwrap();
        instrument.process_key_event("keyboard", 0x5A, KeyPressState::Down);
        messages.lock().unwrap().clear();
        instrument.process_touchpad(TouchpadFrame { position: Some((0.5, 0.25)),
            contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::ZERO }).unwrap();
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&vec![0x90, 60, 95]), "{wire:?}");
    }

    #[test]
    fn output_view_tracks_enabled_mapping_cards_by_physical_surface() {
        use crate::input::TouchpadFrame;
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        let mut library = instrument.mapping_library().clone();
        let bank = library.banks.iter_mut().find(|bank| bank.id == 4).unwrap();
        bank.cards.push(MappingCard { name: "Inverted".into(), source: MappingSource::TouchpadX,
            target: MappingTarget::Midi(OutputDestination::Cc(47)), inverted: true,
            slot: Some(6), ..Default::default() });
        bank.cards.push(MappingCard { name: "Disabled".into(), source: MappingSource::PmpY,
            target: MappingTarget::Gate, enabled: false, slot: Some(7), ..Default::default() });
        bank.cards.push(MappingCard { name: "Gate".into(), source: MappingSource::TouchpadY,
            target: MappingTarget::Gate, slot: Some(8), ..Default::default() });
        instrument.configure_mapping_library(library).unwrap();
        instrument.select_mapping_bank(0, 4).unwrap();
        let initial = instrument.view_model().surface_outputs;
        assert_eq!(initial[0].len(), 5);
        assert_eq!(initial[1].len(), 3);
        assert!(initial.iter().flatten().all(|output| output.value.is_none()));
        instrument.process_touchpad(TouchpadFrame { position: Some((0.7, 0.25)),
            contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::ZERO }).unwrap();
        instrument.process_pfp_midi(&[0x90, 36, 100], Duration::from_millis(1));
        instrument.process_pfp_midi(&[0xB0, 40, 35], Duration::from_millis(2));
        instrument.process_pfp_midi(&[0xB0, 41, 90], Duration::from_millis(3));
        let outputs = instrument.view_model().surface_outputs;
        let value = |column: usize, label: &str| outputs[column].iter()
            .find(|output| output.label == label).unwrap().value;
        assert_eq!(value(0, "Y > CC11"), Some(95));
        assert_eq!(value(0, "Y > Velocity"), Some(95));
        assert_eq!(value(0, "X > CC1"), Some(89));
        assert_eq!(value(0, "Inverted > CC47"), Some(38));
        assert_eq!(value(0, "Gate > Arp gate"), Some(95));
        assert_eq!(value(1, "Y > CC11"), Some(90));
        assert_eq!(value(1, "X > CC1"), Some(35));
        instrument.process_touchpad(TouchpadFrame { position: None, contacts: Vec::new(),
            contact_ids: Vec::new(), at: Duration::from_millis(4) }).unwrap();
        assert_eq!(instrument.view_model().surface_outputs[0][0].value, Some(95));
        instrument.set_pfp_vibrato(false);
        let outputs = instrument.view_model().surface_outputs;
        assert_eq!(outputs[0].iter().find(|output| output.label == "X > CC1").unwrap().value, None);
        assert_eq!(outputs[0].iter().find(|output| output.label == "Y > CC11").unwrap().value, Some(95));
        instrument.midi_panic();
        assert!(instrument.view_model().surface_outputs.iter().flatten().all(|output| output.value.is_none()));
        instrument.select_mapping_bank(0, 3).unwrap();
        assert!(instrument.view_model().surface_outputs.iter().flatten().all(|output| output.value.is_none()));
    }

    #[test]
    fn output_view_uses_legacy_card_banks_only_when_present() {
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        use crate::view_model::{BowModeView, ControlSource};
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_bow_mode(BowModeView::Pad);
        assert!(instrument.view_model().surface_outputs.iter().all(Vec::is_empty));
        instrument.configure_mapping_cards(BowModeView::Pad, ControlSource::Pmp, Some(vec![
            MappingCard { name: String::new(), source: MappingSource::X,
                target: MappingTarget::Midi(OutputDestination::Cc(20)), ..Default::default() },
        ])).unwrap();
        instrument.process_pfp_midi(&[0x90, 36, 100], Duration::ZERO);
        instrument.process_pfp_midi(&[0xB0, 40, 100], Duration::from_millis(1));
        instrument.process_pfp_midi(&[0xB0, 41, 64], Duration::from_millis(2));
        let outputs = instrument.view_model().surface_outputs;
        assert!(outputs[0].is_empty());
        assert!(outputs[1].iter().any(|output| output.label == "X > CC20" && output.value == Some(100)), "{outputs:?}");
    }

    #[test]
    fn solo_source_swap_routes_cards_and_secondary_keyboard_without_rewriting_banks() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_secondary_device("remote".into());
        let mut library = instrument.mapping_library().clone();
        let bank = library.banks.iter_mut().find(|bank| bank.id == 3).unwrap();
        bank.cards = [
            (MappingSource::TouchpadX, MappingTarget::Midi(OutputDestination::Cc(20))),
            (MappingSource::PmpY, MappingTarget::Midi(OutputDestination::Cc(21))),
            (MappingSource::TouchpadY, MappingTarget::Velocity),
            (MappingSource::TouchpadY, MappingTarget::Gate),
        ].into_iter().map(|(source, target)| MappingCard {
            name: String::new(), source, target, ..Default::default()
        }).collect();
        instrument.configure_mapping_library(library).unwrap();
        instrument.select_mapping_bank(0, 3).unwrap();
        let saved_banks = instrument.mapping_library().clone();
        instrument.set_surface_sources_swapped(true);
        assert!(instrument.view_model().surface_sources_swapped);
        instrument.process_key_event("remote", 0x5A, Down);
        instrument.process_pfp_midi(&[0x90, 36, 100], Duration::ZERO);
        instrument.process_pfp_midi(&[0xB0, 40, 100], Duration::from_millis(1));
        instrument.process_pfp_midi(&[0xB0, 41, 64], Duration::from_millis(2));
        assert!(messages.lock().unwrap().contains(&vec![0x90, 60, 64]));
        assert_eq!(instrument.numpad_axis(ControlSource::Touchpad, true, false), Some(100));
        instrument.process_touchpad(TouchpadFrame { position: Some((0.2, 0.25)),
            contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::from_millis(3) }).unwrap();
        for _ in 0..50 {
            instrument.midi_port.flush_expression();
            let wire = messages.lock().unwrap();
            if wire.contains(&vec![0xB0, 20, 100]) && wire.contains(&vec![0xB0, 21, 95]) { break; }
            drop(wire);
            std::thread::sleep(Duration::from_millis(5));
        }
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&vec![0xB0, 20, 100]), "{wire:?}");
        assert!(wire.contains(&vec![0xB0, 21, 95]), "{wire:?}");
        let outputs = instrument.view_model().surface_outputs;
        assert!(outputs[0].iter().any(|output| output.label == "Y > CC21" && output.value == Some(95)));
        assert!(outputs[1].iter().any(|output| output.label == "X > CC20" && output.value == Some(100)));
        assert!(outputs[1].iter().any(|output| output.label == "Y > Arp gate" && output.value == Some(64)));
        instrument.set_surface_sources_swapped(false);
        assert!(instrument.notes_on.is_empty());
        assert!(instrument.view_model().surface_outputs.iter().flatten().all(|output| output.value.is_none()));
        instrument.process_pfp_midi(&[0xB0, 41, 90], Duration::from_millis(4));
        assert!(instrument.notes_on.is_empty(), "old contacts remain blocked after swapping");
        instrument.process_key_event("remote", 0x5A, Up);
        assert_eq!(instrument.mapping_library(), &saved_banks);
    }

    #[test]
    fn output_view_routes_multiplayer_touchpad_aliases_to_pmp_column() {
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_surface_sources_swapped(true);
        let mut library = instrument.mapping_library().clone();
        library.banks[0].cards.push(MappingCard { name: String::new(), source: MappingSource::PmpX,
            target: MappingTarget::Midi(OutputDestination::Cc(20)), slot: Some(0), ..Default::default() });
        instrument.configure_mapping_library(library).unwrap();
        instrument.activate_mapping_library().unwrap();
        instrument.set_multiplayer_enabled(true).unwrap();
        assert!(instrument.surface_sources_swapped());
        assert!(!instrument.view_model().surface_sources_swapped);
        instrument.select_mapping_bank(2, 3).unwrap();
        instrument.configure_pfp(crate::pfp::PfpConfig { fingers_cc: Some(50), ..Default::default() }).unwrap();
        instrument.process_pfp_midi(&[0xB0, 50, 1], Duration::ZERO);
        instrument.process_pfp_midi(&[0xB0, 40, 100], Duration::from_millis(1));
        instrument.process_pfp_midi(&[0xB0, 41, 64], Duration::from_millis(2));
        let outputs = instrument.view_model().surface_outputs;
        assert!(outputs[0].is_empty());
        assert!(outputs[1].iter().any(|output| output.label == "KB1 X > CC20" && output.value == Some(100)), "{outputs:?}");
        assert!(outputs[1].iter().any(|output| output.label == "KB2 X > CC1" && output.value == Some(100)), "{outputs:?}");
        instrument.set_multiplayer_enabled(false).unwrap();
        assert!(instrument.view_model().surface_sources_swapped);
    }

    #[test]
    fn bank_x_output_can_be_disabled_and_reenabled() {
        use crate::input::TouchpadFrame;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.select_mapping_bank(0, 3).unwrap();
        instrument.process_touchpad(TouchpadFrame { position: Some((0.7, 0.5)),
            contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::ZERO }).unwrap();
        for _ in 0..50 {
            instrument.midi_port.flush_expression();
            if messages.lock().unwrap().contains(&vec![0xB0, 1, 89]) { break; }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(messages.lock().unwrap().contains(&vec![0xB0, 1, 89]));
        instrument.set_pfp_vibrato(false);
        assert!(messages.lock().unwrap().contains(&vec![0xB0, 1, 0]));
        messages.lock().unwrap().clear();
        instrument.set_pfp_vibrato(true);
        for _ in 0..50 {
            instrument.midi_port.flush_expression();
            if messages.lock().unwrap().contains(&vec![0xB0, 1, 89]) { break; }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(messages.lock().unwrap().contains(&vec![0xB0, 1, 89]));
    }

    #[test]
    fn bow_bank_uses_pad_notes_with_onset_velocity_and_swipe_pressure() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("keyboard".into());
        instrument.select_mapping_bank(0, 5).unwrap();
        assert_eq!(instrument.bow_mode, crate::view_model::BowModeView::Pad);
        instrument.process_key_event("keyboard", 0x5A, KeyPressState::Down);
        let frame = |x, at| TouchpadFrame { position: Some((x, 0.25)),
            contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::from_millis(at) };
        instrument.process_touchpad(frame(0.1, 0)).unwrap();
        assert!(messages.lock().unwrap().contains(&vec![0x90, 60, 95]));
        assert_eq!(instrument.pressure, 0);
        instrument.process_touchpad(frame(0.9, 10)).unwrap();
        assert!(instrument.pressure > 0);
        instrument.tick_pfp(Duration::from_millis(300));
        assert_eq!(instrument.pressure, 0);
    }

    #[test]
    fn mapping_cards_sample_velocity_and_release_defaults_without_retriggering() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::midi::MultitouchRelease;
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("keyboard".into());
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.configure_mapping_cards(BowModeView::Pad, ControlSource::Touchpad, Some(vec![
            MappingCard { source: MappingSource::X, target: MappingTarget::Velocity, inverted: true,
                ..MappingCard::default() },
            MappingCard { source: MappingSource::Y, target: MappingTarget::Midi(OutputDestination::Cc(20)),
                release: MultitouchRelease { send_default: true, default_value: 23 }, ..MappingCard::default() },
        ])).unwrap();
        let frame = |position, ms| TouchpadFrame { position, contacts: Vec::new(), contact_ids: Vec::new(),
            at: Duration::from_millis(ms) };
        messages.lock().unwrap().clear();
        instrument.process_key_event("keyboard", 0x5A, Down);
        instrument.process_touchpad(frame(Some((0.25, 0.3)), 10)).unwrap();
        assert!(messages.lock().unwrap().iter().any(|(_, message)| message == &[0x90, 60, 95]),
            "{:?}", messages.lock().unwrap());
        messages.lock().unwrap().clear();
        instrument.process_touchpad(frame(Some((0.75, 0.6)), 20)).unwrap();
        assert!(!messages.lock().unwrap().iter().any(|(_, message)| message[0] & 0xF0 == 0x90));
        instrument.process_touchpad(frame(None, 30)).unwrap();
        assert!(messages.lock().unwrap().iter().any(|(_, message)| message == &[0xB0, 20, 23]));
        assert!(messages.lock().unwrap().iter().any(|(_, message)| message == &[0x90, 60, 0]));
        instrument.process_key_event("keyboard", 0x5A, Up);
        instrument.midi_panic();
        messages.lock().unwrap().clear();
        instrument.tick_pfp(Duration::from_secs(1));
        assert!(!messages.lock().unwrap().iter().any(|(_, message)| message == &[0xB0, 20, 23]));
    }

    #[test]
    fn one_touchpad_axis_drives_multiple_ccs_bend_and_arp_gate() {
        use crate::input::TouchpadFrame;
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        use crate::view_model::BowModeView;
        struct FanoutRecorder(Arc<Mutex<Vec<Vec<u8>>>>);
        impl MidiPort for FanoutRecorder {
            fn note_on(&mut self, _: u8, _: u8) {}
            fn note_off(&mut self, _: u8) {}
            fn set_pressure(&mut self, _: u8) {}
            fn set_modulation(&mut self, _: u8) {}
            fn set_expression(&mut self, _: u8) {}
            fn set_pitch_bend(&mut self, value: i16) {
                let bend = (i32::from(value) + 8192).clamp(0, 16383) as u16;
                self.0.lock().unwrap().push(vec![0xE0, (bend & 0x7F) as u8, (bend >> 7) as u8]);
            }
            fn set_pitch_no_bend(&mut self) {}
            fn send_message(&mut self, a: u8, b: u8, c: u8) {
                self.0.lock().unwrap().push(vec![a, b, c]);
            }
            fn get_interfaces(&self) -> Vec<String> { Vec::new() }
            fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
            fn get_current_device_name(&self) -> Option<String> { None }
            fn set_output_device(&mut self, _: usize) -> bool { true }
        }
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = FanoutRecorder(messages.clone());
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_bow_mode(BowModeView::Pad);
        let targets = [
            MappingTarget::Midi(OutputDestination::Cc(10)),
            MappingTarget::Midi(OutputDestination::Cc(47)),
            MappingTarget::Midi(OutputDestination::PitchBend),
            MappingTarget::Gate,
        ];
        instrument.configure_mapping_cards(BowModeView::Pad, ControlSource::Touchpad, Some(
            targets.into_iter().map(|target| MappingCard {
                source: MappingSource::X, target, ..Default::default()
            }).collect()
        )).unwrap();
        instrument.set_arpeggiator_enabled(true).unwrap();
        instrument.midi_port.set_expression_rate(100).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_touchpad(TouchpadFrame { position: Some((1.0, 0.5)), contacts: Vec::new(),
            contact_ids: Vec::new(), at: Duration::from_millis(10) }).unwrap();
        let expected = [vec![0xB0, 10, 127], vec![0xB0, 47, 127], vec![0xE0, 127, 127]];
        for _ in 0..100 {
            instrument.midi_port.flush_expression();
            if expected.iter().all(|message| messages.lock().unwrap().contains(message)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let wire = messages.lock().unwrap().clone();
        for message in expected {
            assert!(wire.contains(&message), "missing {message:?} in {wire:?}");
        }
        assert_eq!(instrument.arp_gate_values[0], Some(100));
    }

    #[test]
    fn mapping_cards_drive_independent_gates_and_preserve_player_routing() {
        use crate::input::TouchpadFrame;
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.set_arpeggiator_gate_source(0, crate::arpeggiator::GateSource::YInverted).unwrap();
        instrument.set_arpeggiator_gate_source(1, crate::arpeggiator::GateSource::X).unwrap();
        for (source, input, inverted) in [
            (ControlSource::Touchpad, MappingSource::X, false),
            (ControlSource::Pmp, MappingSource::Y, true),
        ] {
            instrument.configure_mapping_cards(BowModeView::Pad, source, Some(vec![
                MappingCard { source: input, target: MappingTarget::Gate, inverted, ..Default::default() },
                MappingCard { source: input, target: MappingTarget::Midi(OutputDestination::Cc(20)),
                    release: crate::midi::MultitouchRelease { send_default: true, default_value: 13 },
                    ..Default::default() },
            ])).unwrap();
        }
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.configure_pfp(crate::pfp::PfpConfig { fingers_cc: Some(50), ..Default::default() }).unwrap();
        instrument.set_arpeggiator_enabled(true).unwrap();
        instrument.process_touchpad(TouchpadFrame { position: Some((1.0, 0.5)), contacts: Vec::new(),
            contact_ids: Vec::new(), at: Duration::from_millis(10) }).unwrap();
        for message in [[0xB0, 50, 1], [0xB0, 40, 0], [0xB0, 41, 127]] {
            instrument.process_pfp_midi(&message, Duration::from_millis(20));
        }
        assert_eq!(instrument.arp_gate_values, [Some(100), Some(1)]);
        messages.lock().unwrap().clear();
        instrument.process_touchpad(TouchpadFrame { position: None, contacts: Vec::new(), contact_ids: Vec::new(),
            at: Duration::from_millis(30) }).unwrap();
        instrument.process_pfp_midi(&[0xB0, 50, 0], Duration::from_millis(30));
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&(Some(ControlSource::Touchpad), vec![0xB0, 20, 13])), "{wire:?}");
        assert!(wire.contains(&(Some(ControlSource::Pmp), vec![0xB1, 20, 13])), "{wire:?}");
    }

    #[test]
    fn mapping_cards_preserve_geometry_on_focus_suspension_but_reset_on_panic() {
        use crate::input::TouchpadFrame;
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.configure_touchpad(crate::pfp::TouchpadSettings {
            multitouch_guard_ms: 0, ..Default::default()
        }).unwrap();
        instrument.configure_mapping_cards(BowModeView::Pad, ControlSource::Touchpad, Some(vec![
            MappingCard { source: MappingSource::Distance,
                target: MappingTarget::Midi(OutputDestination::Cc(20)),
                release: crate::midi::MultitouchRelease { send_default: true, default_value: 99 },
                ..Default::default() },
        ])).unwrap();
        instrument.process_touchpad(TouchpadFrame { position: Some((0.0, 0.5)),
            contacts: vec![(0.0, 0.5), (0.5, 0.5)], contact_ids: vec![1, 2],
            at: Duration::from_millis(10) }).unwrap();
        messages.lock().unwrap().clear();
        instrument.suspend_touchpad_touch();
        instrument.tick_pfp(Duration::from_secs(1));
        let wire = messages.lock().unwrap().clone();
        assert!(wire.iter().any(|(_, message)| message == &[0xB0, 20, 64]), "{wire:?}");
        assert!(!wire.iter().any(|(_, message)| message == &[0xB0, 20, 0] || message == &[0xB0, 20, 99]), "{wire:?}");
        messages.lock().unwrap().clear();
        instrument.midi_panic();
        assert!(messages.lock().unwrap().iter().any(|(_, message)| message == &[0xB0, 20, 99]));
    }

    #[test]
    fn area_default_survives_mode_change_without_zero() {
        use crate::input::TouchpadFrame;
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.configure_touchpad(crate::pfp::TouchpadSettings {
            multitouch_guard_ms: 0, ..Default::default()
        }).unwrap();
        instrument.configure_mapping_cards(BowModeView::Pad, ControlSource::Touchpad, Some(vec![
            MappingCard { source: MappingSource::Area, target: MappingTarget::Midi(OutputDestination::Cc(20)),
                release: crate::midi::MultitouchRelease { send_default: true, default_value: 127 },
                ..Default::default() },
        ])).unwrap();
        instrument.process_touchpad(TouchpadFrame { position: Some((0.0, 0.0)),
            contacts: vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], contact_ids: vec![1, 2, 3],
            at: Duration::from_millis(10) }).unwrap();
        instrument.tick_pfp(Duration::from_secs(1));
        for _ in 0..50 {
            instrument.midi_port.flush_expression();
            if messages.lock().unwrap().iter().any(|(_, message)| message == &[0xB0, 20, 64]) { break; }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(messages.lock().unwrap().iter().any(|(_, message)| message == &[0xB0, 20, 64]));
        messages.lock().unwrap().clear();
        instrument.set_bow_mode(BowModeView::Guitar);
        let values: Vec<_> = messages.lock().unwrap().iter().filter_map(|(_, message)|
            (message.len() == 3 && message[0] == 0xB0 && message[1] == 20).then(|| message[2])).collect();
        assert!(!values.is_empty() && values.iter().all(|value| *value == 127), "{values:?}");
    }

    #[test]
    fn bank_change_sends_area_default_without_zero() {
        use crate::input::TouchpadFrame;
        use crate::surface_mapping::{MappingCard, MappingSource, MappingTarget};
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        let mut library = instrument.mapping_library().clone();
        library.banks.iter_mut().find(|bank| bank.id == 3).unwrap().cards.push(MappingCard {
            source: MappingSource::TouchpadArea, target: MappingTarget::Midi(OutputDestination::Cc(20)),
            release: crate::midi::MultitouchRelease { send_default: true, default_value: 127 },
            ..Default::default()
        });
        instrument.configure_mapping_library(library).unwrap();
        instrument.select_mapping_bank(0, 3).unwrap();
        instrument.configure_touchpad(crate::pfp::TouchpadSettings {
            multitouch_guard_ms: 0, ..Default::default()
        }).unwrap();
        instrument.process_touchpad(TouchpadFrame { position: Some((0.0, 0.0)),
            contacts: vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], contact_ids: vec![1, 2, 3],
            at: Duration::from_millis(10) }).unwrap();
        instrument.tick_pfp(Duration::from_secs(1));
        for _ in 0..50 {
            instrument.midi_port.flush_expression();
            if messages.lock().unwrap().iter().any(|(_, message)| message == &[0xB0, 20, 64]) { break; }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(messages.lock().unwrap().iter().any(|(_, message)| message == &[0xB0, 20, 64]));
        messages.lock().unwrap().clear();
        instrument.select_mapping_bank(0, 2).unwrap();
        let values: Vec<_> = messages.lock().unwrap().iter().filter_map(|(_, message)|
            (message.len() == 3 && message[0] == 0xB0 && message[1] == 20).then(|| message[2])).collect();
        assert!(!values.is_empty() && values.iter().all(|value| *value == 127), "{values:?}");
    }

    #[test]
    fn clearing_mapping_uses_default_only_without_another_live_owner() {
        use crate::midi::SurfaceControl;
        let port = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(port.clone()));
        let control = |source, value, reset_default| SurfaceControl {
            destination: OutputDestination::Cc(20), value, active: true, source, reset_default,
        };
        guard.set_control_touch(Some(Duration::ZERO));
        guard.set_surface_controls(&[control(ControlSource::Touchpad, 50, Some(127))]);
        guard.set_control_source(ControlSource::Pmp);
        guard.set_control_touch(Some(Duration::from_secs(1)));
        guard.set_surface_controls(&[control(ControlSource::Pmp, 80, Some(42))]);
        port.1.lock().unwrap().clear();
        guard.clear_surface_controls();
        assert_eq!(*port.1.lock().unwrap(), [vec![0xB0, 20, 50]]);
        guard.set_control_source(ControlSource::Touchpad);
        port.1.lock().unwrap().clear();
        guard.clear_surface_controls();
        assert_eq!(*port.1.lock().unwrap(), [vec![0xB0, 20, 127]]);

        guard.set_control_touch(Some(Duration::ZERO));
        guard.set_surface_controls(&[control(ControlSource::Touchpad, 50, None)]);
        port.1.lock().unwrap().clear();
        guard.clear_surface_controls();
        assert_eq!(*port.1.lock().unwrap(), [vec![0xB0, 20, 0]]);

    }

    #[test]
    fn mapping_cards_send_bend_and_pressure_and_cancel_pending_on_keyboard_reset() {
        use crate::midi::SurfaceControl;
        let port = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(port.clone()));
        guard.set_surface_mapping_enabled(true);
        guard.set_control_touch(Some(Duration::ZERO));
        let control = |value, active| SurfaceControl { destination: OutputDestination::PitchBend, value, active,
            source: ControlSource::Touchpad, reset_default: None };
        let now = guard.clock.elapsed();
        for (step, value, expected) in [(1, 0, [0xE0, 0, 0]), (2, 64, [0xE0, 0, 64]),
            (3, 127, [0xE0, 127, 127])]
        {
            guard.set_surface_controls(&[control(value, true)]);
            guard.flush_at(now + Duration::from_secs(step));
            assert_eq!(port.1.lock().unwrap().last().unwrap(), &expected);
        }
        port.1.lock().unwrap().clear();
        guard.set_surface_controls(&[SurfaceControl {
            destination: OutputDestination::ChannelPressure, value: 95, active: true, source: ControlSource::Touchpad, reset_default: None,
        }]);
        guard.flush_at(now + Duration::from_secs(4));
        assert!(port.1.lock().unwrap().contains(&vec![0xE0, 0, 64]), "removed bend is centered");
        assert_eq!(port.1.lock().unwrap().last().unwrap(), &[0xD0, 95]);
        guard.set_surface_controls(&[control(100, true)]);
        guard.restore_keyboard_controls();
        port.1.lock().unwrap().clear();
        guard.flush_at(now + Duration::from_secs(5));
        assert!(port.1.lock().unwrap().is_empty(), "reset must discard queued custom bend");
    }

    #[test]
    fn resetting_multitouch_discards_pending_values() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut guard = OutputGuard::new(Box::new(port));
        guard.set_output_mapping(OutputMapping { multitouch_distance: OutputDestination::Cc(20),
            ..OutputMapping::default() }).unwrap();
        let now = guard.clock.elapsed();
        guard.set_control_touch(Some(now));
        guard.last_sent = Some(now);
        guard.set_multitouch_distance(99);
        guard.reset_multitouch_distance();
        guard.flush_at(now + Duration::from_secs(1));
        assert!(!messages.lock().unwrap().iter().any(|(_, message)| message == &[0xB0, 20, 99]));
    }

    #[test]
    fn numpad_routes_use_independent_destinations_channels_and_release_old_routes() {
            use crate::keyboard::KeyPressState::{Down, Up};
            use crate::midi::NumpadRoute;
            use crate::numpad::{NumpadBinding, NumpadConfig};
            let messages = Arc::new(Mutex::new(Vec::new()));
            let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
                reject_channel: None, messages: messages.clone() };
            let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
            instrument.set_primary_device("first".into());
            instrument.set_secondary_device("second".into());
            let mut configs = [NumpadConfig::default(); 2];
            configs[0].keys[1] = NumpadBinding::Note { note: 60, velocity: 100, toggle: false };
            configs[1].keys[1] = NumpadBinding::Note { note: 60, velocity: 110, toggle: false };
            instrument.set_numpad_configs(configs).unwrap();
            instrument.set_numpad_route(0, NumpadRoute { channel: Some(5), destination: Some("dedicated".into()) }).unwrap();
            instrument.set_numpad_route(1, NumpadRoute { channel: Some(7), destination: None }).unwrap();
            messages.lock().unwrap().clear();
            instrument.process_key_event("first", 0x5A, Down);
            instrument.process_key_event("first", 0x61, Down);
            instrument.process_key_event("second", 0x61, Down);
            let wire = messages.lock().unwrap().clone();
            assert!(wire.contains(&(None, vec![0x90, 60, 127])), "{wire:?}");
            assert!(wire.contains(&(Some(ControlSource::Touchpad), vec![0x94, 60, 100])), "{wire:?}");
            assert!(wire.contains(&(None, vec![0x96, 60, 110])), "{wire:?}");
            messages.lock().unwrap().clear();
            instrument.set_numpad_route(0, NumpadRoute { channel: Some(6), destination: None }).unwrap();
            let wire = messages.lock().unwrap().clone();
            assert!(wire.contains(&(Some(ControlSource::Touchpad), vec![0x94, 60, 0])), "{wire:?}");
            instrument.process_key_event("first", 0x61, Down);
            instrument.process_key_event("first", 0x61, Up);
            instrument.process_key_event("first", 0x61, Down);
            assert!(messages.lock().unwrap().contains(&(None, vec![0x95, 60, 100])));
            instrument.process_key_event("first", 0x61, Up);
            instrument.process_key_event("first", 0x5A, Up);
            instrument.process_key_event("second", 0x61, Up);
            let previous = instrument.numpad_routes();
            assert!(instrument.set_numpad_route(1, NumpadRoute {
                channel: Some(8), destination: Some("missing".into()),
            }).is_err());
            assert_eq!(instrument.numpad_routes(), previous);
    }

    #[test]
    fn bank_and_program_keys_send_correct_messages_on_the_keypad_route() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::midi::NumpadRoute;
        use crate::numpad::{MidiSelection, NumpadBinding};
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        let mut deck = instrument.numpad_deck().clone();
        deck.cards[0].config.keys[1] = NumpadBinding::Program { selection: MidiSelection::Set(127) };
        deck.cards[0].config.keys[2] = NumpadBinding::Program { selection: MidiSelection::Next };
        deck.cards[0].config.keys[3] = NumpadBinding::Bank { selection: MidiSelection::Previous };
        deck.cards[0].config.keys[4] = NumpadBinding::Bank { selection: MidiSelection::Next };
        deck.cards[0].config.keys[5] = NumpadBinding::Cc { controller: 0, on: 4, off: 0, toggle: false };
        deck.fixed[0].keys[11] = NumpadBinding::Program { selection: MidiSelection::Previous };
        instrument.set_numpad_deck(deck).unwrap();
        instrument.set_numpad_route(0, NumpadRoute { channel: Some(5), destination: Some("dedicated".into()) }).unwrap();
        messages.lock().unwrap().clear();
        for code in [0x61, 0x62, 0x63, 0x64, 0x65, 0x64, 0x6F] {
            instrument.process_key_event("first", code, Down);
            instrument.process_key_event("first", code, Down);
            instrument.process_key_event("first", code, Up);
            assert_eq!(instrument.view_model().numpad_programs,
                [if matches!(code, 0x61 | 0x6F) { 127 } else { 0 }, 0]);
        }
        let actual: Vec<_> = messages.lock().unwrap().iter().map(|(_, message)| message.clone()).collect();
        assert_eq!(actual, [
            vec![0xC4, 127], vec![0xC4, 0],
            vec![0xB4, 0, 127], vec![0xC4, 0],
            vec![0xB4, 0, 0], vec![0xC4, 0],
            vec![0xB4, 0, 4], vec![0xB4, 0, 5], vec![0xC4, 0],
            vec![0xC4, 127],
        ]);
        instrument.set_numpad_route(0, NumpadRoute { channel: Some(5), destination: None }).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x62, Down);
        instrument.process_key_event("first", 0x62, Up);
        assert_eq!(*messages.lock().unwrap(), [(None, vec![0xC4, 1])]);
    }

    #[test]
    fn midi_bank_prompt_uses_originating_keypad_route_and_current_program() {
        use crate::console::EditKey;
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::midi::NumpadRoute;
        use crate::numpad::{MidiSelection, NumpadBinding};
        for (multiplayer, player, device, channel, source, bank) in [
            (false, 0, "first", 5, ControlSource::Touchpad, 0),
            (false, 1, "second", 7, ControlSource::Pmp, 127),
            (true, 0, "first", 5, ControlSource::Touchpad, 0),
            (true, 1, "second", 7, ControlSource::Pmp, 127),
        ] {
            let messages = Arc::new(Mutex::new(Vec::new()));
            let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
                reject_channel: None, messages: messages.clone() };
            let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
            instrument.set_primary_device("first".into());
            instrument.set_secondary_device("second".into());
            if multiplayer { instrument.set_multiplayer_enabled(true).unwrap(); }
            let mut deck = instrument.numpad_deck().clone();
            deck.cards[player].config.keys[1] = NumpadBinding::Program { selection: MidiSelection::Set(42) };
            instrument.set_numpad_deck(deck).unwrap();
            instrument.set_numpad_route(player, NumpadRoute {
                channel: Some(channel), destination: Some("dedicated".into()),
            }).unwrap();
            instrument.process_key_event(device, 0x61, Down);
            instrument.process_key_event(device, 0x61, Up);
            let scale = instrument.scale_selection();
            messages.lock().unwrap().clear();
            instrument.process_key_event(device, 0x5D, Down);
            instrument.process_key_event(device, 0x53, Down);
            instrument.process_key_event(device, 0x53, Down);
            instrument.process_key_event(device, 0x53, Up);
            instrument.process_key_event(device, 0x5D, Up);
            assert_eq!(instrument.scale_selection(), scale);
            assert!(instrument.notes_on.is_empty());
            assert_eq!(instrument.console_view().edit.unwrap().0, format!("KB{} MIDI bank (0-127)", player + 1));
            messages.lock().unwrap().clear();
            for character in bank.to_string().chars() { instrument.console_edit_key(EditKey::Char(character)); }
            instrument.console_edit_key(EditKey::Enter);
            assert!(!instrument.console_active());
            let view = instrument.view_model();
            assert_eq!(view.numpad_banks[player], bank);
            assert_eq!(view.numpad_programs[player], 42);
            assert_eq!(*messages.lock().unwrap(), [
                (Some(source), vec![0xB0 | (channel - 1), 0, bank]),
                (Some(source), vec![0xC0 | (channel - 1), 42]),
            ]);
        }
    }

    #[test]
    fn releasing_a_sounding_b_with_selector_held_does_not_open_bank_prompt() {
        use crate::keyboard::KeyPressState::{Down, Up};
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.process_key_event("first", 0x42, Down);
        assert!(!instrument.notes_on.is_empty());
        instrument.process_key_event("first", 0xA3, Down);
        instrument.process_key_event("first", 0x42, Up);
        instrument.process_key_event("first", 0xA3, Up);
        assert!(!instrument.console_editing());
        assert!(instrument.notes_on.is_empty());
    }

    #[test]
    fn shared_keypad_note_remains_sounding_until_last_owner_releases() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig};
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        let mut configs = [NumpadConfig::default(); 2];
        configs[0].keys[1] = NumpadBinding::Note { note: 60, velocity: 100, toggle: false };
        instrument.set_numpad_configs(configs).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x5A, Down);
        instrument.process_key_event("first", 0x61, Down);
        instrument.process_key_event("first", 0x5A, Up);
        assert_eq!(*messages.lock().unwrap(), [vec![0x90, 60, 127]]);
        instrument.midi_panic();
        let wire = messages.lock().unwrap();
        assert_eq!(wire.iter().filter(|message| **message == vec![0x90, 60, 0]).count(), 1);
    }

    #[test]
    fn live_numpad_updates_keep_route_and_are_cancelled_before_release() {
            let messages = Arc::new(Mutex::new(Vec::new()));
            let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
                reject_channel: None, messages: messages.clone() };
            let mut guard = OutputGuard::new(Box::new(port));
            let start = guard.clock.elapsed();
            guard.last_sent = Some(start);
            guard.set_control_source(ControlSource::Pmp);
            guard.numpad_cc_live(crate::numpad::NUMPAD_KEYS as u8, 30, 50, 9, true);
            guard.numpad_cc_live(crate::numpad::NUMPAD_KEYS as u8, 30, 70, 9, true);
            guard.set_control_source(ControlSource::Touchpad);
            guard.flush_at(start + Duration::from_millis(40));
            assert_eq!(*messages.lock().unwrap(), [(Some(ControlSource::Pmp), vec![0xB8, 30, 70])]);
            guard.numpad_cc_live(crate::numpad::NUMPAD_KEYS as u8, 30, 90, 9, true);
            guard.cancel_numpad_cc_live(crate::numpad::NUMPAD_KEYS as u8);
            guard.flush_at(start + Duration::from_secs(2));
            assert_eq!(messages.lock().unwrap().len(), 1);
    }

    #[test]
    fn shared_cc_pad_events_and_pending_updates_remain_independent() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig};
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        let mut configs = [NumpadConfig::default(); 2];
        configs[0].keys[0] = NumpadBinding::Cc { controller: 30, on: 100, off: 10, toggle: false };
        configs[0].keys[1] = NumpadBinding::Cc { controller: 30, on: 110, off: 20, toggle: false };
        configs[0].cc_events[0].off = true;
        configs[0].cc_events[1].off = true;
        instrument.set_numpad_configs(configs).unwrap();
        messages.lock().unwrap().clear();
        for (code, state) in [(0x60, Down), (0x61, Down), (0x60, Up), (0x61, Up)] {
            instrument.process_key_event("first", code, state);
        }
        assert_eq!(*messages.lock().unwrap(), [
            (None, vec![0xB0, 30, 100]), (None, vec![0xB0, 30, 110]),
            (None, vec![0xB0, 30, 10]), (None, vec![0xB0, 30, 20]),
        ]);

        messages.lock().unwrap().clear();
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut guard = OutputGuard::new(Box::new(port));
        let start = guard.clock.elapsed();
        guard.last_sent = Some(start);
        guard.numpad_cc_live(0, 30, 40, 1, false);
        guard.numpad_cc_live(1, 30, 80, 1, false);
        guard.cancel_numpad_cc_live(0);
        guard.flush_at(start + Duration::from_secs(1));
        assert_eq!(*messages.lock().unwrap(), [(None, vec![0xB0, 30, 80])]);
    }

    impl MidiPort for RouteRecorder {
        fn separate_control_outputs(&self) -> bool { self.separated }
        fn numpad_output_choices(&self) -> Vec<String> { vec!["dedicated".into()] }
        fn configure_numpad_output(&mut self, _: usize, destination: Option<&str>) -> Result<(), String> {
            if destination == Some("missing") { Err("missing destination".into()) } else { Ok(()) }
        }
        fn send_numpad_message(&mut self, player: usize, dedicated: bool, message: [u8; 3]) {
            if dedicated {
                let source = if player == 0 { ControlSource::Touchpad } else { ControlSource::Pmp };
                self.messages.lock().unwrap().push((Some(source), message.to_vec()));
            } else {
                self.record(message.to_vec());
            }
        }
        fn numpad_program_change(&mut self, player: usize, dedicated: bool, channel: u8, program: u8) {
            if dedicated {
                let source = if player == 0 { ControlSource::Touchpad } else { ControlSource::Pmp };
                self.messages.lock().unwrap().push((Some(source), vec![0xC0 | (channel - 1), program]));
            } else {
                self.record(vec![0xC0 | (channel - 1), program]);
            }
        }
        fn set_control_source(&mut self, source: ControlSource) { self.source = source; }
        fn set_multiplayer_outputs(&mut self, enabled: bool) -> Result<(), String> {
            self.separated = enabled;
            Ok(())
        }
        fn set_output_channel(&mut self, channel: u8) -> Result<(), String> {
            if self.reject_channel == Some(channel) { return Err("channel unavailable".into()); }
            self.channel = channel;
            Ok(())
        }
        fn note_on(&mut self, note: u8, velocity: u8) {
            self.record(vec![0x90 | (self.channel - 1), note, velocity]);
        }
        fn note_off(&mut self, note: u8) { self.note_on(note, 0); }
        fn set_pressure(&mut self, value: u8) { self.record(vec![0xD0 | (self.channel - 1), value]); }
        fn set_modulation(&mut self, value: u8) { self.set_control_change(1, value); }
        fn set_expression(&mut self, value: u8) { self.set_control_change(11, value); }
        fn set_pitch_bend(&mut self, _: i16) {}
        fn set_pitch_no_bend(&mut self) {}
        fn send_message(&mut self, a: u8, b: u8, c: u8) { self.record(vec![a, b, c]); }
        fn set_control_change(&mut self, cc: u8, value: u8) {
            self.record(vec![0xB0 | (self.channel - 1), cc, value]);
        }
        fn get_interfaces(&self) -> Vec<String> { vec!["player1".into(), "player2".into()] }
        fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
        fn get_current_device_name(&self) -> Option<String> { self.get_device_name_for_source(self.source) }
        fn get_device_name_for_source(&self, source: ControlSource) -> Option<String> {
            Some(if self.separated && source == ControlSource::Pmp { "player2" }
                else if self.separated { "player1" } else { "shared" }.into())
        }
        fn set_output_device(&mut self, _: usize) -> bool { true }
    }

    #[test]
    fn multiplayer_play_mode_cycles_while_selector_remains_held() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::view_model::BowModeView;
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: Arc::new(Mutex::new(Vec::new())) };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_multiplayer_enabled(true).unwrap();
        for (device, player) in [("first", 0), ("second", 1)] {
            instrument.process_key_event(device, 0xA3, Down);
            for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar, BowModeView::PadHold, BowModeView::Off] {
                instrument.process_key_event(device, 0xDC, Down);
                instrument.process_key_event(device, 0xDC, Down);
                assert_eq!(instrument.player_mode(player), Some(mode));
                assert_eq!(instrument.player_mode(1 - player), Some(BowModeView::Off));
                instrument.process_key_event(device, 0xDC, Up);
            }
            instrument.process_key_event(device, 0xA3, Up);
            instrument.process_key_event(device, 0xDC, Down);
            instrument.process_key_event(device, 0xDC, Up);
            assert_eq!(instrument.player_mode(player), Some(BowModeView::Off));
        }
    }

    #[test]
    fn multiplayer_routes_notes_and_resets_to_separate_outputs() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::Instrument;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_multiplayer_enabled(true).unwrap();
        assert_eq!(instrument.view_model().player_outputs, Some([Some("player1".into()), Some("player2".into())]));
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x5A, Down);
        instrument.process_key_event("second", 0x5A, Down);
        assert!(messages.lock().unwrap().contains(&(Some(ControlSource::Touchpad), vec![0x90, 60, 127])));
        assert!(messages.lock().unwrap().contains(&(Some(ControlSource::Pmp), vec![0x91, 60, 127])));
        messages.lock().unwrap().clear();
        instrument.set_multiplayer_enabled(false).unwrap();
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&(Some(ControlSource::Touchpad), vec![0x90, 60, 0])));
        assert!(wire.contains(&(Some(ControlSource::Pmp), vec![0x91, 60, 0])));
        instrument.process_key_event("first", 0x5A, Up);
        instrument.process_key_event("second", 0x5A, Up);
        messages.lock().unwrap().clear();
        instrument.process_key_event("second", 0x5A, Down);
        assert!(messages.lock().unwrap().contains(&(None, vec![0x90, 60, 127])));
        assert_eq!(instrument.view_model().player_outputs, None);
    }

    #[test]
    fn delayed_controls_follow_their_original_output_not_the_current_source() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: true,
            reject_channel: None, messages: messages.clone() };
        let mut guard = OutputGuard::new(Box::new(port));
        guard.set_control_source(ControlSource::Pmp);
        guard.set_output_channel(2).unwrap();
        guard.set_control_touch(Some(Duration::from_secs(1)));
        guard.request_value(6, 70, Duration::from_secs(1));
        guard.request_value(6, 80, Duration::from_millis(1001));
        guard.set_control_source(ControlSource::Touchpad);
        guard.flush_at(Duration::from_millis(1100));
        assert!(messages.lock().unwrap().contains(&(Some(ControlSource::Pmp), vec![0xB1, 11, 80])));
        guard.note_on(60, 127);
        assert!(messages.lock().unwrap().contains(&(Some(ControlSource::Touchpad), vec![0x90, 60, 127])));
    }

    #[test]
    fn multiplayer_routes_touch_surfaces_and_numpad_cc_to_each_output() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::Down;
        use crate::numpad::{NumpadBinding, NumpadConfig};
        use crate::view_model::BowModeView;
        use crate::Instrument;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.set_player_mode(0, BowModeView::Pad).unwrap();
        instrument.set_player_mode(1, BowModeView::Pad).unwrap();
        instrument.configure_pfp(crate::pfp::PfpConfig { fingers_cc: Some(50), ..Default::default() }).unwrap();
        let mut configs = [NumpadConfig::default(); 2];
        for config in &mut configs {
            config.keys[1] = NumpadBinding::Cc { controller: 30, on: 100, off: 0, toggle: false };
        }
        instrument.set_numpad_configs(configs).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x5A, Down);
        instrument.process_key_event("second", 0x5A, Down);
        instrument.process_key_event("first", 0x61, Down);
        instrument.process_key_event("second", 0x61, Down);
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: Some((0.5, 0.5)), contacts: vec![(0.5, 0.5)], at: Duration::from_secs(1),
        }).unwrap();
        instrument.process_pfp_midi(&[0xB0, 50, 1], Duration::from_secs(1));
        instrument.process_pfp_midi(&[0xB0, 40, 0], Duration::from_millis(1001));
        instrument.process_pfp_midi(&[0xB0, 41, 64], Duration::from_millis(1002));
        let wire = messages.lock().unwrap().clone();
        for (source, channel) in [(ControlSource::Touchpad, 0), (ControlSource::Pmp, 1)] {
            assert!(wire.contains(&(Some(source), vec![0xB0 | channel, 30, 100])));
            assert!(wire.contains(&(Some(source), vec![0x90 | channel, 60, 64])));
        }
    }

    #[test]
    fn pad_and_pad_hold_send_the_same_pitch_to_each_players_own_route() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::view_model::BowModeView;

        for player in 0..2 {
            for mode in [BowModeView::Pad, BowModeView::PadHold] {
                let messages = Arc::new(Mutex::new(Vec::new()));
                let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
                    reject_channel: None, messages: messages.clone() };
                let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
                instrument.set_primary_device("first".into());
                instrument.set_secondary_device("second".into());
                instrument.set_multiplayer_enabled(true).unwrap();
                instrument.set_player_mode(player, mode).unwrap();
                instrument.configure_pfp(crate::pfp::PfpConfig { fingers_cc: Some(50), ..Default::default() }).unwrap();
                let (device, source) = if player == 0 { ("first", ControlSource::Touchpad) }
                    else { ("second", ControlSource::Pmp) };
                let status = 0x90 | player as u8;
                messages.lock().unwrap().clear();
                if player == 0 {
                    instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                        position: Some((0.5, 0.5)), contacts: vec![(0.5, 0.5)],
                        at: Duration::from_secs(1),
                    }).unwrap();
                } else {
                    instrument.process_pfp_midi(&[0xB0, 50, 1], Duration::from_secs(1));
                    instrument.process_pfp_midi(&[0xB0, 40, 64], Duration::from_millis(1001));
                    instrument.process_pfp_midi(&[0xB0, 41, 64], Duration::from_millis(1002));
                }
                instrument.process_key_event(device, 0x5A, Down);
                instrument.process_key_event(device, 0x5A, Up);
                let notes: Vec<_> = messages.lock().unwrap().iter().filter(|(_, message)| {
                    message.len() == 3 && message[0] & 0xF0 == 0x90
                }).cloned().collect();
                assert_eq!(notes, [
                    (Some(source), vec![status, 60, 64]),
                    (Some(source), vec![status, 60, 0]),
                ], "player {player}, {mode}");
            }
        }
    }

    #[test]
    fn pad_hold_keypad_axis_bindings_use_retained_surface_values() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig, ValueSource};
        use crate::view_model::BowModeView;

        for player in 0..2 {
            let messages = Arc::new(Mutex::new(Vec::new()));
            let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
                reject_channel: None, messages: messages.clone() };
            let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
            instrument.set_primary_device("first".into());
            instrument.set_secondary_device("second".into());
            instrument.set_multiplayer_enabled(true).unwrap();
            instrument.set_player_mode(player, BowModeView::PadHold).unwrap();
            instrument.configure_pfp(crate::pfp::PfpConfig { fingers_cc: Some(50), ..Default::default() }).unwrap();
            let mut configs = [NumpadConfig::default(); 2];
            configs[player].keys[1] = NumpadBinding::Note { note: 70, velocity: 127, toggle: false };
            configs[player].sources[1].on = ValueSource::Y;
            configs[player].keys[2] = NumpadBinding::Cc { controller: 30, on: 127, off: 0, toggle: false };
            configs[player].sources[2].on = ValueSource::X;
            instrument.set_numpad_configs(configs).unwrap();
            let (device, source) = if player == 0 { ("first", ControlSource::Touchpad) }
                else { ("second", ControlSource::Pmp) };
            messages.lock().unwrap().clear();
            instrument.process_key_event(device, 0x61, Down);
            instrument.process_key_event(device, 0x61, Up);
            assert!(messages.lock().unwrap().is_empty());
            if player == 0 {
                instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                    position: Some((0.25, 0.75)), contacts: vec![(0.25, 0.75)],
                    at: Duration::from_secs(1),
                }).unwrap();
                instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                    position: None, contacts: vec![], at: Duration::from_millis(1010),
                }).unwrap();
            } else {
                instrument.process_pfp_midi(&[0xB0, 50, 1], Duration::from_secs(1));
                instrument.process_pfp_midi(&[0xB0, 40, 32], Duration::from_millis(1001));
                instrument.process_pfp_midi(&[0xB0, 41, 32], Duration::from_millis(1002));
                instrument.process_pfp_midi(&[0xB0, 50, 0], Duration::from_millis(1010));
            }
            messages.lock().unwrap().clear();
            instrument.process_key_event(device, 0x61, Down);
            instrument.process_key_event(device, 0x61, Up);
            instrument.process_key_event(device, 0x62, Down);
            let wire = messages.lock().unwrap().clone();
            assert!(wire.contains(&(Some(source), vec![0x90 | player as u8, 70, 32])), "{wire:?}");
            assert!(wire.contains(&(Some(source), vec![0xB0 | player as u8, 30, 32])), "{wire:?}");
        }
    }

    #[test]
    fn multiplayer_pad_hold_keeps_each_players_controls_on_lift_and_resets_on_panic() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::Down;
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.set_player_mode(0, BowModeView::PadHold).unwrap();
        instrument.set_player_mode(1, BowModeView::PadHold).unwrap();
        instrument.configure_pfp(crate::pfp::PfpConfig { fingers_cc: Some(50), ..Default::default() }).unwrap();
        instrument.process_key_event("first", 0x5A, Down);
        instrument.process_key_event("second", 0x5A, Down);
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: Some((0.5, 0.5)), contacts: vec![(0.5, 0.5)], at: Duration::from_secs(1),
        }).unwrap();
        instrument.process_pfp_midi(&[0xB0, 50, 1], Duration::from_secs(1));
        instrument.process_pfp_midi(&[0xB0, 40, 50], Duration::from_millis(1001));
        instrument.process_pfp_midi(&[0xB0, 41, 90], Duration::from_millis(1002));
        messages.lock().unwrap().clear();
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: None, contacts: vec![], at: Duration::from_millis(1010),
        }).unwrap();
        instrument.process_pfp_midi(&[0xB0, 50, 0], Duration::from_millis(1011));
        let wire = messages.lock().unwrap().clone();
        for (source, channel) in [(ControlSource::Touchpad, 0), (ControlSource::Pmp, 1)] {
            assert!(!wire.contains(&(Some(source), vec![0x90 | channel, 60, 0])));
            assert!(!wire.iter().any(|(route, message)| *route == Some(source)
                && message.len() == 3 && message[0] == 0xB0 | channel
                && [1, 11].contains(&message[1]) && message[2] == 0));
        }
        messages.lock().unwrap().clear();
        instrument.midi_panic();
        let wire = messages.lock().unwrap();
        for (source, channel) in [(ControlSource::Touchpad, 0), (ControlSource::Pmp, 1)] {
            assert!(wire.iter().any(|(route, message)| *route == Some(source)
                && message == &[0xB0 | channel, 1, 0]));
        }
    }

    #[test]
    fn failed_multiplayer_transition_restores_shared_output() {
        use crate::keyboard::KeyPressState::Down;
        use crate::Instrument;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: Some(2), messages: messages.clone() };
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        assert!(instrument.set_multiplayer_enabled(true).unwrap_err().contains("channel unavailable"));
        assert!(!instrument.multiplayer_enabled());
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x5A, Down);
        assert!(messages.lock().unwrap().contains(&(None, vec![0x90, 60, 127])));
    }

    #[test]
    fn cycling_player_outputs_restores_each_players_controller_state() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::view_model::BowModeView;
        use crate::Instrument;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: false,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.set_player_mode(1, BowModeView::Pad).unwrap();
        instrument.configure_pfp(crate::pfp::PfpConfig { fingers_cc: Some(50), ..Default::default() }).unwrap();
        for keyboard in ["first", "second"] {
            messages.lock().unwrap().clear();
            instrument.process_key_event(keyboard, 0xA3, Down);
            instrument.process_key_event(keyboard, 0x21, Down);
            let wire = messages.lock().unwrap().clone();
            assert!(wire.contains(&(Some(ControlSource::Touchpad), vec![0xB0, 11, 127])));
            assert!(wire.contains(&(Some(ControlSource::Pmp), vec![0xB1, 11, 0])));
            instrument.process_key_event(keyboard, 0x21, Up);
            instrument.process_key_event(keyboard, 0xA3, Up);
        }
    }

    struct ChannelRecorder {
        channel: u8,
        messages: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    impl MidiPort for ChannelRecorder {
        fn set_multiplayer_outputs(&mut self, _: bool) -> Result<(), String> { Ok(()) }
        fn set_output_channel(&mut self, channel: u8) -> Result<(), String> {
            if !(1..=16).contains(&channel) { return Err("Invalid channel".into()); }
            self.channel = channel;
            Ok(())
        }
        fn note_on(&mut self, note: u8, velocity: u8) {
            self.messages.lock().unwrap().push(vec![0x90 | (self.channel - 1), note, velocity]);
        }
        fn note_off(&mut self, note: u8) { self.note_on(note, 0); }
        fn set_pressure(&mut self, value: u8) {
            self.messages.lock().unwrap().push(vec![0xD0 | (self.channel - 1), value]);
        }
        fn set_modulation(&mut self, value: u8) { self.set_control_change(1, value); }
        fn set_expression(&mut self, value: u8) { self.set_control_change(11, value); }
        fn set_pitch_bend(&mut self, value: i16) {
            let bend = (i32::from(value) + 8192).clamp(0, 16383) as u16;
            self.messages.lock().unwrap().push(vec![0xE0 | (self.channel - 1), (bend & 127) as u8, (bend >> 7) as u8]);
        }
        fn set_pitch_no_bend(&mut self) { self.set_pitch_bend(0); }
        fn send_message(&mut self, a: u8, b: u8, c: u8) {
            self.messages.lock().unwrap().push(vec![a, b, c]);
        }
        fn set_control_change(&mut self, cc: u8, value: u8) {
            self.messages.lock().unwrap().push(vec![0xB0 | (self.channel - 1), cc, value]);
        }
        fn get_interfaces(&self) -> Vec<String> { vec![] }
        fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
        fn get_current_device_name(&self) -> Option<String> { None }
        fn set_output_device(&mut self, _: usize) -> bool { true }
    }

    #[test]
    fn hold_release_flushes_pending_mapped_values_without_neutralizing_them() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut guard = OutputGuard::new(Box::new(port));
        guard.set_output_mapping(OutputMapping {
            expression: OutputDestination::PitchBend,
            modulation: OutputDestination::Cc(30),
            multitouch_distance: OutputDestination::ChannelPressure,
            multitouch_area: OutputDestination::Cc(31),
            ..Default::default()
        }).unwrap();
        messages.lock().unwrap().clear();
        guard.set_control_touch(Some(Duration::ZERO));
        guard.last_sent = Some(guard.clock.elapsed());
        guard.set_modulation(80);
        guard.set_expression(100);
        guard.set_multitouch_distance(70);
        guard.set_multitouch_area(60);
        assert!(messages.lock().unwrap().is_empty());
        guard.end_control_touch_hold();
        let held = messages.lock().unwrap().clone();
        assert_eq!(held.len(), 4);
        assert!(held.contains(&vec![0xB0, 30, 80]));
        assert!(held.contains(&vec![0xB0, 31, 60]));
        assert!(held.contains(&vec![0xD0, 70]));
        assert!(held.iter().any(|message| message[0] == 0xE0 && message != &[0xE0, 0, 64]));
        messages.lock().unwrap().clear();
        guard.set_control_touch(Some(Duration::from_secs(1)));
        assert!(messages.lock().unwrap().is_empty());
        guard.set_control_touch(None);
        assert!(messages.lock().unwrap().contains(&vec![0xE0, 0, 64]));
    }

    #[test]
    fn hold_release_does_not_send_a_pending_value_from_a_non_owner() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut guard = OutputGuard::new(Box::new(port));
        guard.last_sent = Some(guard.clock.elapsed());
        guard.set_control_touch(Some(Duration::ZERO));
        guard.set_modulation(40);
        guard.set_control_source(ControlSource::Pmp);
        guard.set_control_touch(Some(Duration::from_millis(1)));
        guard.set_modulation(100);
        guard.set_control_source(ControlSource::Touchpad);
        guard.end_control_touch_hold();
        assert!(messages.lock().unwrap().is_empty());
        guard.set_control_source(ControlSource::Pmp);
        guard.end_control_touch_hold();
        assert_eq!(*messages.lock().unwrap(), [vec![0xB0, 1, 100]]);
    }

    #[test]
    fn pad_hold_displays_the_values_actually_sent_after_touchpad_and_pmp_lift() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::Down;
        use crate::view_model::BowModeView;

        for source in ControlSource::ALL {
            let messages = Arc::new(Mutex::new(Vec::new()));
            let port = ChannelRecorder { channel: 1, messages: messages.clone() };
            let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
            instrument.set_primary_device("first".into());
            instrument.set_bow_mode(BowModeView::PadHold);
            instrument.process_key_event("first", 0x5A, Down);
            messages.lock().unwrap().clear();
            let (x, y) = if source == ControlSource::Touchpad {
                instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                    position: Some((0.25, 0.25)), contacts: vec![(0.25, 0.25)],
                    at: Duration::from_secs(1),
                }).unwrap();
                instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                    position: None, contacts: vec![], at: Duration::from_millis(1010),
                }).unwrap();
                instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                    position: None, contacts: vec![], at: Duration::from_millis(1020),
                }).unwrap();
                (32, 95)
            } else {
                instrument.process_pfp_midi(&[0x90, 36, 100], Duration::from_secs(1));
                instrument.process_pfp_midi(&[0xB0, 40, 37], Duration::from_millis(1001));
                instrument.process_pfp_midi(&[0xB0, 41, 90], Duration::from_millis(1002));
                instrument.process_pfp_midi(&[0x80, 36, 0], Duration::from_millis(1010));
                instrument.process_pfp_midi(&[0xB0, 41, 0], Duration::from_millis(1011));
                (37, 90)
            };
            let view = instrument.view_model();
            assert_eq!((view.output_source, view.modulation, view.pressure), (source, x, y));
            assert!(view.output_held);
            let wire = messages.lock().unwrap().clone();
            assert!(!wire.contains(&vec![0x90, 60, 0]), "{source:?}: {wire:?}");
            for (cc, value) in [(1, x), (11, y)] {
                assert_eq!(wire.iter().rev().find(|msg| msg.len() == 3 && msg[0] == 0xB0 && msg[1] == cc),
                    Some(&vec![0xB0, cc, value]), "{source:?}: {wire:?}");
            }
            instrument.midi_panic();
            let view = instrument.view_model();
            assert_eq!((view.modulation, view.pressure), (0, 0));
            assert!(!view.output_held);
        }
    }

    #[test]
    fn pad_hold_starts_with_full_expression_and_plays_before_touch() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        messages.lock().unwrap().clear();
        instrument.set_bow_mode(BowModeView::PadHold);
        assert_eq!(messages.lock().unwrap().iter().rev()
            .find(|message| message.len() == 3 && message[0] == 0xB0 && message[1] == 11),
            Some(&vec![0xB0, 11, 127]));
        assert_eq!(instrument.view_model().pressure, 127);
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x5A, Down);
        instrument.process_key_event("first", 0x5A, Up);
        assert_eq!(*messages.lock().unwrap(), [vec![0x90, 60, 127], vec![0x90, 60, 0]]);
    }

    #[test]
    fn unfocused_terminal_keeps_its_menu_but_routes_keys_to_the_instrument() {
        use crate::console::ConsoleKey;
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig};
        use crate::view_model::BowModeView;

        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        let mut configs = [NumpadConfig::default(); 2];
        configs[0].keys[1] = NumpadBinding::Note { note: 70, velocity: 100, toggle: false };
        instrument.set_numpad_configs(configs).unwrap();
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(6));
        instrument.console_input(ConsoleKey::Down);
        let menu = instrument.console_view();
        instrument.toggle_console();
        messages.lock().unwrap().clear();
        for key in [0x5A, 0x61] {
            instrument.process_key_event("first", key, Down);
            instrument.process_key_event("first", key, Up);
        }
        assert_eq!(*messages.lock().unwrap(), [
            vec![0x90, 60, 127], vec![0x90, 60, 0],
            vec![0x90, 70, 100], vec![0x90, 70, 0],
        ]);
        instrument.process_key_event("first", 0xA3, Down);
        instrument.process_key_event("first", 0xDC, Down);
        instrument.process_key_event("first", 0xDC, Up);
        instrument.process_key_event("first", 0xA3, Up);
        assert_eq!(instrument.bow_mode, BowModeView::Bow);
        instrument.toggle_console();
        assert_eq!(instrument.console_view().breadcrumb, menu.breadcrumb);
        assert_eq!(instrument.console_view().cursor, menu.cursor);
    }

    #[test]
    fn swapping_a_held_card_note_stops_it_and_requires_a_fresh_press() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::NumpadBinding;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        let mut deck = instrument.numpad_deck().clone();
        deck.cards[0].config.keys[1] = NumpadBinding::Note { note: 60, velocity: 100, toggle: false };
        instrument.set_numpad_deck(deck).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x61, Down);
        instrument.swap_numpad_card_keys(0, 1, 2).unwrap();
        instrument.process_key_event("first", 0x61, Up);
        assert_eq!(*messages.lock().unwrap(), [vec![0x90, 60, 100], vec![0x90, 60, 0]]);
        instrument.process_key_event("first", 0x62, Down);
        instrument.process_key_event("first", 0x62, Up);
        assert_eq!(&messages.lock().unwrap()[2..], [vec![0x90, 60, 100], vec![0x90, 60, 0]]);
    }

    #[test]
    fn distinct_channels_keep_pending_controls_and_keyboard_resets_isolated() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut guard = OutputGuard::new(Box::new(port));
        guard.set_control_source(ControlSource::Pmp);
        assert!(guard.set_output_channel(0).is_err());
        guard.set_output_channel(2).unwrap();
        guard.set_control_touch(Some(Duration::from_millis(1)));
        guard.request_value(6, 70, Duration::from_secs(1));
        guard.set_control_source(ControlSource::Touchpad);
        guard.set_control_touch(Some(Duration::from_millis(2)));
        guard.request_value(2, 80, Duration::from_secs(1));
        guard.note_on(60, 127);
        guard.flush_at(Duration::from_millis(1100));
        assert_eq!(*messages.lock().unwrap(), [
            vec![0xB1, 11, 70], vec![0x90, 60, 127], vec![0xB0, 11, 80],
        ]);
        guard.set_control_source(ControlSource::Pmp);
        assert!(guard.set_output_channel(3).is_err(), "An active source cannot change channel");
        guard.restore_keyboard_controls();
        assert!(guard.touches[ControlSource::Touchpad.index()].is_some());
        assert!(messages.lock().unwrap().contains(&vec![0xB1, 11, 127]));
        assert!(!messages.lock().unwrap().contains(&vec![0xB0, 11, 127]));
    }

    #[test]
    fn multiplayer_routes_touchpad_and_keyboard_notes_to_independent_channels() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState;
        use crate::view_model::BowModeView;
        use crate::Instrument;

        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.set_player_mode(0, BowModeView::Pad).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x5A, KeyPressState::Down);
        instrument.process_key_event("second", 0x5A, KeyPressState::Down);
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: Some((0.5, 0.5)), contacts: vec![(0.5, 0.5)], at: Duration::from_secs(1),
        }).unwrap();
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&vec![0x91, 60, 127]), "secondary Keyboard must use channel 2");
        assert!(wire.contains(&vec![0x90, 60, 64]), "primary Pad must use channel 1");
        messages.lock().unwrap().clear();
        instrument.process_key_event("second", 0x5A, KeyPressState::Up);
        assert_eq!(*messages.lock().unwrap(), [vec![0x91, 60, 0]]);
        messages.lock().unwrap().clear();
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: None, contacts: vec![], at: Duration::from_secs(2),
        }).unwrap();
        assert!(messages.lock().unwrap().contains(&vec![0x90, 60, 0]));
        assert!(!messages.lock().unwrap().contains(&vec![0x91, 60, 0]));
    }

    #[test]
    fn multiplayer_pmp_disconnect_does_not_stop_other_player() {
        use crate::keyboard::KeyPressState::Down;
        use crate::view_model::BowModeView;
        use crate::Instrument;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.set_player_mode(1, BowModeView::Pad).unwrap();
        instrument.configure_pfp(crate::pfp::PfpConfig { fingers_cc: Some(50), ..Default::default() }).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x5A, Down);
        instrument.process_key_event("second", 0x5A, Down);
        instrument.process_pfp_midi(&[0xB0, 50, 1], Duration::ZERO);
        instrument.process_pfp_midi(&[0xB0, 40, 0], Duration::from_millis(1));
        instrument.process_pfp_midi(&[0xB0, 41, 64], Duration::from_millis(2));
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&vec![0x90, 60, 127]));
        assert!(wire.contains(&vec![0x91, 60, 64]), "{wire:?}");
        messages.lock().unwrap().clear();
        instrument.reset_pfp_input();
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&vec![0x91, 60, 0]));
        assert!(!wire.iter().any(|message| message[0] == 0x90 && message[1] == 60));
    }

    #[test]
    fn numpad_notes_share_ownership_and_toggle_cc_resets_on_menu() {
        use crate::keyboard::KeyPressState;
        use crate::numpad::{NumpadBinding, NumpadConfig};
        use crate::Instrument;

        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        let mut configs = [NumpadConfig::default(); 2];
        configs[0].keys[1] = NumpadBinding::Note { note: 60, velocity: 100, toggle: false };
        configs[0].keys[2] = NumpadBinding::Cc { controller: 30, on: 100, off: 10, toggle: true };
        configs[0].cc_events[2].off = true;
        instrument.set_numpad_configs(configs).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x5A, KeyPressState::Down);
        instrument.process_key_event("first", 0x61, KeyPressState::Down);
        instrument.process_key_event("first", 0x61, KeyPressState::Down);
        instrument.process_key_event("first", 0x5A, KeyPressState::Up);
        assert_eq!(*messages.lock().unwrap(), [vec![0x90, 60, 127]]);
        instrument.process_key_event("first", 0x61, KeyPressState::Up);
        assert_eq!(*messages.lock().unwrap(), [vec![0x90, 60, 127], vec![0x90, 60, 0]]);
        instrument.process_key_event("first", 0x62, KeyPressState::Down);
        instrument.process_key_event("first", 0x62, KeyPressState::Down);
        instrument.toggle_console();
        let wire = messages.lock().unwrap().clone();
        assert_eq!(wire.iter().filter(|message| **message == vec![0xB0, 30, 100]).count(), 1);
        assert!(wire.contains(&vec![0xB0, 30, 10]));
        instrument.process_key_event("first", 0x62, KeyPressState::Up);
        instrument.toggle_console();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x62, KeyPressState::Down);
        assert_eq!(*messages.lock().unwrap(), [vec![0xB0, 30, 100]]);
    }

    #[test]
    fn cc_edges_control_momentary_messages_and_safety_resets() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{CcEvents, NumpadBinding, NumpadConfig};
        for (events, expected) in [
            (CcEvents { on: true, off: true }, vec![vec![0xB0, 30, 100], vec![0xB0, 30, 10]]),
            (CcEvents { on: true, off: false }, vec![vec![0xB0, 30, 100]]),
            (CcEvents { on: false, off: true }, vec![vec![0xB0, 30, 10]]),
            (CcEvents { on: false, off: false }, vec![]),
        ] {
            let messages = Arc::new(Mutex::new(Vec::new()));
            let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(ChannelRecorder {
                channel: 1, messages: messages.clone(),
            }))));
            instrument.set_primary_device("first".into());
            let mut configs = [NumpadConfig::default(); 2];
            configs[0].keys[1] = NumpadBinding::Cc { controller: 30, on: 100, off: 10, toggle: false };
            configs[0].cc_events[1] = events;
            instrument.set_numpad_configs(configs).unwrap();
            messages.lock().unwrap().clear();
            instrument.process_key_event("first", 0x61, Down);
            instrument.process_key_event("first", 0x61, Down);
            instrument.process_key_event("first", 0x61, Up);
            assert_eq!(*messages.lock().unwrap(), expected);
            messages.lock().unwrap().clear();
            instrument.process_key_event("first", 0x61, Down);
            instrument.reset_numpad();
            let expected = if events.on && events.off {
                vec![vec![0xB0, 30, 100], vec![0xB0, 30, 10]]
            } else if events.on { vec![vec![0xB0, 30, 100]] } else { vec![] };
            assert_eq!(*messages.lock().unwrap(), expected);
        }
    }

    #[test]
    fn release_only_cc_does_not_require_on_axis_or_emit_live_updates() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig, ValueSource};
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(ChannelRecorder {
            channel: 1, messages: messages.clone(),
        }))));
        instrument.set_primary_device("first".into());
        instrument.set_bow_mode(BowModeView::Pad);
        let mut configs = [NumpadConfig::default(); 2];
        configs[0].keys[1] = NumpadBinding::Cc { controller: 30, on: 100, off: 10, toggle: false };
        configs[0].sources[1].on = ValueSource::X;
        configs[0].cc_events[1].on = false;
        configs[0].cc_events[1].off = true;
        instrument.set_numpad_configs(configs).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x61, Down);
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(), position: Some((0.5, 0.5)), contacts: vec![],
            at: Duration::from_secs(1) }).unwrap();
        instrument.process_key_event("first", 0x61, Up);
        let cc: Vec<_> = messages.lock().unwrap().iter().filter(|m| m.len() == 3 && m[1] == 30).cloned().collect();
        assert_eq!(cc, [vec![0xB0, 30, 10]]);
    }

    #[test]
    fn cc_toggle_switches_suppress_selected_state_transition() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig};
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = crate::Instrument::new(Box::new(ChannelRecorder { channel: 1, messages: messages.clone() }));
        instrument.set_primary_device("first".into());
        let mut configs = [NumpadConfig::default(); 2];
        configs[0].keys[1] = NumpadBinding::Cc { controller: 30, on: 100, off: 10, toggle: true };
        configs[0].cc_events[1].off = false;
        instrument.set_numpad_configs(configs).unwrap();
        messages.lock().unwrap().clear();
        for key in [Down, Up, Down, Up] { instrument.process_key_event("first", 0x61, key); }
        assert_eq!(*messages.lock().unwrap(), [vec![0xB0, 30, 100]]);
    }

    #[test]
    fn axis_pads_sample_touch_and_do_not_retrigger_after_a_failed_press() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig, PadSources, ValueSource};
        use crate::pfp::AxisInversion;
        use crate::view_model::BowModeView;

        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = crate::Instrument::new(Box::new(ChannelRecorder { channel: 1, messages: messages.clone() }));
        instrument.set_primary_device("first".into());
        instrument.set_bow_mode(BowModeView::Pad);
        let mut configs = [NumpadConfig::default(); 2];
        configs[0].keys[1] = NumpadBinding::Note { note: 98, velocity: 50, toggle: false };
        configs[0].sources[1].on = ValueSource::Y;
        configs[0].keys[2] = NumpadBinding::Cc { controller: 30, on: 100, off: 10, toggle: false };
        configs[0].cc_events[2].off = true;
        configs[0].sources[2] = PadSources { on: ValueSource::X, off: ValueSource::Y };
        instrument.set_numpad_configs(configs).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x62, Down);
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(), position: Some((0.25, 1.0)), contacts: vec![],
            at: Duration::from_secs(1) }).unwrap();
        instrument.process_key_event("first", 0x62, Up);
        assert!(!messages.lock().unwrap().iter().any(|m| m.len() == 3 && m[1] == 30));
        instrument.process_key_event("first", 0x61, Down);
        instrument.process_key_event("first", 0x61, Up);
        assert!(messages.lock().unwrap().contains(&vec![0x90, 98, 1]));
        instrument.process_key_event("first", 0x62, Down);
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(), position: Some((0.75, 0.5)), contacts: vec![],
            at: Duration::from_secs(2) }).unwrap();
        instrument.process_key_event("first", 0x62, Up);
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&vec![0xB0, 30, 32]), "{wire:?}");
        assert!(wire.contains(&vec![0xB0, 30, 95]), "{wire:?}");
        assert!(wire.contains(&vec![0xB0, 30, 64]), "{wire:?}");
        instrument.set_axis_inversion(ControlSource::Touchpad, AxisInversion { invert_x: false, invert_y: true });
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(), position: Some((0.0, 1.0)), contacts: vec![],
            at: Duration::from_secs(3) }).unwrap();
        instrument.process_key_event("first", 0x61, Down);
        assert!(messages.lock().unwrap().contains(&vec![0x90, 98, 127]));
    }

    #[test]
    fn axis_toggle_holds_after_lift_and_keyboard_mode_uses_full_and_zero() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig, PadSources, ValueSource};
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = crate::Instrument::new(Box::new(ChannelRecorder { channel: 1, messages: messages.clone() }));
        instrument.set_primary_device("first".into());
        let mut configs = [NumpadConfig::default(); 2];
        configs[0].keys[1] = NumpadBinding::Cc { controller: 30, on: 50, off: 20, toggle: true };
        configs[0].cc_events[1].off = true;
        configs[0].sources[1] = PadSources { on: ValueSource::Y, off: ValueSource::X };
        instrument.set_numpad_configs(configs).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x61, Down);
        instrument.process_key_event("first", 0x61, Up);
        instrument.process_key_event("first", 0x61, Down);
        instrument.process_key_event("first", 0x61, Up);
        assert_eq!(*messages.lock().unwrap(), [vec![0xB0, 30, 127], vec![0xB0, 30, 0]]);
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(), position: Some((0.5, 0.25)), contacts: vec![],
            at: Duration::from_secs(1) }).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x61, Down);
        instrument.process_key_event("first", 0x61, Up);
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(), position: None, contacts: vec![],
            at: Duration::from_secs(2) }).unwrap();
        assert_eq!(messages.lock().unwrap().iter().filter(|m| m.len() == 3 && m[1] == 30).cloned().collect::<Vec<_>>(),
            [vec![0xB0, 30, 95]]);
        instrument.process_key_event("first", 0x61, Down);
        assert!(messages.lock().unwrap().contains(&vec![0xB0, 30, 0]));
    }

    #[test]
    fn live_numpad_cc_shares_budget_coalesces_and_cancels_per_owner() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut guard = OutputGuard::new(Box::new(ChannelRecorder { channel: 1, messages: messages.clone() }));
        guard.set_control_source(ControlSource::Pmp);
        guard.set_output_channel(2).unwrap();
        let start = guard.clock.elapsed();
        guard.last_sent = Some(start);
        guard.set_numpad_cc_live(12, 30, 10);
        guard.set_numpad_cc_live(12, 30, 90);
        guard.set_control_source(ControlSource::Touchpad);
        guard.set_numpad_cc_live(0, 31, 70);
        guard.flush_at(start + Duration::from_millis(10));
        assert!(messages.lock().unwrap().is_empty());
        guard.flush_at(start + Duration::from_millis(40));
        guard.flush_at(start + Duration::from_millis(80));
        assert_eq!(*messages.lock().unwrap(), [vec![0xB0, 31, 70], vec![0xB1, 30, 90]]);
        guard.set_control_source(ControlSource::Pmp);
        guard.set_numpad_cc_live(12, 30, 99);
        guard.cancel_numpad_cc_live(12);
        guard.flush_at(start + Duration::from_secs(2));
        assert_eq!(messages.lock().unwrap().len(), 2);
    }

    #[test]
    fn axis_pads_use_each_players_surface_and_channel_in_multiplayer() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig, ValueSource};
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(ChannelRecorder {
            channel: 1, messages: messages.clone(),
        }))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.set_player_mode(0, BowModeView::Pad).unwrap();
        instrument.set_player_mode(1, BowModeView::Pad).unwrap();
        instrument.configure_pfp(crate::pfp::PfpConfig { fingers_cc: Some(50), ..Default::default() }).unwrap();
        let mut configs = [NumpadConfig::default(); 2];
        for config in &mut configs {
            config.keys[1] = NumpadBinding::Note { note: 98, velocity: 50, toggle: false };
            config.sources[1].on = ValueSource::Y;
        }
        instrument.set_numpad_configs(configs).unwrap();
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(), position: Some((0.5, 0.75)), contacts: vec![],
            at: Duration::from_secs(1) }).unwrap();
        instrument.process_pfp_midi(&[0xB0, 50, 1], Duration::from_secs(1));
        instrument.process_pfp_midi(&[0xB0, 41, 100], Duration::from_millis(1001));
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x61, Down);
        instrument.process_key_event("second", 0x61, Down);
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&vec![0x90, 98, 32]), "{wire:?}");
        assert!(wire.contains(&vec![0x91, 98, 100]), "{wire:?}");
        instrument.process_key_event("first", 0x61, Up);
        instrument.process_key_event("second", 0x61, Up);
    }

    #[test]
    fn solo_second_keyboard_requires_fresh_pmp_axis() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig, ValueSource};
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = crate::Instrument::new(Box::new(ChannelRecorder { channel: 1, messages: messages.clone() }));
        instrument.set_secondary_device("second".into());
        instrument.set_bow_mode(BowModeView::Pad);
        let mut configs = [NumpadConfig::default(); 2];
        configs[1].keys[1] = NumpadBinding::Note { note: 98, velocity: 50, toggle: false };
        configs[1].sources[1].on = ValueSource::X;
        instrument.set_numpad_configs(configs).unwrap();
        instrument.process_pfp_midi(&[0x90, 36, 100], Duration::from_secs(1));
        instrument.process_pfp_midi(&[0xB0, 41, 90], Duration::from_millis(1001));
        messages.lock().unwrap().clear();
        instrument.process_key_event("second", 0x61, Down);
        instrument.process_pfp_midi(&[0xB0, 40, 35], Duration::from_millis(1002));
        instrument.process_key_event("second", 0x61, Up);
        assert!(!messages.lock().unwrap().iter().any(|m| m.len() == 3 && m[1] == 98));
        instrument.process_key_event("second", 0x61, Down);
        assert!(messages.lock().unwrap().contains(&vec![0x90, 98, 35]));
        instrument.process_key_event("second", 0x61, Up);
        instrument.process_pfp_midi(&[0x80, 36, 0], Duration::from_millis(1003));
        instrument.process_pfp_midi(&[0x90, 37, 100], Duration::from_secs(2));
        instrument.process_pfp_midi(&[0xB0, 41, 90], Duration::from_millis(2001));
        messages.lock().unwrap().clear();
        instrument.process_key_event("second", 0x61, Down);
        assert!(!messages.lock().unwrap().iter().any(|m| m.len() == 3 && m[1] == 98));
    }

    #[test]
    fn invalid_surface_input_releases_axis_pads_and_blocks_held_keys() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig, PadSources, ValueSource};
        use crate::view_model::BowModeView;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = crate::Instrument::new(Box::new(OutputGuard::new(Box::new(ChannelRecorder {
            channel: 1, messages: messages.clone(),
        }))));
        instrument.set_primary_device("first".into());
        instrument.set_bow_mode(BowModeView::Pad);
        let mut configs = [NumpadConfig::default(); 2];
        configs[0].keys[1] = NumpadBinding::Cc { controller: 30, on: 100, off: 10, toggle: false };
        configs[0].sources[1] = PadSources { on: ValueSource::X, off: ValueSource::Y };
        configs[0].cc_events[1].off = true;
        instrument.set_numpad_configs(configs).unwrap();
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(), position: Some((0.5, 0.5)), contacts: vec![],
            at: Duration::from_secs(1) }).unwrap();
        instrument.process_key_event("first", 0x61, Down);
        assert!(instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(), position: Some((2.0, 0.5)), contacts: vec![],
            at: Duration::from_secs(2) }).is_err());
        assert!(messages.lock().unwrap().contains(&vec![0xB0, 30, 0]));
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x61, Down);
        instrument.process_key_event("first", 0x61, Up);
        assert!(!messages.lock().unwrap().iter().any(|m| m.len() == 3 && m[1] == 30));
    }

    #[test]
    fn multiplayer_numpads_and_octave_are_independent_and_reassignment_releases_only_one() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig};
        use crate::Instrument;

        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_multiplayer_enabled(true).unwrap();
        let mut configs = [NumpadConfig::default(); 2];
        for config in &mut configs {
            config.keys[1] = NumpadBinding::Note { note: 70, velocity: 100, toggle: true };
        }

        instrument.set_numpad_configs(configs).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x5A, Down);
        instrument.process_key_event("second", 0x5A, Down);
        instrument.process_key_event("first", 0x20, Down);
        instrument.process_key_event("first", 0x61, Down);
        instrument.process_key_event("second", 0x61, Down);
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&vec![0x90, 60, 0]) && wire.contains(&vec![0x90, 48, 127]));
        assert!(wire.contains(&vec![0x91, 60, 127]) && !wire.contains(&vec![0x91, 48, 127]));
        assert!(wire.contains(&vec![0x90, 70, 100]) && wire.contains(&vec![0x91, 70, 100]));
        messages.lock().unwrap().clear();
        instrument.set_primary_device("replacement".into());
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&vec![0x90, 70, 0]));
        assert!(!wire.iter().any(|message| message[0] == 0x91));
        messages.lock().unwrap().clear();
        instrument.process_key_event("second", 0x5A, Up);
        assert!(messages.lock().unwrap().contains(&vec![0x91, 60, 0]));
        instrument.process_key_event("replacement", 0x61, Down);
        assert!(messages.lock().unwrap().contains(&vec![0x90, 70, 100]));
    }

    #[test]
    fn decimal_and_divide_route_per_player_and_release_on_menu() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, NumpadConfig};
        use crate::Instrument;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_multiplayer_enabled(true).unwrap();
        let mut configs = [NumpadConfig::default(); 2];
        configs[0].keys[10] = NumpadBinding::Note { note: 98, velocity: 100, toggle: false };
        configs[1].keys[11] = NumpadBinding::Note { note: 98, velocity: 110, toggle: true };
        instrument.set_numpad_configs(configs).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x6e, Down);
        instrument.process_key_event("second", 0x6f, Down);
        instrument.process_key_event("second", 0x6f, Up);
        instrument.process_key_event("first", 0x6e, Up);
        instrument.toggle_console();
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&vec![0x90, 98, 100]));
        assert!(wire.contains(&vec![0x91, 98, 110]));
        assert!(wire.contains(&vec![0x90, 98, 0]));
        assert!(wire.contains(&vec![0x91, 98, 0]));
        messages.lock().unwrap().clear();
        instrument.process_key_event("second", 0x6f, Down);
        instrument.process_key_event("second", 0x6f, Up);
        assert!(messages.lock().unwrap().is_empty());
    }

    #[test]
    fn row_offsets_retune_both_multiplayer_channels_without_stuck_notes() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::Instrument;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.process_key_event("first", 0x41, Down);
        instrument.process_key_event("second", 0x41, Down);
        messages.lock().unwrap().clear();
        instrument.set_layout(1, 3, [0, 2, 0, 0, 0]).unwrap();
        let wire = messages.lock().unwrap().clone();
        for channel in [0x90, 0x91] {
            assert!(wire.contains(&vec![channel, 63, 0]), "{wire:?}");
            assert!(wire.contains(&vec![channel, 65, 127]), "{wire:?}");
        }
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x41, Up);
        instrument.process_key_event("second", 0x41, Up);
        let wire = messages.lock().unwrap().clone();
        assert!(wire.contains(&vec![0x90, 65, 0]));
        assert!(wire.contains(&vec![0x91, 65, 0]));
    }

    #[test]
    fn numpad_cc_conflicts_are_checked_for_shared_and_distinct_channels() {
        use crate::numpad::{NumpadBinding, NumpadConfig, validate_numpad_configurations};
        let mut configs = [NumpadConfig::default(); 2];
        let cc = NumpadBinding::Cc { controller: 30, on: 127, off: 0, toggle: false };
        configs[0].keys[0] = cc;
        configs[1].keys[0] = cc;
        assert!(validate_numpad_configurations(configs, [OutputMapping::default(); 8], false).is_ok());
        assert!(validate_numpad_configurations(configs, [OutputMapping::default(); 8], true).is_ok());
        configs[0].keys[1] = cc;
        assert!(validate_numpad_configurations(configs, [OutputMapping::default(); 8], true).is_ok());
        configs[0].keys[1] = NumpadBinding::Disabled;
        configs[0].keys[11] = cc;
        assert!(validate_numpad_configurations(configs, [OutputMapping::default(); 8], true).is_ok());
        configs[0].keys[11] = NumpadBinding::Disabled;
        let mut mappings = [OutputMapping::default(); 8];
        mappings[3].expression = OutputDestination::Cc(30);
        assert!(validate_numpad_configurations(configs, mappings, true).is_err());
    }

    #[test]
    fn multiplayer_menu_releases_modifiers_and_blocks_notes_pressed_in_menu() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::Instrument;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = ChannelRecorder { channel: 1, messages: messages.clone() };
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        instrument.set_multiplayer_enabled(true).unwrap();
        instrument.process_key_event("first", 0xA3, Down);
        instrument.process_key_event("second", 0x5A, Down);
        assert!(messages.lock().unwrap().contains(&vec![0x91, 60, 127]));
        instrument.toggle_console();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0xA3, Up);
        instrument.process_key_event("first", 0x5A, Down);
        assert!(!messages.lock().unwrap().iter().any(|message| message[0] == 0x90 && message[2] != 0));
        instrument.toggle_console();
        instrument.process_key_event("first", 0x5A, Down);
        assert!(!messages.lock().unwrap().iter().any(|message| message[0] == 0x90 && message[2] != 0));
        instrument.process_key_event("first", 0x5A, Up);
        instrument.process_key_event("first", 0x5A, Down);
        assert!(messages.lock().unwrap().contains(&vec![0x90, 60, 127]));
    }

    #[derive(Default, Clone)]
    struct Recorder(Arc<Mutex<Vec<(u8, u8)>>>, Arc<Mutex<Vec<Vec<u8>>>>);
    impl MidiPort for Recorder {
        fn set_pressure(&mut self, value: u8) {
            self.0.lock().unwrap().push((0, value));
            self.1.lock().unwrap().push(vec![0xD0, value]);
        }
        fn set_modulation(&mut self, value: u8) {
            self.0.lock().unwrap().push((1, value));
            self.1.lock().unwrap().push(vec![0xB0, 1, value]);
        }
        fn note_on(&mut self, note: u8, velocity: u8) {
            self.0.lock().unwrap().push((2, note));
            self.1.lock().unwrap().push(vec![0x90, note, velocity]);
        }
        fn note_off(&mut self, note: u8) { self.0.lock().unwrap().push((3, note)); }
        fn set_pitch_bend(&mut self, value: i16) {
            let bend = (i32::from(value) + 8192).clamp(0, 16383) as u16;
            self.1.lock().unwrap().push(vec![0xE0, (bend & 0x7F) as u8, (bend >> 7) as u8]);
        }
        fn set_pitch_no_bend(&mut self) { self.set_pitch_bend(0); }
        fn send_message(&mut self, a: u8, b: u8, c: u8) { self.1.lock().unwrap().push(vec![a, b, c]); }
        fn set_expression(&mut self, value: u8) {
            self.0.lock().unwrap().push((4, value));
            self.1.lock().unwrap().push(vec![0xB0, 11, value]);
        }
        fn get_interfaces(&self) -> Vec<String> { vec![] }
        fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
        fn get_current_device_name(&self) -> Option<String> { None }
        fn set_output_device(&mut self, _: usize) -> bool { true }
    }

    #[test]
    fn panic_sends_sound_notes_and_controller_resets_and_works_during_text_editing() {
        use crate::console::{ConsoleKey, EditKey};
        use crate::keyboard::KeyPressState;
        use crate::music::{AbsNotes, ScaleCodes};
        use crate::view_model::BowModeView;
        use crate::Instrument;

        let out = Recorder::default();
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(out.clone()))));
        instrument.set_primary_device("keyboard".into());
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.set_scale_selection(Some(AbsNotes::D), ScaleCodes::Dorian);
        instrument.process_key_event("keyboard", 0x5A, KeyPressState::Down);
        out.1.lock().unwrap().clear();
        instrument.process_key_event("keyboard", 0x08, KeyPressState::Down);
        assert_eq!(*out.1.lock().unwrap(), [vec![0x90, 60, 127]], "Virtual TOUCH must send no CC");
        let mappings = instrument.output_mappings();
        for editing in [false, true] {
            if editing {
                instrument.toggle_console();
                instrument.console_input(ConsoleKey::Digit(7));
                instrument.console_input(ConsoleKey::Digit(3));
                instrument.console_edit_key(EditKey::Char('a'));
                assert!(instrument.console_editing());
            }
            out.1.lock().unwrap().clear();
            instrument.process_key_event("keyboard", 0xA3, KeyPressState::Down);
            instrument.process_key_event("keyboard", 0x6A, KeyPressState::Down);
            let wire = out.1.lock().unwrap().clone();
            for cc in [64, 120, 121, 123] { assert!(wire.contains(&vec![0xB0, cc, 0]), "CC{cc} not reset"); }
            for cc in [7, 11] { assert!(wire.contains(&vec![0xB0, cc, 127])); }
            assert!(wire.contains(&vec![0xE0, 0, 64]));
            assert!(instrument.notes_on.is_empty() && instrument.drone_notes.is_empty());
            assert_eq!(instrument.output_mappings(), mappings);
            assert_eq!(instrument.scale_selection(), (Some(AbsNotes::D), ScaleCodes::Dorian));
            assert_eq!(instrument.console_editing(), editing);
            instrument.process_key_event("keyboard", 0x6A, KeyPressState::Up);
            instrument.process_key_event("keyboard", 0xA3, KeyPressState::Up);
        }
    }

    #[test]
    fn keypad_cards_reorder_transfer_and_preserve_fixed_controls_on_switch() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::NumpadBinding;
        use crate::Instrument;
        let out = Recorder::default();
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(out.clone()))));
        instrument.set_primary_device("keyboard".into());
        let first = instrument.numpad_deck().selected[0];
        let mut configs = instrument.numpad_configs();
        configs[0].keys[0] = NumpadBinding::Note { note: 60, velocity: 100, toggle: false };
        configs[0].keys[11] = NumpadBinding::Note { note: 61, velocity: 100, toggle: true };
        instrument.set_numpad_configs(configs).unwrap();
        let second = instrument.create_numpad_card("Loop".into(), 0, Some(first)).unwrap();
        instrument.move_numpad_card(second, false).unwrap();
        instrument.rename_numpad_card(second, "Solo".into()).unwrap();
        instrument.select_numpad_card(first).unwrap();
        out.1.lock().unwrap().clear();
        instrument.process_key_event("keyboard", 0x60, Down);
        instrument.process_key_event("keyboard", 0x6F, Down);
        instrument.process_key_event("keyboard", 0x6F, Up);
        assert_eq!(out.1.lock().unwrap().len(), 2);
        instrument.process_key_event("keyboard", 0x22, Down);
        assert_eq!(instrument.numpad_deck().selected[0], second);
        assert_eq!(out.1.lock().unwrap().last().unwrap(), &vec![0x90, 60, 0]);
        instrument.process_key_event("keyboard", 0x22, Down);
        assert_eq!(instrument.numpad_deck().selected[0], second, "repeat must not cycle again");
        instrument.process_key_event("keyboard", 0x60, Down);
        assert_eq!(out.1.lock().unwrap().len(), 3, "held card key is blocked");
        instrument.process_key_event("keyboard", 0x60, Up);
        instrument.process_key_event("keyboard", 0x60, Down);
        assert_eq!(out.1.lock().unwrap().len(), 4);
        instrument.process_key_event("keyboard", 0x60, Up);
        instrument.assign_numpad_card(second, 1).unwrap();
        assert_eq!(instrument.numpad_deck().selected[1], second);
        assert_eq!(instrument.numpad_deck().selected[0], first);
        assert!(instrument.delete_numpad_card(first).is_err());
        instrument.delete_numpad_card(second).unwrap();
        assert_eq!(instrument.numpad_deck().cards.len(), 2);
        instrument.process_key_event("keyboard", 0x6F, Down);
        assert!(out.1.lock().unwrap().contains(&vec![0x90, 61, 0]), "fixed toggle survived card changes");
    }

    #[test]
    fn selector_chords_never_send_fixed_midi_or_orphan_releases() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::NumpadBinding;
        use crate::Instrument;
        let out = Recorder::default();
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(out.clone()))));
        instrument.set_primary_device("keyboard".into());
        let mut configs = instrument.numpad_configs();
        configs[0].keys[14] = NumpadBinding::Cc { controller: 30, on: 127, off: 0, toggle: false };
        configs[0].cc_events[14].off = true;
        instrument.set_numpad_configs(configs).unwrap();
        out.1.lock().unwrap().clear();
        let before = instrument.scale_selection();
        instrument.process_key_event("keyboard", 0xA3, Down);
        instrument.process_key_event("keyboard", 0x6B, Down);
        instrument.process_key_event("keyboard", 0xA3, Up);
        instrument.process_key_event("keyboard", 0x6B, Up);
        assert_ne!(instrument.scale_selection(), before);
        assert!(out.1.lock().unwrap().is_empty());
        instrument.process_key_event("keyboard", 0x6B, Down);
        instrument.process_key_event("keyboard", 0xA3, Down);
        instrument.process_key_event("keyboard", 0x6B, Up);
        instrument.process_key_event("keyboard", 0xA3, Up);
        assert_eq!(*out.1.lock().unwrap(), [vec![0xB0, 30, 127], vec![0xB0, 30, 0]]);
        instrument.process_key_event("keyboard", 0x0D, Down);
        instrument.process_key_event("keyboard", crate::input::NUMPAD_ENTER, Down);
        assert!(!instrument.alt_selector);
    }

    #[test]
    fn card_switch_cancels_live_cc_but_preserves_fixed_cc_updates() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::{NumpadBinding, ValueSource};
        use crate::view_model::BowModeView;
        use crate::Instrument;
        let out = Recorder::default();
        let mut instrument = Instrument::new(Box::new(out.clone()));
        instrument.set_primary_device("keyboard".into());
        instrument.set_bow_mode(BowModeView::Pad);
        let first = instrument.numpad_deck().selected[0];
        let mut configs = instrument.numpad_configs();
        for (key, controller) in [(0, 30), (11, 31)] {
            configs[0].keys[key] = NumpadBinding::Cc { controller, on: 127, off: 0, toggle: true };
            configs[0].sources[key].on = ValueSource::Y;
            configs[0].cc_events[key].off = true;
        }
        instrument.set_numpad_configs(configs).unwrap();
        let second = instrument.create_numpad_card("Next".into(), 0, None).unwrap();
        instrument.select_numpad_card(first).unwrap();
        let frame = |y, ms| TouchpadFrame { contact_ids: Vec::new(), position: Some((0.5, y)), contacts: vec![], at: Duration::from_millis(ms) };
        instrument.process_touchpad(frame(0.5, 0)).unwrap();
        for key in [0x60, 0x6F] {
            instrument.process_key_event("keyboard", key, Down);
            instrument.process_key_event("keyboard", key, Up);
        }
        instrument.process_touchpad(frame(0.2, 1)).unwrap();
        out.1.lock().unwrap().clear();
        instrument.select_numpad_card(second).unwrap();
        instrument.process_touchpad(frame(0.1, 100)).unwrap();
        instrument.tick_pfp(Duration::from_millis(100));
        let wire = out.1.lock().unwrap();
        assert!(wire.contains(&vec![0xB0, 30, 0]));
        assert!(!wire.iter().any(|message| message.len() == 3 && message[0] == 0xB0 && message[1] == 30 && message[2] > 0));
        assert!(wire.iter().any(|message| message.len() == 3 && message[0] == 0xB0 && message[1] == 31 && message[2] > 0), "{wire:?}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn keyboard_and_last_fixed_key_use_independent_owners_without_multiplayer() {
        use crate::keyboard::KeyPressState::{Down, Up};
        use crate::numpad::NumpadBinding;
        use crate::Instrument;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let port = RouteRecorder { source: ControlSource::Touchpad, channel: 1, separated: true,
            reject_channel: None, messages: messages.clone() };
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(port))));
        instrument.set_primary_device("first".into());
        instrument.set_secondary_device("second".into());
        let mut configs = instrument.numpad_configs();
        configs[1].keys[16] = NumpadBinding::Note { note: 60, velocity: 100, toggle: false };
        instrument.set_numpad_configs(configs).unwrap();
        messages.lock().unwrap().clear();
        instrument.process_key_event("first", 0x5A, Down);
        instrument.process_key_event("second", 0x5A, Down);
        instrument.process_key_event("second", 0x23, Down);
        assert_eq!(messages.lock().unwrap().len(), 2);
        instrument.process_key_event("first", 0x5A, Up);
        assert_eq!(messages.lock().unwrap().last().unwrap(), &(Some(ControlSource::Touchpad), vec![0x90, 60, 0]));
        instrument.process_key_event("second", 0x5A, Up);
        assert_eq!(messages.lock().unwrap().len(), 3, "fixed key still owns KB2 note");
        instrument.process_key_event("second", 0x23, Up);
        assert_eq!(messages.lock().unwrap().last().unwrap(), &(Some(ControlSource::Pmp), vec![0x90, 60, 0]));
    }

    #[test]
    fn keyboard_restores_volume_expression_and_neutral_controls_before_full_velocity_notes() {
        use crate::input::TouchpadFrame;
        use crate::keyboard::KeyPressState;
        use crate::view_model::BowModeView;
        use crate::Instrument;

        for mode in BowModeView::ALL.into_iter().filter(|mode| mode.is_touch_gated()) {
            for source in ControlSource::ALL {
                let out = Recorder::default();
                let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(out.clone()))));
                instrument.set_primary_device("keyboard".into());
                instrument.configure_source_output_mapping(mode, source, OutputMapping {
                    expression: OutputDestination::Cc(7), modulation: OutputDestination::PitchBend,
                    ..Default::default()
                }).unwrap();
                instrument.set_bow_mode(mode);
                instrument.process_key_event("keyboard", 0x5A, KeyPressState::Down);
                if source == ControlSource::Touchpad {
                    instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                        position: Some((0.0, 1.0)), contacts: vec![], at: Duration::ZERO,
                    }).unwrap();
                } else {
                    for bytes in [[0x90, 36, 100], [0xB0, 40, 0], [0xB0, 41, 0]] {
                        instrument.process_pfp_midi(&bytes, Duration::ZERO);
                    }
                }
                out.1.lock().unwrap().clear();
                instrument.set_bow_mode(BowModeView::Off);
                instrument.process_key_event("keyboard", 0x58, KeyPressState::Down);
                let wire = out.1.lock().unwrap().clone();
                let note = wire.iter().position(|bytes| *bytes == vec![0x90, 61, 127]).unwrap();
                for reset in [vec![0xB0, 121, 0], vec![0xB0, 7, 127], vec![0xB0, 11, 127],
                    vec![0xB0, 1, 0], vec![0xD0, 0], vec![0xE0, 0, 64]]
                {
                    assert!(wire[..note].contains(&reset), "{mode}/{source} did not reset {reset:?} before Note On");
                }
            }
        }
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.request(2, 100, Duration::ZERO);
        guard.request(2, 10, Duration::from_millis(1));
        guard.restore_keyboard_controls();
        out.1.lock().unwrap().clear();
        guard.flush_at(Duration::from_secs(10));
        assert!(out.1.lock().unwrap().is_empty(), "A pending low expression must not mute Keyboard later");
    }

    #[test]
    fn concurrent_sources_arbitrate_per_destination_and_restore_cached_values_on_release() {
        for pmp_started_at in [10, 30] {
            let out = Recorder::default();
            let mut guard = OutputGuard::new(Box::new(out.clone()));
            guard.set_output_mapping(OutputMapping {
                expression: OutputDestination::Cc(74), modulation: OutputDestination::Cc(7),
                ..Default::default()
            }).unwrap();
            guard.set_control_source(ControlSource::Pmp);
            guard.set_output_mapping(OutputMapping {
                expression: OutputDestination::Cc(74), modulation: OutputDestination::Cc(1),
                ..Default::default()
            }).unwrap();
            guard.set_control_source(ControlSource::Touchpad);
            guard.set_control_touch(Some(Duration::from_millis(20)));
            out.1.lock().unwrap().clear();
            guard.request(2, 100, Duration::from_secs(1));
            guard.request(1, 30, Duration::from_secs(2));
            guard.set_control_source(ControlSource::Pmp);
            guard.set_control_touch(Some(Duration::from_millis(pmp_started_at)));
            guard.request(6, 20, Duration::from_secs(3));
            guard.request(5, 80, Duration::from_secs(4));
            guard.set_control_source(ControlSource::Touchpad);
            guard.request(2, 90, Duration::from_secs(5));
            guard.request(1, 60, Duration::from_secs(6));
            let wire = out.1.lock().unwrap().clone();
            assert!(wire.contains(&vec![0xB0, 7, 60]), "Distinct destinations remain independent");
            assert!(wire.contains(&vec![0xB0, 1, 80]));
            let shared = wire.iter().filter(|bytes| bytes[1] == 74).cloned().collect::<Vec<_>>();
            assert_eq!(shared, if pmp_started_at > 20 {
                vec![vec![0xB0, 74, 100], vec![0xB0, 74, 20]]
            } else {
                vec![vec![0xB0, 74, 100], vec![0xB0, 74, 90]]
            }, "Actual contact time wins, not the order queued events are processed");
            guard.set_control_source(ControlSource::Pmp);
            guard.set_control_touch(None);
            assert!(!out.1.lock().unwrap().contains(&vec![0xB0, 74, 0]), "The other touch still owns CC74");
            assert!(out.1.lock().unwrap().contains(&vec![0xB0, 74, 90]), "Fallback restores the latest suppressed value");
            guard.set_control_source(ControlSource::Touchpad);
            guard.set_control_touch(None);
            assert!(out.1.lock().unwrap().contains(&vec![0xB0, 74, 0]));
            let count = out.1.lock().unwrap().len();
            guard.flush_at(Duration::from_secs(10));
            assert_eq!(out.1.lock().unwrap().len(), count, "No losing or released source is replayed");
        }
    }

    #[test]
    fn both_controller_banks_share_one_budget_without_starving_distinct_destinations() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_expression_rate(30).unwrap();
        guard.set_output_mapping(OutputMapping {
            expression: OutputDestination::Cc(74), modulation: OutputDestination::Cc(1),
            multitouch_distance: OutputDestination::Cc(2), multitouch_area: OutputDestination::Cc(3),
            ..Default::default()
        }).unwrap();
        guard.set_control_touch(Some(Duration::ZERO));
        guard.set_control_source(ControlSource::Pmp);
        guard.set_output_mapping(OutputMapping {
            expression: OutputDestination::Cc(7), modulation: OutputDestination::Cc(10),
            ..Default::default()
        }).unwrap();
        guard.set_control_touch(Some(Duration::from_millis(1)));
        out.1.lock().unwrap().clear();
        guard.last_sent = None;
        guard.sent.fill(None);
        for ms in 0..1000 {
            for kind in 1..=6 {
                guard.request(kind, (ms % 126 + 1) as u8, Duration::from_millis(ms));
            }
        }
        let wire = out.1.lock().unwrap();
        assert_eq!(wire.len(), 30);
        for cc in [1, 2, 3, 7, 10, 74] {
            assert_eq!(wire.iter().filter(|bytes| bytes[1] == cc).count(), 5, "CC{cc} is starved");
        }
    }

    #[test]
    fn shared_budget_coalesces_latest_values_without_starving_either_stream() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_expression_rate(20).unwrap();
        for ms in 0..1000 {
            guard.request(0, (ms % 126 + 1) as u8, Duration::from_millis(ms));
            guard.request(1, (ms % 125 + 1) as u8, Duration::from_millis(ms));
        }
        let messages = out.0.lock().unwrap().clone();
        assert_eq!(messages.len(), 20);
        assert_eq!(messages.iter().filter(|(kind, _)| *kind == 0).count(), 10);
        assert_eq!(messages.iter().filter(|(kind, _)| *kind == 1).count(), 10);
        guard.flush_at(Duration::from_millis(1000));
        assert_eq!(out.0.lock().unwrap().last(), Some(&(0, (999 % 126 + 1) as u8)));
        guard.flush_at(Duration::from_millis(1050));
        assert_eq!(out.0.lock().unwrap().last(), Some(&(1, (999 % 125 + 1) as u8)));
    }

    #[test]
    fn notes_and_zero_resets_bypass_guard_and_cancel_stale_values() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.request(0, 100, Duration::ZERO);
        guard.request(0, 110, Duration::from_millis(1));
        guard.request(1, 120, Duration::from_millis(1));
        guard.note_on(60, 127);
        guard.note_off(60);
        guard.request(0, 0, Duration::from_millis(2));
        guard.request(1, 0, Duration::from_millis(2));
        guard.request(0, 0, Duration::from_millis(3));
        guard.flush_at(Duration::from_secs(1));
        assert_eq!(*out.0.lock().unwrap(), vec![(0, 100), (2, 60), (3, 60), (0, 0), (1, 0)]);
        assert!(guard.set_expression_rate(0).is_err());
        assert!(guard.set_expression_rate(101).is_err());
    }

    #[test]
    fn rate_changes_apply_live_and_switching_ports_discards_pending_output() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_expression_rate(10).unwrap();
        guard.request(0, 10, Duration::ZERO);
        guard.request(0, 20, Duration::from_millis(10));
        guard.flush_at(Duration::from_millis(20));
        assert_eq!(out.0.lock().unwrap().len(), 1);
        guard.set_expression_rate(100).unwrap();
        guard.flush_at(Duration::from_millis(20));
        assert_eq!(out.0.lock().unwrap().last(), Some(&(0, 20)));
        guard.request(1, 30, Duration::from_millis(21));
        assert!(guard.set_output_device(1));
        guard.flush_at(Duration::from_secs(1));
        assert_eq!(out.0.lock().unwrap().len(), 2);
    }

    #[test]
    fn expression_cc11_is_coalesced_in_the_shared_budget_and_zero_is_immediate() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_expression_rate(20).unwrap();
        guard.request(2, 60, Duration::ZERO);
        guard.request(2, 80, Duration::from_millis(1));
        guard.request(2, 100, Duration::from_millis(2));
        guard.request(0, 40, Duration::from_millis(3));
        guard.request(1, 50, Duration::from_millis(4));
        for ms in [50, 100, 150] {
            guard.flush_at(Duration::from_millis(ms));
        }
        assert_eq!(*out.0.lock().unwrap(), vec![(4, 60), (0, 40), (1, 50), (4, 100)]);
        guard.request(2, 110, Duration::from_millis(151));
        guard.request(2, 0, Duration::from_millis(152));
        guard.flush_at(Duration::from_millis(300));
        assert_eq!(out.0.lock().unwrap().last(), Some(&(4, 0)));
        assert_eq!(out.0.lock().unwrap().len(), 5);
    }

    #[test]
    fn mapped_bend_and_pressure_have_correct_bytes_share_budget_and_reset_without_stale_output() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_output_mapping(OutputMapping {
            expression: OutputDestination::PitchBend, modulation: OutputDestination::ChannelPressure,
            ..Default::default()
        }).unwrap();
        assert!(out.1.lock().unwrap().contains(&vec![0xB0, 11, 127]), "Leaving CC11 must not leave expression muted");
        out.1.lock().unwrap().clear();
        guard.last_sent = None;
        guard.request(2, 0, Duration::ZERO);
        guard.request(2, 64, Duration::from_millis(1));
        guard.request(1, 96, Duration::from_millis(2));
        assert_eq!(*out.1.lock().unwrap(), [vec![0xE0, 0, 0]]);
        guard.flush_at(Duration::from_millis(40));
        guard.flush_at(Duration::from_millis(80));
        guard.request(2, 127, Duration::from_millis(120));
        assert_eq!(*out.1.lock().unwrap(), [
            vec![0xE0, 0, 0], vec![0xD0, 96], vec![0xE0, 0, 64], vec![0xE0, 127, 127],
        ]);
        guard.request(2, 10, Duration::from_millis(121));
        guard.request(1, 50, Duration::from_millis(122));
        guard.reset_expression();
        guard.reset_modulation();
        guard.flush_at(Duration::from_secs(1));
        assert_eq!(&out.1.lock().unwrap()[4..], [vec![0xE0, 0, 64], vec![0xD0, 0]]);
        let before = out.1.lock().unwrap().len();
        assert!(guard.set_output_mapping(OutputMapping {
            expression: OutputDestination::PitchBend, modulation: OutputDestination::PitchBend,
            ..Default::default()
        }).is_err());
        assert_eq!(out.1.lock().unwrap().len(), before);
    }

    #[test]
    fn touch_modes_map_real_axes_and_lift_disable_and_mode_changes_center_pitch() {
        use crate::input::TouchpadFrame;
        use crate::view_model::BowModeView;
        use crate::Instrument;

        let out = Recorder::default();
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(out.clone()))));
        let mode = BowModeView::Pad;
        instrument.configure_output_mapping(mode, OutputMapping {
            expression: OutputDestination::ChannelPressure, modulation: OutputDestination::PitchBend,
            ..Default::default()
        }).unwrap();
        instrument.set_bow_mode(mode);
        out.1.lock().unwrap().clear();
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: Some((0.0, 0.0)), contacts: Vec::new(), at: Duration::ZERO,
        }).unwrap();
        std::thread::sleep(Duration::from_millis(75));
        instrument.midi_port.flush_expression();
        std::thread::sleep(Duration::from_millis(40));
        instrument.midi_port.flush_expression();
        assert!(out.1.lock().unwrap().contains(&vec![0xD0, 127]));
        assert!(out.1.lock().unwrap().contains(&vec![0xE0, 0, 0]), "X=0 must bend down, not remain neutral after reset");
        instrument.set_pfp_vibrato(false);
        assert_eq!(out.1.lock().unwrap().last(), Some(&vec![0xE0, 0, 64]));
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(), position: None, contacts: Vec::new(), at: Duration::from_millis(130) }).unwrap();
        assert!(out.1.lock().unwrap().contains(&vec![0xD0, 0]));
        instrument.configure_output_mapping(mode, OutputMapping {
            expression: OutputDestination::PitchBend, modulation: OutputDestination::Disabled,
            ..Default::default()
        }).unwrap();
        out.1.lock().unwrap().clear();
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: Some((0.0, 1.0)), contacts: Vec::new(), at: Duration::from_millis(140),
        }).unwrap();
        std::thread::sleep(Duration::from_millis(40));
        instrument.midi_port.flush_expression();
        assert_eq!(out.1.lock().unwrap().last(), Some(&vec![0xE0, 0, 0]));
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(), position: None, contacts: Vec::new(), at: Duration::from_millis(150) }).unwrap();
        assert_eq!(out.1.lock().unwrap().last(), Some(&vec![0xE0, 0, 64]));
        out.1.lock().unwrap().clear();
        instrument.set_bow_mode(BowModeView::Off);
        std::thread::sleep(Duration::from_millis(40));
        instrument.midi_port.flush_expression();
        assert!(out.1.lock().unwrap().contains(&vec![0xB0, 11, 127]));
    }

    #[test]
    fn custom_cc_and_disabled_destinations_do_not_send_the_original_controls() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_output_mapping(OutputMapping {
            expression: OutputDestination::Cc(74), modulation: OutputDestination::Disabled,
            ..Default::default()
        }).unwrap();
        out.1.lock().unwrap().clear();
        guard.last_sent = None;
        guard.request(2, 100, Duration::ZERO);
        guard.request(1, 127, Duration::from_millis(50));
        guard.flush_at(Duration::from_secs(1));
        assert_eq!(*out.1.lock().unwrap(), [vec![0xB0, 74, 100]]);
    }

    #[test]
    fn multitouch_destinations_send_real_midi_and_reset_without_replaying_queued_values() {
        for kind in [3, 4] {
            for (destination, high, neutral) in [
                (OutputDestination::Cc(74), vec![0xB0, 74, 127], vec![0xB0, 74, 0]),
                (OutputDestination::ChannelPressure, vec![0xD0, 127], vec![0xD0, 0]),
                (OutputDestination::PitchBend, vec![0xE0, 127, 127], vec![0xE0, 0, 64]),
                (OutputDestination::Disabled, vec![], vec![]),
            ] {
                let out = Recorder::default();
                let mut guard = OutputGuard::new(Box::new(out.clone()));
                let mut mapping = OutputMapping { expression: OutputDestination::Disabled,
                    modulation: OutputDestination::Disabled, ..Default::default() };
                if kind == 3 { mapping.multitouch_distance = destination; }
                else { mapping.multitouch_area = destination; }
                guard.set_output_mapping(mapping).unwrap();
                out.1.lock().unwrap().clear();
                guard.last_sent = None;
                guard.request(kind, 127, Duration::ZERO);
                guard.request(kind, 10, Duration::from_millis(1));
                if kind == 3 { guard.reset_multitouch_distance(); }
                else { guard.reset_multitouch_area(); }
                guard.flush_at(Duration::from_secs(1));
                let expected = if destination == OutputDestination::Disabled { vec![] } else { vec![high, neutral] };
                assert_eq!(*out.1.lock().unwrap(), expected, "{kind}: {destination}");
            }
        }
    }

    #[test]
    fn all_four_mapped_controls_share_the_rate_budget_and_reject_conflicts() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_output_mapping(OutputMapping {
            multitouch_distance: OutputDestination::Cc(74), multitouch_area: OutputDestination::Cc(7),
            ..Default::default()
        }).unwrap();
        guard.set_expression_rate(20).unwrap();
        guard.last_sent = None;
        guard.sent.fill(None);
        out.1.lock().unwrap().clear();
        for ms in 0..1000 {
            for kind in 1..=4 {
                guard.request(kind, (ms % 126 + 1) as u8, Duration::from_millis(ms));
            }
        }
        let messages = out.1.lock().unwrap().clone();
        assert_eq!(messages.len(), 20);
        for cc in [1, 11, 74, 7] {
            assert_eq!(messages.iter().filter(|message| message[1] == cc).count(), 5);
        }
        assert!(guard.set_output_mapping(OutputMapping {
            multitouch_distance: OutputDestination::Cc(74), multitouch_area: OutputDestination::Cc(74),
            ..Default::default()
        }).is_err());
        assert_eq!(*out.1.lock().unwrap(), messages, "Invalid mappings do not reset the active route");
    }

    #[test]
    fn multitouch_release_defaults_are_immediate_and_cancel_pending_values() {
        let out = Recorder::default();
        let mut guard = OutputGuard::new(Box::new(out.clone()));
        guard.set_output_mapping(OutputMapping {
            expression: OutputDestination::Disabled, modulation: OutputDestination::Disabled,
            multitouch_distance: OutputDestination::PitchBend,
            multitouch_area: OutputDestination::Cc(74), ..Default::default()
        }).unwrap();
        guard.set_control_touch(Some(Duration::ZERO));
        guard.last_sent = Some(guard.clock.elapsed());
        guard.set_multitouch_distance(127);
        guard.set_multitouch_area(127);
        out.1.lock().unwrap().clear();
        guard.release_multitouch_distance(64);
        guard.release_multitouch_area(96);
        guard.end_control_touch_hold();
        guard.flush_at(Duration::from_secs(10));
        assert_eq!(*out.1.lock().unwrap(), [vec![0xE0, 0, 64], vec![0xB0, 74, 96]]);
    }

    #[test]
    fn last_finger_release_applies_defaults_but_focus_loss_preserves_geometry() {
        use crate::input::TouchpadFrame;
        use crate::view_model::BowModeView;
        use crate::Instrument;

        for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar, BowModeView::PadHold] {
            for (focus_loss, distance_release, area_release, distance, area) in [
                (false, "default:96", "hold:32", 96, 64),
                (false, "hold:32", "default:24", 64, 24),
                (true, "default:96", "hold:32", 64, 64),
                (true, "hold:32", "default:24", 64, 64),
            ] {
                let out = Recorder::default();
                let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(out.clone()))));
                instrument.configure_output_mapping(mode, OutputMapping {
                    expression: OutputDestination::Disabled, modulation: OutputDestination::Disabled,
                    multitouch_distance: OutputDestination::Cc(74), multitouch_area: OutputDestination::Cc(71),
                    distance_release: distance_release.parse().unwrap(),
                    area_release: area_release.parse().unwrap(),
                }).unwrap();
                instrument.set_bow_mode(mode);
                instrument.set_multitouch_guard(0).unwrap();
                out.1.lock().unwrap().clear();
                for (contacts, at) in [
                    (vec![(0.0, 0.0), (0.3, 0.4)], 0),
                    (vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], 1),
                ] {
                    instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                        position: Some((0.0, 0.0)), contacts, at: Duration::from_millis(at),
                    }).unwrap();
                }
                if focus_loss {
                    instrument.release_keyboard_input();
                    instrument.suspend_touchpad_touch();
                } else {
                    instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                        position: None, contacts: Vec::new(), at: Duration::from_millis(2),
                    }).unwrap();
                }
                let messages = out.1.lock().unwrap().clone();
                assert_eq!(messages.iter().rev().find(|msg| msg.starts_with(&[0xB0, 74])),
                    Some(&vec![0xB0, 74, distance]), "{mode:?}");
                assert_eq!(messages.iter().rev().find(|msg| msg.starts_with(&[0xB0, 71])),
                    Some(&vec![0xB0, 71, area]), "{mode:?}");
                assert!(!messages.contains(&vec![0xB0, 121, 0]), "{mode:?}");
            }
        }
    }

    #[test]
    fn contact_count_switches_keep_the_last_mapped_midi_values() {
        use crate::input::TouchpadFrame;
        use crate::view_model::BowModeView;
        use crate::Instrument;

        let out = Recorder::default();
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(out.clone()))));
        instrument.configure_output_mapping(BowModeView::Pad, OutputMapping {
            expression: OutputDestination::Disabled, modulation: OutputDestination::Disabled,
            multitouch_distance: OutputDestination::Cc(74), multitouch_area: OutputDestination::ChannelPressure,
            ..Default::default()
        }).unwrap();
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.set_multitouch_guard(0).unwrap();
        out.1.lock().unwrap().clear();
        for (contacts, at) in [
            (vec![(0.0, 0.0), (0.3, 0.4)], 0),
            (vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], 50),
            (vec![(0.0, 0.0), (1.0, 1.0)], 100),
        ] {
            instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                position: Some((0.0, 0.0)), contacts, at: Duration::from_millis(at),
            }).unwrap();
            std::thread::sleep(Duration::from_millis(40));
            instrument.midi_port.flush_expression();
        }
        instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
            position: None, contacts: Vec::new(), at: Duration::from_millis(150),
        }).unwrap();
        assert_eq!(*out.1.lock().unwrap(), [
            vec![0xB0, 74, 64], vec![0xD0, 64], vec![0xB0, 74, 127],
        ]);
    }

    #[test]
    fn lifting_flushes_queued_multitouch_values_and_rearms_identical_gestures() {
        use crate::input::TouchpadFrame;
        use crate::view_model::BowModeView;
        use crate::Instrument;

        for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar, BowModeView::PadHold] {
            let out = Recorder::default();
            let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(out.clone()))));
            instrument.configure_output_mapping(mode, OutputMapping {
                expression: OutputDestination::Disabled, modulation: OutputDestination::Disabled,
                multitouch_distance: OutputDestination::Cc(74), multitouch_area: OutputDestination::ChannelPressure,
                ..Default::default()
            }).unwrap();
            instrument.set_bow_mode(mode);
            instrument.set_multitouch_guard(0).unwrap();
            instrument.midi_port.set_expression_rate(10).unwrap();
            out.1.lock().unwrap().clear();
            for (contacts, at) in [
                (vec![(0.0, 0.0), (0.3, 0.4)], 0),
                (vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], 1),
                (vec![(0.0, 0.0), (1.0, 0.0)], 2),
            ] {
                instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                    position: Some((0.0, 0.0)), contacts, at: Duration::from_millis(at),
                }).unwrap();
            }
            instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                position: None, contacts: Vec::new(), at: Duration::from_millis(3),
            }).unwrap();
            let messages = out.1.lock().unwrap().clone();
            assert_eq!(messages.iter().rev().find(|msg| msg.starts_with(&[0xB0, 74])), Some(&vec![0xB0, 74, 127]), "{mode:?}");
            assert_eq!(messages.iter().rev().find(|msg| msg.starts_with(&[0xD0])), Some(&vec![0xD0, 64]), "{mode:?}");
            assert!(!messages.contains(&vec![0xB0, 74, 0]) && !messages.contains(&vec![0xD0, 0]), "{mode:?}");
            out.1.lock().unwrap().clear();
            instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                position: Some((0.0, 0.0)), contacts: vec![(0.0, 0.0), (1.0, 0.0)],
                at: Duration::from_millis(4),
            }).unwrap();
            instrument.process_touchpad(TouchpadFrame { contact_ids: Vec::new(),
                position: None, contacts: Vec::new(), at: Duration::from_millis(5),
            }).unwrap();
            assert!(out.1.lock().unwrap().contains(&vec![0xB0, 74, 127]), "{mode:?}");
            out.1.lock().unwrap().clear();
            instrument.reset_touchpad_touch();
            let messages = out.1.lock().unwrap();
            assert!(messages.contains(&vec![0xB0, 74, 0]) && messages.contains(&vec![0xD0, 0]), "{mode:?}");
        }
    }

    #[test]
    fn console_preserves_multitouch_midi_values_in_all_touch_modes() {
        use crate::input::TouchpadFrame;
        use crate::view_model::BowModeView;
        use crate::Instrument;

        for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar, BowModeView::PadHold] {
            let out = Recorder::default();
            let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(out.clone()))));
            instrument.configure_output_mapping(mode, OutputMapping {
                expression: OutputDestination::Disabled, modulation: OutputDestination::Disabled,
                multitouch_distance: OutputDestination::Cc(74), multitouch_area: OutputDestination::ChannelPressure,
                ..Default::default()
            }).unwrap();
            instrument.set_bow_mode(mode);
            instrument.set_multitouch_guard(0).unwrap();
            instrument.midi_port.set_expression_rate(10).unwrap();
            for (contacts, at) in [
                (vec![(0.0, 0.0), (0.3, 0.4)], 0),
                (vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], 1),
                (Vec::new(), 2),
            ] {
                let position = (!contacts.is_empty()).then_some((0.0, 0.0));
                instrument.process_touchpad(TouchpadFrame {
                    contact_ids: Vec::new(), position, contacts, at: Duration::from_millis(at),
                }).unwrap();
            }
            out.1.lock().unwrap().clear();
            instrument.set_console_active(true);
            instrument.set_console_active(false);
            let messages = out.1.lock().unwrap();
            assert_eq!(messages.iter().rev().find(|msg| msg.starts_with(&[0xB0, 74])), Some(&vec![0xB0, 74, 64]), "{mode:?}");
            assert_eq!(messages.iter().rev().find(|msg| msg.starts_with(&[0xD0])), Some(&vec![0xD0, 64]), "{mode:?}");
            assert_eq!((instrument.multitouch_distance(), instrument.multitouch_area()), (Some(64), Some(64)), "{mode:?}");
        }
    }

    #[test]
    fn short_distance_is_sent_on_lift_but_short_area_is_guarded() {
        use crate::input::TouchpadFrame;
        use crate::view_model::BowModeView;
        use crate::Instrument;

        for mode in [BowModeView::Bow, BowModeView::Pad, BowModeView::Guitar, BowModeView::PadHold] {
            let out = Recorder::default();
            let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(out.clone()))));
            instrument.configure_output_mapping(mode, OutputMapping {
                expression: OutputDestination::Disabled, modulation: OutputDestination::Disabled,
                multitouch_distance: OutputDestination::Cc(74), multitouch_area: OutputDestination::ChannelPressure,
                ..Default::default()
            }).unwrap();
            instrument.set_bow_mode(mode);
            instrument.midi_port.set_expression_rate(10).unwrap();
            out.1.lock().unwrap().clear();
            for (contacts, at) in [
                (vec![(0.0, 0.0), (0.3, 0.4)], 0),
                (Vec::new(), 10),
                (vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], 20),
                (vec![(0.0, 0.0), (1.0, 0.0)], 30),
                (Vec::new(), 40),
            ] {
                let position = (!contacts.is_empty()).then_some((0.0, 0.0));
                instrument.process_touchpad(TouchpadFrame {
                    contact_ids: Vec::new(), position, contacts, at: Duration::from_millis(at),
                }).unwrap();
            }
            let messages = out.1.lock().unwrap();
            assert_eq!(messages.iter().filter(|msg| msg.starts_with(&[0xB0, 74])).collect::<Vec<_>>(), [&vec![0xB0, 74, 64]], "{mode:?}");
            assert!(!messages.iter().any(|msg| msg.starts_with(&[0xD0])), "{mode:?}");
            assert_eq!((instrument.multitouch_distance(), instrument.multitouch_area()), (Some(64), None), "{mode:?}");
        }
    }
}
