/// Internal output selections, independent of the currently active control source.
/// `shared` is absent when disconnected. `players` is absent when player
/// destinations are fixed or not yet configured; restoring it removes retained
/// selectable player connections and is rejected while those routes are active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiOutputSelections {
    pub shared: Option<String>,
    pub players: Option<[String; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NumpadRoute {
    /// None follows the keyboard's channel.
    pub channel: Option<u8>,
    /// None follows the keyboard's output.
    pub destination: Option<String>,
}

pub const NUMPAD_VIRTUAL_OUTPUT: &str = "Dedicated virtual output";
pub const NUMPAD_LINUX_OUTPUT: &str = "Independent keypad output";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceControl {
    pub destination: OutputDestination,
    pub value: u8,
    pub active: bool,
    pub source: crate::view_model::ControlSource,
    pub reset_default: Option<u8>,
}

/// Trait for MIDI output ports.
/// Converted from NITHdmis.Modules.MIDI.IMidiModule.
pub trait MidiPort: Send + 'static {
    fn drum_output_choices(&self) -> Vec<String> { Vec::new() }
    fn configure_drum_output(&mut self, _player: usize, _destination: Option<&str>) -> Result<(), String> {
        Err("This MIDI backend does not support drum outputs".into())
    }
    fn send_drum_message(&mut self, _player: usize, _message: [u8; 3]) -> Result<(), String> {
        Err("This MIDI backend does not support drum outputs".into())
    }
    fn set_surface_mapping_enabled(&mut self, _enabled: bool) {}
    fn set_surface_controls(&mut self, controls: &[SurfaceControl]) {
        for control in controls {
            match control.destination {
                OutputDestination::Cc(cc) => self.set_control_change(cc, control.value),
                OutputDestination::ChannelPressure => self.set_pressure(control.value),
                OutputDestination::PitchBend => self.set_pitch_bend(normalized_bend(control.value)),
                OutputDestination::Disabled => {}
            }
        }
    }
    fn clear_surface_controls(&mut self) {}
    fn numpad_output_choices(&self) -> Vec<String> { Vec::new() }
    fn configure_numpad_output(&mut self, _player: usize, destination: Option<&str>) -> Result<(), String> {
        if destination.is_some() { Err("This MIDI backend does not support separate numpad outputs".into()) }
        else { Ok(()) }
    }
    fn send_numpad_message(&mut self, _player: usize, dedicated: bool, message: [u8; 3]) {
        if dedicated { eprintln!("Cannot send MIDI: separate numpad output is unsupported"); }
        else { self.send_message(message[0], message[1], message[2]); }
    }
    fn numpad_program_change(&mut self, _player: usize, _dedicated: bool, _channel: u8, _program: u8) {
        eprintln!("Cannot send MIDI program change: unsupported by this MIDI backend");
    }
    fn numpad_note_on(&mut self, owner: u8, note: u8, velocity: u8, channel: u8, dedicated: bool) {
        self.send_numpad_message(usize::from(owner) / crate::numpad::NUMPAD_KEYS, dedicated,
            [0x90 | (channel - 1), note, velocity]);
    }
    fn numpad_note_off(&mut self, owner: u8, note: u8, channel: u8, dedicated: bool) {
        self.send_numpad_message(usize::from(owner) / crate::numpad::NUMPAD_KEYS, dedicated,
            [0x90 | (channel - 1), note, 0]);
    }
    fn numpad_cc_live(&mut self, owner: u8, controller: u8, value: u8, channel: u8, dedicated: bool) {
        self.send_numpad_message(usize::from(owner) / crate::numpad::NUMPAD_KEYS, dedicated,
            [0xB0 | (channel - 1), controller, value]);
    }
    fn set_control_source(&mut self, _source: crate::view_model::ControlSource) {}
    /// Whether the two control sources emit on independent MIDI output ports.
    fn separate_control_outputs(&self) -> bool { false }
    fn set_multiplayer_outputs(&mut self, enabled: bool) -> Result<(), String> {
        if enabled { Err("This MIDI backend does not support separate multiplayer outputs".into()) }
        else { Ok(()) }
    }
    fn set_control_touch(&mut self, _started_at: Option<std::time::Duration>) {}
    fn end_control_touch_hold(&mut self) { self.set_control_touch(None); }
    fn set_output_channel(&mut self, channel: u8) -> Result<(), String> {
        if channel == 1 { Ok(()) } else {
            Err("This MIDI output does not support changing channel".into())
        }
    }
    fn restore_keyboard_controls(&mut self) {
        self.set_control_change(121, 0);
        self.set_control_change(7, 127);
        self.set_expression(127);
        self.set_modulation(0);
        self.set_pressure(0);
        self.set_pitch_no_bend();
    }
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
    fn set_multitouch_distance(&mut self, _value: u8) {}
    fn reset_multitouch_distance(&mut self) { self.set_multitouch_distance(0); }
    fn set_multitouch_area(&mut self, _value: u8) {}
    fn reset_multitouch_area(&mut self) { self.set_multitouch_area(0); }
    fn release_multitouch_distance(&mut self, value: u8) { self.set_multitouch_distance(value); }
    fn release_multitouch_area(&mut self, value: u8) { self.set_multitouch_area(value); }
    fn set_control_change(&mut self, controller: u8, value: u8) {
        self.send_message(0xB0, controller, value);
    }
    fn set_numpad_cc_live(&mut self, _owner: u8, controller: u8, value: u8) {
        self.set_control_change(controller, value);
    }
    fn cancel_numpad_cc_live(&mut self, _owner: u8) {}
    fn flush_expression(&mut self) {}
    fn set_expression_rate(&mut self, _hz: u16) -> Result<(), String> {
        Err("This MIDI output does not support an expression rate guard".into())
    }
    fn note_on(&mut self, note: u8, velocity: u8);
    fn note_off(&mut self, note: u8);
    fn retrigger_note(&mut self, note: u8, velocity: u8) {
        self.note_off(note);
        self.note_on(note, velocity);
    }
    fn note_on_key(&mut self, _owner: u8, note: u8, velocity: u8) { self.note_on(note, velocity); }
    fn note_off_key(&mut self, _owner: u8, note: u8) { self.note_off(note); }
    fn set_pressure(&mut self, pressure: u8);
    fn set_modulation(&mut self, modulation: u8);
    fn set_pitch_bend(&mut self, value: i16);
    fn set_pitch_no_bend(&mut self);
    fn send_message(&mut self, byte1: u8, byte2: u8, byte3: u8);
    fn set_expression(&mut self, expression: u8);
    fn get_interfaces(&self) -> Vec<String>;
    fn refresh_interfaces(&mut self) -> Result<(), String>;
    fn get_current_device_name(&self) -> Option<String>;
    fn get_device_name_for_source(&self, _source: crate::view_model::ControlSource) -> Option<String> {
        self.get_current_device_name()
    }
    /// Returns the retained shared and selectable player destinations.
    fn output_selections(&self) -> Result<MidiOutputSelections, String> {
        Err("This MIDI backend does not support output snapshots".into())
    }
    /// Atomically replaces selections; an error must leave all connections unchanged.
    /// Backends must not change the active control source.
    fn restore_output_selections(&mut self, _selections: &MidiOutputSelections) -> Result<(), String> {
        Err("This MIDI backend does not support restoring output snapshots".into())
    }
    fn set_output_device(&mut self, index: usize) -> bool;
}

