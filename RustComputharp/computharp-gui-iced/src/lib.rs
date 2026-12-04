//! iced presentation of the original Computharp keyboard and indicators.

use computharp_core::input::NUMPAD_ENTER;
use computharp_core::keyboard::KeyPressState;
use computharp_core::layout::LayoutType;
use computharp_core::music::{MidiNotes, ScaleCodes};
use computharp_core::pfp::PfpInputMonitor;
use computharp_core::midi::{OutputDestination, OutputMapping};
use computharp_core::view_model::{BowModeView, GuitarVoicing, KeyboardView, KeyView, ScaleView, ViewModel};
use iced::widget::{button, checkbox, column, container, image, pick_list, progress_bar, row, scrollable, slider, stack, text, text_input, Space};
use iced::{Alignment, Color, ContentFit, Element, Length};

const WHITE: Color = Color::WHITE;
const BLACK: Color = Color::BLACK;
const SECONDARY: Color = Color::from_rgb(0.624, 0.624, 0.624);
const KEY_HEIGHT: f32 = 40.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidiInputSelection {
    #[cfg(target_os = "linux")]
    Virtual,
    Port(String),
}

impl std::fmt::Display for MidiInputSelection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(target_os = "linux")]
            Self::Virtual => f.write_str("Computharp:PFP input (virtual)"),
            Self::Port(name) => f.write_str(name),
        }
    }
}

#[derive(Clone)]
pub struct PfpControls {
    pub ports: Vec<MidiInputSelection>,
    pub selected_port: Option<MidiInputSelection>,
    pub channel: String,
    pub x_cc: String,
    pub y_cc: String,
    pub vibrato: bool,
    pub error: Option<String>,
    pub receiving: bool,
    pub learning: Option<LearnTarget>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LearnTarget {
    X,
    Y,
}

impl Default for PfpControls {
    fn default() -> Self {
        let config = computharp_core::pfp::PfpConfig::default();
        Self {
            ports: Vec::new(),
            selected_port: None,
            channel: config.channel.to_string(),
            x_cc: config.x_cc.to_string(),
            y_cc: config.y_cc.to_string(),
            vibrato: true,
            error: None,
            receiving: false,
            learning: None,
        }
    }
}

pub struct IcedAdapter {
    dark_wood: image::Handle,
    light_wood: image::Handle,
}

pub struct TouchpadControls {
    pub status: String,
    pub sensitivity: f32,
    pub smoothing_ms: u16,
    pub border_deadzone_percent: u16,
    pub expression_hz: u16,
    pub paused: bool,
    pub settings_error: Option<String>,
    pub position: Option<(f64, f64)>,
    pub output: OutputControls,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    Cc(u8),
    ChannelPressure,
    PitchBend,
    Disabled,
}

impl OutputKind {
    pub fn all() -> Vec<Self> {
        [Self::Disabled, Self::PitchBend, Self::ChannelPressure].into_iter()
            .chain((0..=127).map(Self::Cc)).collect()
    }

    fn from_destination(destination: OutputDestination) -> Self {
        match destination {
            OutputDestination::Cc(cc) => Self::Cc(cc),
            OutputDestination::ChannelPressure => Self::ChannelPressure,
            OutputDestination::PitchBend => Self::PitchBend,
            OutputDestination::Disabled => Self::Disabled,
        }
    }

    fn destination(self) -> OutputDestination {
        match self {
            Self::Cc(cc) => OutputDestination::Cc(cc),
            Self::ChannelPressure => OutputDestination::ChannelPressure,
            Self::PitchBend => OutputDestination::PitchBend,
            Self::Disabled => OutputDestination::Disabled,
        }
    }
}

impl std::fmt::Display for OutputKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cc(cc @ 32..=63) => write!(f, "CC{cc} ({} LSB)", cc_name(cc - 32)),
            Self::Cc(cc @ (0 | 6)) => write!(f, "CC{cc} ({} MSB)", cc_name(*cc)),
            Self::Cc(cc) => write!(f, "CC{cc} ({})", cc_name(*cc)),
            Self::ChannelPressure => f.write_str("Channel pressure (Aftertouch)"),
            Self::PitchBend => f.write_str("Pitch bend"),
            Self::Disabled => f.write_str("Disabled"),
        }
    }
}

// MIDI Association CC assignments; undefined numbers may have device-specific uses.
fn cc_name(cc: u8) -> &'static str {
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

pub struct OutputControls {
    pub expression_kind: OutputKind,
    pub modulation_kind: OutputKind,
}

impl OutputControls {
    pub fn from_mapping(mapping: OutputMapping) -> Self {
        Self {
            expression_kind: OutputKind::from_destination(mapping.expression),
            modulation_kind: OutputKind::from_destination(mapping.modulation),
        }
    }

    pub fn mapping(&self) -> Result<OutputMapping, String> {
        let mapping = OutputMapping {
            expression: self.expression_kind.destination(),
            modulation: self.modulation_kind.destination(),
        };
        mapping.validate()?;
        Ok(mapping)
    }
}

impl Default for TouchpadControls {
    fn default() -> Self {
        let settings = computharp_core::pfp::TouchpadSettings::default();
        Self {
            status: "Inactive".into(), sensitivity: settings.sensitivity as f32,
            smoothing_ms: settings.smoothing_ms, paused: false, settings_error: None, position: None,
            border_deadzone_percent: settings.border_deadzone_percent,
            expression_hz: computharp_core::output_guard::DEFAULT_EXPRESSION_HZ,
            output: OutputControls::from_mapping(OutputMapping::default()),
        }
    }
}

