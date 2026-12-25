//! Deterministic step-pattern and note-selection model.

use std::time::Duration;

pub const ROWS: usize = 5;
pub const STEPS: usize = 64;
pub const WINDOW_STEPS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClockSource {
    #[default]
    Internal,
    Midi,
    Jack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GateSource {
    #[default]
    Fixed,
    X,
    Y,
    XInverted,
    YInverted,
}

impl GateSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed", Self::X => "X", Self::Y => "Y",
            Self::XInverted => "X inverted", Self::YInverted => "Y inverted",
        }
    }

    pub fn stepped(self, delta: i32) -> Self {
        let current = match self {
            Self::Fixed => 0, Self::X => 1, Self::Y => 2,
            Self::XInverted => 3, Self::YInverted => 4,
        };
        [Self::Fixed, Self::X, Self::Y, Self::XInverted, Self::YInverted]
            [(current + delta).rem_euclid(5) as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoteMode {
    #[default]
    Literal,
    Cyclic,
}

impl NoteMode {
    pub fn label(self) -> &'static str {
        match self { Self::Literal => "Literal", Self::Cyclic => "Cyclic" }
    }

    pub fn toggled(self) -> Self {
        match self { Self::Literal => Self::Cyclic, Self::Cyclic => Self::Literal }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArpeggiatorConfig {
    pub clock: ClockSource,
    pub bpm: u16,
    pub subdivision: u16,
    pub gate: u8,
}

impl Default for ArpeggiatorConfig {
    fn default() -> Self {
        Self { clock: ClockSource::Internal, bpm: 120, subdivision: 16, gate: 80 }
    }
}

impl ArpeggiatorConfig {
    pub fn validate(self) -> Result<(), &'static str> {
        InternalClock::new(self.bpm, self.subdivision)?;
        if !(1..=100).contains(&self.gate) { return Err("Gate must be 1-100%"); }
        Ok(())
    }
}

pub fn editor_cell(key_code: u16) -> Option<(usize, usize)> {
    crate::ROW_KEY_CODES.iter().enumerate().find_map(|(row, keys)| {
        keys.iter().take(WINDOW_STEPS).position(|code| *code == key_code).map(|column| (row, column))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pattern {
    rows: [u64; ROWS],
    muted_rows: [u64; ROWS],
}

impl Pattern {
    pub fn from_rows(rows: [u64; ROWS]) -> Self { Self { rows, muted_rows: [0; ROWS] } }
    pub fn from_rows_and_muted(rows: [u64; ROWS], muted_rows: [u64; ROWS]) -> Self {
        Self { rows, muted_rows }
    }
    pub fn rows(self) -> [u64; ROWS] { self.rows }
    pub fn muted_rows(self) -> [u64; ROWS] { self.muted_rows }

    pub fn get(self, row: usize, step: usize) -> Option<bool> {
        (row < ROWS && step < STEPS).then(|| self.rows[row] & (1u64 << step) != 0)
    }

    pub fn muted(self, row: usize, step: usize) -> Option<bool> {
        (row < ROWS && step < STEPS).then(|| self.muted_rows[row] & (1u64 << step) != 0)
    }

    pub fn occupied_steps(self) -> u64 {
        self.rows.into_iter().chain(self.muted_rows).fold(0, |all, row| all | row)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedPattern {
    pub id: u64,
    pub name: String,
    pub pattern: Pattern,
}

pub fn validate_patterns(patterns: &[SavedPattern]) -> Result<(), String> {
    for (index, pattern) in patterns.iter().enumerate() {
        if pattern.id == 0 { return Err("Pattern ID must be nonzero".into()); }
        if pattern.pattern.rows.iter().zip(pattern.pattern.muted_rows).any(|(row, muted)| row & muted != 0) {
            return Err(format!("Pattern '{}' has overlapping muted and active notes", pattern.name));
        }
        if pattern.name.trim().is_empty() || pattern.name.trim() != pattern.name
            || pattern.name.chars().count() > 40 || pattern.name.chars().any(char::is_control)
        {
            return Err("Pattern name must contain 1-40 printable characters".into());
        }
        if patterns[..index].iter().any(|other|
            other.id == pattern.id || other.name.eq_ignore_ascii_case(&pattern.name))
        {
            return Err(format!("Pattern '{}' has a duplicate ID or name", pattern.name));
        }
    }
    Ok(())
}

/// A live edit is committed only after the caller has persisted it successfully.
#[derive(Debug, Clone)]
pub struct PatternEdit {
    saved: SavedPattern,
    live: Pattern,
    name: String,
}

impl PatternEdit {
    pub fn new(saved: SavedPattern) -> Result<Self, String> {
        validate_patterns(std::slice::from_ref(&saved))?;
        Ok(Self { live: saved.pattern, name: saved.name.clone(), saved })
    }

    pub fn id(&self) -> u64 { self.saved.id }
    pub fn name(&self) -> &str { &self.name }
    pub fn persisted(&self) -> &SavedPattern { &self.saved }
    pub fn live(&self) -> Pattern { self.live }
    pub fn is_dirty(&self) -> bool { self.live != self.saved.pattern || self.name != self.saved.name }
    pub fn rename(&mut self, name: String) { self.name = name; }
    pub fn toggle(&mut self, row: usize, step: usize) -> Result<bool, &'static str> {
        self.live.toggle(row, step)
    }
    pub fn toggle_mute(&mut self, row: usize, step: usize) -> Result<(), &'static str> {
        self.live.toggle_mute(row, step)
    }
    pub fn pending_save(&self) -> SavedPattern {
        SavedPattern { pattern: self.live, name: self.name.clone(), ..self.saved.clone() }
    }
    pub fn persist(&mut self, write: impl FnOnce(&SavedPattern) -> Result<(), String>) -> Result<(), String> {
        let snapshot = self.pending_save();
        write(&snapshot)?;
        self.saved = snapshot;
        Ok(())
    }
    pub fn saved(&mut self, persisted: &SavedPattern) -> Result<(), &'static str> {
        if *persisted != self.pending_save() { return Err("Saved pattern does not match the live edit"); }
        self.saved = persisted.clone();
        Ok(())
    }
    pub fn discard(&mut self) { self.live = self.saved.pattern; self.name = self.saved.name.clone(); }
}

#[derive(Debug)]
pub struct PatternEditor {
    edit: PatternEdit,
    offset: usize,
    held: Vec<(usize, u16)>,
}

impl PatternEditor {
    pub fn new(edit: PatternEdit) -> Self {
        Self { edit, offset: 0, held: Vec::new() }
    }

    pub fn edit(&self) -> &PatternEdit { &self.edit }
    pub fn edit_mut(&mut self) -> &mut PatternEdit { &mut self.edit }
    pub fn offset(&self) -> usize { self.offset }

    pub fn scroll(&mut self, steps: i32) {
        self.offset = self.offset.saturating_add_signed(steps as isize).min(STEPS - WINDOW_STEPS);
    }

    /// Returns whether the key belongs to the editor grid.
    pub fn key(&mut self, keyboard: usize, code: u16, down: bool) -> Result<bool, &'static str> {
        self.key_with_selector(keyboard, code, down, false)
    }

    pub fn key_with_selector(&mut self, keyboard: usize, code: u16, down: bool, selector: bool) -> Result<bool, &'static str> {
        if keyboard >= 2 { return Err("Invalid keyboard"); }
        let Some((row, column)) = editor_cell(code) else { return Ok(false) };
        let key = (keyboard, code);
        if down {
            if !self.held.contains(&key) {
                self.held.push(key);
                if selector {
                    self.edit.toggle_mute(row, self.offset + column)?;
                } else {
                    self.edit.toggle(row, self.offset + column)?;
                }
            }
        } else {
            self.held.retain(|held| *held != key);
        }
        Ok(true)
    }

    pub fn release_keys(&mut self) { self.held.clear(); }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorTransition {
    Select { player: usize, pattern_id: u64 },
    Create { player: usize },
    Close,
    Instrument,
    Mapping,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsavedDecision {
    Save,
    Discard,
    Cancel,
}

#[derive(Debug)]
pub struct EditorSession {
    editor: PatternEditor,
    creating: bool,
    pending: Option<EditorTransition>,
}

impl EditorSession {
    pub fn new(editor: PatternEditor, creating: bool) -> Self {
        Self { editor, creating, pending: None }
    }

    pub fn editor(&self) -> &PatternEditor { &self.editor }
    pub fn editor_mut(&mut self) -> &mut PatternEditor { &mut self.editor }
    pub fn is_dirty(&self) -> bool { self.creating || self.editor.edit().is_dirty() }
    pub fn is_creating(&self) -> bool { self.creating }
    pub fn pending(&self) -> Option<EditorTransition> { self.pending }

    pub fn save(&mut self, write: impl FnOnce(&mut PatternEdit, bool) -> Result<(), String>) -> Result<(), String> {
        write(self.editor.edit_mut(), self.creating)?;
        if self.editor.edit().is_dirty() {
            return Err("Pattern write did not commit the edit".into());
        }
        self.creating = false;
        Ok(())
    }

    pub fn request(&mut self, transition: EditorTransition) -> Result<Option<EditorTransition>, &'static str> {
        if self.pending.is_some() { return Err("A pattern save is already in progress"); }
        if let EditorTransition::Select { player, pattern_id } = transition {
            if player >= 2 || pattern_id == 0 { return Err("Invalid pattern selection"); }
        }
        if let EditorTransition::Create { player } = transition {
            if player >= 2 { return Err("Invalid pattern player"); }
        }
        if self.is_dirty() {
            self.pending = Some(transition);
            Ok(None)
        } else {
            Ok(Some(transition))
        }
    }

    pub fn resolve(
        &mut self,
        decision: UnsavedDecision,
        write: impl FnOnce(&mut PatternEdit, bool) -> Result<(), String>,
    ) -> Result<Option<EditorTransition>, String> {
        let transition = self.pending.ok_or("No pattern transition is pending")?;
        match decision {
            UnsavedDecision::Save => self.save(write)?,
            UnsavedDecision::Discard => self.editor.edit_mut().discard(),
            UnsavedDecision::Cancel => {
                self.pending = None;
                return Ok(None);
            }
        }
        self.pending = None;
        Ok(Some(transition))
    }
}

impl Pattern {
    pub fn toggle(&mut self, row: usize, step: usize) -> Result<bool, &'static str> {
        if row >= ROWS || step >= STEPS { return Err("Pattern cell is out of bounds"); }
        let bit = 1u64 << step;
        if self.muted_rows[row] & bit != 0 {
            self.muted_rows[row] &= !bit;
        } else {
            self.rows[row] ^= bit;
        }
        Ok(self.rows[row] & bit != 0)
    }

    pub fn toggle_mute(&mut self, row: usize, step: usize) -> Result<(), &'static str> {
        if row >= ROWS || step >= STEPS { return Err("Pattern cell is out of bounds"); }
        let bit = 1u64 << step;
        if self.muted_rows[row] & bit != 0 {
            self.muted_rows[row] &= !bit;
            self.rows[row] |= bit;
        } else {
            self.rows[row] &= !bit;
            self.muted_rows[row] |= bit;
        }
        Ok(())
    }

    pub fn len(self) -> usize {
        STEPS - self.occupied_steps().leading_zeros() as usize
    }

    pub fn is_empty(self) -> bool { self.len() == 0 }
}

/// A metronome timeline independent of the thread that waits for its deadlines.
/// Deadlines are computed from the origin rather than accumulated, avoiding drift.
#[derive(Debug)]
pub struct InternalClock {
    bpm: u16,
    subdivision: u16,
    origin: Option<Duration>,
    next_step: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockStep {
    pub index: u64,
    pub at: Duration,
    pub duration: Duration,
}

impl InternalClock {
    pub fn new(bpm: u16, subdivision: u16) -> Result<Self, &'static str> {
        if !(20..=300).contains(&bpm) {
            return Err("Internal tempo must be 20-300 BPM");
        }
        if !matches!(subdivision, 4 | 8 | 16 | 32 | 64) {
            return Err("Internal subdivision must be 1/4, 1/8, 1/16, 1/32 or 1/64");
        }
        Ok(Self { bpm, subdivision, origin: None, next_step: 0 })
    }

    pub fn start(&mut self, at: Duration) {
        self.origin = Some(at);
        self.next_step = 0;
    }

    pub fn stop(&mut self) {
        self.origin = None;
    }

    fn deadline(&self, origin: Duration, index: u64) -> Result<Duration, &'static str> {
        let numerator = u128::from(index) * 240_000_000_000u128;
        let denominator = u128::from(self.bpm) * u128::from(self.subdivision);
        let nanos = numerator / denominator;
        let seconds = u64::try_from(nanos / 1_000_000_000).map_err(|_| "Clock deadline overflow")?;
        let offset = Duration::new(seconds, (nanos % 1_000_000_000) as u32);
        origin.checked_add(offset).ok_or("Clock deadline overflow")
    }

    pub fn next_deadline(&self) -> Result<Option<Duration>, &'static str> {
        self.origin.map(|origin| self.deadline(origin, self.next_step)).transpose()
    }

    /// Returns only the newest due step; missed steps are not replayed in a burst.
    pub fn poll(&mut self, now: Duration) -> Result<Option<ClockStep>, &'static str> {
        let Some(origin) = self.origin else { return Ok(None) };
        let Some(elapsed) = now.checked_sub(origin) else { return Ok(None) };
        if now < self.deadline(origin, self.next_step)? { return Ok(None); }

        let denominator = u128::from(self.bpm) * u128::from(self.subdivision);
        let index = ((elapsed.as_nanos() + 1) * denominator - 1) / 240_000_000_000u128;
        let index = u64::try_from(index).map_err(|_| "Clock step overflow")?;
        let next = index.checked_add(1).ok_or("Clock step overflow")?;
        let at = self.deadline(origin, index)?;
        let duration = self.deadline(origin, next)? - at;
        self.next_step = next;
        Ok(Some(ClockStep { index, at, duration }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldNote {
    pub key: u16,
    pub pitch: u8,
    pub velocity: u8,
}

pub(crate) const SHARED_SECONDARY_KEY: u16 = 0x100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteEvent {
    On { pitch: u8, velocity: u8 },
    Off { pitch: u8 },
}

#[derive(Debug, Default)]
pub struct Player {
    held: Vec<HeldNote>,
    drone: Vec<HeldNote>,
    sounding: Vec<HeldNote>,
    gate_ends_at: Option<Duration>,
    active_step: Option<usize>,
    note_mode: NoteMode,
}

impl Player {
    pub fn held(&self) -> &[HeldNote] { &self.held }
    pub(crate) fn drone(&self) -> &[HeldNote] { &self.drone }
    pub fn active_step(&self) -> Option<usize> { self.active_step }
    pub(crate) fn gate_deadline(&self) -> Option<Duration> { self.gate_ends_at }
    pub(crate) fn set_note_mode(&mut self, mode: NoteMode) { self.note_mode = mode; }

    pub fn press(&mut self, note: HeldNote) -> Result<(), &'static str> {
        if note.pitch > 127 || note.velocity == 0 || note.velocity > 127 {
            return Err("Note pitch and velocity must be valid MIDI values");
        }
        if !self.held.iter().any(|held| held.key == note.key) { self.held.push(note); }
        Ok(())
    }

    pub fn update(&mut self, note: HeldNote) -> Result<Vec<NoteEvent>, &'static str> {
        if note.pitch > 127 || note.velocity == 0 || note.velocity > 127 {
            return Err("Note pitch and velocity must be valid MIDI values");
        }
        let held = self.held.iter_mut().find(|held| held.key == note.key).ok_or("Key is not held")?;
        let old_pitch = held.pitch;
        *held = note;
        if old_pitch == note.pitch || self.drone.iter().any(|drone| drone.pitch == old_pitch) {
            return Ok(Vec::new());
        }
        let Some(index) = self.sounding.iter().position(|sounding| sounding.key == note.key && sounding.pitch == old_pitch) else {
            return Ok(Vec::new());
        };
        let old_pitch = self.sounding.remove(index).pitch;
        if self.sounding.iter().any(|sounding| sounding.pitch == old_pitch) {
            Ok(Vec::new())
        } else {
            Ok(vec![NoteEvent::Off { pitch: old_pitch }])
        }
    }

    pub fn release(&mut self, key: u16) -> Vec<NoteEvent> {
        let Some(index) = self.held.iter().position(|note| note.key == key) else { return Vec::new() };
        let note = self.held.remove(index);
        if self.drone.iter().any(|drone| drone.pitch == note.pitch) { return Vec::new(); }
        let Some(index) = self.sounding.iter().position(|sounding| sounding.key == key && sounding.pitch == note.pitch) else {
            return Vec::new();
        };
        let pitch = self.sounding.remove(index).pitch;
        if self.sounding.iter().any(|note| note.pitch == pitch) { return Vec::new(); }
        // In the shared arp, either keyboard may continue holding the same pitch.
        if let Some(replacement) = self.held.iter().find(|held| {
            held.pitch == pitch && (held.key ^ note.key) & SHARED_SECONDARY_KEY != 0
        }).copied() {
            self.sounding.push(replacement);
            return Vec::new();
        }
        vec![NoteEvent::Off { pitch }]
    }

    pub fn stop(&mut self) -> Vec<NoteEvent> {
        self.gate_ends_at = None;
        self.active_step = None;
        self.release_sounding()
    }

    pub fn clear(&mut self) -> Vec<NoteEvent> {
        self.held.clear();
        self.drone.clear();
        self.stop()
    }

    pub(crate) fn latch_drone(&mut self) -> Vec<NoteEvent> {
        self.drone = self.held.iter().copied()
            .filter(|note| !self.drone.iter().any(|old| old.pitch == note.pitch)).collect();
        self.release_unowned()
    }

    pub(crate) fn clear_drone(&mut self) -> Vec<NoteEvent> {
        self.drone.clear();
        self.release_unowned()
    }

    fn release_unowned(&mut self) -> Vec<NoteEvent> {
        let mut removed = Vec::new();
        self.sounding.retain(|note| {
            let owned = self.drone.iter().any(|drone| drone.pitch == note.pitch)
                || self.held.iter().any(|held| held.key == note.key && held.pitch == note.pitch);
            if !owned && !removed.contains(&note.pitch) { removed.push(note.pitch); }
            owned
        });
        removed.into_iter().filter(|pitch| !self.sounding.iter().any(|note| note.pitch == *pitch))
            .map(|pitch| NoteEvent::Off { pitch }).collect()
    }

    pub fn advance(&mut self, now: Duration) -> Vec<NoteEvent> {
        if self.gate_ends_at.is_some_and(|deadline| now >= deadline) {
            self.gate_ends_at = None;
            self.release_sounding()
        } else { Vec::new() }
    }

    fn release_sounding(&mut self) -> Vec<NoteEvent> {
        let mut events = Vec::new();
        for note in self.sounding.drain(..) {
            if !events.contains(&NoteEvent::Off { pitch: note.pitch }) {
                events.push(NoteEvent::Off { pitch: note.pitch });
            }
        }
        events
    }

    pub fn step(&mut self, pattern: Pattern, index: usize, at: Duration, duration: Duration,
        gate_percent: u8, touch_active: bool) -> Result<Vec<NoteEvent>, &'static str>
    {
        self.step_with_duration(pattern, index, at, Some(duration), gate_percent, touch_active)
    }

    pub(crate) fn step_with_duration(&mut self, pattern: Pattern, index: usize, at: Duration,
        duration: Option<Duration>, gate_percent: u8, touch_active: bool) -> Result<Vec<NoteEvent>, &'static str>
    {
        if !(1..=100).contains(&gate_percent) || duration.is_some_and(|duration| duration.is_zero()) {
            return Err("Step duration must be positive and gate must be 1-100%");
        }
        let mut events = self.stop();
        if pattern.is_empty() { return Ok(events); }
        let step = index % pattern.len();
        self.active_step = Some(step);
        if touch_active {
            let mut notes: Vec<_> = self.drone.iter().chain(self.held.iter()
                .filter(|held| !self.drone.iter().any(|drone| drone.pitch == held.pitch))).copied().collect();
            notes.sort_by_key(|note| note.pitch);
            for row in 0..ROWS {
                let note = match self.note_mode {
                    NoteMode::Literal => notes.get(row),
                    NoteMode::Cyclic if !notes.is_empty() => notes.get(row % notes.len()),
                    NoteMode::Cyclic => None,
                };
                if let Some(note) = note.filter(|_| pattern.get(row, step) == Some(true)) {
                    if self.sounding.iter().any(|sounding| sounding.key == note.key && sounding.pitch == note.pitch) { continue; }
                    if !self.sounding.iter().any(|sounding| sounding.pitch == note.pitch) {
                        events.push(NoteEvent::On { pitch: note.pitch, velocity: note.velocity });
                    }
                    self.sounding.push(*note);
                }
            }
        }
        if let Some(duration) = duration { self.arm_gate(at, duration, gate_percent); }
        Ok(events)
    }

    pub(crate) fn arm_gate(&mut self, at: Duration, duration: Duration, gate_percent: u8) {
        if !self.sounding.is_empty() {
            let gate = duration.mul_f64(f64::from(gate_percent) / 100.0);
            self.gate_ends_at = Some(at.saturating_add(gate));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(key: u16) -> HeldNote {
        HeldNote { key, pitch: key as u8, velocity: 100 }
    }

    #[test]
    fn muted_cells_extend_the_loop_without_sounding_and_toggle_independently() {
        let mut pattern = Pattern::from_rows([1, 0, 0, 0, 0]);
        pattern.toggle_mute(0, 3).unwrap();
        assert_eq!(pattern.len(), 4);
        assert_eq!(pattern.muted(0, 3), Some(true));
        let mut player = Player::default();
        player.press(note(60)).unwrap();
        let duration = Duration::from_millis(100);
        assert_eq!(player.step(pattern, 0, Duration::ZERO, duration, 100, true).unwrap(),
            [NoteEvent::On { pitch: 60, velocity: 100 }]);
        assert_eq!(player.step(pattern, 3, duration, duration, 100, true).unwrap(),
            [NoteEvent::Off { pitch: 60 }]);
        assert_eq!(player.active_step(), Some(3));
        assert_eq!(player.step(pattern, 4, duration * 2, duration, 100, true).unwrap(),
            [NoteEvent::On { pitch: 60, velocity: 100 }]);
        pattern.toggle_mute(0, 0).unwrap();
        assert_eq!(pattern.get(0, 0), Some(false));
        pattern.toggle_mute(0, 0).unwrap();
        assert_eq!(pattern.get(0, 0), Some(true));
        pattern.toggle(0, 3).unwrap();
        assert_eq!(pattern.muted(0, 3), Some(false));
        assert_eq!(pattern.len(), 1);
        assert!(pattern.toggle_mute(ROWS, 0).is_err());
        assert!(pattern.toggle_mute(0, STEPS).is_err());
    }

    #[test]
    fn drone_plays_pattern_rows_rests_and_gates_after_keys_are_released() {
        let mut player = Player::default();
        player.press(note(60)).unwrap();
        player.press(note(64)).unwrap();
        assert!(player.latch_drone().is_empty());
        assert!(player.release(60).is_empty());
        assert!(player.release(64).is_empty());
        let pattern = Pattern::from_rows([1, 4, 0, 0, 0]);
        let duration = Duration::from_millis(100);
        assert_eq!(player.step(pattern, 0, Duration::ZERO, duration, 50, true).unwrap(),
            [NoteEvent::On { pitch: 60, velocity: 100 }]);
        assert!(player.advance(Duration::from_millis(49)).is_empty());
        assert_eq!(player.advance(Duration::from_millis(50)), [NoteEvent::Off { pitch: 60 }]);
        assert!(player.step(pattern, 1, duration, duration, 50, true).unwrap().is_empty());
        assert_eq!(player.step(pattern, 2, duration * 2, duration, 50, true).unwrap(),
            [NoteEvent::On { pitch: 64, velocity: 100 }]);
        assert_eq!(player.step(pattern, 3, duration * 3, duration, 50, true).unwrap(),
            [NoteEvent::Off { pitch: 64 }, NoteEvent::On { pitch: 60, velocity: 100 }]);
        assert_eq!(player.step(pattern, 0, duration * 4, duration, 50, false).unwrap(),
            [NoteEvent::Off { pitch: 60 }]);
        assert_eq!(player.step(pattern, 2, duration * 5, duration, 50, true).unwrap(),
            [NoteEvent::On { pitch: 64, velocity: 100 }]);
        assert_eq!(player.clear(), [NoteEvent::Off { pitch: 64 }]);
        assert!(player.step(pattern, 0, duration * 6, duration, 50, true).unwrap().is_empty());
    }

    #[test]
    fn drone_keeps_its_pitch_when_live_key_changes_and_can_be_replaced_or_cleared() {
        let mut player = Player::default();
        player.press(note(60)).unwrap();
        player.latch_drone();
        let chord = Pattern::from_rows([1, 1, 0, 0, 0]);
        let step = |player: &mut Player| player.step(chord, 0, Duration::ZERO, Duration::from_secs(1), 100, true).unwrap();
        assert_eq!(step(&mut player), [NoteEvent::On { pitch: 60, velocity: 100 }]);
        assert!(player.update(HeldNote { key: 60, pitch: 72, velocity: 90 }).unwrap().is_empty());
        assert_eq!(step(&mut player), [
            NoteEvent::Off { pitch: 60 },
            NoteEvent::On { pitch: 60, velocity: 100 },
            NoteEvent::On { pitch: 72, velocity: 90 },
        ]);
        assert_eq!(player.release(60), [NoteEvent::Off { pitch: 72 }]);
        player.press(note(64)).unwrap();
        assert_eq!(player.latch_drone(), [NoteEvent::Off { pitch: 60 }]);
        player.release(64);
        assert_eq!(step(&mut player), [NoteEvent::On { pitch: 64, velocity: 100 }]);
        assert_eq!(player.latch_drone(), [NoteEvent::Off { pitch: 64 }]);
        assert!(step(&mut player).is_empty());
        player.press(note(67)).unwrap();
        player.latch_drone();
        assert_eq!(step(&mut player), [NoteEvent::On { pitch: 67, velocity: 100 }]);
        player.press(note(67)).unwrap();
        assert!(player.latch_drone().is_empty());
        assert!(player.drone().is_empty());
        assert_eq!(player.release(67), [NoteEvent::Off { pitch: 67 }]);
    }

    #[test]
    fn cyclic_mode_wraps_rows_and_releases_duplicate_assignments_once() {
        let mut player = Player::default();
        let pattern = Pattern::from_rows([1, 2, 4, 8, 16]);
        let step = |player: &mut Player, index| player.step(pattern, index,
            Duration::ZERO, Duration::from_secs(1), 100, true).unwrap();
        assert!(step(&mut player, 0).is_empty());
        player.press(note(60)).unwrap();
        assert!(step(&mut player, 1).is_empty());
        player.set_note_mode(NoteMode::Cyclic);
        assert_eq!(step(&mut player, 1), [NoteEvent::On { pitch: 60, velocity: 100 }]);
        assert_eq!(player.release(60), [NoteEvent::Off { pitch: 60 }]);

        player.press(note(60)).unwrap();
        player.press(note(64)).unwrap();
        for (row, pitch) in [(0, 60), (1, 64), (2, 60), (3, 64), (4, 60)] {
            player.stop();
            assert_eq!(step(&mut player, row), [NoteEvent::On { pitch, velocity: 100 }]);
        }
        player.stop();
        let chord = Pattern::from_rows([1, 1, 1, 1, 1]);
        assert_eq!(player.step(chord, 0, Duration::ZERO, Duration::from_secs(1), 100, true).unwrap(),
            [NoteEvent::On { pitch: 60, velocity: 100 }, NoteEvent::On { pitch: 64, velocity: 100 }]);
        assert_eq!(player.release(60), [NoteEvent::Off { pitch: 60 }]);
        assert_eq!(player.release(64), [NoteEvent::Off { pitch: 64 }]);
        assert!(player.stop().is_empty());
        player.press(note(60)).unwrap();
        player.press(HeldNote { key: 61, pitch: 60, velocity: 100 }).unwrap();
        assert_eq!(player.step(chord, 0, Duration::ZERO, Duration::from_secs(1), 100, true).unwrap(),
            [NoteEvent::On { pitch: 60, velocity: 100 }]);
        assert!(player.release(60).is_empty());
        assert_eq!(player.release(61), [NoteEvent::Off { pitch: 60 }]);
    }

    #[test]
    fn pattern_length_follows_last_occupied_column_and_checks_bounds() {
        let mut pattern = Pattern::default();
        assert!(pattern.is_empty());
        pattern.toggle(4, 63).unwrap();
        assert_eq!(pattern.len(), 64);
        pattern.toggle(1, 3).unwrap();
        pattern.toggle(4, 63).unwrap();
        assert_eq!(pattern.len(), 4);
        assert_eq!(pattern.get(0, 64), None);
        assert!(pattern.toggle(5, 0).is_err());
    }

    #[test]
    fn pitch_order_chords_releases_and_gate_are_deterministic() {
        let mut player = Player::default();
        let mut pattern = Pattern::default();
        for row in 0..5 { pattern.toggle(row, 0).unwrap(); }
        for key in 60..66 { player.press(note(key)).unwrap(); }
        player.press(note(60)).unwrap();
        let step = player.step(pattern, 0, Duration::ZERO, Duration::from_millis(100), 80, true).unwrap();
        assert_eq!(step, (60..65).map(|pitch| NoteEvent::On { pitch, velocity: 100 }).collect::<Vec<_>>());
        assert_eq!(player.release(61), vec![NoteEvent::Off { pitch: 61 }]);
        assert!(player.advance(Duration::from_millis(79)).is_empty());
        assert_eq!(player.advance(Duration::from_millis(80)),
            [60, 62, 63, 64].map(|pitch| NoteEvent::Off { pitch }));
        let next = player.step(pattern, 1, Duration::from_millis(100), Duration::from_millis(100), 80, true).unwrap();
        assert_eq!(next, [60, 62, 63, 64, 65].map(|pitch| NoteEvent::On { pitch, velocity: 100 }));
        assert_eq!(player.clear().len(), 5);
        assert!(player.stop().is_empty());
    }

    #[test]
    fn editor_rows_follow_pitch_regardless_of_press_order() {
        let mut player = Player::default();
        for pitch in [67, 60, 72, 64] { player.press(note(pitch)).unwrap(); }
        let pattern = Pattern::from_rows([0b0001010000, 0b1010000000, 0, 0b0000001011, 0]);
        let expected = [Some(72), Some(72), None, Some(72), Some(60),
            None, Some(60), Some(64), None, Some(64)];
        for (index, pitch) in expected.into_iter().enumerate() {
            let events = player.step(pattern, index, Duration::from_secs(index as u64),
                Duration::from_secs(1), 80, true).unwrap();
            let actual: Vec<_> = events.into_iter().filter_map(|event| match event {
                NoteEvent::On { pitch, .. } => Some(pitch),
                NoteEvent::Off { .. } => None,
            }).collect();
            assert_eq!(actual, pitch.into_iter().collect::<Vec<_>>(), "step {index}");
        }
    }

    #[test]
    fn rows_resort_after_retuning_release_and_with_drone_in_cyclic_mode() {
        let mut player = Player::default();
        player.press(HeldNote { key: 1, pitch: 72, velocity: 80 }).unwrap();
        player.latch_drone();
        player.release(1);
        player.press(HeldNote { key: 2, pitch: 64, velocity: 90 }).unwrap();
        player.press(HeldNote { key: 3, pitch: 60, velocity: 100 }).unwrap();
        player.set_note_mode(NoteMode::Cyclic);
        let pattern = Pattern::from_rows([1, 2, 4, 8, 16]);
        let step = |player: &mut Player, index| {
            player.stop();
            player.step(pattern, index, Duration::ZERO, Duration::from_secs(1), 80, true).unwrap()
        };
        for (row, pitch, velocity) in [(0, 60, 100), (1, 64, 90), (2, 72, 80),
            (3, 60, 100), (4, 64, 90)] {
            assert_eq!(step(&mut player, row), [NoteEvent::On { pitch, velocity }]);
        }
        player.update(HeldNote { key: 3, pitch: 76, velocity: 100 }).unwrap();
        assert_eq!(step(&mut player, 0), [NoteEvent::On { pitch: 64, velocity: 90 }]);
        assert_eq!(step(&mut player, 2), [NoteEvent::On { pitch: 76, velocity: 100 }]);
        player.release(2);
        assert_eq!(step(&mut player, 0), [NoteEvent::On { pitch: 72, velocity: 80 }]);
        assert_eq!(step(&mut player, 2), [NoteEvent::On { pitch: 72, velocity: 80 }]);
    }

    #[test]
    fn rests_empty_pattern_and_inactive_touch_do_not_leave_notes_sounding() {
        let mut player = Player::default();
        player.press(note(60)).unwrap();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        pattern.toggle(1, 2).unwrap();
        let at = Duration::ZERO;
        let duration = Duration::from_millis(100);
        assert_eq!(player.step(pattern, 0, at, duration, 100, true).unwrap().len(), 1);
        assert_eq!(player.step(pattern, 1, duration, duration, 100, true).unwrap(),
            [NoteEvent::Off { pitch: 60 }]);
        assert!(player.step(pattern, 0, duration, duration, 80, false).unwrap().is_empty());
        assert!(player.step(Pattern::default(), 0, duration, duration, 80, true).unwrap().is_empty());
        assert!(player.step(pattern, 0, duration, duration, 0, true).is_err());
    }

    #[test]
    fn edits_are_live_but_remain_dirty_until_exact_snapshot_is_persisted() {
        let saved = SavedPattern { id: 1, name: "Arp".into(), pattern: Pattern::default() };
        let mut edit = PatternEdit::new(saved.clone()).unwrap();
        edit.toggle(2, 9).unwrap();
        assert_eq!(edit.live().get(2, 9), Some(true));
        assert!(edit.is_dirty());
        assert!(edit.saved(&saved).is_err());
        let snapshot = edit.pending_save();
        edit.toggle(1, 1).unwrap();
        assert!(edit.saved(&snapshot).is_err());
        edit.discard();
        assert_eq!(edit.live(), saved.pattern);
        edit.toggle(2, 9).unwrap();
        edit.saved(&snapshot).unwrap();
        assert!(!edit.is_dirty());
        edit.toggle(2, 9).unwrap();
        edit.discard();
        assert_eq!(edit.live(), snapshot.pattern);
    }

    #[test]
    fn failed_write_keeps_live_edits_dirty_and_discardable() {
        let saved = SavedPattern { id: 1, name: "Arp".into(), pattern: Pattern::default() };
        let mut edit = PatternEdit::new(saved.clone()).unwrap();
        edit.toggle(4, 63).unwrap();
        assert_eq!(edit.persist(|_| Err("disk full".into())), Err("disk full".into()));
        assert!(edit.is_dirty());
        assert_eq!(edit.live().get(4, 63), Some(true));
        let mut written = None;
        edit.persist(|snapshot| { written = Some(snapshot.clone()); Ok(()) }).unwrap();
        assert!(!edit.is_dirty());
        edit.toggle(0, 0).unwrap();
        edit.discard();
        assert_eq!(edit.live(), written.unwrap().pattern);
    }

    #[test]
    fn editor_uses_physical_grid_scrolls_by_one_and_ignores_repeats() {
        let saved = SavedPattern { id: 1, name: "Arp".into(), pattern: Pattern::default() };
        let mut editor = PatternEditor::new(PatternEdit::new(saved).unwrap());
        assert_eq!(editor_cell(0x5A), Some((0, 0)));
        assert_eq!(editor_cell(0x79), Some((4, 9)));
        assert_eq!(editor_cell(0x7A), None);
        assert!(editor.key(0, 0x5A, true).unwrap());
        assert!(editor.key(0, 0x5A, true).unwrap());
        assert_eq!(editor.edit().live().get(0, 0), Some(true));
        editor.scroll(1);
        assert!(editor.key(0, 0x5A, true).unwrap());
        assert_eq!(editor.edit().live().get(0, 1), Some(false));
        editor.key(0, 0x5A, false).unwrap();
        editor.key(1, 0x5A, true).unwrap();
        assert_eq!(editor.edit().live().get(0, 1), Some(true));
        editor.scroll(100);
        assert_eq!(editor.offset(), 54);
        editor.key(0, 0x79, true).unwrap();
        assert_eq!(editor.edit().live().get(4, 63), Some(true));
        editor.scroll(-100);
        assert_eq!(editor.offset(), 0);
        assert!(editor.key(2, 0x5A, true).is_err());
    }

    #[test]
    fn unsaved_transition_can_be_cancelled_discarded_or_saved_without_losing_errors() {
        let saved = SavedPattern { id: 1, name: "Arp".into(), pattern: Pattern::default() };
        let editor = PatternEditor::new(PatternEdit::new(saved.clone()).unwrap());
        let mut session = EditorSession::new(editor, true);
        assert!(session.is_dirty());
        assert_eq!(session.request(EditorTransition::Close), Ok(None));
        assert_eq!(session.resolve(UnsavedDecision::Cancel, |_, _| unreachable!()).unwrap(), None);
        session.editor_mut().key(0, 0x5A, true).unwrap();
        assert_eq!(session.request(EditorTransition::Quit), Ok(None));
        assert!(session.resolve(UnsavedDecision::Save, |_, _| Err("disk full".into())).is_err());
        assert_eq!(session.pending(), Some(EditorTransition::Quit));
        assert!(session.is_dirty());
        assert_eq!(session.editor().edit().live().get(0, 0), Some(true));
        let transition = session.resolve(UnsavedDecision::Save, |edit, creating| {
            assert!(creating);
            edit.persist(|_| Ok(()))
        }).unwrap();
        assert_eq!(transition, Some(EditorTransition::Quit));
        assert!(!session.is_dirty());
        session.editor_mut().key(0, 0x58, true).unwrap();
        assert_eq!(session.request(EditorTransition::Select { player: 1, pattern_id: 2 }), Ok(None));
        assert_eq!(session.resolve(UnsavedDecision::Discard, |_, _| unreachable!()).unwrap(),
            Some(EditorTransition::Select { player: 1, pattern_id: 2 }));
        assert_eq!(session.editor().edit().live().get(0, 1), Some(false));
    }

    #[test]
    fn pattern_names_and_stable_ids_must_be_valid_and_unique() {
        let one = SavedPattern { id: 1, name: "A".into(), pattern: Pattern::default() };
        let mut other = SavedPattern { id: 2, name: "a".into(), pattern: Pattern::default() };
        assert!(validate_patterns(&[one.clone(), other.clone()]).is_err());
        other.name = "B".into();
        assert!(validate_patterns(&[one.clone(), other.clone()]).is_ok());
        other.id = one.id;
        assert!(validate_patterns(&[one, other]).is_err());
    }

    #[test]
    fn shared_pitch_ownership_only_includes_notes_active_in_the_step() {
        let mut player = Player::default();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        let first = HeldNote { key: 1, pitch: 60, velocity: 100 };
        let second = HeldNote { key: 2, ..first };
        player.press(first).unwrap();
        player.press(second).unwrap();
        assert_eq!(player.step(pattern, 0, Duration::ZERO, Duration::from_secs(1), 80, true).unwrap(),
            vec![NoteEvent::On { pitch: 60, velocity: 100 }]);
        assert_eq!(player.release(1), vec![NoteEvent::Off { pitch: 60 }]);
        assert!(player.advance(Duration::from_secs(1)).is_empty());

        player.clear();
        player.press(first).unwrap();
        player.press(second).unwrap();
        pattern.toggle(1, 0).unwrap();
        assert_eq!(player.step(pattern, 0, Duration::ZERO, Duration::from_secs(1), 80, true).unwrap().len(), 1);
        assert!(player.release(1).is_empty());
        assert_eq!(player.release(2), vec![NoteEvent::Off { pitch: 60 }]);
        assert!(player.stop().is_empty());
    }

    #[test]
    fn gate_and_stop_send_one_note_off_for_shared_pitch() {
        let mut player = Player::default();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        pattern.toggle(1, 0).unwrap();
        player.press(HeldNote { key: 1, pitch: 60, velocity: 100 }).unwrap();
        player.press(HeldNote { key: 2, pitch: 60, velocity: 100 }).unwrap();
        let duration = Duration::from_millis(100);
        player.step(pattern, 0, Duration::ZERO, duration, 80, true).unwrap();
        assert_eq!(player.advance(Duration::from_millis(80)), vec![NoteEvent::Off { pitch: 60 }]);
        player.step(pattern, 0, duration, duration, 80, true).unwrap();
        assert_eq!(player.stop(), vec![NoteEvent::Off { pitch: 60 }]);
    }

    #[test]
    fn retuning_releases_old_pitch_and_preserves_held_order() {
        let mut player = Player::default();
        let mut pattern = Pattern::default();
        pattern.toggle(0, 0).unwrap();
        pattern.toggle(1, 0).unwrap();
        player.press(HeldNote { key: 1, pitch: 60, velocity: 100 }).unwrap();
        player.press(HeldNote { key: 2, pitch: 60, velocity: 100 }).unwrap();
        player.step(pattern, 0, Duration::ZERO, Duration::from_secs(1), 80, true).unwrap();
        assert!(player.update(HeldNote { key: 1, pitch: 62, velocity: 90 }).unwrap().is_empty());
        assert_eq!(player.update(HeldNote { key: 2, pitch: 64, velocity: 70 }).unwrap(),
            vec![NoteEvent::Off { pitch: 60 }]);
        let next = player.step(pattern, 0, Duration::from_secs(1), Duration::from_secs(1), 80, true).unwrap();
        assert_eq!(next, vec![NoteEvent::On { pitch: 62, velocity: 90 }, NoteEvent::On { pitch: 64, velocity: 70 }]);
        assert!(player.update(HeldNote { key: 3, pitch: 60, velocity: 100 }).is_err());
    }

    #[test]
    fn internal_clock_uses_absolute_deadlines_and_skips_missed_steps() {
        let mut clock = InternalClock::new(123, 16).unwrap();
        let origin = Duration::from_secs(2);
        assert_eq!(clock.poll(origin).unwrap(), None);
        clock.start(origin);
        let first = clock.poll(origin).unwrap().unwrap();
        assert_eq!(first.index, 0);
        assert_eq!(first.at, origin);
        assert_eq!(clock.poll(origin).unwrap(), None);
        let deadline = clock.next_deadline().unwrap().unwrap();
        assert_eq!(clock.poll(deadline - Duration::from_nanos(1)).unwrap(), None);
        assert_eq!(clock.poll(deadline).unwrap().unwrap().index, 1);
        let late = clock.poll(origin + Duration::from_secs(60)).unwrap().unwrap();
        assert_eq!(late.index, 492);
        assert_eq!(late.at, origin + Duration::from_secs(60));
        assert_eq!(clock.poll(origin + Duration::from_secs(60)).unwrap(), None);
        clock.stop();
        assert_eq!(clock.next_deadline().unwrap(), None);
        assert_eq!(clock.poll(origin + Duration::from_secs(61)).unwrap(), None);
        clock.start(origin + Duration::from_secs(61));
        assert_eq!(clock.poll(origin + Duration::from_secs(61)).unwrap().unwrap().index, 0);
    }

    #[test]
    fn internal_clock_rejects_invalid_tempo_subdivision_and_deadline_overflow() {
        assert!(InternalClock::new(19, 16).is_err());
        assert!(InternalClock::new(301, 16).is_err());
        assert!(InternalClock::new(120, 3).is_err());
        let mut clock = InternalClock::new(120, 16).unwrap();
        clock.start(Duration::MAX);
        assert!(clock.poll(Duration::MAX).is_err());
        assert_eq!(clock.next_deadline().unwrap(), Some(Duration::MAX));
    }
}