pub fn normalized_bend(value: u8) -> i16 {
    if value <= 64 { i16::from(value) * 128 - 8192 }
    else { ((i32::from(value) - 64) * 8191 / 63) as i16 }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputDestination {
    Cc(u8),
    ChannelPressure,
    PitchBend,
    Disabled,
}

/// Number of selectable output destinations: Disabled, pitch bend, channel pressure and CC0-127.
pub const OUTPUT_CHOICES: usize = 131;

impl OutputDestination {
    /// Position in the shared picker order: Disabled, Pitch bend, Channel pressure, CC0..=CC127.
    pub fn choice_index(self) -> usize {
        match self {
            Self::Disabled => 0,
            Self::PitchBend => 1,
            Self::ChannelPressure => 2,
            Self::Cc(cc) => 3 + usize::from(cc.min(127)),
        }
    }

    pub fn from_choice_index(index: usize) -> Self {
        match index {
            0 => Self::Disabled,
            1 => Self::PitchBend,
            2 => Self::ChannelPressure,
            _ => Self::Cc((index - 3).min(127) as u8),
        }
    }

    /// Moves through the picker order, wrapping at both ends.
    pub fn stepped(self, delta: i32) -> Self {
        let count = OUTPUT_CHOICES as i32;
        Self::from_choice_index((self.choice_index() as i32 + delta).rem_euclid(count) as usize)
    }

    /// Human-readable name shown in pickers, using the MIDI Association CC names.
    pub fn label(self) -> String {
        match self {
            Self::Cc(cc @ 32..=63) => format!("CC{cc} ({} LSB)", cc_name(cc - 32)),
            Self::Cc(cc @ (0 | 6)) => format!("CC{cc} ({} MSB)", cc_name(cc)),
            Self::Cc(cc) => format!("CC{cc} ({})", cc_name(cc)),
            Self::ChannelPressure => "Channel pressure (Aftertouch)".into(),
            Self::PitchBend => "Pitch bend".into(),
            Self::Disabled => "Disabled".into(),
        }
    }
}

// MIDI Association CC assignments; undefined numbers may have device-specific uses.
pub fn cc_name(cc: u8) -> &'static str {
    match cc {
        0 => "Bank select",
        1 => "Modulation wheel",
        2 => "Breath controller",
        4 => "Foot controller",
        5 => "Portamento time",
        6 => "Data entry",
        7 => "Channel volume",
        8 => "Balance",
        10 => "Pan",
        11 => "Expression",
        12 => "Effect control 1",
        13 => "Effect control 2",
        16 => "General purpose controller 1",
        17 => "General purpose controller 2",
        18 => "General purpose controller 3",
        19 => "General purpose controller 4",
        64 => "Sustain / Damper pedal",
        65 => "Portamento on/off",
        66 => "Sostenuto",
        67 => "Soft pedal",
        68 => "Legato footswitch",
        69 => "Hold 2",
        70 => "Sound variation",
        71 => "Timbre / Harmonic intensity",
        72 => "Release time",
        73 => "Attack time",
        74 => "Brightness",
        75 => "Decay time",
        76 => "Vibrato rate",
        77 => "Vibrato depth",
        78 => "Vibrato delay",
        79 => "Sound controller 10 - undefined",
        80 => "General purpose controller 5",
        81 => "General purpose controller 6",
        82 => "General purpose controller 7",
        83 => "General purpose controller 8",
        84 => "Portamento control",
        88 => "High-resolution velocity prefix",
        91 => "Effects 1 depth / Reverb send",
        92 => "Effects 2 depth / Tremolo",
        93 => "Effects 3 depth / Chorus send",
        94 => "Effects 4 depth / Detune",
        95 => "Effects 5 depth / Phaser",
        96 => "Data increment",
        97 => "Data decrement",
        98 => "NRPN LSB",
        99 => "NRPN MSB",
        100 => "RPN LSB",
        101 => "RPN MSB",
        120 => "All sound off - channel mode",
        121 => "Reset all controllers - channel mode",
        122 => "Local control on/off - channel mode",
        123 => "All notes off - channel mode",
        124 => "Omni mode off - channel mode",
        125 => "Omni mode on - channel mode",
        126 => "Mono mode on - channel mode",
        127 => "Poly mode on - channel mode",
        _ => "Undefined",
    }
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
    pub multitouch_distance: OutputDestination,
    pub multitouch_area: OutputDestination,
    pub distance_release: MultitouchRelease,
    pub area_release: MultitouchRelease,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MultitouchRelease {
    pub send_default: bool,
    pub default_value: u8,
}

impl std::fmt::Display for MultitouchRelease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", if self.send_default { "default" } else { "hold" }, self.default_value)
    }
}

