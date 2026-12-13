use std::fmt;

use crate::color::RgbaColor;

/// Absolute notes (without octave information).
/// Converted from NITHdmis.Music.AbsNotes.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AbsNotes {
    C,
    SC,   // C#
    D,
    SD,   // D#
    E,
    F,
    SF,   // F#
    G,
    SG,   // G#
    A,
    SA,   // A#
    B,
    NaN,
}

impl AbsNotes {
    pub const COUNT: usize = 12; // number of real notes, excluding NaN

    pub fn is_sharp(self) -> bool {
        matches!(self, AbsNotes::SC | AbsNotes::SD | AbsNotes::SF | AbsNotes::SG | AbsNotes::SA)
    }

    pub fn to_standard_string(self) -> String {
        match self {
            AbsNotes::SC => "C#".to_string(),
            AbsNotes::SD => "D#".to_string(),
            AbsNotes::SF => "F#".to_string(),
            AbsNotes::SG => "G#".to_string(),
            AbsNotes::SA => "A#".to_string(),
            AbsNotes::NaN => "NaN".to_string(),
            n => format!("{:?}", n),
        }
    }

    /// Chromatic degrees relative to the major-scale intervals of the tonic.
    pub fn scale_degree(self, tonic: AbsNotes) -> Option<&'static str> {
        if self == Self::NaN || tonic == Self::NaN { return None; }
        const DEGREES: [&str; 12] = ["1", "♭2", "2", "♭3", "3", "4", "♯4", "5", "♭6", "6", "♭7", "7"];
        Some(DEGREES[(self as i32 - tonic as i32).rem_euclid(12) as usize])
    }

    /// Convert to a MIDI note with the given octave.
    pub fn to_midi_note(self, octave: i32) -> Option<MidiNotes> {
        if self == AbsNotes::NaN {
            return None;
        }
        // MIDI note number = 12 * (octave + 1) + note_index
        // C0 = 12, so octave 0 -> base 12
        let index = self as i32;
        let note_number = 12 * (octave + 1) + index;
        MidiNotes::from_pitch_value(note_number)
    }

    /// Note for a 0..=11 index, wrapping larger values.
    pub fn from_index(index: u8) -> AbsNotes {
        const NOTES: [AbsNotes; 12] = [
            AbsNotes::C, AbsNotes::SC, AbsNotes::D, AbsNotes::SD, AbsNotes::E, AbsNotes::F,
            AbsNotes::SF, AbsNotes::G, AbsNotes::SG, AbsNotes::A, AbsNotes::SA, AbsNotes::B,
        ];
        NOTES[usize::from(index % 12)]
    }

    pub fn next(self) -> AbsNotes {
        if self == AbsNotes::NaN {
            return AbsNotes::C;
        }
        let idx = self as u8;
        let next_idx = idx + 1;
        if next_idx < AbsNotes::COUNT as u8 {
            unsafe { std::mem::transmute::<u8, AbsNotes>(next_idx) }
        } else {
            AbsNotes::C
        }
    }

    pub fn previous(self) -> AbsNotes {
        if self == AbsNotes::NaN {
            return AbsNotes::B;
        }
        let idx = self as u8;
        if idx > 0 {
            unsafe { std::mem::transmute::<u8, AbsNotes>(idx - 1) }
        } else {
            AbsNotes::B
        }
    }

    pub fn get_standard_color(self) -> RgbaColor {
        match self {
            AbsNotes::C => RgbaColor::RED,
            AbsNotes::SC => RgbaColor::DARK_GRAY,
            AbsNotes::D => RgbaColor::ORANGE,
            AbsNotes::SD => RgbaColor::DARK_GRAY,
            AbsNotes::E => RgbaColor::YELLOW,
            AbsNotes::F => RgbaColor::GREEN_YELLOW,
            AbsNotes::SF => RgbaColor::DARK_GRAY,
            AbsNotes::G => RgbaColor::BLUE,
            AbsNotes::SG => RgbaColor::DARK_GRAY,
            AbsNotes::A => RgbaColor::PURPLE,
            AbsNotes::SA => RgbaColor::DARK_GRAY,
            AbsNotes::B => RgbaColor::CORAL,
            AbsNotes::NaN => RgbaColor::DARK_GRAY,
        }
    }
}

