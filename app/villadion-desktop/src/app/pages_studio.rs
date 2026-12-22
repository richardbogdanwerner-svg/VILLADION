//! Custom Macro Studio subsection pages.

use eframe::egui::{self, RichText};

use crate::app::VilladionApp;
use crate::theme::Palette;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StudioPage {
    Library,
    Editor,
    ActionLibrary,
    Variables,
    Statistics,
    ExecutionHistory,
    Templates,
    Validation,
}

pub fn studio_pages(app: &mut VilladionApp, ui: &mut egui::Ui) {
    let colors = app.colors;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for page in crate::app::StudioPage::ALL {
            let selected = app.studio_page == page;
            let label = page.label();
            let button = egui::Button::new(RichText::new(label).size(12.0))
                .fill(if selected {
                    colors.accent_soft
                } else {
                    egui::Color32::TRANSPARENT
                })
                .stroke(if selected {
                    egui::Stroke::new(1.0_f32, colors.accent)
                } else {
                    egui::Stroke::NONE
                })
                .min_size(egui::vec2(120.0, 28.0))
                .corner_radius(4);
            if ui.add(button).clicked() {
                app.studio_page = page;
            }
        }
    });
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(6.0);
    match app.studio_page {
        StudioPage::Library => studio_library_page(app, ui, &colors),
        StudioPage::Editor => studio_editor_page(app, ui, &colors),
        StudioPage::ActionLibrary => studio_action_library_page(app, ui, &colors),
        StudioPage::Variables => studio_variables_page(app, ui, &colors),
        StudioPage::Statistics => studio_statistics_page(app, ui, &colors),
        StudioPage::ExecutionHistory => studio_execution_history_page(app, ui, &colors),
        StudioPage::Templates => studio_templates_page(app, ui, &colors),
        StudioPage::Validation => studio_validation_page(app, ui, &colors),
    }
}

fn studio_library_page(_app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    egui::Frame::default()
        .fill(colors.panel)
        .stroke(egui::Stroke::new(1.0_f32, colors.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Macro Library")
                    .strong()
                    .size(14.0)
                    .color(colors.accent),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Custom macro studio coming soon.")
                    .size(12.0)
                    .color(colors.muted),
            );
        });
}

fn studio_editor_page(_app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    egui::Frame::default()
        .fill(colors.panel)
        .stroke(egui::Stroke::new(1.0_f32, colors.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Visual Editor")
                    .strong()
                    .size(14.0)
                    .color(colors.accent),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Visual macro editor coming soon.")
                    .size(12.0)
                    .color(colors.muted),
            );
        });
}

fn studio_action_library_page(_app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    egui::Frame::default()
        .fill(colors.panel)
        .stroke(egui::Stroke::new(1.0_f32, colors.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Action Library")
                    .strong()
                    .size(14.0)
                    .color(colors.accent),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Action library coming soon.")
                    .size(12.0)
                    .color(colors.muted),
            );
        });
}

fn studio_variables_page(_app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    egui::Frame::default()
        .fill(colors.panel)
        .stroke(egui::Stroke::new(1.0_f32, colors.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Variables")
                    .strong()
                    .size(14.0)
                    .color(colors.accent),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Variables panel coming soon.")
                    .size(12.0)
                    .color(colors.muted),
            );
        });
}

fn studio_statistics_page(_app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    egui::Frame::default()
        .fill(colors.panel)
        .stroke(egui::Stroke::new(1.0_f32, colors.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Statistics")
                    .strong()
                    .size(14.0)
                    .color(colors.accent),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Statistics analysis coming soon.")
                    .size(12.0)
                    .color(colors.muted),
            );
        });
}

fn studio_execution_history_page(_app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    egui::Frame::default()
        .fill(colors.panel)
        .stroke(egui::Stroke::new(1.0_f32, colors.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Execution History")
                    .strong()
                    .size(14.0)
                    .color(colors.accent),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Execution history coming soon.")
                    .size(12.0)
                    .color(colors.muted),
            );
        });
}

fn studio_templates_page(_app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    egui::Frame::default()
        .fill(colors.panel)
        .stroke(egui::Stroke::new(1.0_f32, colors.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Templates")
                    .strong()
                    .size(14.0)
                    .color(colors.accent),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Templates coming soon.")
                    .size(12.0)
                    .color(colors.muted),
            );
        });
}

fn studio_validation_page(_app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    egui::Frame::default()
        .fill(colors.panel)
        .stroke(egui::Stroke::new(1.0_f32, colors.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Validation")
                    .strong()
                    .size(14.0)
                    .color(colors.accent),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Validation coming soon.")
                    .size(12.0)
                    .color(colors.muted),
            );
        });
}
