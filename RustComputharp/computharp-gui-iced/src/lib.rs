//! iced GUI adapter for Computharp.
//! Oldschool aesthetic: dark wood background, light wood keyboard area,
//! black keys with white text, Verdana font, Magneto title.

use computharp_core::view_model::{BowModeView, ViewModel};
use computharp_core::keyboard::KeyPressState;
use computharp_core::color::RgbaColor;
use computharp_core::layout::LayoutType;
use iced::widget::{button, column, container, row, text, Space};
use iced::{Alignment, Color, Element, Length};

/// iced GUI adapter that renders the instrument ViewModel.
pub struct IcedAdapter;

impl Default for IcedAdapter {
    fn default() -> Self {
        Self
    }
}

impl IcedAdapter {
    pub fn new() -> Self {
        Self
    }

    /// Render one frame. Clones all ViewModel data into owned values so
    /// the returned Element is 'static.
    pub fn render(&self, view_model: &ViewModel) -> Element<'static, Message> {
        let primary_keyboard = view_model.primary_keyboard.clone();
        let secondary_keyboard = view_model.secondary_keyboard.clone();
        let layout_type = view_model.layout_type;
        let scale_name = view_model.scale.as_ref().map(|s| s.name.clone()).unwrap_or_default();
        let bow_mode = view_model.bow_mode;
        let pressure = view_model.pressure;
        let master_pitch = view_model.master_pitch;
        let h_rule = view_model.h_rule;
        let v_rule = view_model.v_rule;

