/// Trait for MIDI output ports.
/// Converted from NITHdmis.Modules.MIDI.IMidiModule.
pub trait MidiPort: Send + 'static {
    fn set_output_mapping(&mut self, mapping: OutputMapping) -> Result<(), String> {
        mapping.validate()?;
        if mapping == OutputMapping::default() {
            Ok(())
        } else {
            Err("This MIDI output does not support custom output mapping".into())
        }
    }
    fn reset_expression(&mut self) { self.set_expression(0); }
    fn reset_modulation(&mut self) { self.set_modulation(0); }
    fn set_control_change(&mut self, controller: u8, value: u8) {
        self.send_message(0xB0, controller, value);
    }
    fn flush_expression(&mut self) {}
    fn set_expression_rate(&mut self, _hz: u16) -> Result<(), String> {
        Err("This MIDI output does not support an expression rate guard".into())
    }
    fn note_on(&mut self, note: u8, velocity: u8);
    fn note_off(&mut self, note: u8);
    fn set_pressure(&mut self, pressure: u8);
    fn set_modulation(&mut self, modulation: u8);
    fn set_pitch_bend(&mut self, value: i16);
    fn set_pitch_no_bend(&mut self);
    fn send_message(&mut self, byte1: u8, byte2: u8, byte3: u8);
    fn set_expression(&mut self, expression: u8);
    fn get_interfaces(&self) -> Vec<String>;
    fn refresh_interfaces(&mut self) -> Result<(), String>;
    fn get_current_device_name(&self) -> Option<String>;
    fn set_output_device(&mut self, index: usize) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputDestination {
    Cc(u8),
    ChannelPressure,
    PitchBend,
    Disabled,
}

impl std::fmt::Display for OutputDestination {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cc(cc) => write!(f, "cc:{cc}"),
            Self::ChannelPressure => f.write_str("pressure"),
            Self::PitchBend => f.write_str("bend"),
            Self::Disabled => f.write_str("off"),
        }
    }
}

impl std::str::FromStr for OutputDestination {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "pressure" => Ok(Self::ChannelPressure),
            "bend" => Ok(Self::PitchBend),
            "off" => Ok(Self::Disabled),
            _ => {
                let cc = text.strip_prefix("cc:")
                    .and_then(|value| value.parse::<u8>().ok())
                    .filter(|cc| *cc <= 127)
                    .ok_or_else(|| format!("Invalid MIDI output destination: {text}"))?;
                Ok(Self::Cc(cc))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputMapping {
    pub expression: OutputDestination,
    pub modulation: OutputDestination,
}

impl Default for OutputMapping {
    fn default() -> Self {
        Self { expression: OutputDestination::Cc(11), modulation: OutputDestination::Cc(1) }
    }
}

impl OutputMapping {
    pub fn validate(self) -> Result<(), String> {
        for destination in [self.expression, self.modulation] {
            if matches!(destination, OutputDestination::Cc(cc) if cc > 127) {
                return Err("MIDI output CC must be between 0 and 127".into());
            }
        }
        if self.expression == self.modulation && self.expression != OutputDestination::Disabled {
            return Err("Expression and modulation must use different MIDI output destinations".into());
        }
        Ok(())
    }
}
