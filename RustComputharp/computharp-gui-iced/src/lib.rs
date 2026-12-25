//! iced presentation of the original Computharp keyboard and indicators.

pub mod terminal;

use computharp_core::input::NUMPAD_ENTER;
use computharp_core::keyboard::{KeyboardId, KeyPressState};
use computharp_core::layout::LayoutPreset;
use computharp_core::music::MidiNotes;
use computharp_core::view_model::{
    BowModeView, GuitarVoicing, KeyboardDisplay, KeyboardLegends, KeyboardProfile, KeyboardView, KeyView,
    MappingEditorView, MappingSlotView, ScaleView, ViewModel, KeyColorScheme,
};
use iced::widget::{canvas, column, container, image, row, scrollable, stack, text, Space};
use iced::{Color, ContentFit, Element, Length};

const WHITE: Color = Color::WHITE;
const BLACK: Color = Color::BLACK;
const SECONDARY: Color = Color::from_rgb(0.624, 0.624, 0.624);
const CONFLICT_RED: Color = Color::from_rgb(1.0, 0.25, 0.25);
pub const DESIGN_WIDTH: f32 = 1500.0;
const UI_TEXT_PX: f32 = 14.0;
const MENU_TEXT_PX: f32 = terminal::TEXT_PX;
const CONSOLE_WIDTH: f32 = 280.0;
const GAP: f32 = 12.0;
const FRAME_PADDING: f32 = 12.0;
const OUTER_MARGIN: f32 = 8.0;
const BOTTOM_ROW_HEIGHT: f32 = 170.0;
const STATUS_ROW_HEIGHT: f32 = 175.0;
const XY_SIZE: f32 = 120.0;

fn pmp_point(input: &computharp_core::pfp::PfpInputMonitor, multiplayer: bool) -> Option<(f64, f64)> {
    let active = if multiplayer { input.config.fingers_cc.is_some() && input.fingers > 0 }
        else { input.note.is_some() };
    active.then_some(()).and(input.x.zip(input.y))
        .map(|(x, y)| (f64::from(x) / 127.0, 1.0 - f64::from(y) / 127.0))
}

fn opacity(transparency: u8) -> f32 {
    1.0 - f32::from(transparency) / 100.0
}

fn wood_opacity(display: KeyboardDisplay) -> f32 {
    display.wood_plank.map_or_else(|| opacity(display.background_transparency), |enabled| if enabled { 1.0 } else { 0.0 })
}

fn transparent_background(color: Color, transparency: u8) -> Color {
    Color { a: color.a * opacity(transparency), ..color }
}

fn effective_display(mut display: KeyboardDisplay) -> KeyboardDisplay {
    if !display.transparency_enabled {
        display.background_transparency = 0;
        display.screen_transparency = 0;
        display.key_transparency = 0;
        display.colored_key_transparency = 0;
    }
    display
}

fn key_fill(base: Color, visible: Color, display: KeyboardDisplay) -> Color {
    let transparency = if base.r == 0.0 && base.g == 0.0 && base.b == 0.0 {
        display.key_transparency
    } else {
        display.colored_key_transparency
    };
    transparent_background(visible, transparency)
}

struct OutsideBackground {
    inner_height: f32,
    transparency: u8,
}

impl<Message> canvas::Program<Message> for OutsideBackground {
    type State = ();

    fn draw(&self, _: &(), renderer: &iced::Renderer, _: &iced::Theme, bounds: iced::Rectangle,
        _: iced::mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let margin = 2.0;
        let bottom = (margin + self.inner_height).min(bounds.height);
        let side = margin.min(bounds.width / 2.0);
        let color = transparent_background(BLACK, self.transparency);
        for (x, y, width, height) in [
            (0.0, 0.0, bounds.width, margin.min(bounds.height)),
            (0.0, margin, side, (bottom - margin).max(0.0)),
            (bounds.width - side, margin, side, (bottom - margin).max(0.0)),
            (0.0, bottom, bounds.width, (bounds.height - bottom).max(0.0)),
        ] {
            frame.fill_rectangle(iced::Point::new(x, y), iced::Size::new(width, height), color);
        }
        vec![frame.into_geometry()]
    }
}

/// Keys keep their proportions at any window width: a four-unit key is square.
fn key_height(logical_width: f32) -> f32 {
    // 90 flexible units remain after margins, frame padding, the console and the numpad gap.
    let unit = (logical_width - 2.0 * OUTER_MARGIN - 2.0 * FRAME_PADDING - CONSOLE_WIDTH - GAP - GAP) / 90.0;
    (unit * 4.0).clamp(24.0, 72.0)
}

/// Legends use the interface's text size, shrinking only when a key is too narrow for them.
fn label_px(key_h: f32, units: u16, chars: usize) -> f32 {
    let preferred = UI_TEXT_PX;
    // A four-unit key is key_h wide; Hack glyphs are about 0.6 em wide; leave room for the border.
    let key_width = key_h * f32::from(units) / 4.0 - 6.0;
    let fitting = key_width / (0.6 * chars.max(1) as f32);
    preferred.min(fitting).max(8.0)
}

fn numpad_label_px(key_h: f32, units: u16, chars: usize) -> f32 {
    let width = key_h * f32::from(units) / 4.0 - 6.0;
    UI_TEXT_PX.min(width / (0.6 * chars.max(1) as f32)).max(3.0)
}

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
            Self::Virtual => f.write_str("Computharp:PMP input (virtual)"),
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
    Fingers,
    Distance,
    Area,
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
    pub contacts: Vec<(f64, f64)>,
}

impl Default for TouchpadControls {
    fn default() -> Self {
        let settings = computharp_core::pfp::TouchpadSettings::default();
        Self {
            status: "Inactive".into(), sensitivity: settings.sensitivity as f32,
            smoothing_ms: settings.smoothing_ms, paused: false, settings_error: None, position: None,
            contacts: Vec::new(),
            border_deadzone_percent: settings.border_deadzone_percent,
            expression_hz: computharp_core::output_guard::DEFAULT_EXPRESSION_HZ,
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
            light_wood: image::Handle::from_bytes(
                &include_bytes!("../../computharp/Backgrounds/LightWood.jpg")[..],
            ),
        }
    }

    pub fn render(
        &self, vm: &ViewModel, pfp: &PfpControls, touchpad: &TouchpadControls, logical_width: f32,
    ) -> Element<'static, Message> {
        let logical_width = logical_width.min(DESIGN_WIDTH);
        let display = effective_display(vm.keyboard_display);
        let key_h = key_height(logical_width);
        let primary = &vm.primary_keyboard;
        let secondary = &vm.secondary_keyboard;
        let scale = vm.scale.as_ref();

        let profile = display.profile;
        let terminal_keys = if !vm.console.active { TerminalKeys::Playing }
            else if vm.console.edit_digits_only { TerminalKeys::Digits }
            else if vm.console.edit.is_some() { TerminalKeys::Text }
            else { TerminalKeys::Menu };
        let editor_active = !vm.console.active && vm.mapping_editor.is_none() && vm.arpeggiator_editor.is_some();
        let physical_labels = editor_active || (!vm.console.active && vm.mapping_editor.is_some());
        let main = if vm.console.active {
            render_rows(&main_layout(profile), primary, secondary, scale, display, false, false, terminal_keys, key_h)
        } else if let Some(editor) = &vm.mapping_editor {
            render_mapping_rows(profile, primary, secondary, scale, display, editor, key_h)
        } else if let Some(editor) = &vm.arpeggiator_editor {
            render_arpeggiator_rows(profile, primary, secondary, scale, display, editor, key_h)
        } else {
            render_rows(&main_layout(profile), primary, secondary, scale, display, false, false, terminal_keys, key_h)
        };
        let main = container(main)
            .width(Length::FillPortion(if profile == KeyboardProfile::LaptopIntegratedIso { 60 } else { 74 }));
        let keyboard = if profile.has_numpad() {
            let gap = if matches!(profile, KeyboardProfile::Compact96 | KeyboardProfile::LaptopIntegratedIso) {
                GAP * 0.25
            } else { GAP };
            row![
                main,
                Space::with_width(gap),
                container(render_numpad(primary, secondary, scale, display, editor_active, physical_labels, terminal_keys, key_h))
                    .width(Length::FillPortion(16)),
            ]
        } else {
            row![
                main,
                Space::with_width(GAP),
                Space::with_width(16.0),
            ]
        };
        let keyboard = container(keyboard).width(Length::Fill).height(key_h * 6.0);

        let pfp_point = pmp_point(&vm.pfp_input, vm.players.is_some());
        let (touchpad_label, touchpad_points, held) = touchpad_plot(vm, touchpad);
        let bottom = row![
            terminal::screen_sized(if let Some(editor) = &vm.arpeggiator_editor {
                arpeggiator_info(editor)
            } else { levels_panel(vm) }, Length::Fill, Length::Fill, display.screen_transparency),
            terminal::xy_pad_contacts(touchpad_label, touchpad_points, XY_SIZE, held, display.screen_transparency),
            terminal::xy_pad_contacts("PMP", pfp_point.as_slice(), XY_SIZE, false, display.screen_transparency),
        ].spacing(GAP).height(BOTTOM_ROW_HEIGHT);

        let top_height = key_h * 6.0 + GAP + BOTTOM_ROW_HEIGHT;
        let main = row![
            column![keyboard, bottom].spacing(GAP).width(Length::Fill),
            container(console_panel(vm, pfp, display.screen_transparency)).width(CONSOLE_WIDTH).height(Length::Fill),
        ].spacing(GAP).height(top_height);
        let rectangle = stack![
            image(self.light_wood.clone())
                .width(Length::Fill)
                .height(Length::Fill)
                .opacity(wood_opacity(display))
                .content_fit(ContentFit::Fill),
            container(column![main, status_row(vm, display.screen_transparency)].spacing(GAP)).padding(FRAME_PADDING),
        ]
        .width(Length::Fill)
        .height(top_height + GAP + STATUS_ROW_HEIGHT + 2.0 * FRAME_PADDING);
        let frame_height = top_height + GAP + STATUS_ROW_HEIGHT + 2.0 * FRAME_PADDING;
        let rectangle = stack![
            canvas::Canvas::new(OutsideBackground {
                inner_height: frame_height,
                transparency: display.background_transparency,
            }).width(Length::Fill).height(frame_height + 4.0),
            terminal::frame(rectangle.into(), display.wood_border, display.background_transparency),
        ].width(Length::Fill).height(frame_height + 4.0);

        let mut below = column![].spacing(8);
        if let Some(error) = &touchpad.settings_error {
            below = below.push(text(error.clone()).size(terminal::TEXT_PX).color(Color::from_rgb(1.0, 0.4, 0.4)));
        }
        let background = transparent_background(BLACK, display.background_transparency);
        let blank = |width: Length, height: Length| container(Space::new(width, height))
            .width(width).height(height).style(move |_| container::Style::default().background(background));
        let center = column![
            blank(Length::Fill, Length::Fill),
            blank(Length::Fill, Length::Fixed(OUTER_MARGIN)),
            row![blank(Length::Fixed(OUTER_MARGIN), Length::Fill), rectangle,
                blank(Length::Fixed(OUTER_MARGIN), Length::Fill)].height(frame_height + 4.0),
            container(below).padding(iced::Padding { top: 8.0, left: OUTER_MARGIN, right: OUTER_MARGIN, bottom: 0.0 })
                .width(Length::Fill).style(move |_| container::Style::default().background(background)),
            blank(Length::Fill, Length::Fill),
        ].width(logical_width).height(Length::Fill);
        row![blank(Length::Fill, Length::Fill), center, blank(Length::Fill, Length::Fill)]
            .width(Length::Fill).height(Length::Fill).into()
    }
}

/// Latest musical controller's outputs plus touchpad geometry, not raw PMP inputs.
fn touchpad_plot<'a>(
    vm: &'a ViewModel, touchpad: &'a TouchpadControls,
) -> (&'static str, &'a [(f64, f64)], bool) {
    if touchpad.contacts.is_empty() {
        if let Some(position) = &vm.touchpad_held_position {
            return ("Touchpad HOLD", std::slice::from_ref(position), true);
        }
    }
    ("Touchpad", &touchpad.contacts, false)
}

const OUTPUT_SPACING: f32 = 2.0;
const OUTPUT_ROWS: usize = ((BOTTOM_ROW_HEIGHT - 20.0 - terminal::LEVEL_ROW_HEIGHT)
    / (terminal::LEVEL_ROW_HEIGHT + OUTPUT_SPACING)) as usize;

fn output_visible_count(total: usize, slots: usize) -> (usize, usize) {
    if total <= slots { (total, 0) }
    else {
        let visible = slots.saturating_sub(1);
        (visible, total - visible)
    }
}

fn output_column(title: &'static str, levels: &[computharp_core::view_model::SurfaceOutputView]) -> Element<'static, Message> {
    let mut panel = column![
        container(text(title).font(terminal::MONO).size(terminal::TEXT_PX).color(terminal::ACCENT))
            .height(terminal::LEVEL_ROW_HEIGHT),
    ].spacing(OUTPUT_SPACING).width(Length::FillPortion(1));
    let (visible, remaining) = output_visible_count(levels.len(), OUTPUT_ROWS);
    for level in levels.iter().take(visible) {
        panel = panel.push(terminal::level(&level.label, level.value));
    }
    if remaining > 0 {
        panel = panel.push(container(text(format!("...{remaining} more"))
            .font(terminal::MONO).size(terminal::TEXT_PX).color(terminal::DIM))
            .height(terminal::LEVEL_ROW_HEIGHT));
    }
    panel.into()
}

fn levels_panel(vm: &ViewModel) -> Element<'static, Message> {
    row![
        output_column("Output Touchpad", &vm.surface_outputs[0]),
        output_column("Output PMP", &vm.surface_outputs[1]),
    ].spacing(12).width(Length::Fill).into()
}

fn arpeggiator_info(editor: &computharp_core::view_model::ArpeggiatorEditorView) -> Element<'static, Message> {
    let hidden = match (editor.hidden_left, editor.hidden_right) {
        (true, true) => "Steps hidden: left and right",
        (true, false) => "Steps hidden: left",
        (false, true) => "Steps hidden: right",
        (false, false) => "All active steps visible",
    };
    column![
        text("Arpeggio editor").font(terminal::MONO).size(terminal::TEXT_PX).color(terminal::ACCENT),
        text(format!("KB{}: {}", editor.player + 1, editor.name))
            .font(terminal::MONO).size(terminal::TEXT_PX).color(terminal::TEXT)
            .wrapping(iced::widget::text::Wrapping::None),
        text(format!("Length: {} steps | Grid: 1/{}", editor.length, editor.subdivision))
            .font(terminal::MONO).size(terminal::TEXT_PX).color(terminal::TEXT),
        text(hidden).font(terminal::MONO).size(terminal::TEXT_PX).color(terminal::DIM),
    ].spacing(3).width(Length::Fill).clip(true).into()
}

fn octave_text(value: i32) -> String {
    if value == 0 { "0".into() } else { format!("{value:+}") }
}

fn keyboard_status_lines(vm: &ViewModel, keyboard: &KeyboardView) -> Vec<(&'static str, String)> {
    let mut lines = vec![
        ("device", keyboard.device_name.clone().unwrap_or_else(|| "-".into())),
        ("octave", octave_text(keyboard.octave)),
        ("transpose", octave_text(keyboard.transp)),
    ];
    if let Some(players) = vm.players {
        let channel = match keyboard.id {
            KeyboardId::Primary => Some(players[0].1),
            KeyboardId::Secondary => Some(players[1].1),
            KeyboardId::NaK => None,
        };
        if let Some(channel) = channel { lines.push(("MIDI ch", channel.to_string())); }
    }
    lines
}