        let content = column![
            // Title bar
            container(
                row![
                    Space::with_width(Length::Fill),
                    text("Computharp").size(24),
                    Space::with_width(Length::Fill),
                ]
                .align_y(Alignment::Center)
            )
            .width(Length::Fill)
            .padding(10)
            .style(|_theme: &iced::Theme| container::Style {
                background: Some(iced::Background::Color(Color::from_rgb(0.1, 0.1, 0.1))),
                ..Default::default()
            }),

            Space::with_height(Length::Fixed(10.0)),

            // Controls row
            container(
                row![
                    self.render_controls(
                        layout_type,
                        scale_name,
                        bow_mode,
                        pressure,
                        master_pitch,
                        h_rule,
                        v_rule,
                    ),
                    Space::with_width(Length::Fill),
                    self.render_keyboard_panel(primary_keyboard, secondary_keyboard),
                ]
                .spacing(20)
            )
            .padding(10)
            .style(|_theme: &iced::Theme| container::Style {
                background: Some(iced::Background::Color(Color::from_rgb(0.05, 0.03, 0.0))),
                ..Default::default()
            }),

            Space::with_height(Length::Fill),
        ]
        .spacing(10)
        .padding(20)
        .align_x(Alignment::Center);

        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
    }

    fn render_controls(
        &self,
        layout_type: LayoutType,
        scale_name: String,
        bow_mode: BowModeView,
        pressure: u8,
        master_pitch: i32,
        h_rule: i32,
        v_rule: i32,
    ) -> Element<'static, Message> {
        let content = column![
            text("Layout").size(12),
            row![
                button(if layout_type == LayoutType::Strings { "Strings" } else { "Strings" })
                    .on_press(Message::LayoutToggled)
                    .style(|_theme: &iced::Theme, _status| button::Style {
                        background: Some(iced::Background::Color(Color::from_rgb(0.3, 0.2, 0.1))),
                        ..Default::default()
                    }),
                button(if layout_type == LayoutType::Accordion { "Accordion" } else { "Accordion" })
                    .on_press(Message::LayoutToggled)
                    .style(|_theme: &iced::Theme, _status| button::Style {
                        background: Some(iced::Background::Color(Color::from_rgb(0.2, 0.2, 0.2))),
                        ..Default::default()
                    }),
            ]
            .spacing(5),

            text("Scale").size(12),
            text(scale_name).size(14),

            text("Bow mode").size(12),
            text(match bow_mode {
                BowModeView::Off => "Off",
                BowModeView::Mouse => "Mouse",
                BowModeView::Phone => "Phone",
            })
            .size(14),

            text("Pressure").size(12),
            text(pressure.to_string())
                .size(14),

            text("Master pitch").size(12),
            text(master_pitch.to_string())
                .size(14),

            text("HRule").size(12),
            text(h_rule.to_string())
                .size(14),

            text("VRule").size(12),
            text(v_rule.to_string())
                .size(14),
        ]
        .spacing(8)
        .padding(15);

        container(content)
            .style(|_theme: &iced::Theme| container::Style {
                background: Some(iced::Background::Color(Color::from_rgb(0.15, 0.1, 0.08))),
                ..Default::default()
            })
            .into()
    }

    fn render_keyboard_panel(
        &self,
        primary: computharp_core::view_model::KeyboardView,
        secondary: computharp_core::view_model::KeyboardView,
    ) -> Element<'static, Message> {
        let content = column![
            self.render_keyboard("Primary Keyboard".to_string(), primary),
            Space::with_height(Length::Fixed(20.0)),
            self.render_keyboard("Secondary Keyboard".to_string(), secondary),
        ]
        .spacing(10)
        .padding(15);

        container(content)
            .style(|_theme: &iced::Theme| container::Style {
                background: Some(iced::Background::Color(Color::from_rgb(0.8, 0.7, 0.5))),
                ..Default::default()
            })
            .into()
    }

    fn render_keyboard(
        &self,
        title: String,
        keyboard: computharp_core::view_model::KeyboardView,
    ) -> Element<'static, Message> {
        let mut rows = column![
            text(title).size(14),
            text(format!("Octave: {}  Transp: {}", keyboard.octave, keyboard.transp))
                .size(12),
        ]
        .spacing(5);

        for row_keys in keyboard.rows.iter().rev() {
            let key_elements: Vec<Element<'static, Message>> = row_keys.iter().map(|key| {
                let color = rgba_to_iced(key.background);
                let is_down = key.state == KeyPressState::Down;
                let bg = if is_down {
                    Color {
                        r: (color.r * 1.3).min(1.0),
                        g: (color.g * 1.3).min(1.0),
                        b: (color.b * 1.3).min(1.0),
                        a: color.a,
                    }
                } else {
                    color
                };
                button(text(key.text.clone()).size(11))
                    .width(Length::Fixed(35.0))
                    .height(Length::Fixed(40.0))
                    .style(move |_theme: &iced::Theme, _status| button::Style {
                        background: Some(iced::Background::Color(bg)),
                        ..Default::default()
                    })
                    .into()
            }).collect();

            rows = rows.push(
                row(key_elements)
                    .spacing(2)
            );
        }

        if !keyboard.fun_keys.is_empty() {
            rows = rows.push(
                text("Function keys").size(12),
            );
            let fun_elements: Vec<Element<'static, Message>> = keyboard.fun_keys.iter().map(|key| {
                let color = rgba_to_iced(key.background);
                let is_down = key.state == KeyPressState::Down;
                let bg = if is_down {
                    Color {
                        r: (color.r * 1.3).min(1.0),
                        g: (color.g * 1.3).min(1.0),
                        b: (color.b * 1.3).min(1.0),
                        a: color.a,
                    }
                } else {
                    color
                };
                button(text(key.text.clone()).size(10))
                    .width(Length::Fixed(30.0))
                    .height(Length::Fixed(30.0))
                    .style(move |_theme: &iced::Theme, _status| button::Style {
                        background: Some(iced::Background::Color(bg)),
                        ..Default::default()
                    })
                    .into()
            }).collect();

            rows = rows.push(
                row(fun_elements)
                    .spacing(2)
                    .padding(5)
            );
        }

        rows = rows.push(
            text(format!("Octave: {}  Transp: {}", keyboard.octave, keyboard.transp))
                .size(12),
        );

        container(rows)
            .width(Length::Fill)
            .padding(10)
            .into()
    }
}

/// Convert RgbaColor to iced Color.
fn rgba_to_iced(color: RgbaColor) -> iced::Color {
    iced::Color {
        r: color.r as f32 / 255.0,
        g: color.g as f32 / 255.0,
        b: color.b as f32 / 255.0,
        a: color.a as f32 / 255.0,
    }
}

impl IcedAdapter {
    /// Subscription for the GUI (no-op for now).
    pub fn subscription() -> iced::Subscription<Message> {
        iced::Subscription::none()
    }
}

/// Messages from the GUI.
#[derive(Debug, Clone)]
pub enum Message {
    LayoutToggled,
}
