//! Deterministic note state for a caller-provided quantization clock.

use std::collections::BTreeMap;

use crate::view_model::ControlSource;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct QuantizerConfig {
    pub enabled: bool,
    pub subdivision: u16,
    pub quantize_release: bool,
}

impl Default for QuantizerConfig {
    fn default() -> Self {
        Self { enabled: false, subdivision: 16, quantize_release: false }
    }
}

impl QuantizerConfig {
    pub fn validate(self) -> Result<(), &'static str> {
        if matches!(self.subdivision, 4 | 8 | 16 | 32 | 64) {
            Ok(())
        } else {
            Err("Subdivision must be 1/4, 1/8, 1/16, 1/32 or 1/64")
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum NoteEvent {
    On { source: ControlSource, pitch: u8, velocity: u8 },
    Off { source: ControlSource, pitch: u8 },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Note {
    PendingOn(u8),
    Sounding,
    PendingOff,
    PendingRetrigger(u8),
    Drone,
}

/// One aggregated note per source and pitch. The caller must aggregate physical
/// inputs before calling this model and deliver returned events in order.
///
/// The clock starts stopped. A stopped clock or disabled config bypasses
/// quantization. Boundaries are supplied only by the caller, at the configured
/// subdivision. Pitches and velocities outside the MIDI range are ignored;
/// a zero-velocity on is treated as an off.
pub(crate) struct NoteState {
    config: QuantizerConfig,
    clock_running: bool,
    notes: BTreeMap<(usize, u8), (ControlSource, Note)>,
}

impl NoteState {
    pub(crate) fn new(config: QuantizerConfig) -> Result<Self, &'static str> {
        config.validate()?;
        Ok(Self { config, clock_running: false, notes: BTreeMap::new() })
    }

    /// Stop/loss enters bypass without releasing held sounding notes.
    pub(crate) fn set_clock_running(&mut self, running: bool) -> Vec<NoteEvent> {
        self.clock_running = running;
        if !self.quantizing() { self.bypass() } else { Vec::new() }
    }

    pub(crate) fn note_on(&mut self, source: ControlSource, pitch: u8, velocity: u8) -> Option<NoteEvent> {
        if pitch > 127 || velocity > 127 { return None; }
        if velocity == 0 { return self.note_off(source, pitch); }
        let key = (source.index(), pitch);
        match self.notes.get(&key) {
            Some((_, Note::PendingOff)) => {
                self.notes.insert(key, (source, Note::Sounding));
                None
            }

            Some(_) => None,
            None if self.quantizing() => {
                self.notes.insert(key, (source, Note::PendingOn(velocity)));
                None
            }
            None => {
                self.notes.insert(key, (source, Note::Sounding));
                Some(NoteEvent::On { source, pitch, velocity })
            }
        }
    }

    pub(crate) fn drone_on(&mut self, source: ControlSource, pitch: u8, velocity: u8) -> Option<NoteEvent> {
        let key = (source.index(), pitch);
        let existing = self.notes.insert(key, (source, Note::Drone));
        match existing {
            None => Some(NoteEvent::On { source, pitch, velocity }),
            Some((_, Note::PendingOn(velocity))) => Some(NoteEvent::On { source, pitch, velocity }),
            _ => None,
        }
    }

    /// Retrigger an existing note. The flag can bypass quantization for this
    /// request; the configured quantizer and clock must also both be active.
    /// A pending on is updated rather than generating an extra off/on pair.
    pub(crate) fn retrigger(
        &mut self, source: ControlSource, pitch: u8, velocity: u8, quantizing: bool,
    ) -> Vec<NoteEvent> {
        if pitch > 127 || velocity > 127 { return Vec::new(); }
        let key = (source.index(), pitch);
        let Some((_, note)) = self.notes.get(&key).copied() else { return Vec::new(); };
        if velocity == 0 { return self.note_off(source, pitch).into_iter().collect(); }
        if quantizing && self.quantizing() {
            let note = match note {
                Note::PendingOn(_) => Note::PendingOn(velocity),
                _ => Note::PendingRetrigger(velocity),
            };
            self.notes.insert(key, (source, note));
            Vec::new()
        } else {
            self.notes.insert(key, (source, Note::Sounding));
            let mut events = Vec::new();
            if !matches!(note, Note::PendingOn(_)) {
                events.push(NoteEvent::Off { source, pitch });
            }
            events.push(NoteEvent::On { source, pitch, velocity });
            events
        }
    }

    pub(crate) fn retrigger_or_on(
        &mut self, source: ControlSource, pitch: u8, velocity: u8,
    ) -> Vec<NoteEvent> {
        if self.notes.contains_key(&(source.index(), pitch)) {
            self.retrigger(source, pitch, velocity, true)
        } else {
            self.note_on(source, pitch, velocity).into_iter().collect()
        }
    }

    pub(crate) fn note_off(&mut self, source: ControlSource, pitch: u8) -> Option<NoteEvent> {
        let key = (source.index(), pitch);
        match self.notes.get(&key).map(|(_, note)| *note) {
            Some(Note::PendingOn(_)) => {
                self.notes.remove(&key);
                None
            }
            Some(Note::Sounding | Note::PendingRetrigger(_)) if self.quantizing() && self.config.quantize_release => {
                self.notes.insert(key, (source, Note::PendingOff));
                None
            }
            Some(Note::Sounding | Note::PendingRetrigger(_) | Note::Drone) => {
                self.notes.remove(&key);
                Some(NoteEvent::Off { source, pitch })
            }
            Some(Note::PendingOff) | None => None,
        }
    }

    /// Emit queued offs before queued ons, ordered by source and pitch.
    pub(crate) fn boundary(&mut self) -> Vec<NoteEvent> {
        if !self.quantizing() { return Vec::new(); }
        let mut events = Vec::new();
        self.notes.retain(|&(_, pitch), (source, note)| {
            match *note {
                Note::PendingOff => {
                    events.push(NoteEvent::Off { source: *source, pitch });
                    false
                }
                Note::PendingRetrigger(velocity) => {
                    events.push(NoteEvent::Off { source: *source, pitch });
                    *note = Note::PendingOn(velocity);
                    true
                }
                _ => true,
            }
        });
        for (&(_, pitch), (source, note)) in &mut self.notes {
            if let Note::PendingOn(velocity) | Note::PendingRetrigger(velocity) = *note {
                events.push(NoteEvent::On { source: *source, pitch, velocity });
                *note = Note::Sounding;
            }
        }
        events
    }

    /// Release every sounding note immediately and discard all pending ons.
    pub(crate) fn clear(&mut self) -> Vec<NoteEvent> {
        let events = self.notes.iter().filter_map(|(&(_, pitch), &(source, note))| {
            (!matches!(note, Note::PendingOn(_)))
                .then_some(NoteEvent::Off { source, pitch })
        }).collect();
        self.notes.clear();
        events
    }

    pub(crate) fn clear_source(&mut self, source: ControlSource) -> Vec<NoteEvent> {
        let mut events = Vec::new();
        self.notes.retain(|&(_, pitch), (candidate, note)| {
            if *candidate != source { return true; }
            if !matches!(*note, Note::PendingOn(_)) {
                events.push(NoteEvent::Off { source, pitch });
            }
            false
        });
        events
    }

    pub(crate) fn restore_failed_off(&mut self, source: ControlSource, pitch: u8) {
        self.notes.insert((source.index(), pitch), (source, Note::Sounding));
    }

    pub(crate) fn forget_failed_on(&mut self, source: ControlSource, pitch: u8) {
        self.notes.remove(&(source.index(), pitch));
    }

    fn quantizing(&self) -> bool { self.config.enabled && self.clock_running }

    fn bypass(&mut self) -> Vec<NoteEvent> {
        self.notes.retain(|_, (_, note)| !matches!(note, Note::PendingOn(_)));
        for (_, note) in self.notes.values_mut() {
            if matches!(note, Note::PendingRetrigger(_)) { *note = Note::Sounding; }
        }
        self.flush_offs()
    }

    fn flush_offs(&mut self) -> Vec<NoteEvent> {
        let mut events = Vec::new();
        self.notes.retain(|&(_, pitch), (source, note)| {
            if *note == Note::PendingOff {
                events.push(NoteEvent::Off { source: *source, pitch });
                false
            } else {
                true
            }
        });
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ControlSource::{Pmp, Touchpad};
    use NoteEvent::{Off, On};

    fn config(release: bool) -> QuantizerConfig {
        QuantizerConfig { enabled: true, subdivision: 16, quantize_release: release }
    }

    fn active(release: bool) -> NoteState {
        let mut state = NoteState::new(config(release)).unwrap();
        assert!(state.set_clock_running(true).is_empty());
        state
    }

    #[test]
    fn configuration_validation_and_defaults() {
        assert_eq!(QuantizerConfig::default(), QuantizerConfig {
            enabled: false, subdivision: 16, quantize_release: false,
        });
        for subdivision in [4, 8, 16, 32, 64] {
            assert!(QuantizerConfig { subdivision, ..config(false) }.validate().is_ok());
        }
        for subdivision in [0, 1, 3, 5, 65, u16::MAX] {
            assert!(QuantizerConfig { subdivision, ..config(false) }.validate().is_err());
        }
        assert!(NoteState::new(QuantizerConfig { subdivision: 0, ..config(false) }).is_err());
    }

    #[test]
    fn sources_are_independent_and_emission_is_ordered() {
        let mut state = active(true);
        state.note_on(Pmp, 60, 90);
        state.note_on(Touchpad, 64, 80);
        state.note_on(Touchpad, 60, 70);
        assert_eq!(state.boundary(), vec![
            On { source: Touchpad, pitch: 60, velocity: 70 },
            On { source: Touchpad, pitch: 64, velocity: 80 },
            On { source: Pmp, pitch: 60, velocity: 90 },
        ]);
        state.note_off(Touchpad, 60);
        state.note_off(Pmp, 60);
        state.note_on(Pmp, 61, 100);
        assert_eq!(state.boundary(), vec![
            Off { source: Touchpad, pitch: 60 },
            Off { source: Pmp, pitch: 60 },
            On { source: Pmp, pitch: 61, velocity: 100 },
        ]);
        assert_eq!(state.clear(), vec![Off { source: Touchpad, pitch: 64 }, Off { source: Pmp, pitch: 61 }]);
    }

    #[test]
    fn rapid_notes_and_repeated_requests_never_double() {
        let mut state = active(true);
        state.note_on(Touchpad, 60, 50);
        state.note_on(Touchpad, 60, 100);
        state.note_off(Touchpad, 60);
        state.note_off(Touchpad, 60);
        assert!(state.boundary().is_empty());
        state.note_on(Touchpad, 60, 80);
        assert_eq!(state.boundary(), vec![On { source: Touchpad, pitch: 60, velocity: 80 }]);
        assert_eq!(state.note_on(Touchpad, 60, 90), None);
        state.note_off(Touchpad, 60);
        state.note_off(Touchpad, 60);
        state.note_on(Touchpad, 60, 100);
        assert!(state.boundary().is_empty());
        state.note_off(Touchpad, 60);
        assert_eq!(state.boundary(), vec![Off { source: Touchpad, pitch: 60 }]);
        assert!(state.boundary().is_empty());
        assert_eq!(state.note_off(Touchpad, 60), None);
    }

    #[test]
    fn release_modes() {
        let mut state = active(false);
        state.note_on(Touchpad, 60, 100);
        state.boundary();
        assert_eq!(state.note_off(Touchpad, 60), Some(Off { source: Touchpad, pitch: 60 }));
        let mut state = active(true);
        state.note_on(Touchpad, 60, 100);
        state.boundary();
        state.note_off(Touchpad, 60);
        state.note_on(Pmp, 61, 100);
        assert_eq!(state.boundary(), vec![Off { source: Touchpad, pitch: 60 }, On { source: Pmp, pitch: 61, velocity: 100 }]);
    }

    #[test]
    fn stop_cancels_pending_ons_and_flushes_offs() {
        let mut state = active(true);
        state.note_on(Touchpad, 60, 100);
        state.note_on(Pmp, 61, 90);
        state.boundary();
        state.note_off(Touchpad, 60);
        state.note_on(Touchpad, 62, 80);
        let events = state.set_clock_running(false);
        assert_eq!(events, vec![Off { source: Touchpad, pitch: 60 }]);
        assert_eq!(state.note_on(Touchpad, 63, 70), Some(On { source: Touchpad, pitch: 63, velocity: 70 }));
        assert_eq!(state.note_off(Pmp, 61), Some(Off { source: Pmp, pitch: 61 }));
        state.set_clock_running(true);
        assert!(state.boundary().is_empty());
        assert_eq!(state.clear(), vec![Off { source: Touchpad, pitch: 63 }]);
    }

    #[test]
    fn clear_and_bypass_are_safe_and_idempotent() {
        let mut state = NoteState::new(config(true)).unwrap();
        assert_eq!(state.note_on(Pmp, 60, 90), Some(On { source: Pmp, pitch: 60, velocity: 90 }));
        assert_eq!(state.note_on(Pmp, 60, 90), None);
        state.set_clock_running(true);
        state.note_off(Pmp, 60);
        state.note_on(Touchpad, 61, 70);
        assert_eq!(state.clear(), vec![Off { source: Pmp, pitch: 60 }]);
        assert!(state.clear().is_empty());
        assert!(state.boundary().is_empty());
        assert_eq!(state.note_on(Touchpad, 128, 1), None);
        assert_eq!(state.note_on(Touchpad, 60, 128), None);
        state.note_on(Touchpad, 60, 1);
        state.note_on(Touchpad, 60, 0);
        assert!(state.boundary().is_empty());
    }

    #[test]
    fn retrigger_updates_pending_on_and_restarts_sounding_notes() {
        let mut state = active(true);
        assert!(state.retrigger(Touchpad, 60, 90, true).is_empty());
        state.note_on(Touchpad, 60, 20);
        assert!(state.retrigger(Touchpad, 60, 50, true).is_empty());
        assert_eq!(state.boundary(), vec![On { source: Touchpad, pitch: 60, velocity: 50 }]);
        assert!(state.retrigger(Touchpad, 60, 70, true).is_empty());
        assert!(state.retrigger(Touchpad, 60, 80, true).is_empty());
        assert_eq!(state.boundary(), vec![
            Off { source: Touchpad, pitch: 60 },
            On { source: Touchpad, pitch: 60, velocity: 80 },
        ]);
        assert!(state.boundary().is_empty());
        assert_eq!(state.retrigger(Touchpad, 60, 90, false), vec![
            Off { source: Touchpad, pitch: 60 },
            On { source: Touchpad, pitch: 60, velocity: 90 },
        ]);
        state.note_off(Touchpad, 60);
        state.retrigger(Touchpad, 60, 100, true);
        assert_eq!(state.boundary(), vec![
            Off { source: Touchpad, pitch: 60 },
            On { source: Touchpad, pitch: 60, velocity: 100 },
        ]);
    }

    #[test]
    fn retrigger_cancellation_and_clock_loss_do_not_create_ghosts() {
        let mut state = active(true);
        state.note_on(Touchpad, 60, 20);
        assert_eq!(state.retrigger(Touchpad, 60, 30, false), vec![
            On { source: Touchpad, pitch: 60, velocity: 30 },
        ]);
        state.retrigger(Touchpad, 60, 40, true);
        state.note_off(Touchpad, 60);
        assert_eq!(state.boundary(), vec![Off { source: Touchpad, pitch: 60 }]);
        state.note_on(Pmp, 61, 50);
        state.boundary();
        state.retrigger(Pmp, 61, 60, true);
        assert!(state.set_clock_running(false).is_empty());
        assert_eq!(state.retrigger(Pmp, 61, 70, true), vec![
            Off { source: Pmp, pitch: 61 },
            On { source: Pmp, pitch: 61, velocity: 70 },
        ]);
        state.set_clock_running(true);
        assert!(state.boundary().is_empty());
        assert_eq!(state.clear(), vec![Off { source: Pmp, pitch: 61 }]);
    }

    #[test]
    fn drone_latches_immediately_and_releases_without_quantization() {
        let mut state = active(true);
        state.note_on(Touchpad, 60, 75);
        assert_eq!(state.drone_on(Touchpad, 60, 127),
            Some(On { source: Touchpad, pitch: 60, velocity: 75 }));
        assert!(state.boundary().is_empty());
        assert_eq!(state.note_off(Touchpad, 60), Some(Off { source: Touchpad, pitch: 60 }));
        assert_eq!(state.drone_on(Touchpad, 60, 90), Some(On { source: Touchpad, pitch: 60, velocity: 90 }));
        assert_eq!(state.clear(), vec![Off { source: Touchpad, pitch: 60 }]);
    }
}