fn keyboard_screen(title: &'static str, vm: &ViewModel, keyboard: &KeyboardView, transparency: u8) -> Element<'static, Message> {
    let mut lines = column![].spacing(2);
    for (label, value) in keyboard_status_lines(vm, keyboard) {
        lines = lines.push(terminal::line(label, value));
    }
    terminal::titled(title, lines.into(), transparency)
}

fn midi_status_lines(vm: &ViewModel) -> Vec<(&'static str, String)> {
    #[cfg(target_os = "linux")]
    let mut lines = {
        let mut lines = vec![("KB1 out", "Computharp:KB1".into()), ("KB2 out", "Computharp:KB2".into())];
        if let Some(output) = vm.midi_output.as_deref().filter(|name| *name != "Computharp: MIDI output" && !name.starts_with("Computharp:KB")) {
            lines.push(("direct", output.to_string()));
        }
        lines
    };
    #[cfg(not(target_os = "linux"))]
    let mut lines = if let Some(outputs) = &vm.player_outputs {
        vec![
            ("KB1 out", outputs[0].clone().unwrap_or_else(|| "-".into())),
            ("KB2 out", outputs[1].clone().unwrap_or_else(|| "-".into())),
        ]
    } else {
        vec![("out", vm.midi_output.clone().unwrap_or_else(|| "-".into()))]
    };
    lines.push(("master", vm.master_pitch.to_string()));
    lines.push(("bank", format!("KB1 {} / KB2 {}", vm.numpad_banks[0], vm.numpad_banks[1])));
    lines.push(("program", format!("KB1 {} / KB2 {}", vm.numpad_programs[0], vm.numpad_programs[1])));
    if vm.surface_sources_swapped {
        lines.push(("sources", "Touchpad <-> PMP".into()));
    }
    lines
}

fn music_status_lines(vm: &ViewModel) -> Vec<(&'static str, String)> {
    use computharp_core::view_model::PlaybackView;
    let scale = vm.scale.as_ref().map_or_else(|| "off".to_string(), |scale| scale.name.clone());
    vec![
        ("scale", scale),
        ("last note", vm.last_note.map_or_else(|| "-".into(), |note| note.to_string())),
        ("layout", vm.layout_name.clone()),
        ("KB1 card", vm.console.numpad_card_names[0].clone()),
        ("KB2 card", vm.console.numpad_card_names[1].clone()),
        ("H / V", format!("{} / {}", vm.h_rule, vm.v_rule)),
        ("Quantize", match &vm.playback {
            PlaybackView::Normal => "NO".into(),
            PlaybackView::Arpeggiator { pattern } => format!("ARP [{pattern}]"),
            PlaybackView::Quantizer { subdivision } => format!("1/{subdivision}"),
        }),
    ]
}

fn clock_label(clock: computharp_core::clock_view::ClockView) -> String {
    use computharp_core::arpeggiator::ClockSource;
    use computharp_core::clock_view::ClockViewState;
    let source = match clock.source { ClockSource::Internal => "INT", ClockSource::Midi => "MIDI", ClockSource::Jack => "JACK" };
    let state = match clock.state {
        ClockViewState::Running => "Running", ClockViewState::Stopped => "Stopped",
        ClockViewState::Waiting => "Waiting", ClockViewState::Lost => "Lost",
        ClockViewState::Estimated => "Estimated", ClockViewState::Error => "Error",
    };
    format!("{source} {}/{}\n{state}", clock.meter.numerator, clock.meter.denominator)
}

fn music_panel(vm: &ViewModel, transparency: u8) -> Element<'static, Message> {
    let header = row![
        text("MUSIC").font(terminal::MONO).size(terminal::TEXT_PX).color(terminal::ACCENT),
        Space::with_width(Length::Fill),
        terminal::clock_dial(vm.clock.phase, 28.0),
        text(clock_label(vm.clock)).font(terminal::MONO).size(terminal::TEXT_PX).color(terminal::TEXT),
    ].spacing(4).align_y(iced::Alignment::Center);
    let mut music = column![header].spacing(2);
    for (label, value) in music_status_lines(vm) {
        music = music.push(terminal::line(label, value));
    }
    terminal::screen_sized(music.into(), Length::Fill, Length::Fill, transparency)
}

fn status_row(vm: &ViewModel, transparency: u8) -> Element<'static, Message> {
    let mut midi = column![].spacing(2);
    for (label, value) in midi_status_lines(vm) {
        midi = midi.push(terminal::line(label, value));
    }
    row![
        keyboard_screen("KB1", vm, &vm.primary_keyboard, transparency),
        keyboard_screen("KB2", vm, &vm.secondary_keyboard, transparency),
        terminal::titled("MIDI", midi.into(), transparency),
        music_panel(vm, transparency),
        context_panel(&vm.console, transparency),
    ].spacing(GAP).height(STATUS_ROW_HEIGHT).into()
}

fn console_panel(vm: &ViewModel, pfp: &PfpControls, transparency: u8) -> Element<'static, Message> {
    terminal::screen_sized(console_menu(&vm.console, pfp), Length::Fill, Length::Fill, transparency)
}

fn conflict_lines(console: &computharp_core::console::ConsoleView) -> impl Iterator<Item = (String, Color)> + '_ {
    console.warnings.iter().map(|warning| (format!("CONFLICT: {warning}"), CONFLICT_RED))
}

fn console_menu(
    console: &computharp_core::console::ConsoleView, pfp: &PfpControls,
) -> Element<'static, Message> {
    let active = console.active;
    let color = |focused| if active { focused } else { terminal::DIM };
    let mut menu = column![
        text(console.breadcrumb.clone()).font(terminal::MONO).size(MENU_TEXT_PX).color(terminal::DIM),
    ].spacing(2);
    for (warning, color) in conflict_lines(console) {
        menu = menu.push(text(warning).font(terminal::MONO)
            .size(MENU_TEXT_PX).color(color));
    }
    if let Some(message) = &console.message {
        menu = menu.push(text(message.clone()).font(terminal::MONO)
            .size(MENU_TEXT_PX).color(terminal::WARN));
    }
    for (index, entry) in console.entries.iter().enumerate() {
        let selected = index == console.cursor;
        let marker = if entry.current { "*" } else { " " };
        let mut lines = column![
            text(format!("{}{}{} {}", if selected { ">" } else { " " },
                if index == 9 { 0 } else { index + 1 }, marker, entry.label))
                .font(terminal::MONO).size(MENU_TEXT_PX)
                .color(if selected && active { BLACK } else { color(terminal::TEXT) }),
        ].spacing(0);
        if let Some(value) = &entry.value {
            let value = if entry.editable && selected { format!("   < {value} >") } else { format!("     {value}") };
            lines = lines.push(text(value).font(terminal::MONO).size(MENU_TEXT_PX)
                .color(if selected && active { BLACK } else { terminal::DIM }));
        }
        menu = menu.push(container(lines).width(Length::Fill).padding([2, 3])
            .style(move |_| if selected && active {
                container::Style::default().background(WHITE)
            } else {
                container::Style::default()
            }));
    }
    for line in &console.footer {
        menu = menu.push(text(line.clone()).font(terminal::MONO).size(MENU_TEXT_PX).color(terminal::DIM));
    }
    let learning = pfp.learning.map(|target| format!("Move the controller's {target:?} control..."));
    for message in [learning, pfp.error.clone()].into_iter().flatten() {
        menu = menu.push(text(message).font(terminal::MONO).size(MENU_TEXT_PX).color(color(terminal::WARN)));
    }
    if console.edit.is_some() {
        return scrollable(menu.push(text("edit in bottom-right screen").font(terminal::MONO)
            .size(MENU_TEXT_PX).color(terminal::DIM))).height(Length::Fill).into();
    }
    if !active {
        return scrollable(menu
            .push(text("playing  Esc to focus menu").font(terminal::MONO).size(MENU_TEXT_PX).color(terminal::DIM))
            .push(text("INS / CANC assign KB1 / KB2").font(terminal::MONO).size(MENU_TEXT_PX).color(terminal::DIM)))
            .height(Length::Fill).into();
    }
    menu = menu
        .push(text("1-9,0 open/apply  up/down move").font(terminal::MONO).size(MENU_TEXT_PX).color(terminal::DIM))
        .push(text("left/right edit  numpad +/- step").font(terminal::MONO).size(MENU_TEXT_PX).color(terminal::DIM))
        .push(text("Enter open  Backspace back").font(terminal::MONO).size(MENU_TEXT_PX).color(terminal::DIM));
    scrollable(menu).height(Length::Fill).into()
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

// Widths are quarter-key units; the integrated laptop compresses its function row.
fn main_layout(profile: KeyboardProfile) -> [Vec<KeySpec>; 6] {
    let mut rows = [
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
            KeySpec::fun("Play\nMode", 0xDC, 4),
            KeySpec::note("1", 0x31), KeySpec::note("2", 0x32),
            KeySpec::note("3", 0x33), KeySpec::note("4", 0x34),
            KeySpec::note("5", 0x35), KeySpec::note("6", 0x36),
            KeySpec::note("7", 0x37), KeySpec::note("8", 0x38),
            KeySpec::note("9", 0x39), KeySpec::note("0", 0x30),
            KeySpec::note("'", 0xDB), KeySpec::note("ì", 0xDD),
            KeySpec::fun("Touch", 0x08, 8), KeySpec::space(2),
            KeySpec::fun("KB 1", 0x2D, 4), KeySpec::fun("Home", 0x24, 4),
            KeySpec::fun("Card-", 0x21, 4),
        ],
        vec![
            KeySpec::fun("Tab", 0x09, 6),
            KeySpec::note("Q", 0x51), KeySpec::note("W", 0x57),
            KeySpec::note("E", 0x45), KeySpec::note("R", 0x52),
            KeySpec::note("T", 0x54), KeySpec::note("Y", 0x59),
            KeySpec::note("U", 0x55), KeySpec::note("I", 0x49),
            KeySpec::note("O", 0x4F), KeySpec::note("P", 0x50),
            KeySpec::note("è", 0xBA), KeySpec::note("+", 0xBB),
            KeySpec::fun("", 0x0D, 6), KeySpec::space(2),
            KeySpec::fun("KB 2", 0x2E, 4), KeySpec::fun("End", 0x23, 4),
            KeySpec::fun("Card+", 0x22, 4),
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
            KeySpec::fun("Drone", 0xA2, 5), KeySpec::fun("Win", 0x5B, 5),
            KeySpec::fun("Alt", 0xA4, 5), KeySpec::fun("Octave", 0x20, 25),
            KeySpec::fun("AltGr", 0xA5, 5), KeySpec::fun("Win", 0x5C, 5),
            KeySpec::fun("Menu", 0x5D, 5), KeySpec::fun("Sel", 0xA3, 5),
            KeySpec::space(2), KeySpec::fun("T -", 0x25, 4),
            KeySpec::fun("O -", 0x28, 4), KeySpec::fun("T +", 0x27, 4),
        ],
    ];
    match profile {
        KeyboardProfile::FullSizeAnsi => {
            rows[4][0] = KeySpec::fun("Shift", 0xA0, 9);
            rows[4].remove(1);
        }
        KeyboardProfile::FullSizeJis => {
            rows[5] = vec![
                KeySpec::fun("Drone", 0xA2, 4), KeySpec::fun("Win", 0x5B, 4),
                KeySpec::fun("Alt", 0xA4, 4), KeySpec::unmapped("NoConv"),
                KeySpec::fun("Octave", 0x20, 20), KeySpec::unmapped("Conv"),
                KeySpec::unmapped("Kana"), KeySpec::fun("AltGr", 0xA5, 4),
                KeySpec::fun("Win", 0x5C, 4), KeySpec::fun("Menu", 0x5D, 4),
                KeySpec::fun("Sel", 0xA3, 4), KeySpec::space(2),
                KeySpec::fun("T -", 0x25, 4), KeySpec::fun("O -", 0x28, 4),
                KeySpec::fun("T +", 0x27, 4),
            ];
        }
        KeyboardProfile::LaptopNumpadNav | KeyboardProfile::Compact75 => {
            rows[0] = vec![
                KeySpec::fun("Esc", 0x1B, 4), KeySpec::space(2),
                KeySpec::note("F1", 0x70), KeySpec::note("F2", 0x71), KeySpec::note("F3", 0x72),
                KeySpec::note("F4", 0x73), KeySpec::note("F5", 0x74), KeySpec::note("F6", 0x75),
                KeySpec::note("F7", 0x76), KeySpec::note("F8", 0x77), KeySpec::note("F9", 0x78),
                KeySpec::note("F10", 0x79), KeySpec::note("F11", 0x7A), KeySpec::note("F12", 0x7B),
                KeySpec::space(8), KeySpec::fun("Prt", 0x2C, 4),
                KeySpec::unmapped("Scr"), KeySpec::unmapped("Pause"),
            ];
        }
        KeyboardProfile::LaptopIntegratedIso => {
            rows[0] = vec![
                KeySpec::fun("Esc", 0x1B, 4),
                KeySpec::note("F1", 0x70), KeySpec::note("F2", 0x71), KeySpec::note("F3", 0x72),
                KeySpec::note("F4", 0x73), KeySpec::note("F5", 0x74), KeySpec::note("F6", 0x75),
                KeySpec::note("F7", 0x76), KeySpec::note("F8", 0x77), KeySpec::note("F9", 0x78),
                KeySpec::note("F10", 0x79), KeySpec::note("F11", 0x7A), KeySpec::note("F12", 0x7B),
                KeySpec::fun("Prt", 0x2C, 4), KeySpec::fun("KB 1", 0x2D, 4),
                KeySpec::fun("KB 2", 0x2E, 4),
            ];
            rows[1].truncate(14);
            rows[2].truncate(14);
            rows[3].truncate(14);
            rows[4].truncate(13);
            rows[4][12] = KeySpec::fun("Shift", 0xA1, 7);
            rows[4].push(KeySpec::fun("O +", 0x26, 4));
            rows[5] = vec![
                KeySpec::fun("Drone", 0xA2, 4), KeySpec::unmapped("Fn"),
                KeySpec::fun("Win", 0x5B, 4), KeySpec::fun("Alt", 0xA4, 4),
                KeySpec::fun("Octave", 0x20, 22), KeySpec::fun("AltGr", 0xA5, 4),
                KeySpec::fun("Menu", 0x5D, 4), KeySpec::fun("Sel", 0xA3, 6),
                KeySpec::fun("T -", 0x25, 4), KeySpec::fun("O -", 0x28, 4),
            ];
        }
        _ => {}
    }
    if matches!(profile, KeyboardProfile::LaptopNumpadNav | KeyboardProfile::Compact96) {
        rows[1][16] = KeySpec::space(4);
        rows[1][17] = KeySpec::space(4);
        rows[2][16] = KeySpec::space(4);
        rows[2][17] = KeySpec::space(4);
    }
    rows
}