impl fmt::Display for AbsNotes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_standard_string())
    }
}

// MidiNotes: C0=12 ... G9=127, NaN=0
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MidiNotes(pub i32);

impl MidiNotes {
    pub const NAN: MidiNotes = MidiNotes(0);

    pub fn from_pitch_value(value: i32) -> Option<MidiNotes> {
        if value == 0 {
            return Some(MidiNotes::NAN);
        }
        if value >= 12 && value <= 127 {
            Some(MidiNotes(value))
        } else {
            None
        }
    }

    pub fn pitch_value(self) -> i32 {
        self.0
    }

    pub fn to_abs_note(self) -> AbsNotes {
        // Remove octave: note index = (pitch - 12) % 12
        if self.0 == 0 {
            return AbsNotes::NaN;
        }
        let idx = ((self.0 - 12) % 12 + 12) % 12;
        match idx {
            0 => AbsNotes::C,
            1 => AbsNotes::SC,
            2 => AbsNotes::D,
            3 => AbsNotes::SD,
            4 => AbsNotes::E,
            5 => AbsNotes::F,
            6 => AbsNotes::SF,
            7 => AbsNotes::G,
            8 => AbsNotes::SG,
            9 => AbsNotes::A,
            10 => AbsNotes::SA,
            11 => AbsNotes::B,
            _ => AbsNotes::NaN,
        }
    }

    pub fn get_frequency(self) -> Option<f64> {
        if self.0 == 0 {
            return None;
        }
        const A: f64 = 440.0;
        Some((A / 32.0) * 2.0_f64.powf(((self.0 as f64) - 9.0) / 12.0))
    }

    pub fn is_sharp(self) -> bool {
        self.to_abs_note().is_sharp()
    }

    pub fn to_standard_string(self) -> String {
        if self.0 == 0 {
            return "NaN".to_string();
        }
        let octave = (self.0 / 12) - 1;
        let abs = self.to_abs_note();
        let name = abs.to_standard_string();
        format!("{}{}", name, octave)
    }
}

impl fmt::Display for MidiNotes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_standard_string())
    }
}

/// Scale type codes: the original major/minor/chromatic plus modes and other scales.
/// Converted from NITHdmis.Music.ScaleCodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleCodes {
    Min,
    Maj,
    Chrom,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    Locrian,
    HarmonicMinor,
    MelodicMinor,
    PentatonicMajor,
    PentatonicMinor,
    Blues,
    WholeTone,
    DiminishedWholeHalf,
    DiminishedHalfWhole,
    Hirajoshi,
    Iwato,
    InSen,
    PhrygianDominant,
    HungarianMinor,
    DoubleHarmonic,
    Persian,
    NeapolitanMinor,
}

