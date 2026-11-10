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

/// Scale type codes.
/// Converted from NITHdmis.Music.ScaleCodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleCodes {
    Min,
    Maj,
    Chrom,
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
        format!("{} {}", self.root, match self.code {
            ScaleCodes::Min => "min",
            ScaleCodes::Maj => "maj",
            ScaleCodes::Chrom => "chrom",
        })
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