fn numpad_layout(profile: KeyboardProfile) -> [Vec<KeySpec>; 6] {
    let top = match profile {
        KeyboardProfile::LaptopNumpadNav => vec![
            KeySpec::fun("Home", 0x24, 3), KeySpec::fun("End", 0x23, 3),
            KeySpec::fun("Card-", 0x21, 3), KeySpec::fun("Card+", 0x22, 3),
        ],
        KeyboardProfile::Compact96 => vec![
            KeySpec::fun("Home", 0x24, 3), KeySpec::fun("End", 0x23, 3),
            KeySpec::fun("Card-", 0x21, 3), KeySpec::fun("Card+", 0x22, 3),
        ],
        KeyboardProfile::LaptopIntegratedIso => vec![
            KeySpec::fun("Home", 0x24, 4), KeySpec::fun("End", 0x23, 4),
            KeySpec::fun("Card-", 0x21, 4),
        ],
        _ => vec![KeySpec::space(12)],
    };
    let mut rows = [
        top,
        vec![KeySpec::fun("Num", 0x90, 4), KeySpec::fun("/", 0x6F, 4), KeySpec::fun("*", 0x6A, 4)],
        vec![KeySpec::fun("G#", 0x67, 4), KeySpec::fun("A", 0x68, 4), KeySpec::fun("A#", 0x69, 4)],
        vec![KeySpec::fun("F", 0x64, 4), KeySpec::fun("F#", 0x65, 4), KeySpec::fun("G", 0x66, 4)],
        vec![KeySpec::fun("D", 0x61, 4), KeySpec::fun("D#", 0x62, 4), KeySpec::fun("E", 0x63, 4)],
        vec![KeySpec::fun("C", 0x60, 8), KeySpec::fun("C#", 0x6E, 4)],
    ];
    if profile == KeyboardProfile::LaptopIntegratedIso {
        rows[5] = vec![
            KeySpec::fun("T +", 0x27, 4), KeySpec::fun("C", 0x60, 4),
            KeySpec::fun("C#", 0x6E, 4),
        ];
    }
    rows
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

fn assignment_color(code: Option<u16>, primary: &KeyboardView, secondary: &KeyboardView) -> Option<Color> {
    match code {
        Some(0x2D) if primary.device_name.is_some() => Some(WHITE),
        Some(0x2E) if secondary.device_name.is_some() => Some(WHITE),
        _ => None,
    }
}

const SCALE_COLORS: [Color; 7] = [
    Color::from_rgb(1.0, 0.48, 0.48),
    Color::from_rgb(1.0, 0.70, 0.40),
    Color::from_rgb(1.0, 0.92, 0.42),
    Color::from_rgb(0.62, 0.92, 0.46),
    Color::from_rgb(0.44, 0.90, 0.86),
    Color::from_rgb(0.52, 0.74, 1.0),
    Color::from_rgb(0.83, 0.58, 1.0),
];

fn with_intensity(color: Color, intensity: u8) -> Color {
    let amount = f32::from(intensity.min(100)) / 100.0;
    Color::from_rgb(
        color.r * amount,
        color.g * amount,
        color.b * amount,
    )
}

fn idle_key_text_color(background: Color) -> Color {
    let linear = |component: f32| if component <= 0.04045 {
        component / 12.92
    } else {
        ((component + 0.055) / 1.055).powf(2.4)
    };
    let luminance = 0.2126 * linear(background.r)
        + 0.7152 * linear(background.g) + 0.0722 * linear(background.b);
    // Above this crossover, black has better contrast than white (WCAG luminance).
    if luminance > 0.179 { BLACK } else { WHITE }
}

fn key_border(first: Option<&KeyView>, second: Option<&KeyView>, assignment: Option<Color>) -> iced::Border {
    let drone = first.is_some_and(|key| key.is_drone) || second.is_some_and(|key| key.is_drone);
    iced::Border {
        color: assignment.unwrap_or(if drone { WHITE } else { Color::from_rgb(0.25, 0.25, 0.25) }),
        width: if assignment.is_some() || drone { 2.0 } else { 1.0 },
        radius: 2.0.into(),
    }
}

fn palette_color(index: usize, display: KeyboardDisplay) -> Color {
    let color = match display.color_scheme {
        KeyColorScheme::Colored => SCALE_COLORS[index % SCALE_COLORS.len()],
        KeyColorScheme::Neutral => Color::from_rgb(0.4, 0.4, 0.4),
    };
    with_intensity(color, display.color_saturation)
}

fn note_color(note: Option<MidiNotes>, scale: Option<&ScaleView>, display: KeyboardDisplay) -> Color {
    let (Some(note), Some(scale)) = (note, scale) else { return BLACK };
    let root = scale.root as u8;
    if root >= 12 || note == MidiNotes::NAN {
        return BLACK;
    }
    let offset = (note.to_abs_note() as u8 + 12 - root) % 12;
    let steps = scale.code.steps();
    steps.iter().position(|&step| step == offset)
        .map_or(BLACK, |i| palette_color(i, display))
}

struct ArpeggiatorLayout {
    leading: [Vec<KeySpec>; 5],
    cells: [Vec<KeySpec>; 5],
    trailing: [Vec<KeySpec>; 5],
    bottom: Vec<KeySpec>,
}

fn arpeggiator_layout(profile: KeyboardProfile) -> ArpeggiatorLayout {
    let rows = main_layout(profile);
    let mut leading = std::array::from_fn(|_| Vec::new());
    let mut cells = std::array::from_fn(|_| Vec::new());
    let mut trailing = std::array::from_fn(|_| Vec::new());
    for (row, keys) in rows.iter().take(5).enumerate() {
        let is_cell = |key: &KeySpec| key.code.and_then(computharp_core::arpeggiator::editor_cell).is_some();
        let first = keys.iter().position(is_cell).expect("profile has sequencer cells");
        let last = keys.iter().rposition(is_cell).expect("profile has sequencer cells");
        leading[row] = keys[..first].to_vec();
        cells[row] = keys[first..=last].iter().copied().filter(is_cell).collect();
        trailing[row] = keys[last + 1..].to_vec();
    }
    for side in [&mut leading, &mut trailing] {
        let width = side.iter().map(|keys| keys.iter().map(|key| key.width).sum::<u16>()).max().unwrap_or(0);
        for keys in side {
            let padding = width - keys.iter().map(|key| key.width).sum::<u16>();
            if padding > 0 { keys.push(KeySpec::space(padding)); }
        }
    }
    ArpeggiatorLayout { leading, cells, trailing, bottom: rows[5].clone() }
}

const MAPPING_EMPTY: Color = Color::from_rgb(0.08, 0.08, 0.08);
const MAPPING_SELECTED: Color = Color::from_rgb(1.0, 0.85, 0.35);

fn mapping_char_width(ch: char) -> usize {
    if ch.is_ascii() || ch == '…' { 1 } else { 2 }
}

fn mapping_label(slot: Option<&MappingSlotView>, key_h: f32, units: u16) -> String {
    let Some(slot) = slot else { return String::new() };
    if let Some(lines) = &slot.automatic_label { return lines.join("\n"); }
    // Keep at least eight pixels per glyph at the narrowest supported size.
    let width = (key_h * f32::from(units) / 4.0 - 8.0).max(0.0);
    let per_line = ((width / (0.65 * 8.0)) as usize).clamp(3, 10);
    let name = slot.name.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut lines = vec![String::new()];
    let mut widths = vec![0];
    for ch in name.chars() {
        let char_width = mapping_char_width(ch);
        let last = lines.len() - 1;
        if widths[last] + char_width > per_line {
            if lines.len() == 2 {
                while widths[1] + 1 > per_line {
                    if let Some(removed) = lines[1].pop() {
                        widths[1] -= mapping_char_width(removed);
                    }
                }
                lines[1].push('…');
                break;
            }
            lines.push(String::new());
            widths.push(0);
        }
        let last = lines.len() - 1;
        lines[last].push(ch);
        widths[last] += char_width;
    }
    lines.join("\n")
}

fn render_mapping_key(
    slot: Option<&MappingSlotView>, key: KeySpec, key_h: f32, display: KeyboardDisplay, menu: bool, edit: bool,
) -> Element<'static, Message> {
    let legends = display.legends;
    let background = match slot {
        Some(slot) => with_intensity(SCALE_COLORS[if slot.enabled { 3 } else { 0 }], display.color_saturation),
        None => MAPPING_EMPTY,
    };
    let foreground = idle_key_text_color(background);
    let border = iced::Border {
        color: if slot.is_some_and(|slot| slot.selected) { MAPPING_SELECTED } else { Color::from_rgb(0.35, 0.35, 0.35) },
        width: if slot.is_some_and(|slot| slot.selected) { 3.0 } else { 1.0 },
        radius: 2.0.into(),
    };
    let legend = if menu {
        key.code.and_then(|code| view_shortcut(code, legends)).map(str::to_string)
            .unwrap_or_else(|| mapping_label(slot, key_h, key.width))
    } else { mapping_label(slot, key_h, key.width) };
    let chars = legend.lines().map(|line| line.chars().map(mapping_char_width).sum()).max().unwrap_or(1);
    let size = numpad_label_px(key_h, key.width, chars).min(((key_h - 18.0) / 2.4).max(6.0));
    let physical = physical_key_legend(key, legends);
    let header_size = numpad_label_px(key_h, key.width, physical.chars().count() + if edit { 4 } else { 0 })
        .min((key_h * 0.19).clamp(7.0, 12.0));
    let mut header = row![
        container(text(physical).font(terminal::MONO).size(header_size).color(foreground))
            .width(Length::Fill),
    ];
    if edit {
        header = header.push(text("Edit").font(terminal::MONO).size(header_size).color(foreground));
    }
    let contents = column![
        container(header).width(Length::Fill).height(Length::Shrink),
        container(text(legend).font(terminal::MONO).size(size).color(foreground)
        .align_x(iced::alignment::Horizontal::Center)
        .wrapping(iced::widget::text::Wrapping::None))
            .width(Length::Fill).height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center).align_y(iced::alignment::Vertical::Center),
    ];
    container(contents)
        .width(Length::Fill).height(key_h).padding([2, 2])
        .clip(true)
        .style(move |_| container::Style::default().background(background).border(border))
        .into()
}

fn render_mapping_rows(
    profile: KeyboardProfile, primary: &KeyboardView, secondary: &KeyboardView,
    scale: Option<&ScaleView>, display: KeyboardDisplay, editor: &MappingEditorView, key_h: f32,
) -> Element<'static, Message> {
    let mut result = column![];
    for keys in main_layout(profile) {
        let mut line = row![];
        for key in keys {
            let content = match key.code {
                Some(code) if computharp_core::surface_mapping::mapping_editor_key(code) => {
                    render_mapping_key(editor.slots.iter().find(|slot| slot.key_code == code), key, key_h,
                        display, menu_active(primary, secondary),
                        primary.selector_active || secondary.selector_active)
                }
                _ => render_key(key, primary, secondary, scale, display, false, true, TerminalKeys::Playing, key_h, key_h),
            };
            line = line.push(container(content).width(Length::FillPortion(key.width)));
        }
        result = result.push(line.height(key_h));
    }
    result.width(Length::Fill).into()
}

const ARP_REGION_BORDER: f32 = 3.0;
const ARP_HEADER: f32 = 16.0;

struct ArpeggiatorGridOverlay {
    editor: computharp_core::view_model::ArpeggiatorEditorView,
    color_saturation: u8,
}

fn arp_bar(step: usize, subdivision: u16, meter: computharp_core::clock_view::ClockMeter) -> usize {
    step * usize::from(meter.denominator) / (usize::from(subdivision) * usize::from(meter.numerator)) + 1
}

fn arp_beat_boundary(step: usize, subdivision: u16, meter: computharp_core::clock_view::ClockMeter) -> bool {
    (step * usize::from(meter.denominator)) % usize::from(subdivision) == 0
}

fn arp_line_color(
    step: usize, subdivision: u16, meter: computharp_core::clock_view::ClockMeter, saturation: u8,
) -> Option<Color> {
    let position = step * usize::from(meter.denominator);
    if position % (usize::from(subdivision) * usize::from(meter.numerator)) == 0 {
        Some(with_intensity(SCALE_COLORS[0], saturation))
    } else if arp_beat_boundary(step, subdivision, meter) {
        Some(WHITE)
    } else {
        None
    }
}

fn arp_position_label(step: usize, subdivision: u16, meter: computharp_core::clock_view::ClockMeter) -> String {
    let beat = step * usize::from(meter.denominator) / usize::from(subdivision)
        % usize::from(meter.numerator) + 1;
    format!("{}.{}", arp_bar(step, subdivision, meter), beat)
}

impl<Message> canvas::Program<Message> for ArpeggiatorGridOverlay {
    type State = ();

    fn draw(&self, _: &(), renderer: &iced::Renderer, _: &iced::Theme, bounds: iced::Rectangle,
        _: iced::mouse::Cursor) -> Vec<canvas::Geometry>
    {
        let editor = &self.editor;
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let width = bounds.width / 10.0;
        for column in 0..10 {
            let step = editor.offset + column;
            let x = column as f32 * width;
            let beat = arp_beat_boundary(step, editor.subdivision, editor.meter);
            if let Some(color) = arp_line_color(step, editor.subdivision, editor.meter, self.color_saturation) {
                frame.fill_rectangle(iced::Point::new(x, ARP_HEADER),
                    iced::Size::new(2.0, bounds.height - ARP_HEADER), color);
            }
            if column == 0 || beat {
                frame.fill_text(canvas::Text {
                    content: arp_position_label(step, editor.subdivision, editor.meter),
                    position: iced::Point::new(x + if column == 0 && editor.hidden_left { 14.0 } else { 4.0 }, 1.0),
                    color: terminal::TEXT, size: 11.0.into(), font: terminal::MONO,
                    ..Default::default()
                });
            }
        }
        for (visible, label, x) in [(editor.hidden_left, "<", 0.0),
            (editor.hidden_right, ">", bounds.width - 10.0)] {
            if visible {
                frame.fill_text(canvas::Text { content: label.into(), position: iced::Point::new(x, 1.0),
                    color: WHITE, size: 12.0.into(), font: terminal::MONO, ..Default::default() });
            }
        }
        vec![frame.into_geometry()]
    }
}

fn render_arpeggiator_rows(
    profile: KeyboardProfile, primary: &KeyboardView, secondary: &KeyboardView,
    scale: Option<&ScaleView>, display: KeyboardDisplay,
    editor: &computharp_core::view_model::ArpeggiatorEditorView, key_h: f32,
) -> Element<'static, Message> {
    let layout = arpeggiator_layout(profile);
    let cell_h = key_h - (2.0 * ARP_REGION_BORDER + ARP_HEADER) / 5.0;
    let side = |keys: &[Vec<KeySpec>]| {
        let width = keys[0].iter().map(|key| key.width).sum();
        container(render_rows(keys, primary, secondary, scale, display, true, true, TerminalKeys::Playing, cell_h))
            .padding(iced::Padding { top: ARP_REGION_BORDER + ARP_HEADER, bottom: ARP_REGION_BORDER, left: 0.0, right: 0.0 })
            .width(Length::FillPortion(width)).height(key_h * 5.0)
    };
    let cells = container(render_rows(&layout.cells, primary, secondary, scale, display, true, true, TerminalKeys::Playing, cell_h))
        .padding(iced::Padding { top: ARP_HEADER, ..iced::Padding::ZERO });
    let grid = container(stack![
        cells,
        canvas::Canvas::new(ArpeggiatorGridOverlay {
            editor: editor.clone(), color_saturation: display.color_saturation,
        }).width(Length::Fill).height(Length::Fill),
    ])
        .padding(ARP_REGION_BORDER)
        .width(Length::FillPortion(40))
        .height(key_h * 5.0)
        .style(|_| container::Style {
            border: iced::Border { color: terminal::ACCENT, width: ARP_REGION_BORDER, radius: 0.0.into() },
            ..Default::default()
        });
    column![
        row![side(&layout.leading), grid, side(&layout.trailing)].height(key_h * 5.0),
        render_rows(&[layout.bottom], primary, secondary, scale, display, true, true, TerminalKeys::Playing, key_h),
    ].width(Length::Fill).into()
}

fn render_rows(
    rows: &[Vec<KeySpec>], primary: &KeyboardView, secondary: &KeyboardView,
    scale: Option<&ScaleView>, display: KeyboardDisplay, editor_active: bool, physical_labels: bool,
    terminal_keys: TerminalKeys, key_h: f32,
) -> Element<'static, Message> {
    let mut result = column![];
    for keys in rows {
        let mut line = row![];
        for key in keys {
            line = line.push(
                container(render_key(*key, primary, secondary, scale, display, editor_active, physical_labels, terminal_keys, key_h, key_h))
                    .width(Length::FillPortion(key.width)),
            );
        }
        result = result.push(line.height(key_h));
    }
    result.width(Length::Fill).into()
}

fn render_numpad(
    primary: &KeyboardView, secondary: &KeyboardView, scale: Option<&ScaleView>, display: KeyboardDisplay,
    editor_active: bool, physical_labels: bool, terminal_keys: TerminalKeys, key_h: f32,
) -> Element<'static, Message> {
    let right = column![
        if display.profile == KeyboardProfile::LaptopIntegratedIso {
            render_key(KeySpec::fun("Card+", 0x22, 4), primary, secondary, scale, display, editor_active, physical_labels, terminal_keys, key_h, key_h)
        } else {
            Space::with_height(key_h).into()
        },
        render_key(KeySpec::fun("-", 0x6D, 4), primary, secondary, scale, display, editor_active, physical_labels, terminal_keys, key_h, key_h),
        render_key(KeySpec::fun("+", 0x6B, 4), primary, secondary, scale, display, editor_active, physical_labels, terminal_keys, key_h * 2.0, key_h),
        render_key(KeySpec::fun("Enter", NUMPAD_ENTER, 4), primary, secondary, scale, display, editor_active, physical_labels, terminal_keys, key_h * 2.0, key_h),
    ];
    row![
        container(render_rows(&numpad_layout(display.profile), primary, secondary, scale, display, editor_active, physical_labels, terminal_keys, key_h))
            .width(Length::FillPortion(3)),
        container(right).width(Length::FillPortion(1)),
    ].into()
}

fn key_legend(
    key: KeySpec, first: Option<&KeyView>, second: Option<&KeyView>,
    primary_assigned: bool, secondary_assigned: bool, display: KeyboardDisplay, legends: KeyboardLegends,
) -> String {
    if !key.note {
        return match key.code {
            Some(0xE2) => match legends {
                KeyboardLegends::Japanese => "Ro".into(),
                _ => key.label.into(),
            },
            _ => key.label.into(),
        };
    }
    if display.labels == computharp_core::view_model::KeyLabels::Physical {
        return localized_key_label(key, legends);
    }
    let note = |key: Option<&KeyView>| match display.labels {
        computharp_core::view_model::KeyLabels::Degrees => key.and_then(|key| key.scale_degree).unwrap_or("-").into(),
        _ => key.and_then(|key| key.effective_note)
            .map_or_else(|| "-".to_string(), |note| note.to_abs_note().to_standard_string()),
    };
    let first = note(first);
    let second = note(second);
    match (primary_assigned, secondary_assigned) {
        (false, true) => second,
        (true, true) if first != second => format!("{first}\n{second}"),
        _ => first,
    }
}

fn physical_key_legend(key: KeySpec, legends: KeyboardLegends) -> String {
    match key.code {
        Some(code @ 0x60..=0x69) => (code - 0x60).to_string(),
        Some(0x6E) => ".".into(),
        Some(0x08) => "Backspace".into(),
        Some(0x0D) => "Enter".into(),
        Some(0x20) => "Space".into(),
        Some(0x21) => "PgUp".into(),
        Some(0x22) => "PgDn".into(),
        Some(0x25) => "←".into(),
        Some(0x26) => "↑".into(),
        Some(0x27) => "→".into(),
        Some(0x28) => "↓".into(),
        Some(0x2D) => "Ins".into(),
        Some(0x2E) => "Del".into(),
        Some(0xA2 | 0xA3) => "Ctrl".into(),
        Some(0xDC) => match legends {
            KeyboardLegends::Italian => "\\",
            KeyboardLegends::German => "^",
            KeyboardLegends::French => "²",
            KeyboardLegends::Spanish => "º",
            KeyboardLegends::Nordic => "½",
            _ => "`",
        }.into(),
        _ => localized_key_label(key, legends),
    }
}

fn view_shortcut(code: u16, legends: KeyboardLegends) -> Option<&'static str> {
    if code == 0x6B { Some("Scale >") }
    else if code == 0x6D { Some("Scale <") }
    else if code == legends.shortcut_key(0x49) { Some("Instru\nment") }
    else if code == legends.shortcut_key(0x4D) { Some("Mapping") }
    else if code == legends.shortcut_key(0x53) { Some("MIDI\nBank") }
    else if code == legends.shortcut_key(0x41) { Some("Arp\nEditor") }
    else if code == legends.shortcut_key(0x43) { Some("Clock") }
    else if code == legends.shortcut_key(0x51) { Some("Quant") }
    else if code == legends.shortcut_key(0x46) { Some("Full\nscreen") }
    else if code == legends.shortcut_key(0x57) { Some("Frame") }
    else if code == legends.shortcut_key(0x58) { Some("Multi\ntouch") }
    else if code == legends.shortcut_key(0x44) { Some("Drums") }
    else if code == legends.shortcut_key(0x54) { Some("Trans\nparency") }
    else if code == legends.shortcut_key(0x42) { Some("Back\nground") }
    else if code == legends.shortcut_key(0x52) { Some("Refresh\nkeys") }
    else if (0x70..=0x7B).contains(&code) {
        Some(["Arp 1", "Arp 2", "Arp 3", "Arp 4", "Arp 5", "Arp 6",
            "Arp 7", "Arp 8", "Arp 9", "Arp 10", "Arp 11", "Arp 12"][usize::from(code - 0x70)])
    }
    else { None }
}

fn editor_key_legend(key: KeySpec, legends: KeyboardLegends, menu: bool) -> String {
    if menu {
        if let Some(shortcut) = key.code.and_then(|code| view_shortcut(code, legends)) {
            return shortcut.into();
        }
    }
    physical_key_legend(key, legends)
}

