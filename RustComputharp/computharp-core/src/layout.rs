pub const MAX_H_RULE: i32 = 7;
pub const MAX_V_RULE: i32 = 12;
pub const ROW_COUNT: usize = 5;
pub const MAX_ROW_OFFSET: i32 = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedLayout {
    pub name: String,
    pub h_rule: i32,
    pub v_rule: i32,
}

pub fn validate_saved_layouts(layouts: &[SavedLayout]) -> Result<(), String> {
    let builtins = builtin_layouts();
    for (index, layout) in layouts.iter().enumerate() {
        validate_rules(layout.h_rule, layout.v_rule)?;
        if layout.name.trim().is_empty() || layout.name.trim() != layout.name
            || layout.name.chars().count() > 40 || layout.name.chars().any(char::is_control)
        {
            return Err("Layout names must contain 1-40 characters without surrounding whitespace or control characters".into());
        }
        if builtins.iter().chain(&layouts[..index]).any(|other|
            other.name.eq_ignore_ascii_case(&layout.name)
            || (other.h_rule, other.v_rule) == (layout.h_rule, layout.v_rule))
        {
            return Err(format!("Layout '{}' duplicates an existing name or H/V rules", layout.name));
        }
    }
    Ok(())
}

pub fn builtin_layouts() -> Vec<SavedLayout> {
    LayoutPreset::ALL.into_iter().map(|preset| {
        let (h_rule, v_rule) = preset.rules().expect("built-in layout has rules");
        SavedLayout { name: preset.name().into(), h_rule, v_rule }
    }).collect()
}

pub fn validate_row_offsets(offsets: [i32; ROW_COUNT]) -> Result<(), String> {
    if offsets.iter().any(|offset| !(-MAX_ROW_OFFSET..=MAX_ROW_OFFSET).contains(offset)) {
        return Err(format!("Row offsets must be between -{MAX_ROW_OFFSET} and {MAX_ROW_OFFSET}"));
    }
    Ok(())
}

/// Interval presets adapted to computer-keyboard rows, from Z upwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutPreset {
    Computharp,
    AccordionC,
    AccordionB,
    GuitarBass,
    WickiHayden,
    ViolinMandolin,
    Grub,
    Customized,
}

impl LayoutPreset {
    pub const ALL: [Self; 7] = [
        Self::Computharp, Self::AccordionC, Self::AccordionB,
        Self::GuitarBass, Self::WickiHayden, Self::ViolinMandolin, Self::Grub,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Computharp => "Computharp",
            Self::AccordionC => "Accordion C",
            Self::AccordionB => "Accordion B",
            Self::GuitarBass => "Guitar/Bass",
            Self::WickiHayden => "Wicki-Hayden",
            Self::ViolinMandolin => "Violin/Mandolin",
            Self::Grub => "GRUB",
            Self::Customized => "Customized",
        }
    }

    pub fn rules(self) -> Option<(i32, i32)> {
        match self {
            Self::Computharp => Some((1, 3)),
            Self::AccordionC => Some((3, 1)),
            Self::AccordionB => Some((3, -1)),
            Self::GuitarBass => Some((1, 5)),
            Self::WickiHayden => Some((2, 5)),
            Self::ViolinMandolin => Some((1, 7)),
            Self::Grub => Some((4, -1)),
            Self::Customized => None,
        }
    }

    pub fn from_rules(h: i32, v: i32) -> Self {
        Self::ALL.into_iter().find(|preset| preset.rules() == Some((h, v)))
            .unwrap_or(Self::Customized)
    }
}

pub fn validate_rules(h: i32, v: i32) -> Result<(), String> {
    if h == 0 || !(-MAX_H_RULE..=MAX_H_RULE).contains(&h) {
        return Err(format!("H rule must be between -{MAX_H_RULE} and {MAX_H_RULE}, excluding zero"));
    }
    if v == 0 || !(-MAX_V_RULE..=MAX_V_RULE).contains(&v) {
        return Err(format!("V rule must be between -{MAX_V_RULE} and {MAX_V_RULE}, excluding zero"));
    }
    Ok(())
}

pub(crate) fn step_rule(value: i32, direction: i32, limit: i32) -> i32 {
    let next = (value + direction).clamp(-limit, limit);
    if next == 0 { direction } else { next }
}
