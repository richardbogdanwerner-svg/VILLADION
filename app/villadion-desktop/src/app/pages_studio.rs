//! Custom Macro Studio subsection pages.

use std::sync::{Arc, Mutex};

use custom_macro as custom_macro_crate;
use eframe::egui::{self, RichText};

use crate::app::{CustomRunState, VilladionApp};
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

fn card(colors: Palette, ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::default()
        .fill(colors.panel)
        .stroke(egui::Stroke::new(1.0_f32, colors.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new(title)
                    .strong()
                    .size(14.0)
                    .color(colors.accent),
            );
            ui.add_space(4.0);
            add(ui);
        });
}

fn studio_library_page(app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    card(*colors, ui, "Macro Library", |ui| {
        ui.horizontal(|ui| {
            if ui.button("Reload").clicked() {
                app.reload_custom_macros();
            }
            if ui.button("New blank").clicked() {
                let m = custom_macro_crate::CustomMacro {
                    schema: custom_macro_crate::definition::CUSTOM_MACRO_SCHEMA.to_string(),
                    metadata: custom_macro_crate::definition::MacroMetadata::new(
                        custom_macro_crate::definition::new_action_id(),
                        "New Custom Macro".into(),
                        String::new(),
                        "1.0.0".into(),
                    ),
                    execution_config: Default::default(),
                    statistics_config: Default::default(),
                    error_config: Default::default(),
                    category: None,
                    actions: Vec::new(),
                };
                let _ = app.save_custom_macro(&m);
                app.selected_custom_macro = Some(m.metadata.id);
            }
        });
        ui.add_space(6.0);
        ui.label(format!("{} macro(s) stored", app.custom_macros.len()));
        egui::ScrollArea::vertical()
            .max_height(220.0)
            .show(ui, |ui| {
                for m in app.custom_macros.clone() {
                    let selected =
                        app.selected_custom_macro.as_deref() == Some(m.metadata.id.as_str());
                    if ui
                        .selectable_label(
                            selected,
                            format!("{} - {}", m.metadata.name, m.metadata.id),
                        )
                        .clicked()
                    {
                        app.selected_custom_macro = Some(m.metadata.id.clone());
                    }
                }
            });
        if let Some(id) = app.selected_custom_macro.clone() {
            if let Some(m) = app
                .custom_macros
                .iter()
                .find(|m| m.metadata.id == id)
                .cloned()
            {
                ui.add_space(6.0);
                ui.label(RichText::new(m.metadata.name.clone()).strong());
                ui.label(m.metadata.description.clone());
                ui.label(format!("{} action(s)", m.actions.len()));
                ui.horizontal(|ui| {
                    if ui.button("Run").clicked() {
                        if let Some(history) = app.custom_history.clone() {
                            let state = Arc::new(Mutex::new(CustomRunState {
                                status: "running".into(),
                                report: None,
                            }));
                            app.custom_run = Some(state.clone());
                            custom_macro_crate::spawn_run(m, history, move |report| {
                                let mut guard = state.lock().unwrap();
                                guard.status = report.status.clone();
                                guard.report = Some(report);
                            });
                        }
                    }
                    if ui.button("Delete").clicked() {
                        let _ = app.delete_custom_macro(&id);
                    }
                });
            }
        }
        if let Some(run) = &app.custom_run {
            if let Ok(guard) = run.lock() {
                ui.add_space(6.0);
                ui.label(format!("Run status: {}", guard.status));
                if let Some(report) = &guard.report {
                    ui.label(format!(
                        "Actions: {} | Errors: {} | Duration: {:.2}s",
                        report.actions_executed, report.errors, report.duration_seconds
                    ));
                }
            }
        }
    });
}

fn studio_editor_page(app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    card(*colors, ui, "Visual Editor", |ui| {
        let Some(id) = app.selected_custom_macro.clone() else {
            ui.label("Select a macro in the library first.");
            return;
        };
        let Some(idx) = app.custom_macros.iter().position(|m| m.metadata.id == id) else {
            ui.label("Selected macro not found.");
            return;
        };
        let mut macro_model = app.custom_macros[idx].clone();
        ui.label(RichText::new(macro_model.metadata.name.clone()).strong());
        ui.horizontal(|ui| {
            ui.label("Name:");
            ui.text_edit_singleline(&mut macro_model.metadata.name);
        });
        ui.horizontal(|ui| {
            if ui.button("Add wait action").clicked() {
                macro_model
                    .actions
                    .push(custom_macro_crate::definition::ActionNode::new(
                        custom_macro_crate::ActionKind::Wait,
                        serde_json::json!({"min_seconds": 1.0, "max_seconds": 2.0}),
                    ));
            }
            if ui.button("Add log action").clicked() {
                macro_model
                    .actions
                    .push(custom_macro_crate::definition::ActionNode::new(
                        custom_macro_crate::ActionKind::LogMessage,
                        serde_json::json!({"message": "step"}),
                    ));
            }
            if ui.button("Save").clicked() {
                macro_model.metadata.updated_at =
                    custom_macro_crate::definition::MacroMetadata::now_iso();
                let _ = app.save_custom_macro(&macro_model);
            }
        });
        ui.add_space(4.0);
        for (i, action) in macro_model.actions.iter().enumerate() {
            ui.label(format!("{}. {:?} {}", i + 1, action.kind, action.id));
        }
        // keep edited copy in list
        app.custom_macros[idx] = macro_model;
    });
}