impl Default for IcedAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl IcedAdapter {
    pub fn new() -> Self {
        Self {
            dark_wood: image::Handle::from_bytes(
                &include_bytes!("../../computharp/Backgrounds/DarkWood.png")[..],
            ),
            light_wood: image::Handle::from_bytes(
                &include_bytes!("../../computharp/Backgrounds/LightWood.jpg")[..],
            ),
        }
    }

    pub fn render(&self, vm: &ViewModel, pfp: &PfpControls, touchpad: &TouchpadControls) -> Element<'static, Message> {
        let primary = &vm.primary_keyboard;
        let secondary = &vm.secondary_keyboard;
        let scale = vm.scale.as_ref();

        let keyboard = row![
            container(render_rows(&main_layout(), primary, secondary, scale))
                .width(Length::FillPortion(74)),
            Space::with_width(12),
            container(render_numpad(primary, secondary, scale))
                .width(Length::FillPortion(16)),
        ]
        .spacing(0);
        let frame = stack![
            image(self.light_wood.clone())
                .width(Length::Fill)
                .height(Length::Fill)
                .content_fit(ContentFit::Fill),
            container(keyboard).padding(12),
        ]
        .width(Length::Fill)
        .height(KEY_HEIGHT * 6.0 + 24.0);
        let frame = container(frame)
            .padding(2)
            .style(|_| container::Style::default().border(iced::Border {
                color: Color::from_rgb(0.85, 0.85, 0.85),
                width: 1.0,
                radius: 0.0.into(),
            }));

        let layout_buttons = row![
            layout_button("Strings", LayoutType::Strings, vm.layout_type),
            layout_button("Accordion", LayoutType::Accordion, vm.layout_type),
        ]
        .spacing(5);
        let output_pressure = row![
            text(format!("{}: {}", if vm.bow_mode.is_touch_gated() {
                format!("{} -> {}", if vm.bow_mode.is_touchpad() { "Y" } else { "Expression" }, match vm.output_mapping.expression {
                    OutputDestination::Cc(cc) => format!("CC{cc}"),
                    destination => OutputKind::from_destination(destination).to_string(),
                })
            } else { "Output pressure".into() }, vm.pressure)).size(14).color(WHITE),
            progress_bar(0.0..=127.0, vm.pressure as f32)
                .height(15)
                .style(|_| progress_bar::Style {
                    background: BLACK.into(),
                    bar: WHITE.into(),
                    border: iced::Border {
                        color: WHITE,
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                }),
            text(format!("Guard: {}/s", touchpad.expression_hz)).size(14).color(WHITE),
            slider(10..=100, touchpad.expression_hz, Message::ExpressionRateChanged)
                .step(5_u16).width(140),
        ].spacing(12).align_y(Alignment::Center);
        let mut output_panel = column![output_pressure];
        output_panel = output_panel.push(output_mapping_panel(vm, &touchpad.output));
        if vm.bow_mode.is_guitar() {
            output_panel = output_panel.push(row![
                text("Guitar voices:").size(14).color(WHITE),
                pick_list(GuitarVoicing::ALL.to_vec(), Some(vm.guitar_voicing), Message::GuitarVoicingSelected)
                    .width(180),
                text("Sustain until touch lifts; each keyboard row is an independent string.")
                    .size(12).color(WHITE),
            ].spacing(8).align_y(Alignment::Center));
        }
        if let Some(error) = &touchpad.settings_error {
            output_panel = output_panel.push(text(error.clone())
                .size(12).color(Color::from_rgb(1.0, 0.4, 0.4)));
        }
        let output_pressure = container(output_panel).padding(8).width(Length::Fill);
        let indicators = column![
            row![
                info("Bow", vm.bow_mode.to_string(), 3),
                info("Scale", scale.map_or_else(|| "Off".into(), |s| s.name.clone()), 3),
            ].spacing(12).align_y(Alignment::Center),
            row![
                info("MIDI Out", vm.midi_output.clone().unwrap_or_else(|| "-".into()), 3),
                info("Master pitch", vm.master_pitch.to_string(), 3),
                info("H / V", format!("{} / {}", vm.h_rule, vm.v_rule), 3),
            ].spacing(12),
            keyboard_status("Primary Keyboard", primary),
            keyboard_status("Secondary Keyboard", secondary),
            row![text("Layout:").size(14).color(WHITE), layout_buttons]
                .spacing(8).align_y(Alignment::Center),
            row![
                text("Play mode:").size(14).color(WHITE),
                pick_list(BowModeView::ALL.to_vec(), Some(vm.bow_mode), Message::ModeSelected),
                checkbox("Enable pad/guitar X output", pfp.vibrato)
                    .on_toggle(Message::VibratoChanged)
                    .style(|theme, status| checkbox::Style {
                        text_color: Some(WHITE),
                        ..checkbox::primary(theme, status)
                    }),
            ].spacing(8).align_y(Alignment::Center),
            row![
                text("PFP input:").size(14).color(WHITE),
                pick_list(pfp.ports.clone(), pfp.selected_port.clone(), Message::InputSelected)
                    .placeholder("Select MIDI input").width(300),
                button("Refresh").on_press(Message::RefreshInputs),
                button("Disconnect").on_press(Message::DisconnectInput),
            ].spacing(8).align_y(Alignment::Center),
            text("PFP: CC 40/41 are unverified defaults. Use Learn or edit the pinned MIDI mapping.")
                .size(12).color(WHITE),
        ]
        .spacing(8);
        let surface_panel = if vm.bow_mode.is_touch_gated() {
            let mut panel = column![
                text("Surface response (shared by PFP and touchpad)").size(14).color(WHITE),
                row![
                    text(format!("Bow sensitivity: {:.1}x", touchpad.sensitivity)).color(WHITE),
                    slider(0.1..=5.0, touchpad.sensitivity, Message::TouchpadSensitivityChanged)
                        .step(0.1).width(240),
                ].spacing(8).align_y(Alignment::Center),
                row![
                    text(format!("Bow smoothing: {} ms", touchpad.smoothing_ms)).color(WHITE),
                    slider(10..=500, touchpad.smoothing_ms, Message::TouchpadSmoothingChanged)
                        .step(10_u16).width(240),
                    text("Higher = smoother, slower response").size(12).color(WHITE),
                ].spacing(8).align_y(Alignment::Center),
                row![
                    text(format!("Border deadzone: {}% per edge", touchpad.border_deadzone_percent)).color(WHITE),
                    slider(0..=25, touchpad.border_deadzone_percent, Message::TouchpadBorderDeadzoneChanged)
                        .step(1_u16).width(240),
                    text("Borders saturate X/Y at their endpoints").size(12).color(WHITE),
                ].spacing(8).align_y(Alignment::Center),
            ].spacing(8);
            if vm.bow_mode.is_touchpad() {
                panel = panel.push(text(format!("Touchpad: {} | {}", touchpad.status,
                    touchpad.position.map_or_else(|| "No touch".into(),
                        |(x, y)| format!("Touch X {:.0}%  Y {:.0}%", x * 100.0, y * 100.0))))
                    .size(14).color(WHITE));
                panel = panel.push(row![
                    button(if touchpad.paused { "Resume capture" } else { "Pause capture" })
                        .on_press(if touchpad.paused { Message::ResumeTouchpad } else { Message::PauseTouchpad }),
                    text("Esc toggles capture while focused. Lift and retouch after resuming.")
                        .size(12).color(WHITE),
                ].spacing(8).align_y(Alignment::Center));
            }
            Some(container(panel).padding(8))
        } else { None };
        let content = column![frame, indicators].spacing(12).padding(8).width(940);
        let background = image(self.dark_wood.clone())
            .width(Length::Fill)
            .height(Length::Fill)
            .content_fit(ContentFit::Fill);
        let content = scrollable(content).height(Length::Fill).direction(scrollable::Direction::Both {
            vertical: scrollable::Scrollbar::default(),
            horizontal: scrollable::Scrollbar::default(),
        });
        let mut foreground = column![content, output_pressure];
        if let Some(panel) = surface_panel {
            foreground = foreground.push(panel);
        }
        let foreground = foreground.push(midi_input_panel(vm, pfp))
            .width(Length::Fill).height(Length::Fill);
        stack![background, foreground]
            .width(Length::Fill).height(Length::Fill).into()
    }
}