fn selector_shortcut(code: u16, banks_active: bool) -> Option<&'static str> {
    match code {
        0x6A => Some("Panic"),
        0x6B => Some(if banks_active { "Map >" } else { "Scl+" }),
        0x6D => Some(if banks_active { "Map <" } else { "Scl-" }),
        0x21 => Some("MIDI+"),
        0x22 => Some("MIDI-"),
        0xA2 => Some("Arp"),
        _ => None,
    }
}

fn menu_active(primary: &KeyboardView, secondary: &KeyboardView) -> bool {
    [primary, secondary].iter().any(|keyboard| {
        keyboard.device_name.is_some() && !keyboard.selector_active
            && keyboard.fun_keys.iter().any(|key| key.key_code == 0x5D && key.state == KeyPressState::Down)
    })
}

fn selector_aware_legend(
    key: KeySpec, first: Option<&KeyView>, second: Option<&KeyView>,
    primary: &KeyboardView, secondary: &KeyboardView, display: KeyboardDisplay,
) -> String {
    if menu_active(primary, secondary) {
        if let Some(shortcut) = key.code.and_then(|code| view_shortcut(code, display.legends)) {
            return shortcut.into();
        }
    }
    let legend = |view: Option<&KeyView>, keyboard: &KeyboardView| {
        if keyboard.selector_active {
            if key.note {
                let editing_drums = view.is_some_and(|key| key.drum_label.is_some());
                if editing_drums { return "Edit".into(); }
                return view.and_then(|key| key.effective_note)
                    .map_or_else(|| "-".into(), |note| note.to_abs_note().to_standard_string());
            }
            if let Some(shortcut) = key.code.and_then(|code| selector_shortcut(code, keyboard.mapping_banks_active)) {
                return shortcut.into();
            }
        }
        key_legend(key, view, None, false, false, display, display.legends)
    };
    if !primary.selector_active && !secondary.selector_active {
        let mut legend = key_legend(key, first, second, primary.device_name.is_some(), secondary.device_name.is_some(),
            display, display.legends);
        if key.note {
            let first_drum = first.and_then(|key| key.drum_label.as_deref()).filter(|_| primary.device_name.is_some());
            let second_drum = second.and_then(|key| key.drum_label.as_deref()).filter(|_| secondary.device_name.is_some());
            match (first_drum, second_drum) {
                (Some(first), Some(second)) if first == second => legend.push_str(&format!("\n{first}")),
                (Some(first), Some(second)) => legend.push_str(&format!("\n1:{first}\n2:{second}")),
                (Some(first), None) => legend.push_str(&format!("\n1:{first}")),
                (None, Some(second)) => legend.push_str(&format!("\n2:{second}")),
                (None, None) => {}
            }
        }
        return legend;
    }
    let first = legend(first, primary);
    let second = legend(second, secondary);
    match (primary.device_name.is_some(), secondary.device_name.is_some()) {
        (false, true) => second,
        (true, true) if first != second => format!("{first}\n{second}"),
        _ => first,
    }
}

const ARP_ACTIVE: Color = WHITE;
const ARP_MUTED: Color = Color::from_rgb(0.22, 0.22, 0.22);
const ARP_CURRENT: Color = Color::from_rgb(0.8, 0.8, 0.8);

fn arpeggiator_note_appearance(
    key: KeySpec, editor_active: bool, cell: Option<computharp_core::view_model::ArpeggiatorCell>,
) -> Option<Color> {
    if !editor_active || !key.note { return None; }
    Some(match cell {
        Some(cell) => if cell.enabled { ARP_ACTIVE } else if cell.muted { ARP_MUTED } else { BLACK },
        None => BLACK,
    })
}

fn numpad_legend(code: u16, primary: &KeyboardView, secondary: &KeyboardView) -> Option<String> {
    use computharp_core::numpad::{numpad_index, NumpadBinding};
    let index = numpad_index(code)?;
    if menu_active(primary, secondary) && matches!(code, 0x6B | 0x6D) {
        let label = if code == 0x6B { "Scale >" } else { "Scale <" };
        return Some(format!("{label}\n{label}"));
    }
    let label = |binding| match binding {
        NumpadBinding::Disabled => String::new(),
        NumpadBinding::Note { note, .. } => format!("N{note}"),
        NumpadBinding::Cc { controller, .. } => format!("CC{controller}"),
        NumpadBinding::Pattern { id } => format!("Arp{id}"),
        NumpadBinding::Bank { selection } => format!("B{}", match selection {
            computharp_core::numpad::MidiSelection::Previous => "-".into(),
            computharp_core::numpad::MidiSelection::Next => "+".into(),
            computharp_core::numpad::MidiSelection::Set(value) => value.to_string(),
        }),
        NumpadBinding::Program { selection } => format!("P{}", match selection {
            computharp_core::numpad::MidiSelection::Previous => "-".into(),
            computharp_core::numpad::MidiSelection::Next => "+".into(),
            computharp_core::numpad::MidiSelection::Set(value) => value.to_string(),
        }),
    };
    let legend = |keyboard: &KeyboardView| {
        if keyboard.selector_active {
            if let Some(shortcut) = selector_shortcut(code, keyboard.mapping_banks_active) { return shortcut.to_string(); }
        }
        let name = &keyboard.numpad_appearance[index].name;
        if name.is_empty() { label(keyboard.numpad.keys[index]) } else { name.clone() }
    };
    let (first, second) = (legend(primary), legend(secondary));
    if index >= computharp_core::numpad::CARD_KEYS && first.is_empty() && second.is_empty()
        && primary.numpad_appearance[index].color.is_none() && secondary.numpad_appearance[index].color.is_none() {
        None
    } else {
        Some(format!("{first}\n{second}"))
    }
}

fn numpad_half_colors(
    index: usize, primary: &KeyboardView, secondary: &KeyboardView, down: [bool; 2],
) -> Option<[Color; 2]> {
    let colors = [primary.numpad_appearance[index].color, secondary.numpad_appearance[index].color];
    if colors.iter().all(Option::is_none) { return None; }
    Some(std::array::from_fn(|player| {
        if down[player] { if player == 0 { WHITE } else { SECONDARY } }
        else { colors[player].map_or(BLACK, |[r, g, b]| Color::from_rgb8(r, g, b)) }
    }))
}

fn localized_key_label(key: KeySpec, legends: KeyboardLegends) -> String {
    let Some(code) = key.code else { return key.label.into() };
    if (0x41..=0x5A).contains(&code) {
        let label = match (legends, code) {
            (KeyboardLegends::German, 0x59) => 'Z',
            (KeyboardLegends::German, 0x5A) => 'Y',
            (KeyboardLegends::French, 0x51) => 'A',
            (KeyboardLegends::French, 0x57) => 'Z',
            (KeyboardLegends::French, 0x41) => 'Q',
            (KeyboardLegends::French, 0x5A) => 'W',
            (KeyboardLegends::French, 0x4D) => ',',
            (KeyboardLegends::French, _) => char::from_u32(u32::from(code)).unwrap_or('?'),
            _ => char::from_u32(u32::from(code)).unwrap_or('?'),
        };
        return label.to_string();
    }
    if (0x31..=0x39).contains(&code) || code == 0x30 {
        if legends == KeyboardLegends::French {
            return ["&", "é", "\"", "'", "(", "-", "è", "_", "ç", "à"]
                [if code == 0x30 { 9 } else { (code - 0x31) as usize }]
                .into();
        }
    }
    let label = match (legends, code) {
        (KeyboardLegends::Italian, 0xDB) => "'",
        (KeyboardLegends::Italian, 0xDD) => "ì",
        (KeyboardLegends::Italian, 0xBA) => "è",
        (KeyboardLegends::Italian, 0xBB) => "+",
        (KeyboardLegends::Italian, 0xC0) => "ò",
        (KeyboardLegends::Italian, 0xDE) => "à",
        (KeyboardLegends::Italian, 0xBF) => "ù",
        (KeyboardLegends::Italian, 0xE2) => "<",
        (KeyboardLegends::German, 0xDB) => "ß",
        (KeyboardLegends::German, 0xDD) => "´",
        (KeyboardLegends::German, 0xBA) => "ü",
        (KeyboardLegends::German, 0xBB) => "+",
        (KeyboardLegends::German, 0xC0) => "ö",
        (KeyboardLegends::German, 0xDE) => "ä",
        (KeyboardLegends::German, 0xBF) => "#",
        (KeyboardLegends::French, 0xDB) => ")",
        (KeyboardLegends::French, 0xDD) => "=",
        (KeyboardLegends::French, 0xBA) => "^",
        (KeyboardLegends::French, 0xBB) => "$",
        (KeyboardLegends::French, 0xC0) => "M",
        (KeyboardLegends::French, 0xDE) => "ù",
        (KeyboardLegends::French, 0xBF) => "*",
        (KeyboardLegends::Spanish, 0xDB) => "'",
        (KeyboardLegends::Spanish, 0xDD) => "¡",
        (KeyboardLegends::Spanish, 0xBA) => "´",
        (KeyboardLegends::Spanish, 0xBB) => "+",
        (KeyboardLegends::Spanish, 0xC0) => "ñ",
        (KeyboardLegends::Spanish, 0xDE) => "´",
        (KeyboardLegends::Nordic, 0xDB) => "+",
        (KeyboardLegends::Nordic, 0xDD) => "´",
        (KeyboardLegends::Nordic, 0xBA) => "å",
        (KeyboardLegends::Nordic, 0xBB) => "¨",
        (KeyboardLegends::Nordic, 0xC0) => "ö",
        (KeyboardLegends::Nordic, 0xDE) => "ä",
        (KeyboardLegends::Nordic, 0xBF) => "-",
        (KeyboardLegends::Italian, _) => key.label,
        (KeyboardLegends::Us | KeyboardLegends::Uk | KeyboardLegends::Japanese, 0xDB) => "-",
        (KeyboardLegends::Us | KeyboardLegends::Uk | KeyboardLegends::Japanese, 0xDD) => "=",
        (KeyboardLegends::Us | KeyboardLegends::Uk | KeyboardLegends::Japanese, 0xBA) => "[",
        (KeyboardLegends::Us | KeyboardLegends::Uk | KeyboardLegends::Japanese, 0xBB) => "]",
        (KeyboardLegends::Us | KeyboardLegends::Uk | KeyboardLegends::Japanese, 0xC0) => ";",
        (KeyboardLegends::Us | KeyboardLegends::Uk | KeyboardLegends::Japanese, 0xDE) => "'",
        (KeyboardLegends::Us | KeyboardLegends::Uk | KeyboardLegends::Japanese, 0xBF) => "\\",
        (_, _) => key.label,
    };
    label.into()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TerminalKeys { Playing, Menu, Text, Digits }

const TERMINAL_INACTIVE: Color = Color::from_rgb(0.16, 0.16, 0.16);

fn terminal_key_enabled(key: KeySpec, mode: TerminalKeys, primary: &KeyboardView, secondary: &KeyboardView,
    legends: KeyboardLegends) -> bool
{
    if mode == TerminalKeys::Playing { return true; }
    let Some(code) = key.code else { return false };
    if matches!(code, 0x1B | 0x08 | 0x0D | NUMPAD_ENTER | 0x6A | 0x25 | 0x27) { return true; }
    if mode == TerminalKeys::Digits {
        return matches!(code, 0x30..=0x39 | 0x60..=0x69 | 0xA0 | 0xA1);
    }
    if mode == TerminalKeys::Text {
        return key.note || matches!(code, 0x20 | 0x30..=0x39 | 0x60..=0x69 | 0x6B | 0x6D | 0x6E | 0x6F | 0xA0 | 0xA1);
    }
    if matches!(code, 0x26 | 0x28 | 0x60..=0x69 | 0x6B | 0x6D | 0x21 | 0x22 | 0x2D | 0x2E | 0x5D | 0xA3) {
        return true;
    }
    if menu_active(primary, secondary) && view_shortcut(code, legends).is_some() { return true; }
    let selector = [primary, secondary].iter().any(|keyboard| keyboard.device_name.is_some()
        && keyboard.fun_keys.iter().any(|key| key.key_code == 0xA3 && key.state == KeyPressState::Down));
    selector && code == 0xA2
}

fn render_key(
    key: KeySpec, primary: &KeyboardView, secondary: &KeyboardView,
    scale: Option<&ScaleView>, display: KeyboardDisplay, editor_active: bool, physical_labels: bool,
    terminal_keys: TerminalKeys, height: f32, key_h: f32,
) -> Element<'static, Message> {
    if key.code.is_none() && key.label.is_empty() {
        return Space::new(Length::Fill, height).into();
    }

    let first = key.code.and_then(|code| find_key(primary, code, key.note));
    let second = key.code.and_then(|code| find_key(secondary, code, key.note));
    let arp_cell = first.and_then(|view| view.arp_cell).or_else(|| second.and_then(|view| view.arp_cell));
    let arp_appearance = arpeggiator_note_appearance(key, editor_active, arp_cell);
    let assignment = assignment_color(key.code, primary, secondary);
    let enabled = terminal_key_enabled(key, terminal_keys, primary, secondary, display.legends);
    if let Some(index) = key.code.and_then(computharp_core::numpad::numpad_index).filter(|_| !physical_labels && enabled) {
        let down = [first, second].map(|view| view.is_some_and(|view| view.state == KeyPressState::Down));
        if let Some(colors) = numpad_half_colors(index, primary, secondary, down) {
            let base_colors = numpad_half_colors(index, primary, secondary, [false; 2])
                .expect("custom pad colors do not depend on pressed state");
            let legend = numpad_legend(key.code.expect("numpad key"), primary, secondary).expect("numpad legend");
            let labels: Vec<_> = legend.split('\n').collect();
            let chars = labels.iter().map(|label| label.chars().count()).max().unwrap_or(0);
            let size = numpad_label_px(key_h, key.width, chars).min(((height - 6.0) / 2.4).max(8.0));
            let mut halves = column![].height(Length::Fill);
            for index in 0..2 {
                let background = colors[index];
                let foreground = idle_key_text_color(background);
                let mut label = text(labels[index].to_string()).font(terminal::MONO).size(size)
                    .color(foreground).wrapping(iced::widget::text::Wrapping::None);
                if display.centered { label = label.align_x(iced::alignment::Horizontal::Center); }
                let mut half = container(label).width(Length::Fill).height(Length::FillPortion(1)).padding([0, 2]);
                if display.centered { half = half.align_x(iced::alignment::Horizontal::Center); }
                let background = key_fill(base_colors[index], background, display);
                halves = halves.push(half.style(move |_| container::Style::default().background(background)));
            }
            let border = key_border(first, second, assignment);
            return container(halves).width(Length::Fill).height(height).padding(1)
                .style(move |_| container::Style::default().border(border)).into();
        }
    }
    let base = if !enabled {
        TERMINAL_INACTIVE
    } else if let Some(color) = arp_appearance {
        color
    } else if key.note {
        note_color(first.and_then(|key| key.effective_note), scale, display)
    } else if let Some(color) = assignment {
        color
    } else {
        BLACK
    };
    let (left, right, foreground) = if !enabled || arp_appearance.is_some() {
        (base, base, idle_key_text_color(base))
    } else { match pressed(first, second) {
        Pressed::Neither => (base, base, idle_key_text_color(base)),
        Pressed::Primary => (WHITE, WHITE, BLACK),
        Pressed::Secondary => (SECONDARY, SECONDARY, BLACK),
        Pressed::Both => (WHITE, SECONDARY, BLACK),
    }};
    let left = key_fill(base, left, display);
    let right = key_fill(base, right, display);
    let background = row![
        container(Space::new(Length::Fill, Length::Fill))
            .width(Length::FillPortion(1)).height(Length::Fill)
            .style(move |_| container::Style::default().background(left)),
        container(Space::new(Length::Fill, Length::Fill))
            .width(Length::FillPortion(1)).height(Length::Fill)
            .style(move |_| container::Style::default().background(right)),
    ].height(Length::Fill);
    let legend = if physical_labels {
        editor_key_legend(key, display.legends, menu_active(primary, secondary))
    } else {
        key.code.and_then(|code| numpad_legend(code, primary, secondary))
            .unwrap_or_else(|| selector_aware_legend(key, first, second, primary, secondary, display))
    };
    let chars = legend.lines().map(|line| line.chars().count()).max().unwrap_or(0);
    let custom_numpad = key.code.and_then(computharp_core::numpad::numpad_index).is_some_and(|index|
        !primary.numpad_appearance[index].name.is_empty() || !secondary.numpad_appearance[index].name.is_empty());
    let lines = legend.lines().count();
    let label_size = if lines > 1 {
        let size = if custom_numpad { numpad_label_px(key_h, key.width, chars) } else { label_px(key_h, key.width, chars) };
        let minimum = if lines > 2 { 1.0 } else { 8.0 };
        size.min(((height - 6.0) / (lines as f32 * 1.2)).max(minimum))
    } else {
        label_px(key_h, key.width, chars)
    };
    let mut label_text = text(legend).font(terminal::MONO).size(label_size).color(foreground)
        .shaping(if display.labels == computharp_core::view_model::KeyLabels::Degrees {
            iced::widget::text::Shaping::Advanced
        } else {
            iced::widget::text::Shaping::Basic
        })
        .wrapping(iced::widget::text::Wrapping::None);
    if display.centered {
        label_text = label_text.align_x(iced::alignment::Horizontal::Center);
    }
    let mut label = container(label_text)
        .padding([3, 2]).width(Length::Fill).height(Length::Fill);
    if display.centered {
        label = label.align_x(iced::alignment::Horizontal::Center).align_y(iced::alignment::Vertical::Center);
    }
    let tile = stack![background, label].width(Length::Fill).height(Length::Fill);
    let border = if arp_cell.is_some_and(|cell| cell.current) {
        iced::Border { color: if arp_cell.is_some_and(|cell| cell.enabled) { BLACK } else { ARP_CURRENT },
            width: 4.0, radius: 2.0.into() }
    } else {
        key_border(first, second, assignment)
    };
    container(tile)
        .width(Length::Fill)
        .height(height)
        .padding(1)
        .style(move |_| container::Style::default().border(border))
        .into()
}

