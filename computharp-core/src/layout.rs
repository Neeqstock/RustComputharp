use crate::music::MidiNotes;

/// Available accordion/string layouts.
/// Converted from Computharp.Modules.AccordionLayouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutType {
    Strings,
    Accordion,
}

/// An accordion layout with per-row note offsets.
/// Converted from Computharp.Modules.AccordionLayout.
pub struct AccordionLayout {
    pub layout_type: LayoutType,
    pub display_name: String,
    /// Row index -> column index -> MIDI note offset from base
    pub row_note_offsets: Vec<Vec<i32>>,
}

impl AccordionLayout {
    pub fn new(layout_type: LayoutType, display_name: &str) -> Self {
        Self {
            layout_type,
            display_name: display_name.to_string(),
            row_note_offsets: Vec::new(),
        }
    }

    /// Get the MIDI note for a row/column given master pitch and rules.
    pub fn get_note(&self, row: usize, col: usize, master_pitch: i32, h_rule: i32, v_rule: i32) -> Option<MidiNotes> {
        if self.layout_type == LayoutType::Accordion {
            // Accordion layout: row_note_offsets are absolute MIDI values (from C# factory)
            let row_offsets = self.row_note_offsets.get(row)?;
            let base = row_offsets.get(col).copied().unwrap_or(0);
            MidiNotes::from_pitch_value(base)
        } else {
            // Strings layout: master_pitch + v_rule * row + h_rule * col
            let note = master_pitch + (row as i32 * v_rule) + (col as i32 * h_rule);
            MidiNotes::from_pitch_value(note)
        }
    }
}

/// Factory for creating predefined layouts.
/// Converted from Computharp.Modules.AccordionLayoutFactory.
pub struct AccordionLayoutFactory;

impl AccordionLayoutFactory {
    /// C-System Chromatic Button Accordion layout.
    /// HRule = 3 semitones per column, VRule = 2 semitones per row.
    pub fn create_accordion() -> AccordionLayout {
        let mut layout = AccordionLayout::new(LayoutType::Accordion, "Accordion");
        // Row bases relative to A1 (MIDI 21): row0=A(21), row1=G(19), row2=G#(20), row3=A(21), row4=G(19)
        let row_bases = [21, 19, 20, 21, 19];
        const H_RULE: i32 = 3;

        for row in 0..5 {
            let mut offsets = Vec::new();
            for col in 0..12 {
                offsets.push(row_bases[row] + col * H_RULE);
            }
            layout.row_note_offsets.push(offsets);
        }

        layout
    }

    /// Strings layout: standard chromatic progression, no fixed offsets.
    /// The keyboard builder uses master_pitch + v_rule * row + h_rule * col.
    pub fn create_strings() -> AccordionLayout {
        AccordionLayout::new(LayoutType::Strings, "Strings")
    }
}
