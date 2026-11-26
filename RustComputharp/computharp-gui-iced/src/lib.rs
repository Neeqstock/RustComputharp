//! iced presentation of the original Computharp keyboard and indicators.

use computharp_core::input::NUMPAD_ENTER;
use computharp_core::keyboard::KeyPressState;
use computharp_core::layout::LayoutType;
use computharp_core::music::{MidiNotes, ScaleCodes};
use computharp_core::view_model::{BowModeView, KeyboardView, KeyView, ScaleView, ViewModel};
use iced::widget::{button, column, container, image, progress_bar, row, scrollable, stack, text, Space};
use iced::{Alignment, Color, ContentFit, Element, Length};

const WHITE: Color = Color::WHITE;
const BLACK: Color = Color::BLACK;
const SECONDARY: Color = Color::from_rgb(0.624, 0.624, 0.624);
const KEY_HEIGHT: f32 = 40.0;

pub struct IcedAdapter {
    dark_wood: image::Handle,
    light_wood: image::Handle,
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

    pub fn render(&self, vm: &ViewModel) -> Element<'static, Message> {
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
        let indicators = column![
            row![
                container(progress_bar(0.0..=127.0, vm.pressure as f32)
                    .height(15)
                    .style(|_| progress_bar::Style {
                        background: BLACK.into(),
                        bar: WHITE.into(),
                        border: iced::Border {
                            color: WHITE,
                            width: 1.0,
                            radius: 0.0.into(),
                        },
                    })).width(Length::FillPortion(3)),
                info("Bow", match vm.bow_mode {
                    BowModeView::Off => "Off", BowModeView::Mouse => "Mouse",
                    BowModeView::Phone => "Phone",
                }.to_owned(), 3),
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
        ]
        .spacing(8);
        let content = column![frame, indicators].spacing(12).padding(8).width(940);
        let background = image(self.dark_wood.clone())
            .width(Length::Fill)
            .height(Length::Fill)
            .content_fit(ContentFit::Fill);
        let content = scrollable(content).direction(scrollable::Direction::Both {
            vertical: scrollable::Scrollbar::default(),
            horizontal: scrollable::Scrollbar::default(),
        });
        stack![background, content].width(Length::Fill).height(Length::Fill).into()
    }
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
    LayoutSelected(LayoutType),
}

#[cfg(test)]
mod tests {
    use super::*;
    use computharp_core::color::RgbaColor;
    use computharp_core::keyboard::KKeyType;
    use computharp_core::music::AbsNotes;

    fn key(state: KeyPressState) -> KeyView {
        KeyView {
            text: "Z".into(), key_code: 0x5A, state, midi_note: MidiNotes::from_pitch_value(60),
            key_type: KKeyType::Note, background: RgbaColor::BLACK, is_active_key: false,
        }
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