fn preview_window(total: usize, selected: usize, maximum: usize) -> std::ops::Range<usize> {
    let visible = total.min(maximum);
    if visible == total {
        return 0..total;
    }
    let selected = selected.min(total.saturating_sub(1));
    let start = selected.saturating_sub(visible / 2).min(total - visible);
    start..start + visible
}

fn context_preview(preview: &computharp_core::console::ConsolePreview, transparency: u8) -> Element<'static, Message> {
    const VISIBLE: usize = 5;
    let range = preview_window(preview.entries.len(), preview.selected, VISIBLE);
    let mut list = column![].spacing(2);
    if range.start > 0 {
        list = list.push(text("  ...").font(terminal::MONO).size(MENU_TEXT_PX).color(terminal::DIM));
    }
    for index in range.clone() {
        let selected = index == preview.selected;
        let entry = &preview.entries[index];
        let shortened = if entry.chars().count() > 22 {
            format!("{}...", entry.chars().take(19).collect::<String>())
        } else {
            entry.clone()
        };
        let item = text(format!("{} {}", if selected { ">" } else { " " }, shortened))
            .font(terminal::MONO).size(MENU_TEXT_PX)
            .color(if selected { BLACK } else { terminal::DIM });
        list = list.push(container(item).width(Length::Fill)
            .style(move |_| if selected {
                container::Style::default().background(WHITE)
            } else {
                container::Style::default()
            }));
    }
    if range.end < preview.entries.len() {
        list = list.push(text("  ...").font(terminal::MONO).size(MENU_TEXT_PX).color(terminal::DIM));
    }
    terminal::screen_sized(
        column![
            text(preview.title.clone()).font(terminal::MONO).size(MENU_TEXT_PX).color(terminal::ACCENT),
            list,
        ].spacing(2).into(),
        Length::Fill,
        Length::Fill,
        transparency,
    )
}

fn context_panel(console: &computharp_core::console::ConsoleView, transparency: u8) -> Element<'static, Message> {
    let Some((prompt, value)) = &console.edit else {
        return context_preview(&console.preview, transparency);
    };
    let color = if console.active { terminal::ACCENT } else { terminal::DIM };
    let mut editor = column![
        text(prompt.clone()).font(terminal::MONO).size(terminal::TEXT_PX).color(color),
        text(prompt_with_cursor(value, console.edit_cursor.unwrap_or(value.len()))).font(terminal::MONO).size(terminal::TEXT_PX)
            .color(if console.active { terminal::TEXT } else { terminal::DIM }),
        text("Enter confirm / Esc cancel").font(terminal::MONO).size(terminal::TEXT_PX).color(terminal::DIM),
    ].spacing(2);
    if let Some(message) = &console.message {
        editor = editor.push(text(message.clone()).font(terminal::MONO).size(terminal::TEXT_PX)
            .color(if console.active { terminal::WARN } else { terminal::DIM }));
    }
    terminal::screen_sized(scrollable(editor).into(), Length::Fill, Length::Fill, transparency)
}

fn prompt_with_cursor(value: &str, cursor: usize) -> String {
    format!("{}_{}", &value[..cursor], &value[cursor..])
}

#[derive(Debug, Clone)]
pub enum Message {
    GuitarVoicingSelected(GuitarVoicing),
    LayoutSelected(LayoutPreset),
    ModeSelected(BowModeView),
    InputSelected(MidiInputSelection),
    RefreshInputs,
    DisconnectInput,
    ChannelChanged(String),
    XccChanged(String),
    YccChanged(String),
    ApplyMapping,
    ResetMapping,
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
    #[test]
    fn prompt_cursor_is_rendered_at_unicode_boundary() {
        assert_eq!(super::prompt_with_cursor("aé🦀b", 3), "aé_🦀b");
        assert_eq!(super::prompt_with_cursor("é", 0), "_é");
        assert_eq!(super::prompt_with_cursor("é", "é".len()), "é_");
    }
    use computharp_core::music::ScaleCodes;
    use super::*;
    use computharp_core::console::midi_message_text;
    use computharp_core::pfp::PfpInputMonitor;
    use computharp_core::color::RgbaColor;
    use computharp_core::keyboard::KKeyType;
    use computharp_core::music::AbsNotes;

    #[test]
    fn keyboard_status_shows_its_player_channel_only_in_multiplayer() {
        let mut view = ViewModel::empty();
        assert!(keyboard_status_lines(&view, &view.primary_keyboard).iter().all(|(label, _)| *label != "MIDI ch"));
        assert!(keyboard_status_lines(&view, &view.secondary_keyboard).iter().all(|(label, _)| *label != "MIDI ch"));
        view.players = Some([(BowModeView::Pad, 16), (BowModeView::Off, 2)]);
        assert!(keyboard_status_lines(&view, &view.primary_keyboard).contains(&("MIDI ch", "16".into())));
        assert!(keyboard_status_lines(&view, &view.secondary_keyboard).contains(&("MIDI ch", "2".into())));
        view.players = Some([(BowModeView::Pad, 4), (BowModeView::Off, 7)]);
        assert!(keyboard_status_lines(&view, &view.primary_keyboard).contains(&("MIDI ch", "4".into())));
        assert!(keyboard_status_lines(&view, &view.secondary_keyboard).contains(&("MIDI ch", "7".into())));
    }

    #[test]
    fn music_status_shows_current_card_names_between_layout_and_intervals() {
        let mut view = ViewModel::empty();
        view.console.numpad_card_names = ["Drums".into(), "Loops".into()];
        let lines = music_status_lines(&view);
        let layout = lines.iter().position(|(label, _)| *label == "layout").unwrap();
        assert_eq!(lines[layout + 1], ("KB1 card", "Drums".into()));
        assert_eq!(lines[layout + 2], ("KB2 card", "Loops".into()));
        assert_eq!(lines[layout + 3].0, "H / V");
        assert_eq!(lines.last(), Some(&("Quantize", "NO".into())));
        view.console.numpad_card_names = ["Solo".into(), "Record".into()];
        let lines = music_status_lines(&view);
        assert_eq!(lines[layout + 1].1, "Solo");
        assert_eq!(lines[layout + 2].1, "Record");
        assert_eq!(lines.last(), Some(&("Quantize", "NO".into())));
    }

    #[test]
    fn music_quantize_status_shows_pattern_or_quantizer_step() {
        use computharp_core::view_model::PlaybackView;
        let mut view = ViewModel::empty();
        view.playback = PlaybackView::Arpeggiator { pattern: "My pattern".into() };
        assert_eq!(music_status_lines(&view).last(), Some(&("Quantize", "ARP [My pattern]".into())));
        for subdivision in [4, 8, 16, 32, 64] {
            view.playback = PlaybackView::Quantizer { subdivision };
            assert_eq!(music_status_lines(&view).last(), Some(&("Quantize", format!("1/{subdivision}"))));
        }
        view.playback = PlaybackView::Normal;
        assert_eq!(music_status_lines(&view).last(), Some(&("Quantize", "NO".into())));
    }

    #[test]
    fn selector_and_enter_legends_follow_keyboard_profiles() {
        for profile in KeyboardProfile::ALL {
            let rows = main_layout(profile);
            assert!(rows.iter().flatten().any(|key| key.code == Some(0xA3) && key.label == "Sel"), "{profile:?}");
            assert!(rows.iter().flatten().filter(|key| key.code == Some(0x0D)).all(|key| key.label.is_empty()), "{profile:?}");
        }
    }

    #[test]
    fn midi_status_shows_current_banks_and_programs_below_master() {
        let mut view = ViewModel::empty();
        view.numpad_banks = [1, 42];
        view.numpad_programs = [9, 127];
        let lines = midi_status_lines(&view);
        let master = lines.iter().position(|(label, _)| *label == "master").unwrap();
        assert_eq!(lines[master + 1], ("bank", "KB1 1 / KB2 42".into()));
        assert_eq!(lines[master + 2], ("program", "KB1 9 / KB2 127".into()));
        view.numpad_banks = [127, 0];
        view.numpad_programs = [10, 0];
        let lines = midi_status_lines(&view);
        assert_eq!(lines[master + 1], ("bank", "KB1 127 / KB2 0".into()));
        assert_eq!(lines[master + 2], ("program", "KB1 10 / KB2 0".into()));
    }

    #[test]
    fn midi_status_shows_both_player_outputs_and_restores_shared_view() {
        let mut view = ViewModel::empty();
        view.midi_output = Some("shared".into());
        #[cfg(target_os = "linux")]
        {
            assert_eq!(midi_status_lines(&view)[0], ("KB1 out", "Computharp:KB1".into()));
            assert_eq!(midi_status_lines(&view)[1], ("KB2 out", "Computharp:KB2".into()));
            assert!(midi_status_lines(&view).contains(&("direct", "shared".into())));
        }
        #[cfg(not(target_os = "linux"))]
        {
        assert_eq!(midi_status_lines(&view)[0], ("out", "shared".into()));
        view.player_outputs = Some([Some("KB1 destination".into()), Some("KB2 destination".into())]);
        let lines = midi_status_lines(&view);
        assert_eq!(lines[0], ("KB1 out", "KB1 destination".into()));
        assert_eq!(lines[1], ("KB2 out", "KB2 destination".into()));
        view.player_outputs = None;
        assert_eq!(midi_status_lines(&view)[0], ("out", "shared".into()));
        }
    }

    #[test]
    fn wooden_plank_can_override_background_transparency() {
        let display = KeyboardDisplay { background_transparency: 100, transparency_enabled: true, ..Default::default() };
        assert_eq!(wood_opacity(effective_display(display)), 0.0);
        assert_eq!(wood_opacity(effective_display(KeyboardDisplay { wood_plank: Some(true), ..display })), 1.0);
        assert_eq!(wood_opacity(effective_display(KeyboardDisplay { wood_plank: Some(false), ..display })), 0.0);
        let opaque = KeyboardDisplay { transparency_enabled: false, ..display };
        assert_eq!(wood_opacity(effective_display(opaque)), 1.0);
        assert_eq!(wood_opacity(effective_display(KeyboardDisplay { wood_plank: Some(false), ..opaque })), 0.0);
    }