impl ScaleCodes {
    /// Menu order: the seven diatonic modes first, then other scales.
    pub const ALL: [Self; 24] = [
        Self::Maj, Self::Dorian, Self::Phrygian, Self::Lydian, Self::Mixolydian, Self::Min,
        Self::Locrian, Self::HarmonicMinor, Self::MelodicMinor, Self::PentatonicMajor,
        Self::PentatonicMinor, Self::Blues, Self::WholeTone, Self::DiminishedWholeHalf,
        Self::DiminishedHalfWhole, Self::Hirajoshi, Self::Iwato, Self::InSen,
        Self::PhrygianDominant, Self::HungarianMinor, Self::DoubleHarmonic, Self::Persian,
        Self::NeapolitanMinor, Self::Chrom,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Min => "minor",
            Self::Maj => "major",
            Self::Chrom => "chromatic",
            Self::Dorian => "dorian",
            Self::Phrygian => "phrygian",
            Self::Lydian => "lydian",
            Self::Mixolydian => "mixolydian",
            Self::Locrian => "locrian",
            Self::HarmonicMinor => "harmonic_minor",
            Self::MelodicMinor => "melodic_minor",
            Self::PentatonicMajor => "pentatonic_major",
            Self::PentatonicMinor => "pentatonic_minor",
            Self::Blues => "blues",
            Self::WholeTone => "whole_tone",
            Self::DiminishedWholeHalf => "diminished_whole_half",
            Self::DiminishedHalfWhole => "diminished_half_whole",
            Self::Hirajoshi => "hirajoshi",
            Self::Iwato => "iwato",
            Self::InSen => "in_sen",
            Self::PhrygianDominant => "phrygian_dominant",
            Self::HungarianMinor => "hungarian_minor",
            Self::DoubleHarmonic => "double_harmonic",
            Self::Persian => "persian",
            Self::NeapolitanMinor => "neapolitan_minor",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "minor" => Self::Min,
            "major" => Self::Maj,
            "chromatic" => Self::Chrom,
            "dorian" => Self::Dorian,
            "phrygian" => Self::Phrygian,
            "lydian" => Self::Lydian,
            "mixolydian" => Self::Mixolydian,
            "locrian" => Self::Locrian,
            "harmonic_minor" => Self::HarmonicMinor,
            "melodic_minor" => Self::MelodicMinor,
            "pentatonic_major" => Self::PentatonicMajor,
            "pentatonic_minor" => Self::PentatonicMinor,
            "blues" => Self::Blues,
            "whole_tone" => Self::WholeTone,
            "diminished_whole_half" => Self::DiminishedWholeHalf,
            "diminished_half_whole" => Self::DiminishedHalfWhole,
            "hirajoshi" => Self::Hirajoshi,
            "iwato" => Self::Iwato,
            "in_sen" => Self::InSen,
            "phrygian_dominant" => Self::PhrygianDominant,
            "hungarian_minor" => Self::HungarianMinor,
            "double_harmonic" => Self::DoubleHarmonic,
            "persian" => Self::Persian,
            "neapolitan_minor" => Self::NeapolitanMinor,
            _ => return None,
        })
    }

    /// Semitone offsets from the root, ascending.
    pub fn steps(self) -> &'static [u8] {
        match self {
            Self::Maj => &[0, 2, 4, 5, 7, 9, 11],
            Self::Min => &[0, 2, 3, 5, 7, 8, 10],
            Self::Chrom => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Self::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Self::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Self::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Self::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Self::Locrian => &[0, 1, 3, 5, 6, 8, 10],
            Self::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Self::MelodicMinor => &[0, 2, 3, 5, 7, 9, 11],
            Self::PentatonicMajor => &[0, 2, 4, 7, 9],
            Self::PentatonicMinor => &[0, 3, 5, 7, 10],
            Self::Blues => &[0, 3, 5, 6, 7, 10],
            Self::WholeTone => &[0, 2, 4, 6, 8, 10],
            Self::DiminishedWholeHalf => &[0, 2, 3, 5, 6, 8, 9, 11],
            Self::DiminishedHalfWhole => &[0, 1, 3, 4, 6, 7, 9, 10],
            Self::Hirajoshi => &[0, 2, 3, 7, 8],
            Self::Iwato => &[0, 1, 5, 6, 10],
            Self::InSen => &[0, 1, 5, 7, 10],
            Self::PhrygianDominant => &[0, 1, 4, 5, 7, 8, 10],
            Self::HungarianMinor => &[0, 2, 3, 6, 7, 8, 11],
            Self::DoubleHarmonic => &[0, 1, 4, 5, 7, 8, 11],
            Self::Persian => &[0, 1, 4, 5, 6, 8, 11],
            Self::NeapolitanMinor => &[0, 1, 3, 5, 7, 8, 11],
        }
    }

    /// Name shown in menus.
    pub fn name(self) -> &'static str {
        match self {
            Self::Maj => "Major (Ionian)",
            Self::Min => "Minor (Aeolian)",
            Self::Chrom => "Chromatic",
            Self::Dorian => "Dorian",
            Self::Phrygian => "Phrygian",
            Self::Lydian => "Lydian",
            Self::Mixolydian => "Mixolydian",
            Self::Locrian => "Locrian",
            Self::HarmonicMinor => "Harmonic minor",
            Self::MelodicMinor => "Melodic minor",
            Self::PentatonicMajor => "Pentatonic major",
            Self::PentatonicMinor => "Pentatonic minor",
            Self::Blues => "Blues",
            Self::WholeTone => "Whole tone",
            Self::DiminishedWholeHalf => "Diminished (whole-half)",
            Self::DiminishedHalfWhole => "Diminished (half-whole)",
            Self::Hirajoshi => "Hirajoshi (Japan)",
            Self::Iwato => "Iwato (Japan)",
            Self::InSen => "In Sen (Japan)",
            Self::PhrygianDominant => "Phrygian dominant (Spanish/Arabic)",
            Self::HungarianMinor => "Hungarian minor",
            Self::DoubleHarmonic => "Double harmonic (Byzantine)",
            Self::Persian => "Persian",
            Self::NeapolitanMinor => "Neapolitan minor",
        }
    }

    /// Compact name used next to the root, such as "C dorian".
    pub fn short_name(self) -> &'static str {
        match self {
            Self::Maj => "maj",
            Self::Min => "min",
            Self::Chrom => "chrom",
            Self::Dorian => "dorian",
            Self::Phrygian => "phrygian",
            Self::Lydian => "lydian",
            Self::Mixolydian => "mixolydian",
            Self::Locrian => "locrian",
            Self::HarmonicMinor => "harm min",
            Self::MelodicMinor => "mel min",
            Self::PentatonicMajor => "pent maj",
            Self::PentatonicMinor => "pent min",
            Self::Blues => "blues",
            Self::WholeTone => "whole tone",
            Self::DiminishedWholeHalf => "dim w-h",
            Self::DiminishedHalfWhole => "dim h-w",
            Self::Hirajoshi => "hirajoshi",
            Self::Iwato => "iwato",
            Self::InSen => "in sen",
            Self::PhrygianDominant => "phryg dom",
            Self::HungarianMinor => "hung min",
            Self::DoubleHarmonic => "dbl harm",
            Self::Persian => "persian",
            Self::NeapolitanMinor => "neap min",
        }
    }
}