fn midi_input_panel(vm: &ViewModel, pfp: &PfpControls) -> Element<'static, Message> {
    let input = &vm.pfp_input;
    let pfp_mode = vm.bow_mode.is_pfp();
    let status = if pfp.selected_port.is_none() {
        "Disconnected"
    } else if pfp.receiving {
        "RECEIVING"
    } else if input.received_count == 0 {
        "Waiting for MIDI"
    } else {
        "Idle"
    };
    let panel = column![
        row![
            text("MIDI IN").size(16).color(WHITE),
            text(status).size(14).color(if pfp.receiving {
                Color::from_rgb(0.35, 1.0, 0.55)
            } else { SECONDARY }),
            text(format!("Messages: {}", input.received_count)).size(13).color(WHITE),
            text(midi_message_text(input)).size(13).color(WHITE).width(Length::Fill),
        ].spacing(12).align_y(Alignment::Center),
        text("Incoming controller MIDI: learn X/Y here. Set outgoing synth destinations in MIDI OUT.")
            .size(12).color(WHITE),
        row![
            text(format!("Input mapping [{}]:", vm.bow_mode)).size(13).color(WHITE),
            text("Ch").size(13).color(WHITE),
            text_input("1-16", &pfp.channel).on_input(Message::ChannelChanged).width(55),
            text("X CC").size(13).color(WHITE),
            text_input("0-127", &pfp.x_cc).on_input(Message::XccChanged).width(60),
            text("Y CC").size(13).color(WHITE),
            text_input("0-127", &pfp.y_cc).on_input(Message::YccChanged).width(60),
            button("Apply").on_press_maybe(pfp_mode.then_some(Message::ApplyMapping)),
            button("Reset").on_press_maybe(pfp_mode.then_some(Message::ResetMapping)),
            learn_button("X", LearnTarget::X, pfp.learning, pfp_mode),
            learn_button("Y", LearnTarget::Y, pfp.learning, pfp_mode),
            text(match (pfp_mode, pfp.learning) {
                (false, _) => "Select a PFP play mode to map".to_string(),
                (_, Some(target)) => format!("Move the controller's {target:?} control..."),
                _ => String::new(),
            }).size(12).color(WHITE),
        ].spacing(8).align_y(Alignment::Center),
        row![
            text(format!("PFP ch {}", input.config.channel)).size(13).color(WHITE),
            pfp_input_level(format!("X / CC{}", input.config.x_cc), input.x),
            pfp_input_level(format!("Y / CC{}", input.config.y_cc), input.y),
            pfp_input_level("Note On velocity".into(), input.velocity),
            container(text(input.note.map_or_else(
                || "Touch: OFF".into(), |note| format!("Touch: ON ({note})"),
            )).size(13).color(if input.note.is_some() {
                Color::from_rgb(0.35, 1.0, 0.55)
            } else { SECONDARY })).width(Length::FillPortion(2)),
        ].spacing(12).align_y(Alignment::Center),
    ].spacing(8);
    let panel = if let Some(error) = &pfp.error {
        panel.push(text(error.clone()).size(12).color(Color::from_rgb(1.0, 0.6, 0.4)))
    } else { panel };
    container(panel).padding(8).width(Length::Fill)
        .style(|_| container::Style {
            background: Some(Color::from_rgb(0.05, 0.07, 0.08).into()),
            border: iced::Border {
                color: WHITE,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        }).into()
}