    #[test]
    fn output_levels_fit_in_two_compact_columns() {
        use iced::advanced::{layout::Limits, widget::Tree};
        use computharp_core::view_model::SurfaceOutputView;
        let mut view = ViewModel::empty();
        view.surface_outputs[0] = (0..OUTPUT_ROWS + 1).map(|i| SurfaceOutputView {
            label: format!("Y > CC{i}"), value: Some(50),
        }).collect();
        view.surface_outputs[1] = vec![SurfaceOutputView { label: "X > CC1".into(), value: Some(80) }];
        let element = levels_panel(&view);
        let widget = element.as_widget();
        let renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(iced::Font::DEFAULT, 14.0.into()));
        let mut tree = Tree::new(widget);
        let node = widget.layout(&mut tree, &renderer, &Limits::new(iced::Size::ZERO, iced::Size::new(600.0, 150.0)));
        assert_eq!(node.children().len(), 2);
        assert_eq!(node.children()[0].children().len(), OUTPUT_ROWS + 1);
        assert_eq!(node.children()[1].children().len(), 2);
        assert!(node.size().height <= 150.0);
        assert!(node.children()[1].bounds().x > node.children()[0].bounds().x);
        assert_eq!(output_visible_count(OUTPUT_ROWS, OUTPUT_ROWS), (OUTPUT_ROWS, 0));
        assert_eq!(output_visible_count(OUTPUT_ROWS + 1, OUTPUT_ROWS), (OUTPUT_ROWS - 1, 2));
        assert_eq!(output_visible_count(OUTPUT_ROWS + 10, OUTPUT_ROWS), (OUTPUT_ROWS - 1, 11));
    }

    #[test]
    fn touchpad_plot_shows_held_position_only_without_live_contacts() {
        let mut view = ViewModel::empty();
        let mut touchpad = TouchpadControls::default();
        assert_eq!(touchpad_plot(&view, &touchpad), ("Touchpad", &[][..], false));
        view.touchpad_held_position = Some((0.2, 0.7));
        assert_eq!(touchpad_plot(&view, &touchpad), ("Touchpad HOLD", &[(0.2, 0.7)][..], true));
        touchpad.contacts = vec![(0.8, 0.3), (0.4, 0.5)];
        assert_eq!(touchpad_plot(&view, &touchpad),
            ("Touchpad", &[(0.8, 0.3), (0.4, 0.5)][..], false));
        touchpad.contacts.clear();
        view.touchpad_held_position = None;
        assert_eq!(touchpad_plot(&view, &touchpad), ("Touchpad", &[][..], false));
    }

    fn key(state: KeyPressState) -> KeyView {
        KeyView {
            text: "Z".into(), key_code: 0x5A, state, midi_note: MidiNotes::from_pitch_value(60),
            effective_note: MidiNotes::from_pitch_value(60),
            scale_degree: Some("1"),
            key_type: KKeyType::Note, background: RgbaColor::BLACK, is_active_key: false, is_drone: false,
            arp_cell: None, drum_label: None,
        }
    }

    #[test]
    fn key_and_background_transparency_preserves_color_and_existing_alpha() {
        let color = Color { r: 0.8, g: 0.4, b: 0.2, a: 0.8 };
        assert_eq!(transparent_background(color, 0), color);
        assert_eq!(transparent_background(color, 50), Color { a: 0.4, ..color });
        assert_eq!(transparent_background(color, 100), Color { a: 0.0, ..color });
    }

    #[test]
    fn black_and_colored_keys_keep_independent_opacity_when_pressed() {
        let display = KeyboardDisplay { key_transparency: 75, colored_key_transparency: 20, ..Default::default() };
        let red = Color::from_rgb8(255, 0, 0);
        assert_eq!(key_fill(BLACK, BLACK, display).a, 0.25);
        assert_eq!(key_fill(BLACK, WHITE, display).a, 0.25);
        assert_eq!(key_fill(red, red, display).a, 0.8);
        assert_eq!(key_fill(red, WHITE, display).a, 0.8);
        assert_eq!(key_fill(red, SECONDARY, display).a, 0.8);
    }

    #[test]
    fn disabling_transparency_preserves_saved_levels_and_other_display_options() {
        let display = KeyboardDisplay {
            background_transparency: 100, screen_transparency: 75,
            key_transparency: 50, colored_key_transparency: 25,
            transparency_enabled: false, wood_border: true, centered: true, ..Default::default()
        };
        let effective = effective_display(display);
        assert_eq!((effective.background_transparency, effective.screen_transparency,
            effective.key_transparency, effective.colored_key_transparency), (0, 0, 0, 0));
        assert!(effective.centered);
        assert!(effective.wood_border);
        assert_eq!((display.background_transparency, display.screen_transparency,
            display.key_transparency, display.colored_key_transparency), (100, 75, 50, 25));
        let enabled = KeyboardDisplay { transparency_enabled: true, ..display };
        assert_eq!(effective_display(enabled), enabled);
    }

    #[test]
    fn wood_border_option_is_independent_of_transparency() {
        use iced::advanced::{layout::{Layout, Limits}, renderer, widget::Tree};
        for transparency_enabled in [false, true] {
            for wood_border in [false, true] {
                let mut vm = ViewModel::empty();
                vm.keyboard_display.transparency_enabled = transparency_enabled;
                vm.keyboard_display.wood_border = wood_border;
                vm.keyboard_display.background_transparency = 50;
                let view = IcedAdapter::new().render(&vm, &PfpControls::default(), &TouchpadControls::default(), 1500.0);
                let widget = view.as_widget();
                let mut renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(iced::Font::DEFAULT, 14.0.into()));
                let mut tree = Tree::new(widget);
                let size = iced::Size::new(1500.0, 725.0);
                let node = widget.layout(&mut tree, &renderer, &Limits::new(iced::Size::ZERO, size));
                widget.draw(&tree, &mut renderer, &iced::Theme::Dark, &renderer::Style::default(),
                    Layout::new(&node), iced::mouse::Cursor::Unavailable, &iced::Rectangle::with_size(size));
                let iced::Renderer::Secondary(renderer) = &mut renderer else { unreachable!() };
                let borders: Vec<_> = renderer.layers().iter().flat_map(|layer| &layer.quads)
                    .filter(|(quad, _)| quad.border.width == 1.0
                        && quad.border.color.r == 0.85 && quad.border.color.g == 0.85 && quad.border.color.b == 0.85)
                    .map(|(quad, _)| quad.border.color.a).collect();
                assert_eq!(borders, if wood_border {
                    vec![if transparency_enabled { 0.5 } else { 1.0 }]
                } else { Vec::new() });
            }
        }
    }

    #[test]
    fn interface_frame_is_centered_in_tall_and_wide_windows() {
        use iced::advanced::{layout::Limits, widget::Tree};
        let renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(iced::Font::DEFAULT, 14.0.into()));
        for (width, height) in [(1500.0, 725.0), (1500.0, 900.0), (2000.0, 900.0), (1000.0, 725.0)] {
            let view = IcedAdapter::new().render(&ViewModel::empty(), &PfpControls::default(),
                &TouchpadControls::default(), width);
            let widget = view.as_widget();
            let mut tree = Tree::new(widget);
            let layout = widget.layout(&mut tree, &renderer, &Limits::new(iced::Size::ZERO, iced::Size::new(width, height)));
            let center = &layout.children()[1];
            let frame_row = &center.children()[2];
            let frame = &frame_row.children()[1];
            let x = center.bounds().x + frame_row.bounds().x + frame.bounds().x;
            let y = center.bounds().y + frame_row.bounds().y + frame.bounds().y;
            assert!((x + frame.bounds().width / 2.0 - width / 2.0).abs() < 0.1, "width {width}");
            assert!((y + frame.bounds().height / 2.0 - height / 2.0).abs() < 0.1, "height {height}");
            assert!(frame.bounds().width <= DESIGN_WIDTH - 2.0 * OUTER_MARGIN);
        }
    }

    #[test]
    fn music_clock_and_arpeggiator_status_fit_in_panel() {
        use iced::advanced::{layout::Limits, widget::Tree};
        let renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(iced::Font::DEFAULT, 14.0.into()));
        let mut vm = ViewModel::empty();
        vm.playback = computharp_core::view_model::PlaybackView::Arpeggiator { pattern: "W".repeat(40) };
        let view = status_row(&vm, 0);
        let widget = view.as_widget();
        let mut tree = Tree::new(widget);
        let layout = widget.layout(&mut tree, &renderer, &Limits::new(
            iced::Size::ZERO, iced::Size::new(1476.0, STATUS_ROW_HEIGHT)));
        let music = &layout.children()[3];
        let content = &music.children()[0];
        let arp = &content.children()[7];
        let bottom = content.bounds().y + arp.bounds().y + arp.bounds().height;
        assert!(bottom <= music.bounds().height - 10.0, "arpeggiator status is clipped: {bottom}");
        assert!(arp.bounds().height <= terminal::TEXT_PX * 1.4, "Quantize status wraps: {:?}", arp.bounds());
        let value = &arp.children()[1];
        assert!(value.bounds().x + value.bounds().width <= content.bounds().width + 0.1);
        let header = &content.children()[0];
        let dial = &header.children()[2];
        assert_eq!(dial.size(), iced::Size::new(28.0, 28.0));
        let label = &header.children()[3];
        assert!(label.bounds().x + label.bounds().width <= content.bounds().width + 0.1);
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
    fn pmp_plot_uses_fingers_in_multiplayer_and_note_in_solo() {
        let mut input = PfpInputMonitor { x: Some(0), y: Some(127), note: Some(36),
            ..Default::default() };
        assert_eq!(pmp_point(&input, false), Some((0.0, 0.0)));
        assert_eq!(pmp_point(&input, true), None);
        input.note = None;
        input.fingers = 2;
        input.config.fingers_cc = Some(50);
        assert_eq!(pmp_point(&input, false), None);
        assert_eq!(pmp_point(&input, true), Some((0.0, 0.0)));
        input.fingers = 0;
        assert_eq!(pmp_point(&input, true), None);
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
    fn note_legends_follow_assigned_keyboards_and_keep_function_legends() {
        let first = key(KeyPressState::Up);
        let mut second = first.clone();
        second.effective_note = MidiNotes::from_pitch_value(63);
        let display = KeyboardDisplay { labels: computharp_core::view_model::KeyLabels::Notes, centered: true, ..Default::default() };
        let spec = KeySpec::note("Z", 0x5A);
        assert_eq!(key_legend(spec, Some(&first), Some(&second), false, false, display, KeyboardLegends::Italian), "C");
        assert_eq!(key_legend(spec, Some(&first), Some(&second), false, true, display, KeyboardLegends::Italian), "D#");
        assert_eq!(key_legend(spec, Some(&first), Some(&second), true, true, display, KeyboardLegends::Italian), "C\nD#");
        assert_eq!(key_legend(spec, Some(&first), None, true, true, display, KeyboardLegends::Italian), "C\n-");
        assert_eq!(key_legend(spec, Some(&first), Some(&first), true, true, display, KeyboardLegends::Italian), "C");
        second.effective_note = MidiNotes::from_pitch_value(72);
        assert_eq!(key_legend(spec, Some(&first), Some(&second), true, true, display, KeyboardLegends::Italian), "C");
        assert_eq!(key_legend(
            KeySpec::fun("O +", 0x26, 4), None, None, true, true, display, KeyboardLegends::Italian,
        ), "O +");
        assert_eq!(key_legend(
            spec, Some(&first), Some(&second), true, true, KeyboardDisplay::default(), KeyboardLegends::Italian,
        ), "Z");
    }

    #[test]
    fn degree_legends_show_alterations_and_each_assigned_keyboard() {
        let first = key(KeyPressState::Up);
        let mut second = first.clone();
        second.scale_degree = Some("♭3");
        let display = KeyboardDisplay { labels: computharp_core::view_model::KeyLabels::Degrees, ..Default::default() };
        let spec = KeySpec::note("Z", 0x5A);
        let legend = |first: Option<&KeyView>, second: Option<&KeyView>, primary, secondary|
            key_legend(spec, first, second, primary, secondary, display, KeyboardLegends::Italian);
        assert_eq!(legend(Some(&first), Some(&second), true, true), "1\n♭3");
        assert_eq!(legend(Some(&first), Some(&second), false, true), "♭3");
        second.scale_degree = Some("♯4");
        assert_eq!(legend(Some(&first), Some(&second), true, true), "1\n♯4");
        assert_eq!(legend(Some(&first), Some(&first), true, true), "1");
        second.scale_degree = None;
        assert_eq!(legend(Some(&first), Some(&second), true, true), "1\n-");
        assert_eq!(legend(None, None, false, false), "-");
        assert_eq!(key_legend(KeySpec::fun("O +", 0x26, 4), None, None, true, true, display, KeyboardLegends::Italian), "O +");
    }

    #[test]
    fn selector_legends_follow_each_keyboard_and_show_actual_root_and_shortcuts() {
        let view = ViewModel::empty();
        let mut primary = view.primary_keyboard;
        let mut secondary = view.secondary_keyboard;
        primary.device_name = Some("first".into());
        secondary.device_name = Some("second".into());
        let first = key(KeyPressState::Up);
        let mut second = first.clone();
        second.midi_note = MidiNotes::from_pitch_value(63);
        second.effective_note = MidiNotes::from_pitch_value(67);
        let spec = KeySpec::note("Z", 0x5A);
        let display = KeyboardDisplay::default();
        assert_eq!(selector_aware_legend(spec, Some(&first), Some(&second), &primary, &secondary, display), "Z");
        primary.selector_active = true;
        assert_eq!(selector_aware_legend(spec, Some(&first), Some(&second), &primary, &secondary, display), "C\nZ");
        secondary.selector_active = true;
        assert_eq!(selector_aware_legend(spec, Some(&first), Some(&second), &primary, &secondary, display), "C\nG");
        primary.selector_active = false;
        assert_eq!(selector_aware_legend(spec, Some(&first), Some(&second), &primary, &secondary, display), "Z\nG");
        second.effective_note = None;
        assert_eq!(selector_aware_legend(spec, Some(&first), Some(&second), &primary, &secondary, display), "Z\n-");
        second.drum_label = Some("38".into());
        assert_eq!(selector_aware_legend(spec, Some(&first), Some(&second), &primary, &secondary, display), "Z\nEdit");
        assert_eq!(selector_aware_legend(KeySpec::fun("Card-", 0x21, 4), None, None,
            &primary, &secondary, display), "Card-\nMIDI+");
        assert_eq!(selector_aware_legend(KeySpec::fun("AltGr", 0xA5, 4), None, None,
            &primary, &secondary, display), "AltGr");
        assert_eq!(selector_aware_legend(KeySpec::fun("Esc", 0x1B, 4), None, None,
            &primary, &secondary, display), "Esc");
        let menu = KeySpec::fun("Menu", 0x5D, 4);
        assert_eq!(selector_aware_legend(menu, None, None, &primary, &secondary, display),
            "Menu");
        let mut shift = key(KeyPressState::Down);
        shift.key_code = 0xA1;
        secondary.fun_keys.push(shift);
        assert_eq!(selector_aware_legend(menu, None, None, &primary, &secondary, display),
            "Menu");
        assert_eq!(numpad_legend(0x6B, &primary, &secondary).as_deref(), Some("\nScl+"));
        assert_eq!(numpad_legend(0x6D, &primary, &secondary).as_deref(), Some("\nScl-"));
        secondary.mapping_banks_active = true;
        assert_eq!(numpad_legend(0x6B, &primary, &secondary).as_deref(), Some("\nMap >"));
        assert_eq!(numpad_legend(0x6D, &primary, &secondary).as_deref(), Some("\nMap <"));
        assert_eq!(numpad_legend(0x6A, &primary, &secondary).as_deref(), Some("\nPanic"));
        secondary.device_name = None;
        secondary.selector_active = false;
        primary.selector_active = true;
        assert_eq!(selector_aware_legend(KeySpec::fun("AltGr", 0xA5, 4), None, None,
            &primary, &secondary, display), "AltGr");
        assert_eq!(selector_aware_legend(KeySpec::fun("Drone", 0xA2, 5), None, None,
            &primary, &secondary, display), "Arp");
        assert_eq!(selector_aware_legend(KeySpec::fun("Esc", 0x1B, 4), None, None,
            &primary, &secondary, display), "Esc");
        assert_eq!(selector_aware_legend(menu, None, None, &primary, &secondary, display),
            "Menu");
        let mut shift = key(KeyPressState::Down);
        shift.key_code = 0xA0;
        primary.fun_keys.push(shift);
        assert_eq!(selector_aware_legend(menu, None, None, &primary, &secondary, display), "Menu");
        assert_eq!(selector_aware_legend(KeySpec::fun("Esc", 0x1B, 4), None, None,
            &primary, &secondary, display), "Esc");
        let notes = KeyboardDisplay { labels: computharp_core::view_model::KeyLabels::Notes, ..display };
        assert_eq!(selector_aware_legend(spec, Some(&first), None, &primary, &secondary, notes), "C");
        primary.selector_active = false;
        assert_eq!(selector_aware_legend(KeySpec::fun("AltGr", 0xA5, 4), None, None,
            &primary, &secondary, display), "AltGr");
        assert_eq!(selector_aware_legend(KeySpec::fun("Drone", 0xA2, 5), None, None,
            &primary, &secondary, display), "Drone");
        assert_eq!(selector_aware_legend(KeySpec::fun("Esc", 0x1B, 4), None, None,
            &primary, &secondary, display), "Esc");
        assert_eq!(selector_aware_legend(menu, None, None, &primary, &secondary, display), "Menu");
        assert_eq!(selector_aware_legend(spec, Some(&first), None, &primary, &secondary, display), "Z");
    }

    #[test]
    fn menu_shortcuts_label_clock_and_quantizer_on_localized_keys() {
        for legends in KeyboardLegends::ALL {
            assert_eq!(view_shortcut(legends.shortcut_key(0x43), legends), Some("Clock"));
            assert_eq!(view_shortcut(legends.shortcut_key(0x51), legends), Some("Quant"));
        }
    }

    #[test]
    fn menu_labels_midi_bank_and_mapping_on_localized_keys() {
        for legends in KeyboardLegends::ALL {
            assert_eq!(view_shortcut(legends.shortcut_key(0x53), legends), Some("MIDI\nBank"));
            assert_eq!(view_shortcut(legends.shortcut_key(0x4D), legends), Some("Mapping"));
        }
    }

    #[test]
    fn arpeggiator_layout_preserves_every_profile_key_in_five_aligned_rows() {
        for profile in KeyboardProfile::ALL {
            let physical = main_layout(profile);
            let editor = arpeggiator_layout(profile);
            let keys = |rows: &[Vec<KeySpec>]| {
                let mut keys: Vec<_> = rows.iter().flatten()
                    .filter(|key| key.code.is_some() || !key.label.is_empty())
                    .map(|key| (key.code, key.label, key.note)).collect();
                keys.sort_unstable();
                keys
            };
            let mut rows = Vec::new();
            for row in 0..5 {
                assert_eq!(editor.cells[row].len(), 10, "{profile:?} row {row}");
                for (column, key) in editor.cells[row].iter().enumerate() {
                    assert_eq!(key.code.and_then(computharp_core::arpeggiator::editor_cell), Some((4 - row, column)));
                    assert_eq!(key.width, 4);
                }
                rows.push([editor.leading[row].clone(), editor.cells[row].clone(), editor.trailing[row].clone()].concat());
            }
            rows.push(editor.bottom);
            assert_eq!(keys(&physical), keys(&rows), "{profile:?} lost or duplicated keys");
        }
    }

    #[test]
    fn mapping_automatic_labels_keep_source_and_target_separate() {
        let slot = MappingSlotView {
            key_code: 0x5A, name: String::new(),
            automatic_label: Some(["Touch Y".into(), "CC11".into()]),
            enabled: false, selected: true,
        };
        assert_eq!(mapping_label(Some(&slot), 60.0, 4), "Touch Y\nCC11");
        let custom = MappingSlotView {
            name: "My bow".into(), automatic_label: None, ..slot
        };
        assert_eq!(mapping_label(Some(&custom), 60.0, 4), "My bow");
    }

    #[test]
    fn mapping_keys_draw_status_palette_with_configured_intensity_even_in_neutral() {
        use iced::advanced::{layout::{Layout, Limits}, renderer, widget::Tree};
        for intensity in [0, 20, 100] {
            for enabled in [false, true] {
                let display = KeyboardDisplay {
                    color_scheme: KeyColorScheme::Neutral, color_saturation: intensity, ..Default::default()
                };
                let slot = MappingSlotView {
                    key_code: 0x5A, name: String::new(), automatic_label: Some(["Touch Y".into(), "CC11".into()]),
                    enabled, selected: true,
                };
                let element = render_mapping_key(Some(&slot), KeySpec::note("Z", 0x5A), 60.0, display, false, true);
                let widget = element.as_widget();
                let mut tree = Tree::new(widget);
                let mut renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(iced::Font::DEFAULT, 14.0.into()));
                let size = iced::Size::new(60.0, 60.0);
                let node = widget.layout(&mut tree, &renderer, &Limits::new(iced::Size::ZERO, size));
                widget.draw(&tree, &mut renderer, &iced::Theme::Dark, &renderer::Style::default(),
                    Layout::new(&node), iced::mouse::Cursor::Unavailable, &iced::Rectangle::with_size(size));
                let iced::Renderer::Secondary(renderer) = &mut renderer else { unreachable!() };
                let expected = iced::Background::Color(with_intensity(SCALE_COLORS[if enabled { 3 } else { 0 }], intensity));
                assert!(renderer.layers().iter().flat_map(|layer| &layer.quads)
                    .any(|(quad, background)| *background == expected && quad.border.color == MAPPING_SELECTED));
            }
        }
    }

    #[test]
    fn mapping_names_fit_two_lines_and_truncate_unicode_safely() {
        let mut slot = MappingSlotView {
            key_code: 0x7a, name: "短い名前".into(), automatic_label: None, enabled: true, selected: false,
        };
        assert_eq!(mapping_label(None, 60.0, 4), "");
        assert_eq!(mapping_label(Some(&slot), 60.0, 4), "短い名前");
        slot.enabled = false;
        slot.name = "éèêë αβγδε ζηθικ long\nname".into();
        for height in [24.0, 40.0, 60.0] {
            let label = mapping_label(Some(&slot), height, 4);
            assert!(!label.starts_with('-'));
            assert!(label.ends_with('…'));
            assert_eq!(label.lines().count(), 2);
            let max_chars = (((height - 8.0) / (0.65 * 8.0)) as usize).clamp(3, 10);
            assert!(label.lines().all(|line| line.chars().count() <= max_chars));
        }
    }

    #[test]
    fn mapping_editor_draws_all_keys_and_restores_every_profile_after_close() {
        use iced::advanced::{layout::{Layout, Limits}, renderer, widget::Tree};
        for profile in KeyboardProfile::ALL {
            let mut vm = ViewModel::empty();
            vm.keyboard_display.profile = profile;
            let render = |vm: &ViewModel| {
                let view = IcedAdapter::new().render(vm, &PfpControls::default(), &TouchpadControls::default(), 1500.0);
                let widget = view.as_widget();
                let mut tree = Tree::new(widget);
                let mut renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(iced::Font::DEFAULT, 14.0.into()));
                let size = iced::Size::new(1500.0, 725.0);
                let layout = widget.layout(&mut tree, &renderer, &Limits::new(iced::Size::ZERO, size));
                widget.draw(&tree, &mut renderer, &iced::Theme::Dark, &renderer::Style::default(),
                    Layout::new(&layout), iced::mouse::Cursor::Unavailable, &iced::Rectangle::with_size(size));
                let iced::Renderer::Secondary(renderer) = &mut renderer else { unreachable!() };
                renderer.layers().iter().flat_map(|layer| &layer.quads)
                    .map(|(quad, background)| (quad.bounds, quad.border, *background)).collect::<Vec<_>>()
            };
            let before = render(&vm);
            vm.mapping_editor = Some(MappingEditorView {
                page: 0,
                slots: vec![
                    MappingSlotView { key_code: 0x7a, name: "F11".into(), automatic_label: None, enabled: true, selected: true },
                    MappingSlotView { key_code: 0xbf, name: "Disabled".into(), automatic_label: None, enabled: false, selected: false },
                ],
            });
            let editing = render(&vm);
            let count = |color| editing.iter().filter(|(_, _, background)| *background == iced::Background::Color(color)).count();
            assert_eq!(count(with_intensity(SCALE_COLORS[3], vm.keyboard_display.color_saturation)), 1, "{profile:?}");
            assert_eq!(count(with_intensity(SCALE_COLORS[0], vm.keyboard_display.color_saturation)), 1, "{profile:?}");
            assert_eq!(count(MAPPING_EMPTY), 56, "{profile:?}");
            assert_eq!(editing.iter().filter(|(_, border, _)| border.color == MAPPING_SELECTED && border.width == 3.0).count(), 1);
            vm.mapping_editor = None;
            assert_eq!(render(&vm), before, "{profile:?} did not restore its keyboard");
        }
    }

    #[test]
    fn mapping_editor_keeps_physical_key_geometry() {
        use iced::advanced::{layout::Limits, widget::Tree};
        for profile in KeyboardProfile::ALL {
            let vm = ViewModel::empty();
            let editor = MappingEditorView { page: 0, slots: vec![] };
            let size = iced::Size::new(1000.0, 360.0);
            let renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(iced::Font::DEFAULT, 14.0.into()));
            let normal = render_rows(&main_layout(profile), &vm.primary_keyboard, &vm.secondary_keyboard,
                None, vm.keyboard_display, false, false, TerminalKeys::Playing, 60.0);
            let editing = render_mapping_rows(profile, &vm.primary_keyboard, &vm.secondary_keyboard,
                None, vm.keyboard_display, &editor, 60.0);
            let layouts: Vec<_> = [&normal, &editing].into_iter().map(|view| {
                let widget = view.as_widget();
                let mut tree = Tree::new(widget);
                let layout = widget.layout(&mut tree, &renderer, &Limits::new(iced::Size::ZERO, size));
                layout.children().iter().map(|row|
                    row.children().iter().map(|key| key.bounds()).collect::<Vec<_>>()
                ).collect::<Vec<_>>()
            }).collect();
            assert_eq!(layouts[0], layouts[1], "{profile:?}");
        }
    }

    #[test]
    fn arpeggiator_grid_has_ten_aligned_columns_and_its_own_accent_outline() {
        use iced::advanced::{layout::{Layout, Limits}, renderer, widget::Tree};
        for profile in KeyboardProfile::ALL {
            let vm = ViewModel::empty();
            let editor = computharp_core::view_model::ArpeggiatorEditorView::default();
            let key_h = 60.0;
            let view = render_arpeggiator_rows(profile, &vm.primary_keyboard, &vm.secondary_keyboard,
                None, vm.keyboard_display, &editor, key_h);
            let widget = view.as_widget();
            let mut tree = Tree::new(widget);
            let mut renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(iced::Font::DEFAULT, 14.0.into()));
            let size = iced::Size::new(1000.0, key_h * 6.0);
            let layout = widget.layout(&mut tree, &renderer, &Limits::new(iced::Size::ZERO, size));
            let top = &layout.children()[0];
            let grid = &top.children()[1];
            assert!(grid.bounds().x > 0.0 && grid.bounds().x + grid.bounds().width < layout.bounds().width);
            assert_eq!(grid.bounds().height, key_h * 5.0);
            let rows = grid.children()[0].children()[0].children()[0].children();
            assert_eq!(rows.len(), 5);
            let reference: Vec<_> = rows[0].children().iter().map(|key| key.bounds()).collect();
            for row in rows {
                assert_eq!(row.children().len(), 10);
                for (key, reference) in row.children().iter().zip(&reference) {
                    assert!((key.bounds().x - reference.x).abs() < 0.01);
                    assert!((key.bounds().width - reference.width).abs() < 0.01);
                    assert!(key.bounds().height > 0.0);
                }
            }
            widget.draw(&tree, &mut renderer, &iced::Theme::Dark, &renderer::Style::default(),
                Layout::new(&layout), iced::mouse::Cursor::Unavailable, &iced::Rectangle::with_size(size));
            let iced::Renderer::Secondary(renderer) = &mut renderer else { unreachable!() };
            let borders: Vec<_> = renderer.layers().iter().flat_map(|layer| &layer.quads)
                .filter(|(quad, _)| quad.border.color == terminal::ACCENT && quad.border.width == ARP_REGION_BORDER)
                .map(|(quad, _)| quad.bounds).collect();
            assert_eq!(borders.len(), 1);
            assert_eq!(borders[0].size(), grid.size());
            assert!(ARP_REGION_BORDER > 1.0);
        }
    }

    #[test]
    fn arpeggiator_position_labels_follow_subdivision_and_meter() {
        use computharp_core::clock_view::ClockMeter;
        let four_four = ClockMeter { numerator: 4, denominator: 4 };
        assert_eq!((0..10).filter(|step| arp_beat_boundary(*step, 16, four_four))
            .collect::<Vec<_>>(), [0, 4, 8]);
        assert_eq!([0, 4, 8, 12, 16, 19].map(|step| arp_position_label(step, 16, four_four)),
            ["1.1", "1.2", "1.3", "1.4", "2.1", "2.1"]);
        let six_eight = ClockMeter { numerator: 6, denominator: 8 };
        assert_eq!([0, 2, 10, 12].map(|step| arp_position_label(step, 16, six_eight)),
            ["1.1", "1.2", "1.6", "2.1"]);
        assert_eq!([0, 1, 2, 3].map(|step| arp_position_label(step, 4, six_eight)),
            ["1.1", "1.3", "1.5", "2.1"]);
    }

    #[test]
    fn arpeggiator_measure_lines_are_red_and_other_beats_are_white() {
        use computharp_core::clock_view::ClockMeter;
        let four_four = ClockMeter { numerator: 4, denominator: 4 };
        let red = with_intensity(SCALE_COLORS[0], 50);
        assert_eq!([0, 1, 4, 8, 12, 16, 20].map(|step|
            arp_line_color(step, 16, four_four, 50)),
            [Some(red), None, Some(WHITE), Some(WHITE), Some(WHITE), Some(red), Some(WHITE)]);
        let six_eight = ClockMeter { numerator: 6, denominator: 8 };
        assert_eq!([0, 2, 10, 12].map(|step| arp_line_color(step, 16, six_eight, 50)),
            [Some(red), Some(WHITE), Some(WHITE), Some(red)]);
    }

    #[test]
    fn arpeggiator_layout_uses_explicit_editor_state_and_reverts_after_close() {
        use computharp_core::view_model::ArpeggiatorEditorView;
        use iced::advanced::{layout::{Layout, Limits}, renderer, widget::Tree};
        let mut vm = ViewModel::empty();
        let profile = vm.keyboard_display.profile;
        for editor in [Some(ArpeggiatorEditorView::default()),
            Some(ArpeggiatorEditorView { player: 1, ..Default::default() }), None] {
            vm.arpeggiator_editor = editor.clone();
            let view = IcedAdapter::new().render(&vm, &PfpControls::default(), &TouchpadControls::default(), 1500.0);
            let widget = view.as_widget();
            let mut tree = Tree::new(widget);
            let mut renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(iced::Font::DEFAULT, 14.0.into()));
            let size = iced::Size::new(1500.0, 725.0);
            let layout = widget.layout(&mut tree, &renderer, &Limits::new(iced::Size::ZERO, size));
            widget.draw(&tree, &mut renderer, &iced::Theme::Dark, &renderer::Style::default(),
                Layout::new(&layout), iced::mouse::Cursor::Unavailable, &iced::Rectangle::with_size(size));
            let iced::Renderer::Secondary(renderer) = &mut renderer else { unreachable!() };
            let regions = renderer.layers().iter().flat_map(|layer| &layer.quads)
                .filter(|(quad, _)| quad.border.color == terminal::ACCENT && quad.border.width == ARP_REGION_BORDER)
                .count();
            assert_eq!(regions, usize::from(editor.is_some()));
            assert_eq!(vm.keyboard_display.profile, profile);
        }
    }

    #[test]
    fn menu_shows_instrument_and_arpeggiator_view_shortcuts() {
        let view = ViewModel::empty();
        let mut primary = view.primary_keyboard;
        let mut secondary = view.secondary_keyboard;
        primary.device_name = Some("first".into());
        secondary.device_name = Some("second".into());
        let display = KeyboardDisplay::default();
        let f11 = KeySpec::note("F11", 0x7A);
        let f12 = KeySpec::note("F12", 0x7B);
        let q = KeySpec::note("Q", 0x51);
        let i = KeySpec::note("I", 0x49);
        let m = KeySpec::note("M", 0x4D);
        let a = KeySpec::note("A", 0x41);
        assert_eq!(selector_aware_legend(f11, None, None, &primary, &secondary, display), "F11");
        let mut menu = key(KeyPressState::Down);
        menu.key_code = 0x5D;
        secondary.fun_keys.push(menu);
        assert_eq!(selector_aware_legend(f11, None, None, &primary, &secondary, display), "Arp 11");
        assert_eq!(selector_aware_legend(f12, None, None, &primary, &secondary, display), "Arp 12");
        assert_eq!(selector_aware_legend(q, None, None, &primary, &secondary, display), "Quant");
        assert_eq!(selector_aware_legend(KeySpec::note("C", 0x43), None, None,
            &primary, &secondary, display), "Clock");
        assert_eq!(selector_aware_legend(i, None, None, &primary, &secondary, display), "Instru\nment");
        assert_eq!(selector_aware_legend(m, None, None, &primary, &secondary, display), "Mapping");
        assert_eq!(selector_aware_legend(KeySpec::note("S", 0x53), None, None,
            &primary, &secondary, display), "MIDI\nBank");
        assert_eq!(selector_aware_legend(a, None, None, &primary, &secondary, display), "Arp\nEditor");
        for (code, label) in [(0x46, "Full\nscreen"), (0x57, "Frame"), (0x58, "Multi\ntouch"),
            (0x54, "Trans\nparency"), (0x42, "Back\nground"), (0x52, "Refresh\nkeys")] {
            assert_eq!(selector_aware_legend(KeySpec::note("?", code), None, None,
                &primary, &secondary, display), label);
        }
        assert_eq!(numpad_legend(0x6B, &primary, &secondary).as_deref(), Some("Scale >\nScale >"));
        assert_eq!(editor_key_legend(KeySpec::fun("-", 0x6D, 4), display.legends, true), "Scale <");
        secondary.fun_keys[0].state = KeyPressState::Up;
        assert_eq!(selector_aware_legend(f12, None, None, &primary, &secondary, display), "F12");
    }

    fn rendered_backgrounds(view: Element<'static, Message>) -> Vec<iced::Background> {
        use iced::advanced::{layout::{Layout, Limits}, renderer, widget::Tree};
        let widget = view.as_widget();
        let mut tree = Tree::new(widget);
        let mut renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(iced::Font::DEFAULT, 14.0.into()));
        let size = iced::Size::new(60.0, 60.0);
        let layout = widget.layout(&mut tree, &renderer, &Limits::new(iced::Size::ZERO, size));
        widget.draw(&tree, &mut renderer, &iced::Theme::Dark, &renderer::Style::default(),
            Layout::new(&layout), iced::mouse::Cursor::Unavailable, &iced::Rectangle::with_size(size));
        let iced::Renderer::Secondary(renderer) = &mut renderer else { unreachable!() };
        renderer.layers().iter().flat_map(|layer| &layer.quads)
            .map(|(_, background)| *background).collect()
    }

    #[test]
    fn terminal_dims_inactive_keys_but_preserves_navigation_and_prompt_input() {
        let vm = ViewModel::empty();
        let primary = &vm.primary_keyboard;
        let secondary = &vm.secondary_keyboard;
        let display = vm.keyboard_display;
        let note = KeySpec::note("Z", 0x5A);
        let inactive = iced::Background::Color(key_fill(TERMINAL_INACTIVE, TERMINAL_INACTIVE, display));
        let render = |key, mode| rendered_backgrounds(render_key(
            key, primary, secondary, None, display, false, false, mode, 60.0, 60.0));
        assert!(render(note, TerminalKeys::Menu).contains(&inactive));
        assert!(!render(note, TerminalKeys::Playing).contains(&inactive));
        assert!(!render(note, TerminalKeys::Text).contains(&inactive));
        assert!(render(note, TerminalKeys::Digits).contains(&inactive));
        for key in [KeySpec::fun("Esc", 0x1B, 4), KeySpec::fun("1", 0x61, 4),
            KeySpec::fun("Enter", NUMPAD_ENTER, 4), KeySpec::fun("Up", 0x26, 4)] {
            assert!(!render(key, TerminalKeys::Menu).contains(&inactive));
        }
        assert!(!render(KeySpec::fun("1", 0x61, 4), TerminalKeys::Digits).contains(&inactive));
        assert!(render(KeySpec::fun("+", 0x6B, 4), TerminalKeys::Digits).contains(&inactive));
    }

    #[test]
    fn transposed_tonic_keeps_the_same_rendered_key_color() {
        let mut vm = ViewModel::empty();
        vm.primary_keyboard.device_name = Some("keyboard".into());
        let mut tonic = key(KeyPressState::Up);
        let code = tonic.key_code;
        let display = KeyboardDisplay { color_saturation: 100, ..vm.keyboard_display };
        let render = |primary: &KeyboardView, scale: &ScaleView| rendered_backgrounds(render_key(
            KeySpec::note("Z", code), primary, &vm.secondary_keyboard,
            Some(scale), display, false, false, TerminalKeys::Playing, 60.0, 60.0));
        let mut scale = ScaleView { root: AbsNotes::C, code: ScaleCodes::Maj, name: "C maj".into() };
        vm.primary_keyboard.rows = vec![vec![tonic.clone()]];
        let before = render(&vm.primary_keyboard, &scale);
        assert!(before.contains(&iced::Background::Color(key_fill(SCALE_COLORS[0], SCALE_COLORS[0], display))));
        for (pitch, root) in [(61, AbsNotes::SC), (59, AbsNotes::B)] {
            tonic.effective_note = MidiNotes::from_pitch_value(pitch);
            scale.root = root;
            vm.primary_keyboard.rows = vec![vec![tonic.clone()]];
            assert_eq!(render(&vm.primary_keyboard, &scale), before);
        }
    }

    #[test]
    fn menu_shortcuts_preserve_key_colors_in_all_views() {
        use computharp_core::view_model::ArpeggiatorCell;
        let vm = ViewModel::empty();
        let mut primary = vm.primary_keyboard;
        primary.device_name = Some("keyboard".into());
        let mut menu = key(KeyPressState::Up);
        menu.key_code = 0x5D;
        primary.fun_keys.push(menu);
        let mut cell = key(KeyPressState::Up);
        cell.key_code = 0x49;
        cell.arp_cell = Some(ArpeggiatorCell { enabled: true, muted: false, current: false });
        primary.rows.push(vec![cell]);
        for editor in [false, true] {
            let render = |primary: &KeyboardView| rendered_backgrounds(render_key(
                KeySpec::note("I", 0x49), primary, &vm.secondary_keyboard,
                None, vm.keyboard_display, editor, editor, TerminalKeys::Playing, 60.0, 60.0));
            let before = render(&primary);
            if editor {
                assert!(before.contains(&iced::Background::Color(
                    key_fill(ARP_ACTIVE, ARP_ACTIVE, vm.keyboard_display))));
            }
            primary.fun_keys[0].state = KeyPressState::Down;
            assert_eq!(render(&primary), before);
            primary.fun_keys[0].state = KeyPressState::Up;
        }
        for enabled in [false, true] {
            let slot = MappingSlotView {
                key_code: 0x49, name: String::new(),
                automatic_label: Some(["Touch Y".into(), "CC11".into()]),
                enabled, selected: true,
            };
            let render = |menu| rendered_backgrounds(render_mapping_key(Some(&slot),
                KeySpec::note("I", 0x49), 60.0, vm.keyboard_display, menu, false));
            assert_eq!(render(true), render(false));
        }
        let render_empty = |menu| rendered_backgrounds(render_mapping_key(None,
            KeySpec::note("I", 0x49), 60.0, vm.keyboard_display, menu, false));
        assert_eq!(render_empty(true), render_empty(false));
    }

    #[test]
    fn editor_legends_use_physical_keys_even_with_musical_labels_selected() {
        let cases = [
            (KeySpec::note("Q", 0x51), KeyboardLegends::French, "A"),
            (KeySpec::note("ò", 0xC0), KeyboardLegends::French, "M"),
            (KeySpec::note("è", 0xBA), KeyboardLegends::Italian, "è"),
            (KeySpec::note("F11", 0x7A), KeyboardLegends::Italian, "F11"),
            (KeySpec::fun("G#", 0x67, 4), KeyboardLegends::Italian, "7"),
            (KeySpec::fun("O +", 0x26, 4), KeyboardLegends::Italian, "↑"),
        ];
        for (key, legends, expected) in cases {
            assert_eq!(editor_key_legend(key, legends, false), expected);
        }
        assert_eq!(editor_key_legend(KeySpec::note("Q", 0x51), KeyboardLegends::French, true), "Arp\nEditor");
        assert_eq!(editor_key_legend(KeySpec::note("ò", 0xC0), KeyboardLegends::French, true), "Mapping");
        assert_eq!(editor_key_legend(KeySpec::note("A", 0x41), KeyboardLegends::French, true), "Quant");
        assert_eq!(editor_key_legend(KeySpec::note("C", 0x43), KeyboardLegends::French, true), "Clock");
        assert_eq!(editor_key_legend(KeySpec::note("Z", 0x5A), KeyboardLegends::French, true), "Frame");
    }

    #[test]
    fn arpeggiator_keys_distinguish_steps_without_hiding_legends() {
        use computharp_core::view_model::ArpeggiatorCell;
        let cell = KeySpec::note("Z", 0x5A);
        let unused = KeySpec::note("-", 0xBD);
        let f11 = KeySpec::note("F11", 0x7A);
        let enabled = ArpeggiatorCell { enabled: true, muted: false, current: true };
        let disabled = ArpeggiatorCell { enabled: false, muted: false, current: false };
        let muted = ArpeggiatorCell { enabled: false, muted: true, current: false };
        assert_eq!(arpeggiator_note_appearance(cell, true, Some(enabled)), Some(ARP_ACTIVE));
        assert_eq!(arpeggiator_note_appearance(cell, true, Some(muted)), Some(ARP_MUTED));
        assert_eq!(idle_key_text_color(ARP_ACTIVE), BLACK);
        assert_eq!(arpeggiator_note_appearance(cell, true, Some(disabled)), Some(BLACK));
        assert_eq!(arpeggiator_note_appearance(unused, true, None), Some(BLACK));
        assert_eq!(arpeggiator_note_appearance(f11, true, None), Some(BLACK));
        assert_eq!(arpeggiator_note_appearance(cell, false, None), None);
        let linear = |value: f32| ((value + 0.055) / 1.055).powf(2.4);
        assert!((linear(ARP_CURRENT.r) + 0.05) / (linear(ARP_MUTED.r) + 0.05) >= 3.0);
    }

    #[test]
    fn context_preview_keeps_the_selection_visible_and_limits_long_lists() {
        assert_eq!(preview_window(3, 1, 7), 0..3);
        assert_eq!(preview_window(24, 0, 7), 0..7);
        assert_eq!(preview_window(24, 23, 7), 17..24);
        assert_eq!(preview_window(131, 80, 7), 77..84);
        assert_eq!(preview_window(131, usize::MAX, 7), 124..131);
    }

    #[test]
    fn mapping_conflicts_are_prominent_red_lines() {
        let mut console = computharp_core::console::ConsoleView::default();
        console.warnings.push("Gate: 1: First / 12: Last. First available card wins.".into());
        let lines: Vec<_> = conflict_lines(&console).collect();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].0.contains("First / 12: Last"));
        assert_eq!(lines[0].1, CONFLICT_RED);
        assert!(lines[0].1.r > lines[0].1.g && lines[0].1.r > lines[0].1.b);
        assert!(preview_window(12, 11, 5).contains(&11));
    }

    #[test]
    fn legends_use_the_interface_text_size_and_shrink_only_to_fit() {
        assert_eq!(label_px(60.0, 4, 1), UI_TEXT_PX);
        assert_eq!(label_px(60.0, 4, 5), UI_TEXT_PX, "Typical legends keep the common size");
        assert_eq!(label_px(60.0, 25, 6), UI_TEXT_PX);
        for (units, chars) in [(4, 3), (4, 5), (5, 5), (4, 4)] {
            let size = label_px(60.0, units, chars);
            assert!(size * 0.6 * chars as f32 <= 60.0 * f32::from(units) / 4.0, "{units} units, {chars} chars");
        }

        assert!(label_px(40.0, 4, 5) < label_px(40.0, 4, 2));
        assert_eq!(label_px(24.0, 4, 20), 8.0, "Never smaller than the minimum");
    }

    #[test]
    fn numpad_legends_show_both_bindings_in_order_including_blank_lines() {
        use computharp_core::numpad::NumpadBinding;
        let mut vm = ViewModel::empty();
        vm.primary_keyboard.numpad.keys[10] = NumpadBinding::Cc {
            controller: 127, on: 127, off: 0, toggle: false,
        };
        vm.secondary_keyboard.numpad.keys[10] = NumpadBinding::Note {
            note: 127, velocity: 127, toggle: false,
        };
        let legend = |code, vm: &ViewModel| numpad_legend(code, &vm.primary_keyboard, &vm.secondary_keyboard);
        assert_eq!(legend(0x6e, &vm).as_deref(), Some("CC127\nN127"));
        vm.primary_keyboard.numpad_appearance[10].name = "Record".into();
        vm.secondary_keyboard.numpad_appearance[10].name = "Stop".into();
        assert_eq!(legend(0x6e, &vm).as_deref(), Some("Record\nStop"));
        vm.primary_keyboard.numpad_appearance[10].name.clear();
        vm.secondary_keyboard.numpad_appearance[10].name.clear();
        assert_eq!(legend(0x6f, &vm), None);
        vm.primary_keyboard.numpad.keys[10] = NumpadBinding::Disabled;
        assert_eq!(legend(0x6e, &vm).as_deref(), Some("\nN127"));
        assert_eq!(legend(0x6a, &vm), None);
    }

    #[test]
    fn numpad_custom_colors_follow_each_keyboard_and_pressed_state() {
        let mut vm = ViewModel::empty();
        assert_eq!(numpad_half_colors(0, &vm.primary_keyboard, &vm.secondary_keyboard, [false, false]), None);
        vm.primary_keyboard.numpad_appearance[0].color = Some([255, 0, 0]);
        vm.secondary_keyboard.numpad_appearance[0].color = Some([0, 0, 255]);
        assert_eq!(numpad_half_colors(0, &vm.primary_keyboard, &vm.secondary_keyboard, [false, false]),
            Some([Color::from_rgb8(255, 0, 0), Color::from_rgb8(0, 0, 255)]));
        assert_eq!(numpad_half_colors(0, &vm.primary_keyboard, &vm.secondary_keyboard, [true, false]),
            Some([WHITE, Color::from_rgb8(0, 0, 255)]));
        assert_eq!(numpad_half_colors(0, &vm.primary_keyboard, &vm.secondary_keyboard, [false, true]),
            Some([Color::from_rgb8(255, 0, 0), SECONDARY]));
        vm.secondary_keyboard.numpad_appearance[0].color = None;
        let base = numpad_half_colors(0, &vm.primary_keyboard, &vm.secondary_keyboard, [false, false]).unwrap();
        let down = numpad_half_colors(0, &vm.primary_keyboard, &vm.secondary_keyboard, [true, true]).unwrap();
        let display = KeyboardDisplay { key_transparency: 75, colored_key_transparency: 20, ..Default::default() };
        assert_eq!(key_fill(base[0], down[0], display).a, 0.8);
        assert_eq!(key_fill(base[1], down[1], display).a, 0.25);
    }

    #[test]
    fn new_fixed_key_legends_and_colors_are_per_player() {
        let mut vm = ViewModel::empty();
        for (code, index) in [(0x90, 17), (NUMPAD_ENTER, 18)] {
            assert_eq!(numpad_legend(code, &vm.primary_keyboard, &vm.secondary_keyboard), None);
            vm.primary_keyboard.numpad_appearance[index].name = "One".into();
            vm.secondary_keyboard.numpad_appearance[index].name = "Two".into();
            vm.primary_keyboard.numpad_appearance[index].color = Some([255, 0, 0]);
            vm.secondary_keyboard.numpad_appearance[index].color = Some([0, 0, 255]);
            assert_eq!(numpad_legend(code, &vm.primary_keyboard, &vm.secondary_keyboard).as_deref(), Some("One\nTwo"));
            assert_eq!(numpad_half_colors(index, &vm.primary_keyboard, &vm.secondary_keyboard, [false, true]),
                Some([Color::from_rgb8(255, 0, 0), SECONDARY]));
        }
    }

    #[test]
    fn assignment_keys_remain_lit_only_for_their_assigned_keyboard() {
        let mut vm = ViewModel::empty();
        assert_eq!(assignment_color(Some(0x2D), &vm.primary_keyboard, &vm.secondary_keyboard), None);
        assert_eq!(assignment_color(Some(0x2E), &vm.primary_keyboard, &vm.secondary_keyboard), None);
        vm.primary_keyboard.device_name = Some("first".into());
        let first = assignment_color(Some(0x2D), &vm.primary_keyboard, &vm.secondary_keyboard);
        assert_eq!(first, Some(WHITE));
        assert_eq!(assignment_color(Some(0x2E), &vm.primary_keyboard, &vm.secondary_keyboard), None);
        vm.secondary_keyboard.device_name = Some("second".into());
        let second = assignment_color(Some(0x2E), &vm.primary_keyboard, &vm.secondary_keyboard);
        assert_eq!(second, Some(WHITE));
        assert_eq!(assignment_color(Some(0x5A), &vm.primary_keyboard, &vm.secondary_keyboard), None);
    }

    #[test]
    fn colors_only_notes_in_the_selected_scale() {
        let scale = ScaleView { root: AbsNotes::C, code: ScaleCodes::Maj, name: "C maj".into() };
        let display = KeyboardDisplay::default();
        assert_ne!(note_color(MidiNotes::from_pitch_value(60), Some(&scale), display), BLACK);
        assert_eq!(note_color(MidiNotes::from_pitch_value(61), Some(&scale), display), BLACK);
        assert_eq!(note_color(MidiNotes::from_pitch_value(60), None, display), BLACK);
        assert_eq!(note_color(MidiNotes::from_pitch_value(60), Some(&scale),
            KeyboardDisplay { color_saturation: 0, ..display }), BLACK);
        assert_eq!(note_color(MidiNotes::from_pitch_value(60), Some(&scale),
            KeyboardDisplay { color_saturation: 100, ..display }), SCALE_COLORS[0]);
        assert_eq!(note_color(MidiNotes::from_pitch_value(60), Some(&scale), display).r, 0.7);
        assert_eq!(idle_key_text_color(note_color(MidiNotes::from_pitch_value(60), Some(&scale), display)), WHITE);
        assert_eq!(idle_key_text_color(BLACK), WHITE);
    }

    #[test]
    fn neutral_scheme_marks_scale_notes_dark_gray_and_other_notes_black() {
        let scale = ScaleView { root: AbsNotes::C, code: ScaleCodes::Maj, name: "C maj".into() };
        let display = KeyboardDisplay {
            color_scheme: KeyColorScheme::Neutral, color_saturation: 100, ..Default::default()
        };
        let gray = Color::from_rgb(0.4, 0.4, 0.4);
        assert_eq!(note_color(MidiNotes::from_pitch_value(60), Some(&scale), display), gray);
        assert_eq!(note_color(MidiNotes::from_pitch_value(64), Some(&scale), display), gray);
        assert_eq!(note_color(MidiNotes::from_pitch_value(61), Some(&scale), display), BLACK);
        assert_eq!(note_color(MidiNotes::from_pitch_value(60), None, display), BLACK);
    }

    #[test]
    fn key_labels_keep_white_text_on_dark_colors_and_switch_at_the_contrast_crossover() {
        for color in SCALE_COLORS {
            assert_eq!(idle_key_text_color(with_intensity(color, 20)), WHITE);
            assert_eq!(idle_key_text_color(with_intensity(color, 100)), BLACK);
        }
        assert_eq!(idle_key_text_color(Color::from_rgb(0.45, 0.45, 0.45)), WHITE);
        assert_eq!(idle_key_text_color(Color::from_rgb(0.47, 0.47, 0.47)), BLACK);
        assert_eq!(idle_key_text_color(Color::from_rgb(0.2, 0.2, 0.2)), WHITE);
    }

    #[test]
    fn drone_keys_have_a_white_border_on_either_keyboard_without_changing_assignment_highlights() {
        let mut first = key(KeyPressState::Up);
        let mut second = key(KeyPressState::Up);
        assert_eq!(key_border(Some(&first), Some(&second), None).width, 1.0);
        for primary in [true, false] {
            first.is_drone = primary;
            second.is_drone = !primary;
            let border = key_border(Some(&first), Some(&second), None);
            assert_eq!((border.color, border.width), (WHITE, 2.0));
        }
        let border = key_border(Some(&first), Some(&second), Some(SECONDARY));
        assert_eq!((border.color, border.width), (SECONDARY, 2.0));
    }

    #[test]
    fn key_color_intensity_runs_from_black_to_the_original_muted_palette() {
        for color in SCALE_COLORS {
            assert_eq!(with_intensity(color, 0), BLACK);
            assert_eq!(with_intensity(color, 100), color);
            let dim = with_intensity(color, 5);
            assert!(dim.r.max(dim.g).max(dim.b) <= 0.05);
            let halfway = with_intensity(color, 50);
            assert_eq!((halfway.r, halfway.g, halfway.b), (color.r * 0.5, color.g * 0.5, color.b * 0.5));
            assert!(color.r.min(color.g).min(color.b) > 0.0);
            assert!(color.r.max(color.g).max(color.b) <= 1.0);
        }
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
        let rows = main_layout(KeyboardProfile::FullSizeIso);
        for profile in KeyboardProfile::ALL {
            for (index, row) in main_layout(profile).iter().enumerate() {
                let width = if profile == KeyboardProfile::LaptopIntegratedIso {
                    if index == 0 { 64 } else { 60 }
                } else { 74 };
                assert_eq!(row.iter().map(|key| key.width).sum::<u16>(), width, "{profile:?}");
            }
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

        for profile in KeyboardProfile::ALL {
            for row in &numpad_layout(profile) {
                assert_eq!(row.iter().map(|key| key.width).sum::<u16>(), 12, "{profile:?}");
            }
        }
        let pad = numpad_layout(KeyboardProfile::FullSizeIso);
        assert_eq!(position(&pad[5], 0x60), (0, 8));
        let laptop_pad = numpad_layout(KeyboardProfile::LaptopNumpadNav);
        assert_eq!(laptop_pad[0].iter().map(|key| key.label).collect::<Vec<_>>(),
            ["Home", "End", "Card-", "Card+"]);
        let ansi = main_layout(KeyboardProfile::FullSizeAnsi);
        assert_eq!(ansi[4][0].width, 9);
        assert!(!ansi.iter().flatten().any(|key| key.code == Some(0xE2)));
        let jis = main_layout(KeyboardProfile::FullSizeJis);
        assert!(jis[5].iter().any(|key| key.label == "NoConv"));
        assert!(main_layout(KeyboardProfile::LaptopNumpadNav)[1][16].code.is_none());
        assert_eq!(main_layout(KeyboardProfile::Compact75)[0].iter()
            .filter(|key| (0x70..=0x7B).contains(&key.code.unwrap_or_default())).count(), 12);
        assert!(!KeyboardProfile::Tkl.has_numpad());
        assert!(!KeyboardProfile::Compact75.has_numpad());
        assert!(KeyboardProfile::LaptopNumpadNav.has_numpad());
    }

    #[test]
    fn integrated_laptop_matches_the_contiguous_function_row_and_embedded_arrows() {
        let profile = KeyboardProfile::LaptopIntegratedIso;
        let rows = main_layout(profile);
        let codes = |row: &[KeySpec]| row.iter().filter_map(|key| key.code).collect::<Vec<_>>();
        let mut top = vec![0x1B];
        top.extend(0x70..=0x7B);
        top.extend([0x2C, 0x2D, 0x2E]);
        assert_eq!(codes(&rows[0]), top);
        assert!(rows[0].iter().all(|key| key.width == 4));
        let position = |row: &[KeySpec], code| row.iter()
            .take_while(|key| key.code != Some(code)).map(|key| key.width).sum::<u16>();
        assert_eq!(position(&rows[1], 0x08), 52);
        assert_eq!(position(&rows[2], 0x51), 6);
        assert_eq!(position(&rows[3], 0x41), 7);
        assert_eq!((position(&rows[2], 0x0D), position(&rows[3], 0x0D)), (54, 55));
        assert_eq!(position(&rows[4], 0x26), 56);
        assert_eq!(position(&rows[5], 0x28), 56);
        assert_eq!(position(&rows[5], 0x25), 52);
        assert_eq!(rows[4][12].width, 7, "Right Shift makes room for the embedded Up arrow");
        assert!(rows[0].iter().map(|key| key.width).sum::<u16>()
            > rows[1].iter().map(|key| key.width).sum::<u16>(), "The function row is compressed into the main width");
        assert_eq!(rows[4].last().unwrap().code, Some(0x26));
        assert_eq!(codes(&rows[5]), [0xA2, 0x5B, 0xA4, 0x20, 0xA5, 0x5D, 0xA3, 0x25, 0x28]);
        assert!(rows[5].iter().any(|key| key.label == "Fn" && key.code.is_none()));
        let pad = numpad_layout(profile);
        assert_eq!(codes(&pad[0]), [0x24, 0x23, 0x21]);
        assert_eq!(codes(&pad[5]), [0x27, 0x60, 0x6E]);
        assert_eq!(pad[5][1].width, 4);
        assert!(!rows[1..].iter().flatten().any(|key|
            matches!(key.code, Some(0x2D | 0x2E | 0x24 | 0x23 | 0x21 | 0x22))));
    }

    #[test]
    fn key_legends_follow_the_selected_keyboard_language() {
        let spec = KeySpec::note("Q", 0x51);
        let key = |spec, legends| key_legend(spec, None, None, false, false, KeyboardDisplay::default(), legends);
        assert_eq!(key(spec, KeyboardLegends::Italian), "Q");
        assert_eq!(key(spec, KeyboardLegends::German), "Q");
        assert_eq!(key(spec, KeyboardLegends::French), "A");
        assert_eq!(key(KeySpec::note("Y", 0x59), KeyboardLegends::German), "Z");
        assert_eq!(key(KeySpec::note("Z", 0x5A), KeyboardLegends::German), "Y");
        assert_eq!(key(KeySpec::note("'", 0xDB), KeyboardLegends::Italian), "'");
        assert_eq!(key(KeySpec::note("'", 0xDB), KeyboardLegends::German), "ß");
        assert_eq!(key(KeySpec::note("0", 0x31), KeyboardLegends::French), "&");
    }
}
