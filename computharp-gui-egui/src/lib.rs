//! egui GUI adapter for Computharp.
//! Renders the Instrument ViewModel: key grid, layout switcher, scale selector, pressure meter.

use computharp_core::view_model::{BowModeView, ViewModel};
use computharp_core::keyboard::KeyPressState;
use computharp_core::color::RgbaColor;
use computharp_core::layout::LayoutType;
use eframe::egui;

/// GUI adapter that renders the instrument ViewModel using egui.
pub struct EguiAdapter;

impl Default for EguiAdapter {
    fn default() -> Self {
        Self
    }
}

impl EguiAdapter {
    pub fn new() -> Self {
        Self
    }

    /// Render one egui frame. Returns true if the UI changed (needs repaint).
    pub fn render(&mut self, ui: &mut egui::Ui, view_model: &ViewModel) -> bool {
        let mut changed = false;

        egui::Grid::new("instrument_grid")
            .num_columns(2)
            .spacing([20.0, 10.0])
            .show(ui, |ui| {
                // Layout selector (interactive)
                ui.label("Layout:");
                ui.horizontal(|ui| {
                    let strings_selected = view_model.layout_type == LayoutType::Strings;
                    let accordion_selected = view_model.layout_type == LayoutType::Accordion;
                    if ui.selectable_label(strings_selected, "Strings").clicked() {
                        changed = true;
                    }
                    if ui.selectable_label(accordion_selected, "Accordion").clicked() {
                        changed = true;
                    }
                });
                ui.end_row();

                // Scale
                ui.label("Scale:");
                match &view_model.scale {
                    Some(s) => { ui.label(&s.name); }
                    None => { ui.label("chromatic"); }
                }
                ui.end_row();

                // Bow mode
                ui.label("Bow mode:");
                ui.label(match view_model.bow_mode {
                    BowModeView::Off => "Off",
                    BowModeView::Mouse => "Mouse",
                    BowModeView::Phone => "Phone",
                });
                ui.end_row();

                // Pressure (read-only label)
                ui.label("Pressure:");
                ui.label(format!("{}", view_model.pressure));
                ui.end_row();

                // Master pitch
                ui.label("Master pitch:");
                ui.label(view_model.master_pitch.to_string());
                ui.end_row();

                // HRule / VRule
                ui.label("HRule:");
                ui.label(view_model.h_rule.to_string());
                ui.end_row();
                ui.label("VRule:");
                ui.label(view_model.v_rule.to_string());
                ui.end_row();
            });

        ui.separator();

        // Keyboards
        ui.heading("Primary Keyboard");
        changed |= self.render_keyboard(ui, &view_model.primary_keyboard);

        ui.separator();

        ui.heading("Secondary Keyboard");
        changed |= self.render_keyboard(ui, &view_model.secondary_keyboard);

        changed
    }

    fn render_keyboard(&mut self, ui: &mut egui::Ui, keyboard: &computharp_core::view_model::KeyboardView) -> bool {
        let mut changed = false;

        egui::Grid::new(format!("keyboard_grid_{:?}", keyboard.id))
            .num_columns(12)
            .spacing([2.0, 2.0])
            .show(ui, |ui| {
                for row in keyboard.rows.iter() {
                    for key in row {
                        let color = rgba_to_egui(key.background);
                        let is_down = key.state == KeyPressState::Down;
                        let mut button = egui::Button::new(&key.text)
                            .fill(color)
                            .min_size(egui::vec2(30.0, 30.0));
                        if is_down {
                            button = button.fill(color.linear_multiply(1.5));
                        }
                        let response = ui.add(button);
                        if response.changed() {
                            changed = true;
                        }
                        if is_down {
                            response.highlight();
                        }
                    }
                    ui.end_row();
                }
            });

        // Fun keys row
        if !keyboard.fun_keys.is_empty() {
            ui.label("Function keys:");
            egui::Grid::new(format!("fun_grid_{:?}", keyboard.id))
                .num_columns(8)
                .spacing([2.0, 2.0])
                .show(ui, |ui| {
                    for (i, key) in keyboard.fun_keys.iter().enumerate() {
                        let color = rgba_to_egui(key.background);
                        let is_down = key.state == KeyPressState::Down;
                        let mut button = egui::Button::new(&key.text)
                            .fill(color)
                            .min_size(egui::vec2(30.0, 30.0));
                        if is_down {
                            button = button.fill(color.linear_multiply(1.5));
                        }
                        let response = ui.add(button);
                        if response.changed() {
                            changed = true;
                        }
                        if is_down {
                            response.highlight();
                        }
                        if (i + 1) % 8 == 0 {
                            ui.end_row();
                        }
                    }
                });
        }

        ui.label(format!("Octave: {}  Transp: {}", keyboard.octave, keyboard.transp));
        changed
    }
}

/// Convert RgbaColor to egui::Color32.
fn rgba_to_egui(color: RgbaColor) -> egui::Color32 {
    egui::Color32::from_rgba_premultiplied(color.r, color.g, color.b, color.a)
}