fn learn_button(
    axis: &'static str, target: LearnTarget, learning: Option<LearnTarget>, enabled: bool,
) -> Element<'static, Message> {
    let active = learning == Some(target);
    button(text(if active { format!("Cancel {axis}") } else { format!("Learn {axis}") }).size(13))
        .on_press_maybe(enabled.then_some(if active {
            Message::LearnCancel
        } else {
            Message::LearnStart(target)
        }))
        .into()
}

fn output_mapping_panel(vm: &ViewModel, output: &OutputControls) -> Element<'static, Message> {
    let enabled = vm.bow_mode.is_touch_gated();
    let expression = pick_list(OutputKind::all(), Some(output.expression_kind), Message::ExpressionOutputSelected)
        .text_size(13).width(Length::Fill);
    let modulation = pick_list(OutputKind::all(), Some(output.modulation_kind), Message::ModulationOutputSelected)
        .text_size(13).width(Length::Fill);
    let controls = row![
        text(format!("MIDI OUT [{}]", vm.bow_mode)).size(13).color(WHITE),
        text(if vm.bow_mode.is_touchpad() { "Y" } else { "Expression" }).size(13).color(WHITE), expression,
        button("Apply").on_press_maybe(enabled.then_some(Message::ApplyOutputMapping)),
        button("Reset").on_press_maybe(enabled.then_some(Message::ResetOutputMapping)),
    ].spacing(8).align_y(Alignment::Center);
    let mut panel = column![
        controls,
        text("Outgoing synth controls, saved per mode. To match touchpad, use the same destinations.")
            .size(12).color(WHITE),
        row![text("X/mod").size(13).color(WHITE), modulation]
            .spacing(8).align_y(Alignment::Center),
        text(if vm.bow_mode.is_touchpad() {
            "Y = bow speed in bow mode, Y position in pad/guitar; X/mod = pad/guitar X. Bend: 0 down, 64 neutral, 127 up."
        } else if enabled {
            "Expression = bow speed or Y; X/mod = pad/guitar X. Bend: 0 down, 64 neutral, 127 up; release resets neutral."
        } else { "Select a PFP or touchpad play mode to map output." }).size(12).color(WHITE),
    ].spacing(4);
    if [output.expression_kind, output.modulation_kind].iter()
        .any(|kind| matches!(kind, OutputKind::Cc(120..=127)))
    {
        panel = panel.push(text("Warning: CC120-127 change channel modes or stop/reset the synthesizer; they are not continuous sound controls.")
            .size(12).color(Color::from_rgb(1.0, 0.6, 0.4)));
    }
    panel.into()
}

fn midi_message_text(input: &PfpInputMonitor) -> String {
    let Some(bytes) = input.last_message else {
        return "Last: -".into();
    };
    let channel = (bytes[0] & 0x0F) + 1;
    match (bytes[0] & 0xF0, input.last_message_len) {
        (0xB0, 3) => format!("Last: ch {channel} CC{} = {}", bytes[1], bytes[2]),
        (0x90, 3) if bytes[2] > 0 =>
            format!("Last: ch {channel} Note On {} velocity {}", bytes[1], bytes[2]),
        (0x80 | 0x90, 3) => format!("Last: ch {channel} Note Off {}", bytes[1]),
        (_, 1) => format!("Last: {:02X}", bytes[0]),
        (_, 2) => format!("Last: {:02X} {:02X}", bytes[0], bytes[1]),
        _ => format!("Last: {:02X} {:02X} {:02X}{}", bytes[0], bytes[1], bytes[2],
            if bytes[0] == 0xF0 { " ..." } else { "" }),
    }
}

fn pfp_input_level(label: String, value: Option<u8>) -> Element<'static, Message> {
    container(column![
        text(format!("{label}: {}", value.map_or_else(|| "-".into(), |v| v.to_string())))
            .size(12).color(WHITE),
        progress_bar(0.0..=127.0, f32::from(value.unwrap_or(0)))
            .height(5)
            .style(|_| progress_bar::Style {
                background: BLACK.into(),
                bar: Color::from_rgb(0.25, 0.8, 0.9).into(),
                border: iced::Border::default(),
            }),
    ].spacing(3)).width(Length::FillPortion(2)).into()
}