/// A musical scale with root note and type.
/// Converted from NITHdmis.Music.Scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scale {
    pub root: AbsNotes,
    pub code: ScaleCodes,
}

impl Scale {
    pub fn new(root: AbsNotes, code: ScaleCodes) -> Self {
        Self { root, code }
    }

    pub fn get_name(self) -> String {
        format!("{} {}", self.root, self.code.short_name())
    }
}

/// Factory for creating scales.
/// Converted from NITHdmis.Music.ScalesFactory.
pub struct ScalesFactory;

impl ScalesFactory {
    pub fn major(root: AbsNotes) -> Scale {
        Scale::new(root, ScaleCodes::Maj)
    }

    pub fn minor(root: AbsNotes) -> Scale {
        Scale::new(root, ScaleCodes::Min)
    }

    pub fn chromatic(root: AbsNotes) -> Scale {
        Scale::new(root, ScaleCodes::Chrom)
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    #[test]
    fn every_scale_has_distinct_sorted_steps_inside_one_octave() {
        for (index, code) in ScaleCodes::ALL.iter().enumerate() {
            let steps = code.steps();
            assert_eq!(steps[0], 0, "{code:?}");
            assert!(steps.windows(2).all(|pair| pair[0] < pair[1]) && *steps.last().unwrap() < 12, "{code:?}");
            assert_eq!(ScaleCodes::ALL.iter().filter(|other| *other == code).count(), 1);
            assert_eq!(ScaleCodes::ALL.iter().position(|other| other == code), Some(index));
            assert!(!code.name().is_empty() && !code.short_name().is_empty());
        }
        // The diatonic modes are rotations of the major scale.
        let major = ScaleCodes::Maj.steps();
        for (rotation, code) in [(0, ScaleCodes::Maj), (1, ScaleCodes::Dorian), (2, ScaleCodes::Phrygian),
            (3, ScaleCodes::Lydian), (4, ScaleCodes::Mixolydian), (5, ScaleCodes::Min), (6, ScaleCodes::Locrian)] {
            let mut rotated: Vec<u8> = major.iter().map(|step| (step + 12 - major[rotation]) % 12).collect();
            rotated.sort_unstable();
            assert_eq!(rotated, code.steps(), "{code:?}");
        }
        assert_eq!(Scale::new(AbsNotes::D, ScaleCodes::Dorian).get_name(), "D dorian");
    }
}