fn studio_action_library_page(_app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    card(*colors, ui, "Action Library", |ui| {
        let groups = [
            (
                "Basic",
                vec!["Wait", "SetVariable", "LogMessage", "CreateCheckpoint"],
            ),
            ("Vision", vec!["DetectColor", "WaitForColor"]),
            ("Conditional", vec!["If", "CompareVariables"]),
            ("Loop", vec!["RepeatN", "WhileCondition"]),
            (
                "Statistics",
                vec!["InsertStatisticsSnapshot", "RecordStatistic"],
            ),
            (
                "Execution",
                vec!["StartSession", "EndSession", "ExportExecutionReport"],
            ),
        ];
        for (group, items) in groups {
            ui.label(RichText::new(group).strong().color(colors.accent));
            ui.horizontal_wrapped(|ui| {
                for item in items {
                    ui.label(item);
                }
            });
            ui.add_space(4.0);
        }
    });
}

fn studio_variables_page(_app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    card(*colors, ui, "Variables", |ui| {
        ui.label("Supported value types:");
        for t in [
            "Boolean",
            "Integer",
            "Float",
            "String",
            "Duration",
            "DetectionResult",
            "StatisticsSnapshot",
        ] {
            ui.label(format!("- {}", t));
        }
        ui.add_space(4.0);
        ui.label("Scopes: Global, MacroSession, LocalAction.");
    });
}

fn studio_statistics_page(app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    card(*colors, ui, "Statistics", |ui| {
        let summary = app.status.stats_summary.clone();
        ui.label(format!("Total runs: {}", summary.total_runs));
        ui.label(format!("Completed: {}", summary.completed));
        ui.label(format!("Stopped: {}", summary.stopped));
        ui.label(format!("Failed: {}", summary.failed));
        ui.label(format!("Total actions: {}", summary.total_actions));
        ui.label(format!(
            "Average duration: {:.1}s",
            summary.average_duration_seconds
        ));
        if let Some(m) = app.status.metrics.clone() {
            ui.add_space(4.0);
            ui.label(format!(
                "Detection success rate: {:.1}%",
                m.detection_success_rate * 100.0
            ));
            ui.label(format!(
                "Frame acquisition: {:.1} fps",
                m.frame_acquisition_fps
            ));
        }
    });
}

fn studio_execution_history_page(app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    card(*colors, ui, "Execution History", |ui| {
        let Some(history) = app.custom_history.clone() else {
            ui.label("History unavailable.");
            return;
        };
        let records = history.records();
        ui.label(format!("{} recorded custom run(s)", records.len()));
        if ui.button("Clear history").clicked() {
            history.clear();
        }
        egui::ScrollArea::vertical()
            .max_height(300.0)
            .show(ui, |ui| {
                for r in records.iter().rev() {
                    ui.label(format!(
                        "#{} {} - {} ({:.2}s, {} actions)",
                        r.id, r.macro_name, r.status, r.duration_seconds, r.actions_executed
                    ));
                }
            });
    });
}

fn studio_templates_page(app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    card(*colors, ui, "Templates", |ui| {
        let templates = [
            ("Basic", custom_macro_crate::templates::template_basic()),
            (
                "Statistics Collection",
                custom_macro_crate::templates::template_statistics_collection(),
            ),
            (
                "Vision Monitoring",
                custom_macro_crate::templates::template_vision_monitoring(),
            ),
            (
                "Color Detection Workflow",
                custom_macro_crate::templates::template_color_detection_workflow(),
            ),
            (
                "Execution Reliability Test",
                custom_macro_crate::templates::template_execution_reliability_test(),
            ),
            (
                "Performance Benchmark",
                custom_macro_crate::templates::template_performance_benchmark(),
            ),
            (
                "Conditional Workflow",
                custom_macro_crate::templates::template_conditional_workflow(),
            ),
            (
                "Custom Loop Workflow",
                custom_macro_crate::templates::template_custom_loop_workflow(),
            ),
        ];
        for (name, template) in templates {
            ui.horizontal(|ui| {
                ui.label(name);
                if ui.button("Use").clicked() {
                    let mut m = template;
                    m.metadata.id = custom_macro_crate::definition::new_action_id();
                    m.metadata.name = format!("{} (copy)", name);
                    let _ = app.save_custom_macro(&m);
                    app.selected_custom_macro = Some(m.metadata.id);
                    app.studio_page = StudioPage::Library;
                }
            });
        }
    });
}

fn studio_validation_page(app: &mut VilladionApp, ui: &mut egui::Ui, colors: &Palette) {
    card(*colors, ui, "Validation", |ui| {
        let Some(id) = app.selected_custom_macro.clone() else {
            ui.label("Select a macro in the library first.");
            return;
        };
        let Some(m) = app
            .custom_macros
            .iter()
            .find(|m| m.metadata.id == id)
            .cloned()
        else {
            ui.label("Selected macro not found.");
            return;
        };
        let errors = custom_macro_crate::validation::validate(&m);
        if errors.is_empty() {
            ui.label(RichText::new("No validation issues.").color(colors.success));
        } else {
            for e in errors {
                let msg = match e {
                    custom_macro_crate::ValidationError::Critical(s) => format!("CRITICAL: {}", s),
                    custom_macro_crate::ValidationError::Warning(s) => format!("WARNING: {}", s),
                };
                ui.label(msg);
            }
        }
    });
}