#[derive(Clone, Copy)]
struct KeySpec {
    label: &'static str,
    code: Option<u16>,
    note: bool,
    width: u16,
}

impl KeySpec {
    const fn note(label: &'static str, code: u16) -> Self {
        Self { label, code: Some(code), note: true, width: 4 }
    }

    const fn fun(label: &'static str, code: u16, width: u16) -> Self {
        Self { label, code: Some(code), note: false, width }
    }

    const fn space(width: u16) -> Self {
        Self { label: "", code: None, note: false, width }
    }

    const fn unmapped(label: &'static str) -> Self {
        Self { label, code: None, note: false, width: 4 }
    }
}

// Widths are quarter-key units, shared across every row.
fn main_layout() -> [Vec<KeySpec>; 6] {
    [
        vec![
            KeySpec::fun("Esc", 0x1B, 4), KeySpec::space(4),
            KeySpec::note("F1", 0x70), KeySpec::note("F2", 0x71),
            KeySpec::note("F3", 0x72), KeySpec::note("F4", 0x73), KeySpec::space(2),
            KeySpec::note("F5", 0x74), KeySpec::note("F6", 0x75),
            KeySpec::note("F7", 0x76), KeySpec::note("F8", 0x77), KeySpec::space(2),
            KeySpec::note("F9", 0x78), KeySpec::note("F10", 0x79),
            KeySpec::note("F11", 0x7A), KeySpec::note("F12", 0x7B),
            KeySpec::space(2), KeySpec::fun("Prt", 0x2C, 4),
            KeySpec::unmapped("Scr"), KeySpec::unmapped("Pause"),
        ],
        vec![
            KeySpec::fun("BOW", 0xDC, 4),
            KeySpec::note("1", 0x31), KeySpec::note("2", 0x32),
            KeySpec::note("3", 0x33), KeySpec::note("4", 0x34),
            KeySpec::note("5", 0x35), KeySpec::note("6", 0x36),
            KeySpec::note("7", 0x37), KeySpec::note("8", 0x38),
            KeySpec::note("9", 0x39), KeySpec::note("0", 0x30),
            KeySpec::note("'", 0xDB), KeySpec::note("ì", 0xDD),
            KeySpec::fun("MOD", 0x08, 8), KeySpec::space(2),
            KeySpec::fun("KB 1", 0x2D, 4), KeySpec::fun("Home", 0x24, 4),
            KeySpec::fun("MIDI+", 0x21, 4),
        ],
        vec![
            KeySpec::fun("Tab", 0x09, 6),
            KeySpec::note("Q", 0x51), KeySpec::note("W", 0x57),
            KeySpec::note("E", 0x45), KeySpec::note("R", 0x52),
            KeySpec::note("T", 0x54), KeySpec::note("Y", 0x59),
            KeySpec::note("U", 0x55), KeySpec::note("I", 0x49),
            KeySpec::note("O", 0x4F), KeySpec::note("P", 0x50),
            KeySpec::note("è", 0xBA), KeySpec::note("+", 0xBB),
            KeySpec::fun("SEL", 0x0D, 6), KeySpec::space(2),
            KeySpec::fun("KB 2", 0x2E, 4), KeySpec::fun("End", 0x23, 4),
            KeySpec::fun("MIDI-", 0x22, 4),
        ],
        vec![
            KeySpec::fun("Caps", 0x14, 7),
            KeySpec::note("A", 0x41), KeySpec::note("S", 0x53),
            KeySpec::note("D", 0x44), KeySpec::note("F", 0x46),
            KeySpec::note("G", 0x47), KeySpec::note("H", 0x48),
            KeySpec::note("J", 0x4A), KeySpec::note("K", 0x4B),
            KeySpec::note("L", 0x4C), KeySpec::note("ò", 0xC0),
            KeySpec::note("à", 0xDE), KeySpec::note("ù", 0xBF),
            KeySpec::fun("", 0x0D, 5), KeySpec::space(14),
        ],
        vec![
            KeySpec::fun("Shift", 0xA0, 5), KeySpec::fun("<", 0xE2, 4),
            KeySpec::note("Z", 0x5A), KeySpec::note("X", 0x58),
            KeySpec::note("C", 0x43), KeySpec::note("V", 0x56),
            KeySpec::note("B", 0x42), KeySpec::note("N", 0x4E),
            KeySpec::note("M", 0x4D), KeySpec::note(",", 0xBC),
            KeySpec::note(".", 0xBE), KeySpec::note("-", 0xBD),
            KeySpec::fun("Shift", 0xA1, 11), KeySpec::space(6),
            KeySpec::fun("O +", 0x26, 4), KeySpec::space(4),
        ],
        vec![
            KeySpec::fun("DRONE", 0xA2, 5), KeySpec::fun("Win", 0x5B, 5),
            KeySpec::fun("Alt", 0xA4, 5), KeySpec::fun("OCTAVE", 0x20, 25),
            KeySpec::fun("AltGr", 0xA5, 5), KeySpec::fun("Win", 0x5C, 5),
            KeySpec::fun("Menu", 0x5D, 5), KeySpec::fun("Ctrl", 0xA3, 5),
            KeySpec::space(2), KeySpec::fun("T -", 0x25, 4),
            KeySpec::fun("O -", 0x28, 4), KeySpec::fun("T +", 0x27, 4),
        ],
    ]
}