impl std::str::FromStr for MultitouchRelease {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let (action, value) = text.split_once(':').ok_or("Expected hold:value or default:value")?;
        let send_default = match action {
            "hold" => false, "default" => true,
            _ => return Err("Release action must be hold or default".into()),
        };
        let default_value = value.parse::<u8>().map_err(|_| "Default must be between 0 and 127")?;
        if default_value > 127 { return Err("Default must be between 0 and 127".into()); }
        Ok(Self { send_default, default_value })
    }
}

impl Default for OutputMapping {
    fn default() -> Self {
        Self {
            expression: OutputDestination::Cc(11), modulation: OutputDestination::Cc(1),
            multitouch_distance: OutputDestination::Disabled,
            multitouch_area: OutputDestination::Disabled,
            distance_release: MultitouchRelease::default(),
            area_release: MultitouchRelease::default(),
        }
    }
}

impl OutputMapping {
    pub fn validate_for_source(self, source: crate::view_model::ControlSource) -> Result<(), String> {
        self.validate()?;
        if source != crate::view_model::ControlSource::Touchpad
            && [self.multitouch_distance, self.multitouch_area].iter()
                .any(|destination| *destination != OutputDestination::Disabled)
        {
            return Err("Multitouch outputs require the touchpad controller".into());
        }
        Ok(())
    }

    pub fn validate(self) -> Result<(), String> {
        if self.distance_release.default_value > 127 || self.area_release.default_value > 127 {
            return Err("Multitouch defaults must be between 0 and 127".into());
        }
        for destination in [self.expression, self.modulation, self.multitouch_distance, self.multitouch_area] {
            if matches!(destination, OutputDestination::Cc(cc) if cc > 127) {
                return Err("MIDI output CC must be between 0 and 127".into());
            }
        }
        if self.expression == self.modulation && self.expression != OutputDestination::Disabled {
            return Err("Expression and modulation must use different MIDI output destinations".into());
        }
        if self.multitouch_distance != OutputDestination::Disabled
            && [self.expression, self.modulation].contains(&self.multitouch_distance)
        {
            return Err("Multitouch distance must use a different MIDI output destination".into());
        }
        if self.multitouch_area != OutputDestination::Disabled
            && [self.expression, self.modulation, self.multitouch_distance].contains(&self.multitouch_area)
        {
            return Err("Multitouch area must use a different MIDI output destination".into());
        }
        Ok(())
    }
}