fn numpad_layout() -> [Vec<KeySpec>; 6] {
    [
        vec![KeySpec::space(12)],
        vec![KeySpec::fun("Num", 0x90, 4), KeySpec::fun("B", 0x6F, 4), KeySpec::fun("N", 0x6A, 4)],
        vec![KeySpec::fun("G#", 0x67, 4), KeySpec::fun("A", 0x68, 4), KeySpec::fun("A#", 0x69, 4)],
        vec![KeySpec::fun("F", 0x64, 4), KeySpec::fun("F#", 0x65, 4), KeySpec::fun("G", 0x66, 4)],
        vec![KeySpec::fun("D", 0x61, 4), KeySpec::fun("D#", 0x62, 4), KeySpec::fun("E", 0x63, 4)],
        vec![KeySpec::fun("C", 0x60, 8), KeySpec::fun("C#", 0x6E, 4)],
    ]
}

fn find_key(keyboard: &KeyboardView, code: u16, note: bool) -> Option<&KeyView> {
    if note {
        keyboard.rows.iter().flatten().find(|key| key.key_code == code)
    } else {
        keyboard.fun_keys.iter().find(|key| key.key_code == code)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Pressed {
    Neither,
    Primary,
    Secondary,
    Both,
}

fn pressed(primary: Option<&KeyView>, secondary: Option<&KeyView>) -> Pressed {
    match (primary.is_some_and(|key| key.state == KeyPressState::Down),
           secondary.is_some_and(|key| key.state == KeyPressState::Down)) {
        (false, false) => Pressed::Neither,
        (true, false) => Pressed::Primary,
        (false, true) => Pressed::Secondary,
        (true, true) => Pressed::Both,
    }
}

fn note_color(note: Option<MidiNotes>, scale: Option<&ScaleView>) -> Color {
    let (Some(note), Some(scale)) = (note, scale) else { return BLACK };
    let root = scale.root as u8;
    if root >= 12 || note == MidiNotes::NAN {
        return BLACK;
    }
    let offset = (note.to_abs_note() as u8 + 12 - root) % 12;
    let steps: &[u8] = match scale.code {
        ScaleCodes::Maj => &[0, 2, 4, 5, 7, 9, 11],
        ScaleCodes::Min => &[0, 2, 3, 5, 7, 8, 10],
        ScaleCodes::Chrom => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    };
    const COLORS: [Color; 7] = [
        Color::from_rgb(0.20, 0.0, 0.0), Color::from_rgb(0.20, 0.10, 0.0),
        Color::from_rgb(0.20, 0.20, 0.0), Color::from_rgb(0.05, 0.20, 0.0),
        Color::from_rgb(0.0, 0.20, 0.20), Color::from_rgb(0.0, 0.035, 0.20),
        Color::from_rgb(0.17, 0.0, 0.20),
    ];
    steps.iter().position(|&step| step == offset).map_or(BLACK, |i| COLORS[i % COLORS.len()])
}

fn selector_color(code: Option<u16>, scale: Option<&ScaleView>) -> Color {
    let (Some(code), Some(scale)) = (code, scale) else { return BLACK };
    let root = match code {
        0x60 => 0, 0x6E => 1, 0x61 => 2, 0x62 => 3,
        0x63 => 4, 0x64 => 5, 0x65 => 6, 0x66 => 7,
        0x67 => 8, 0x68 => 9, 0x69 => 10, 0x6F => 11,
        _ => return BLACK,
    };
    if scale.root as u8 != root {
        return BLACK;
    }
    match scale.code {
        ScaleCodes::Maj => Color::from_rgb(0.20, 0.0, 0.0),
        ScaleCodes::Min => Color::from_rgb(0.0, 0.031, 0.20),
        ScaleCodes::Chrom => BLACK,
    }
}

fn render_rows(
    rows: &[Vec<KeySpec>], primary: &KeyboardView, secondary: &KeyboardView,
    scale: Option<&ScaleView>,
) -> Element<'static, Message> {
    let mut result = column![];
    for keys in rows {
        let mut line = row![];
        for key in keys {
            line = line.push(
                container(render_key(*key, primary, secondary, scale, KEY_HEIGHT))
                    .width(Length::FillPortion(key.width)),
            );
        }
        result = result.push(line.height(KEY_HEIGHT));
    }
    container(result.width(Length::Fill))
        .style(|_| container::Style::default().background(BLACK))
        .into()
}

fn render_numpad(
    primary: &KeyboardView, secondary: &KeyboardView, scale: Option<&ScaleView>,
) -> Element<'static, Message> {
    let right = column![
        Space::with_height(KEY_HEIGHT),
        render_key(KeySpec::fun("-", 0x6D, 4), primary, secondary, scale, KEY_HEIGHT),
        render_key(KeySpec::fun("+", 0x6B, 4), primary, secondary, scale, KEY_HEIGHT * 2.0),
        render_key(KeySpec::fun("SEL", NUMPAD_ENTER, 4), primary, secondary, scale, KEY_HEIGHT * 2.0),
    ];
    container(row![
        container(render_rows(&numpad_layout(), primary, secondary, scale)).width(Length::FillPortion(3)),
        container(right).width(Length::FillPortion(1)),
    ]).style(|_| container::Style::default().background(BLACK)).into()
}

fn render_key(
    key: KeySpec, primary: &KeyboardView, secondary: &KeyboardView,
    scale: Option<&ScaleView>, height: f32,
) -> Element<'static, Message> {
    if key.code.is_none() && key.label.is_empty() {
        return Space::new(Length::Fill, height).into();
    }

    let first = key.code.and_then(|code| find_key(primary, code, key.note));
    let second = key.code.and_then(|code| find_key(secondary, code, key.note));
    let base = if key.note {
        note_color(first.and_then(|key| key.midi_note), scale)
    } else {
        selector_color(key.code, scale)
    };
    let (left, right, foreground) = match pressed(first, second) {
        Pressed::Neither => (base, base, WHITE),
        Pressed::Primary => (WHITE, WHITE, BLACK),
        Pressed::Secondary => (SECONDARY, SECONDARY, BLACK),
        Pressed::Both => (WHITE, SECONDARY, BLACK),
    };
    let background = row![
        container(Space::new(Length::Fill, Length::Fill))
            .width(Length::FillPortion(1)).height(Length::Fill)
            .style(move |_| container::Style::default().background(left)),
        container(Space::new(Length::Fill, Length::Fill))
            .width(Length::FillPortion(1)).height(Length::Fill)
            .style(move |_| container::Style::default().background(right)),
    ].height(Length::Fill);
    let label_size = if key.label.len() > 4 { 10 } else { 12 };
    let label = container(text(key.label).size(label_size).color(foreground))
        .padding([3, 2]).width(Length::Fill).height(Length::Fill);
    let tile = stack![background, label].width(Length::Fill).height(Length::Fill);
    container(tile)
        .width(Length::Fill)
        .height(height)
        .padding(1)
        .style(|_| container::Style::default().border(iced::Border {
            color: Color::from_rgb(0.25, 0.25, 0.25),
            width: 1.0,
            radius: 2.0.into(),
        }))
        .into()
}

fn info(label: &'static str, value: String, width: u16) -> Element<'static, Message> {
    container(row![text(format!("{label}:")).size(14).color(WHITE),
                   text(value).size(14).color(WHITE)]
        .spacing(8))
        .width(Length::FillPortion(width)).clip(true).into()
}

fn keyboard_status(label: &'static str, keyboard: &KeyboardView) -> Element<'static, Message> {
    row![
        info(label, keyboard.device_name.clone().unwrap_or_else(|| "-".into()), 3),
        info("Octave", keyboard.octave.to_string(), 3),
        info("Transp", keyboard.transp.to_string(), 3),
    ].spacing(12).into()
}

fn layout_button(label: &'static str, layout: LayoutType, selected: LayoutType) -> Element<'static, Message> {
    button(text(label).size(13).color(WHITE))
        .padding([4, 10])
        .style(move |_, _| button::Style {
            background: Some(if layout == selected {
                Color::from_rgb(0.32, 0.22, 0.13).into()
            } else {
                Color::from_rgb(0.12, 0.12, 0.12).into()
            }),
            text_color: WHITE,
            ..Default::default()
        })
        .on_press(Message::LayoutSelected(layout))
        .into()
}

#[derive(Debug, Clone)]
pub enum Message {
    GuitarVoicingSelected(GuitarVoicing),
    LayoutSelected(LayoutType),
    ModeSelected(BowModeView),
    InputSelected(MidiInputSelection),
    RefreshInputs,
    DisconnectInput,
    ChannelChanged(String),
    XccChanged(String),
    YccChanged(String),
    ApplyMapping,
    ResetMapping,
    ExpressionOutputSelected(OutputKind),
    ModulationOutputSelected(OutputKind),
    ApplyOutputMapping,
    ResetOutputMapping,
    LearnStart(LearnTarget),
    LearnCancel,
    VibratoChanged(bool),
    TouchpadSensitivityChanged(f32),
    TouchpadSmoothingChanged(u16),
    TouchpadBorderDeadzoneChanged(u16),
    ExpressionRateChanged(u16),
    PauseTouchpad,
    ResumeTouchpad,
}

#[cfg(test)]
mod tests {
    use super::*;
    use computharp_core::color::RgbaColor;
    use computharp_core::keyboard::KKeyType;
    use computharp_core::music::AbsNotes;

    #[test]
    fn output_choices_cover_every_cc_with_names_and_preserve_exact_destinations() {
        let choices = OutputKind::all();
        assert_eq!(choices.len(), 131);
        for cc in 0..=127 {
            let kind = OutputKind::Cc(cc);
            assert_eq!(choices.iter().filter(|choice| **choice == kind).count(), 1);
            let label = kind.to_string();
            assert!(label.starts_with(&format!("CC{cc} (")) && label.ends_with(')'), "{label}");
            let mapping = OutputMapping {
                expression: OutputDestination::Cc(cc), modulation: OutputDestination::Disabled,
            };
            assert_eq!(OutputControls::from_mapping(mapping).mapping().unwrap(), mapping);
        }
        for kind in [OutputKind::Disabled, OutputKind::PitchBend, OutputKind::ChannelPressure] {
            assert_eq!(choices.iter().filter(|choice| **choice == kind).count(), 1);
            let mapping = OutputMapping {
                expression: kind.destination(), modulation: OutputDestination::Disabled,
            };
            assert_eq!(OutputControls::from_mapping(mapping).mapping().unwrap(), mapping);
        }
        for (cc, expected) in [
            (1, "CC1 (Modulation wheel)"),
            (7, "CC7 (Channel volume)"),
            (33, "CC33 (Modulation wheel LSB)"),
            (64, "CC64 (Sustain / Damper pedal)"),
            (74, "CC74 (Brightness)"),
            (88, "CC88 (High-resolution velocity prefix)"),
            (102, "CC102 (Undefined)"),
            (123, "CC123 (All notes off - channel mode)"),
        ] {
            assert_eq!(OutputKind::Cc(cc).to_string(), expected);
        }
        let mut controls = OutputControls::from_mapping(OutputMapping::default());
        controls.modulation_kind = OutputKind::Cc(11);
        assert!(controls.mapping().is_err(), "Named selections must still reject conflicting destinations");
    }

    fn key(state: KeyPressState) -> KeyView {
        KeyView {
            text: "Z".into(), key_code: 0x5A, state, midi_note: MidiNotes::from_pitch_value(60),
            key_type: KKeyType::Note, background: RgbaColor::BLACK, is_active_key: false,
        }
    }

    #[test]
    fn midi_diagnostics_show_actual_channel_cc_and_short_messages() {
        let mut input = PfpInputMonitor {
            last_message: Some([0xB4, 74, 96]),
            last_message_len: 3,
            ..Default::default()
        };
        assert_eq!(midi_message_text(&input), "Last: ch 5 CC74 = 96");
        input.last_message = Some([0x90, 36, 0]);
        assert_eq!(midi_message_text(&input), "Last: ch 1 Note Off 36");
        input.last_message = Some([0xD2, 99, 0]);
        input.last_message_len = 2;
        assert_eq!(midi_message_text(&input), "Last: D2 63");
        input.last_message = Some([0xF8, 0, 0]);
        input.last_message_len = 1;
        assert_eq!(midi_message_text(&input), "Last: F8");
    }

    #[test]
    fn highlights_each_keyboard_independently_and_together() {
        let down = key(KeyPressState::Down);
        let up = key(KeyPressState::Up);
        assert_eq!(pressed(Some(&up), Some(&up)), Pressed::Neither);
        assert_eq!(pressed(Some(&down), Some(&up)), Pressed::Primary);
        assert_eq!(pressed(Some(&up), Some(&down)), Pressed::Secondary);
        assert_eq!(pressed(Some(&down), Some(&down)), Pressed::Both);
        assert_eq!(pressed(None, Some(&down)), Pressed::Secondary);
    }

    #[test]
    fn colors_only_notes_in_the_selected_scale() {
        let scale = ScaleView { root: AbsNotes::C, code: ScaleCodes::Maj, name: "C maj".into() };
        assert_ne!(note_color(MidiNotes::from_pitch_value(60), Some(&scale)), BLACK);
        assert_eq!(note_color(MidiNotes::from_pitch_value(61), Some(&scale)), BLACK);
        assert_eq!(note_color(MidiNotes::from_pitch_value(60), None), BLACK);
        assert_ne!(selector_color(Some(0x60), Some(&scale)), BLACK);
        assert_eq!(selector_color(Some(0x61), Some(&scale)), BLACK);
    }

    #[test]
    fn finds_keyboard_states_by_key_code_independently_of_order() {
        let mut vm = ViewModel::empty();
        let mut other = key(KeyPressState::Down);
        other.key_code = 0x58;
        vm.primary_keyboard.rows = vec![vec![other, key(KeyPressState::Down)]];
        vm.secondary_keyboard.rows = vec![vec![key(KeyPressState::Down)]];
        assert_eq!(
            pressed(find_key(&vm.primary_keyboard, 0x5A, true),
                    find_key(&vm.secondary_keyboard, 0x5A, true)),
            Pressed::Both,
        );
        vm.primary_keyboard.rows[0][1].state = KeyPressState::Up;
        assert_eq!(
            pressed(find_key(&vm.primary_keyboard, 0x5A, true),
                    find_key(&vm.secondary_keyboard, 0x5A, true)),
            Pressed::Secondary,
        );
    }

    #[test]
    fn keyboard_rows_use_shared_iso_key_positions() {
        let rows = main_layout();
        for row in &rows {
            assert_eq!(row.iter().map(|key| key.width).sum::<u16>(), 74);
        }
        let position = |row: &[KeySpec], code| {
            let mut x = 0;
            for key in row {
                if key.code == Some(code) {
                    return (x, key.width);
                }
                x += key.width;
            }
            panic!("key {code:#x} is missing");
        };
        assert_eq!(position(&rows[1], 0x31), (4, 4));
        assert_eq!(position(&rows[2], 0x51), (6, 4));
        assert_eq!(position(&rows[3], 0x41), (7, 4));
        assert_eq!(position(&rows[4], 0x5A), (9, 4));
        assert_eq!(position(&rows[4], 0xA1), (49, 11));
        assert_eq!(position(&rows[5], 0x20), (15, 25));
        assert_eq!(position(&rows[4], 0x26).0, position(&rows[5], 0x28).0);

        let pad = numpad_layout();
        for row in &pad {
            assert_eq!(row.iter().map(|key| key.width).sum::<u16>(), 12);
        }
        assert_eq!(position(&pad[5], 0x60), (0, 8));
    }
}
