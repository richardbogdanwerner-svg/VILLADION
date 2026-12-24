//! Macro Studio 2.0: visual workflow editor, canvas, inspector, validation
//! and execution preview backed by the native Rust macro engine.

use std::path::Path;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Stroke, StrokeKind};
use macro_engine::{CompiledPlan, EngineSnapshot, MacroState, RunStatus};
use macro_studio::editor::EditorState;
use macro_studio::model::{Node, NodeKind, NodeType, Port, Position};
use macro_studio::validation::Severity;
use macro_studio::Workflow;

use crate::app::VilladionApp;
use crate::theme::Palette;

const CANVAS_HEIGHT: f32 = 560.0;
const LEFT_WIDTH: f32 = 232.0;
const RIGHT_WIDTH: f32 = 312.0;
const GAP: f32 = 12.0;

/// Active canvas drag gesture.
pub struct StudioDrag {
    pub mode: StudioDragMode,
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioDragMode {
    Nodes,
    Pan,
}

#[derive(Debug, Clone)]
enum CanvasHit {
    Port(String, Port),
    Node(String),
    Background,
}

pub fn studio_page(app: &mut VilladionApp, ui: &mut egui::Ui) {
    let colors = app.colors;
    project_toolbar(app, ui, colors);
    if !app.studio_status.is_empty() {
        let color = if app.studio_status.contains("failed")
            || app.studio_status.contains("Could not")
            || app.studio_status.contains("not ")
        {
            colors.warning
        } else {
            colors.muted
        };
        ui.label(
            RichText::new(app.studio_status.clone())
                .size(11.0)
                .color(color),
        );
    }
    ui.add_space(8.0);

    let total = ui.available_width();
    let canvas_width = (total - LEFT_WIDTH - RIGHT_WIDTH - 2.0 * GAP).max(360.0);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(LEFT_WIDTH);
            left_sidebar(app, ui, colors);
        });
        ui.add_space(GAP);
        ui.vertical(|ui| {
            ui.set_width(canvas_width);
            canvas_area(app, ui, colors);
        });
        ui.add_space(GAP);
        ui.vertical(|ui| {
            ui.set_width(RIGHT_WIDTH);
            right_sidebar(app, ui, colors);
        });
    });
}

// ---------------------------------------------------------------- toolbar

fn project_toolbar(app: &mut VilladionApp, ui: &mut egui::Ui, colors: Palette) {
    panel(colors, ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Project").strong().color(colors.muted));
            let mut name = app.studio_editor.workflow().name.clone();
            if ui
                .add(egui::TextEdit::singleline(&mut name).desired_width(170.0))
                .changed()
            {
                if let Err(err) = app.studio_editor.rename_workflow(&name) {
                    app.studio_status = err;
                } else {
                    app.studio_compiled_len = None;
                }
            }
            if app.studio_editor.is_dirty() {
                ui.label(RichText::new("• unsaved").color(colors.warning));
            }
            if ui
                .button("New")
                .on_hover_text("Start a new workflow")
                .clicked()
            {
                app.studio_editor
                    .set_workflow(Workflow::new("New Workflow"));
                app.studio_compiled_len = None;
                app.studio_drag = None;
                app.studio_link = None;
                app.studio_confirm_delete = false;
                app.studio_status = "New workflow created".into();
            }
            if ui
                .button("Save")
                .on_hover_text("Save the workflow atomically")
                .clicked()
            {
                save_current(app);
            }
            let exists = app
                .studio_workflows
                .iter()
                .any(|w| w.id == app.studio_editor.workflow().id);
            if ui
                .add_enabled(exists, egui::Button::new("Delete"))
                .on_hover_text("Delete the saved project (enable confirmation below)")
                .clicked()
            {
                delete_current(app);
            }
            ui.checkbox(&mut app.studio_confirm_delete, "Confirm delete");

            ui.separator();
            if ui
                .add_enabled(app.studio_editor.can_undo(), egui::Button::new("Undo"))
                .clicked()
            {
                app.studio_editor.undo();
                app.studio_compiled_len = None;
                app.studio_status = "Undo".into();
            }
            if ui
                .add_enabled(app.studio_editor.can_redo(), egui::Button::new("Redo"))
                .clicked()
            {
                app.studio_editor.redo();
                app.studio_compiled_len = None;
                app.studio_status = "Redo".into();
            }

            ui.separator();
            if ui.button("Validate").clicked() {
                let issues = app.studio_editor.validate();
                let errors = issues.iter().filter(|i| i.is_error()).count();
                let warnings = issues.len() - errors;
                app.studio_status = format!("Validation: {errors} error(s), {warnings} warning(s)");
            }
            if ui.button("Compile").clicked() {
                let _ = compile_current(app);
            }
            ui.horizontal(|ui| {
                ui.checkbox(&mut app.studio_overall_timeout_enabled, "Overall timeout");
                if app.studio_overall_timeout_enabled {
                    ui.add(
                        egui::DragValue::new(&mut app.studio_overall_timeout_seconds)
                            .speed(1.0)
                            .range(0.1..=3600.0)
                            .suffix(" s"),
                    );
                }
            });
            let run = egui::Button::new(RichText::new("Run preview").strong().color(colors.text))
                .fill(colors.accent_soft);
            if ui.add(run).clicked() {
                if let Some(plan) = compile_current(app) {
                    let timeout = if app.studio_overall_timeout_enabled {
                        Some(std::time::Duration::from_secs_f64(
                            app.studio_overall_timeout_seconds,
                        ))
                    } else {
                        None
                    };
                    match app.controller.core().start_plan_with_timeout(plan, timeout) {
                        Ok(()) => app.studio_status = "Preview started".into(),
                        Err(err) => app.studio_status = format!("Could not start preview: {err}"),
                    }
                }
            }
            let state = app.status.engine.state;
            if ui
                .add_enabled(state == MacroState::Running, egui::Button::new("Pause"))
                .clicked()
                && !app.controller.core().pause()
            {
                app.studio_status = "Pause is not available now".into();
            }
            if ui
                .add_enabled(state == MacroState::Paused, egui::Button::new("Resume"))
                .clicked()
                && !app.controller.core().resume()
            {
                app.studio_status = "Resume is not available now".into();
            }
            if ui
                .add_enabled(state.is_active(), egui::Button::new("Stop"))
                .clicked()
                && app.controller.core().stop()
            {
                app.studio_status = "Stop requested".into();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Import").color(colors.muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.studio_import_path)
                    .desired_width(190.0)
                    .hint_text("path to workflow JSON"),
            );
            if ui.button("Import").clicked() {
                import_workflow(app);
            }
            ui.separator();
            ui.label(RichText::new("Export").color(colors.muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.studio_export_path)
                    .desired_width(190.0)
                    .hint_text("export file path"),
            );
            if ui.button("Export").clicked() {
                export_workflow(app);
            }
        });
    });
}

fn save_current(app: &mut VilladionApp) {
    let result = match app.studio_store.as_ref() {
        Some(store) => store.save(app.studio_editor.workflow()),
        None => Err("Workflow folder is not available".to_string()),
    };
    match result {
        Ok(path) => {
            app.studio_editor.mark_saved();
            app.reload_workflows();
            app.studio_status = format!("Saved {}", path.display());
        }
        Err(err) => app.studio_status = format!("Could not save: {err}"),
    }
}

fn delete_current(app: &mut VilladionApp) {
    if !app.studio_confirm_delete {
        app.studio_status = "Enable 'Confirm delete' first".into();
        return;
    }
    let id = app.studio_editor.workflow().id.clone();
    let result = match app.studio_store.as_ref() {
        Some(store) => store.delete(&id),
        None => Err("Workflow folder is not available".to_string()),
    };
    match result {
        Ok(true) => {
            app.studio_editor
                .set_workflow(Workflow::new("New Workflow"));
            app.studio_compiled_len = None;
            app.studio_confirm_delete = false;
            app.reload_workflows();
            app.studio_status = "Project deleted".into();
        }
        Ok(false) => app.studio_status = "This project is not saved yet".into(),
        Err(err) => app.studio_status = format!("Could not delete: {err}"),
    }
}

fn import_workflow(app: &mut VilladionApp) {
    let path = app.studio_import_path.trim().to_string();
    if path.is_empty() {
        app.studio_status = "Enter a workflow JSON path to import".into();
        return;
    }
    let result = match app.studio_store.as_mut() {
        Some(store) => store.import_file(Path::new(&path)),
        None => Err("Workflow folder is not available".to_string()),
    };
    match result {
        Ok(workflow) => {
            app.studio_editor.set_workflow(workflow);
            app.studio_compiled_len = None;
            app.studio_drag = None;
            app.studio_link = None;
            app.reload_workflows();
            app.studio_status = format!("Imported {path}");
        }
        Err(err) => app.studio_status = format!("Import failed: {err}"),
    }
}

fn export_workflow(app: &mut VilladionApp) {
    let path = app.studio_export_path.trim().to_string();
    if path.is_empty() {
        app.studio_status = "Enter an export file path".into();
        return;
    }
    let result = match app.studio_store.as_ref() {
        Some(store) => store.export_file(app.studio_editor.workflow(), Path::new(&path)),
        None => Err("Workflow folder is not available".to_string()),
    };
    match result {
        Ok(()) => app.studio_status = format!("Exported {path}"),
        Err(err) => app.studio_status = format!("Export failed: {err}"),
    }
}

fn compile_current(app: &mut VilladionApp) -> Option<CompiledPlan> {
    match macro_compiler::compile(app.studio_editor.workflow()) {
        Ok(plan) => {
            app.studio_compiled_len = Some(plan.instructions.len());
            app.studio_status = format!(
                "Compiled {} instruction(s), {} repeat slot(s)",
                plan.instructions.len(),
                plan.repeat_slots
            );
            Some(plan)
        }
        Err(err) => {
            app.studio_compiled_len = None;
            app.studio_status = format!("Compile failed: {err}");
            None
        }
    }
}

// -------------------------------------------------------------- sidebars

fn left_sidebar(app: &mut VilladionApp, ui: &mut egui::Ui, colors: Palette) {
    panel(colors, ui, |ui| {
        ui.label(
            RichText::new("PROJECTS")
                .strong()
                .size(12.0)
                .color(colors.accent),
        );
        let workflows = app.studio_workflows.clone();
        if workflows.is_empty() {
            ui.label(
                RichText::new("No saved workflows yet")
                    .size(11.0)
                    .color(colors.muted),
            );
        } else {
            egui::ScrollArea::vertical()
                .max_height(170.0)
                .id_salt("studio_projects")
                .show(ui, |ui| {
                    for workflow in &workflows {
                        let current = workflow.id == app.studio_editor.workflow().id;
                        let mut label = workflow.name.clone();
                        if current && app.studio_editor.is_dirty() {
                            label.push_str(" •");
                        }
                        if ui.selectable_label(current, label).clicked() && !current {
                            let loaded = match app.studio_store.as_ref() {
                                Some(store) => store.load(&workflow.id),
                                None => Err("Workflow folder is not available".to_string()),
                            };
                            match loaded {
                                Ok(opened) => {
                                    app.studio_editor.set_workflow(opened);
                                    app.studio_compiled_len = None;
                                    app.studio_drag = None;
                                    app.studio_link = None;
                                    app.studio_status = format!("Opened '{}'", workflow.name);
                                }
                                Err(err) => app.studio_status = format!("Could not open: {err}"),
                            }
                        }
                    }
                });
        }
        for warning in &app.studio_warnings {
            ui.label(RichText::new(warning).size(10.0).color(colors.warning));
        }
    });
    ui.add_space(8.0);
    panel(colors, ui, |ui| {
        ui.label(
            RichText::new("SEARCH")
                .strong()
                .size(12.0)
                .color(colors.accent),
        );
        let mut query = app.studio_editor.search_query().to_string();
        if ui
            .add(
                egui::TextEdit::singleline(&mut query)
                    .hint_text("name, kind, parameter")
                    .desired_width(LEFT_WIDTH - 24.0),
            )
            .changed()
        {
            app.studio_editor.set_search_query(&query);
        }
        let results = app.studio_editor.search_results();
        if results.is_empty() && !query.trim().is_empty() {
            ui.label(
                RichText::new("No matching nodes")
                    .size(11.0)
                    .color(colors.muted),
            );
        }
        for id in results.into_iter().take(12) {
            let label = app
                .studio_editor
                .workflow()
                .node(&id)
                .map(|node| node.display_label())
                .unwrap_or_else(|| id.clone());
            if ui.selectable_label(false, label).clicked() {
                app.studio_editor.select_only(&id);
            }
        }
    });
    ui.add_space(8.0);
    panel(colors, ui, |ui| {
        ui.label(
            RichText::new("NODE PALETTE")
                .strong()
                .size(12.0)
                .color(colors.accent),
        );
        let has_start = app.studio_editor.workflow().start_node().is_some();
        for node_type in NodeType::ALL {
            let enabled = !(node_type == NodeType::Start && has_start);
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(RichText::new(node_type.title()).color(colors.text))
                        .min_size(egui::vec2(LEFT_WIDTH - 28.0, 24.0)),
                )
                .on_hover_text(node_type.default_kind().summary())
                .clicked()
            {
                let zoom = app.studio_editor.zoom().max(0.05);
                let pan = app.studio_editor.pan();
                let index = app.studio_editor.workflow().nodes.len() as f32;
                let jitter_x = (index % 5.0) * 26.0;
                let jitter_y = ((index as u32 / 5) % 6) as f32 * 22.0;
                let world = Position::new(
                    (80.0 - pan.x) / zoom + jitter_x,
                    (80.0 - pan.y) / zoom + jitter_y,
                );
                match app.studio_editor.add_node(node_type.default_kind(), world) {
                    Ok(id) => {
                        app.studio_editor.select_only(&id);
                        app.studio_compiled_len = None;
                        app.studio_status = format!("Added {}", node_type.title());
                    }
                    Err(err) => app.studio_status = err,
                }
            }
        }
    });
    ui.add_space(8.0);
    panel(colors, ui, |ui| {
        ui.label(
            RichText::new("GROUPS")
                .strong()
                .size(12.0)
                .color(colors.accent),
        );
        let groups = app.studio_editor.groups().to_vec();
        if groups.is_empty() {
            ui.label(
                RichText::new("Select 2+ nodes to group them")
                    .size(11.0)
                    .color(colors.muted),
            );
        }
        for group in groups {
            ui.horizontal(|ui| {
                ui.label(format!("{} ({})", group.name, group.node_ids.len()));
                if ui.small_button("Select").clicked() {
                    app.studio_editor.clear_selection();
                    for id in &group.node_ids {
                        app.studio_editor.toggle_select(id);
                    }
                    app.studio_editor.select_group(Some(group.id.clone()));
                }
                if ui.small_button("Ungroup").clicked() && app.studio_editor.ungroup(&group.id) {
                    app.studio_compiled_len = None;
                    app.studio_status = format!("Ungrouped '{}'", group.name);
                }
            });
        }
        if app.studio_editor.selected_nodes().len() >= 2 {
            ui.separator();
            ui.label(
                RichText::new("Group selection")
                    .size(11.0)
                    .color(colors.muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.studio_group_name)
                    .desired_width(LEFT_WIDTH - 24.0),
            );
            if ui.button("Create group").clicked() {
                let name = app.studio_group_name.clone();
                match app.studio_editor.group_selected(&name) {
                    Ok(_) => {
                        app.studio_compiled_len = None;
                        app.studio_status = format!("Grouped as '{name}'");
                    }
                    Err(err) => app.studio_status = err,
                }
            }
        }
    });
}

fn right_sidebar(app: &mut VilladionApp, ui: &mut egui::Ui, colors: Palette) {
    panel(colors, ui, |ui| {
        ui.label(
            RichText::new("WORKFLOW")
                .strong()
                .size(12.0)
                .color(colors.accent),
        );
        let mut description = app.studio_editor.workflow().description.clone();
        if ui
            .add(
                egui::TextEdit::multiline(&mut description)
                    .desired_rows(2)
                    .desired_width(RIGHT_WIDTH - 24.0)
                    .hint_text("description"),
            )
            .changed()
        {
            if let Err(err) = app.studio_editor.set_description(&description) {
                app.studio_status = err;
            }
        }
        ui.horizontal(|ui| {
            ui.label("Repeat whole workflow:");
            let mut repeat = app.studio_editor.workflow().repeat_count;
            if ui
                .add(egui::DragValue::new(&mut repeat).range(0..=100_000))
                .on_hover_text("0 = unlimited cycles")
                .changed()
            {
                if let Err(err) = app.studio_editor.set_repeat_count(repeat) {
                    app.studio_status = err;
                }
            }
        });
        if let Some(len) = app.studio_compiled_len {
            ui.label(
                RichText::new(format!("Compiled plan: {len} instruction(s)"))
                    .size(11.0)
                    .color(colors.success),
            );
        }
    });
    ui.add_space(8.0);
    panel(colors, ui, |ui| {
        ui.label(
            RichText::new("INSPECTOR")
                .strong()
                .size(12.0)
                .color(colors.accent),
        );
        let selected = app.studio_editor.selected_nodes();
        if selected.len() == 1 {
            if let Some(original) = app.studio_editor.workflow().node(&selected[0]).cloned() {
                let mut node = original.clone();
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Node name").size(11.0).color(colors.muted));
                });
                changed |= ui.text_edit_singleline(&mut node.name).changed();
                changed |= kind_editor(ui, &mut node.kind, colors);
                if changed && node != original {
                    if let Err(err) = app.studio_editor.update_node(node) {
                        app.studio_status = err;
                    } else {
                        app.studio_compiled_len = None;
                    }
                }
            }
        } else if selected.len() > 1 {
            ui.label(format!("{} nodes selected", selected.len()));
            ui.label(
                RichText::new("Drag to move together, copy, duplicate or group.")
                    .size(11.0)
                    .color(colors.muted),
            );
        } else {
            ui.label(
                RichText::new("Click a node to edit its parameters")
                    .size(11.0)
                    .color(colors.muted),
            );
        }
    });
    ui.add_space(8.0);
    panel(colors, ui, |ui| {
        ui.label(
            RichText::new("VALIDATION")
                .strong()
                .size(12.0)
                .color(colors.accent),
        );
        let issues = app.studio_editor.validate();
        if issues.is_empty() {
            ui.label(
                RichText::new("No problems found")
                    .size(11.0)
                    .color(colors.success),
            );
        }
        for issue in issues.iter().take(30) {
            let color = if issue.severity == Severity::Error {
                colors.danger
            } else {
                colors.warning
            };
            let prefix = if issue.severity == Severity::Error {
                "Error"
            } else {
                "Warning"
            };
            let response = ui.add(
                egui::Label::new(
                    RichText::new(format!("{prefix}: {}", issue.message))
                        .size(11.0)
                        .color(color),
                )
                .sense(egui::Sense::click()),
            );
            if response.clicked() {
                if let Some(id) = &issue.node_id {
                    app.studio_editor.select_only(id);
                }
            }
        }
    });
    ui.add_space(8.0);
    execution_panel(app, ui, colors);
}

fn execution_panel(app: &mut VilladionApp, ui: &mut egui::Ui, colors: Palette) {
    panel(colors, ui, |ui| {
        ui.label(
            RichText::new("EXECUTION")
                .strong()
                .size(12.0)
                .color(colors.accent),
        );
        let snapshot: EngineSnapshot = app.status.engine.clone();
        let state_color = match snapshot.state {
            MacroState::Completed => colors.success,
            MacroState::Failed | MacroState::EmergencyStopped => colors.danger,
            MacroState::Stopped | MacroState::Cancelled => colors.warning,
            MacroState::Running | MacroState::Starting => colors.accent,
            MacroState::Pausing | MacroState::Paused => colors.warning,
            _ => colors.muted,
        };
        ui.label(
            RichText::new(format!("State: {}", snapshot.state.as_str()))
                .strong()
                .color(state_color),
        );
        if let Some(name) = &snapshot.macro_name {
            ui.label(
                RichText::new(format!("Macro: {name}"))
                    .size(11.0)
                    .color(colors.text),
            );
        }
        let workflow = app.studio_editor.workflow();
        let label_for = |id: &Option<String>| -> Option<String> {
            id.as_ref()
                .and_then(|node_id| workflow.node(node_id))
                .map(|node| node.display_label())
        };
        let active = matches!(
            snapshot.state,
            MacroState::Running | MacroState::Pausing | MacroState::Paused
        );
        if active {
            if let Some(label) = label_for(&snapshot.current_node_id) {
                ui.label(
                    RichText::new(format!("Current node: {label}"))
                        .size(11.0)
                        .color(colors.accent),
                );
            }
        }
        if snapshot.state == MacroState::Failed {
            if let Some(label) = label_for(&snapshot.failed_node_id) {
                ui.label(
                    RichText::new(format!("Failed node: {label}"))
                        .size(11.0)
                        .color(colors.danger),
                );
            }
            if let Some(category) = &snapshot.failure_category {
                ui.label(
                    RichText::new(format!("Failure category: {category}"))
                        .size(11.0)
                        .color(colors.danger),
                );
            }
        }
        if let Some(last_error) = &snapshot.last_error {
            ui.label(
                RichText::new(last_error.clone())
                    .size(11.0)
                    .color(colors.danger),
            );
        }
        ui.label(format!(
            "Actions: attempted {} · completed {} · failed {} · skipped {} · cancelled {}",
            snapshot.attempted_actions,
            snapshot.completed_actions,
            snapshot.failed_actions,
            snapshot.skipped_actions,
            snapshot.cancelled_actions
        ));
        if snapshot.recovery_attempts > 0 {
            ui.label(format!(
                "Recovery: {} attempt(s), {} success(es)",
                snapshot.recovery_attempts, snapshot.recovery_successes
            ));
        }
        if let Some(result) = &snapshot.last_result {
            let status = match result.status {
                RunStatus::Completed => "Completed",
                RunStatus::Failed => "Failed",
                RunStatus::Stopped => "Stopped",
                RunStatus::Cancelled => "Cancelled",
                RunStatus::TimedOut => "Timed out",
                RunStatus::EmergencyStopped => "Emergency stopped",
            };
            ui.label(
                RichText::new(format!("Last run: {status} — {}", result.reason))
                    .size(11.0)
                    .color(colors.text),
            );
        }
        ui.label(
            RichText::new(
                "Drag nodes · drag background to pan · Ctrl+wheel to zoom · Del removes selection",
            )
            .size(10.0)
            .color(colors.muted),
        );
    });
}

// ---------------------------------------------------------------- canvas

fn canvas_area(app: &mut VilladionApp, ui: &mut egui::Ui, colors: Palette) {
    let width = ui.available_width().max(320.0);
    let (_, rect) = ui.allocate_space(egui::vec2(width, CANVAS_HEIGHT));
    let painter = ui.painter_at(rect);
    let snapshot = app.status.engine.clone();
    draw_canvas(&painter, rect, app, colors, &snapshot);
    handle_canvas_input(app, ui, rect, colors);
}

fn canvas_min(rect: Rect) -> Position {
    Position::new(rect.min.x, rect.min.y)
}

fn node_rect(editor: &EditorState, node: &Node, min: Position) -> Rect {
    let zoom = editor.zoom();
    let top_left = editor.world_to_screen(node.position, min);
    Rect::from_min_size(
        egui::pos2(top_left.x, top_left.y),
        egui::vec2(
            macro_studio::model::NODE_WIDTH * zoom,
            macro_studio::model::NODE_HEIGHT * zoom,
        ),
    )
}

fn output_port_pos(editor: &EditorState, node: &Node, port_index: usize, min: Position) -> Pos2 {
    let rect = node_rect(editor, node, min);
    let count = node.kind.outputs().len().max(1);
    let y = rect.top() + rect.height() * (port_index as f32 + 1.0) / (count as f32 + 1.0);
    egui::pos2(rect.right(), y)
}

fn hit_test(editor: &EditorState, rect: Rect, pointer: Pos2) -> CanvasHit {
    let min = canvas_min(rect);
    let hit_radius = 9.0_f32;
    for node in editor.workflow().nodes.iter().rev() {
        for (index, port) in node.kind.outputs().iter().enumerate() {
            let port_pos = output_port_pos(editor, node, index, min);
            if (port_pos - pointer).length() <= hit_radius {
                return CanvasHit::Port(node.id.clone(), port.clone());
            }
        }
    }
    for node in editor.workflow().nodes.iter().rev() {
        if node_rect(editor, node, min).contains(pointer) {
            return CanvasHit::Node(node.id.clone());
        }
    }
    CanvasHit::Background
}

fn node_at(editor: &EditorState, rect: Rect, pointer: Pos2) -> Option<String> {
    let min = canvas_min(rect);
    editor
        .workflow()
        .nodes
        .iter()
        .rev()
        .find(|node| node_rect(editor, node, min).contains(pointer))
        .map(|node| node.id.clone())
}

fn handle_canvas_input(app: &mut VilladionApp, ui: &egui::Ui, rect: Rect, _colors: Palette) {
    let (pressed, released, primary_down, pos, delta, shift, ctrl_scroll) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.primary_down(),
            i.pointer.interact_pos(),
            i.pointer.delta(),
            i.modifiers.shift,
            if i.modifiers.ctrl {
                i.smooth_scroll_delta.y
            } else {
                0.0
            },
        )
    });
    let hovered = pos.is_some_and(|p| rect.contains(p));

    if hovered {
        if ctrl_scroll != 0.0 {
            app.studio_editor.zoom_by((ctrl_scroll * 0.0015).exp());
        }
        let ctrl_z = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z));
        let ctrl_y = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y));
        let ctrl_c = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::C));
        let ctrl_v = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::V));
        let ctrl_d = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::D));
        let ctrl_a = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::A));
        if ctrl_z && app.studio_editor.undo() {
            app.studio_compiled_len = None;
            app.studio_status = "Undo".into();
        }
        if ctrl_y && app.studio_editor.redo() {
            app.studio_compiled_len = None;
            app.studio_status = "Redo".into();
        }
        if ctrl_a {
            app.studio_editor.select_all();
        }
        if ctrl_c {
            let count = app.studio_editor.copy_selected();
            app.studio_status = format!("Copied {count} node(s)");
        }
        if ctrl_v {
            match app.studio_editor.paste(Position::new(30.0, 30.0)) {
                Ok(ids) => {
                    app.studio_compiled_len = None;
                    app.studio_status = format!("Pasted {} node(s)", ids.len());
                }
                Err(err) => app.studio_status = err,
            }
        }
        if ctrl_d {
            match app
                .studio_editor
                .duplicate_selected(Position::new(30.0, 30.0))
            {
                Ok(ids) => {
                    app.studio_compiled_len = None;
                    app.studio_status = format!("Duplicated {} node(s)", ids.len());
                }
                Err(err) => app.studio_status = err,
            }
        }
        let delete_pressed =
            ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace));
        if delete_pressed {
            let removed = app.studio_editor.delete_selected();
            if removed > 0 {
                app.studio_compiled_len = None;
                app.studio_status = format!("Removed {removed} node(s)");
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.studio_editor.clear_selection();
            app.studio_link = None;
        }
    }

    if pressed {
        if let Some(pointer) = pos.filter(|p| rect.contains(*p)) {
            if let Some((from, port)) = app.studio_link.take() {
                if let Some(target) = node_at(&app.studio_editor, rect, pointer) {
                    match app.studio_editor.connect(&from, port.clone(), &target) {
                        Ok(()) => {
                            app.studio_compiled_len = None;
                            app.studio_status = format!("Connected {}", port.label());
                        }
                        Err(err) => app.studio_status = format!("Connection failed: {err}"),
                    }
                }
            } else {
                match hit_test(&app.studio_editor, rect, pointer) {
                    CanvasHit::Port(id, port) => {
                        app.studio_editor.select_only(&id);
                        app.studio_link = Some((id, port));
                        app.studio_status =
                            "Click a target node to connect; click the background to cancel".into();
                    }
                    CanvasHit::Node(id) => {
                        if shift {
                            app.studio_editor.toggle_select(&id);
                        } else {
                            if !app.studio_editor.is_selected(&id) {
                                app.studio_editor.select_only(&id);
                            }
                            let ids = app.studio_editor.selected_nodes();
                            app.studio_editor.begin_drag();
                            app.studio_drag = Some(StudioDrag {
                                mode: StudioDragMode::Nodes,
                                ids,
                            });
                        }
                    }
                    CanvasHit::Background => {
                        app.studio_editor.clear_selection();
                        app.studio_link = None;
                        app.studio_drag = Some(StudioDrag {
                            mode: StudioDragMode::Pan,
                            ids: Vec::new(),
                        });
                    }
                }
            }
        }
    }

    if primary_down {
        if let Some(drag) = app.studio_drag.as_ref() {
            match drag.mode {
                StudioDragMode::Nodes => {
                    let zoom = app.studio_editor.zoom().max(0.05);
                    app.studio_editor
                        .translate_nodes(&drag.ids, delta.x / zoom, delta.y / zoom);
                }
                StudioDragMode::Pan => app.studio_editor.pan_by(delta.x, delta.y),
            }
        }
    }

    if released {
        if let Some(drag) = app.studio_drag.take() {
            if drag.mode == StudioDragMode::Nodes {
                app.studio_editor.end_drag();
            }
        }
    }
}

fn draw_canvas(
    painter: &egui::Painter,
    rect: Rect,
    app: &VilladionApp,
    colors: Palette,
    snapshot: &EngineSnapshot,
) {
    let editor = &app.studio_editor;
    let min = canvas_min(rect);
    let zoom = editor.zoom();

    painter.rect_filled(rect, egui::CornerRadius::same(8), colors.background);
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(8),
        Stroke::new(1.0_f32, colors.border),
        StrokeKind::Inside,
    );

    draw_grid(painter, rect, editor, colors);
    draw_groups(painter, rect, editor, colors);

    let workflow = editor.workflow();
    let selected_ids = editor.selected();
    let active = matches!(
        snapshot.state,
        MacroState::Running | MacroState::Pausing | MacroState::Paused
    );
    let failed = snapshot.state == MacroState::Failed;

    // Connections.
    let connection_color = colors.muted.linear_multiply(0.9);
    for connection in &workflow.connections {
        let (Some(from), Some(to)) = (
            workflow.node(&connection.from),
            workflow.node(&connection.to),
        ) else {
            continue;
        };
        let Some(index) = from
            .kind
            .outputs()
            .iter()
            .position(|port| port == &connection.port)
        else {
            continue;
        };
        let start = output_port_pos(editor, from, index, min);
        let target_rect = node_rect(editor, to, min);
        let end = egui::pos2(target_rect.left(), target_rect.center().y);
        let color = if selected_ids.contains(&from.id) {
            colors.accent
        } else {
            connection_color
        };
        draw_arrow(
            painter,
            start,
            end,
            Stroke::new((2.0 * zoom).clamp(1.0, 3.0), color),
        );
        painter.circle_filled(start, (3.5 * zoom).clamp(2.0, 5.0), color);
        painter.circle_filled(end, (3.5 * zoom).clamp(2.0, 5.0), color);
    }

    // Pending link.
    if let Some((from_id, port)) = &app.studio_link {
        if let Some(from) = workflow.node(from_id) {
            if let Some(index) = from.kind.outputs().iter().position(|p| p == port) {
                let start = output_port_pos(editor, from, index, min);
                if let Some(pointer) = painter.ctx().input(|i| i.pointer.interact_pos()) {
                    painter.line_segment([start, pointer], Stroke::new(2.0_f32, colors.accent));
                }
            }
        }
    }

    // Nodes.
    for node in &workflow.nodes {
        let r = node_rect(editor, node, min);
        if !r.intersects(rect) {
            continue;
        }
        let selected = selected_ids.contains(&node.id);
        let is_current = active && snapshot.current_node_id.as_deref() == Some(node.id.as_str());
        let is_failed = failed && snapshot.failed_node_id.as_deref() == Some(node.id.as_str());
        let fill = node_fill(&node.kind, colors);
        let corner = egui::CornerRadius::same(8);
        painter.rect_filled(r, corner, fill);
        let (stroke, width) = if is_failed {
            (colors.danger, 3.0)
        } else if is_current {
            (colors.success, 3.0)
        } else if selected {
            (colors.accent, 2.0)
        } else {
            (colors.border, 1.0)
        };
        painter.rect_stroke(
            r,
            corner,
            Stroke::new(width * zoom.clamp(0.6, 1.5), stroke),
            StrokeKind::Inside,
        );

        let title_size = (12.0 * zoom).clamp(8.0, 18.0);
        let body_size = (10.0 * zoom).clamp(7.0, 14.0);
        let pad = 8.0 * zoom;
        let max_chars = ((macro_studio::model::NODE_WIDTH * zoom - 2.0 * pad)
            / (6.0 * zoom.max(0.5)))
        .max(8.0) as usize;
        let title = clip_text(node.kind.title(), max_chars);
        let name = clip_text(node.name.trim(), max_chars);
        let summary = clip_text(&node.kind.summary(), max_chars);
        let mut y = r.top() + pad;
        painter.text(
            egui::pos2(r.left() + pad, y),
            Align2::LEFT_TOP,
            title.clone(),
            FontId::proportional(title_size),
            colors.text,
        );
        y += title_size * 1.25;
        if !name.is_empty() && name != title {
            painter.text(
                egui::pos2(r.left() + pad, y),
                Align2::LEFT_TOP,
                name,
                FontId::proportional(body_size),
                colors.muted,
            );
            y += body_size * 1.3;
        }
        painter.text(
            egui::pos2(r.left() + pad, y),
            Align2::LEFT_TOP,
            summary,
            FontId::proportional(body_size),
            colors.muted,
        );

        let port_radius = (4.2 * zoom).clamp(2.5, 7.0);
        painter.circle_filled(
            egui::pos2(r.left(), r.center().y),
            port_radius * 0.8,
            colors.muted,
        );
        for (index, port) in node.kind.outputs().iter().enumerate() {
            let p = output_port_pos(editor, node, index, min);
            painter.circle_filled(p, port_radius, colors.accent);
            if zoom >= 0.7 {
                painter.text(
                    egui::pos2(p.x + port_radius + 3.0, p.y - port_radius),
                    Align2::LEFT_CENTER,
                    port.label(),
                    FontId::proportional((9.0 * zoom).clamp(7.0, 12.0)),
                    colors.muted,
                );
            }
        }
    }

    draw_minimap(painter, rect, editor, colors);
    if zoom < 0.45 {
        painter.text(
            egui::pos2(rect.left() + 10.0, rect.bottom() - 18.0),
            Align2::LEFT_CENTER,
            format!("{:.0}%", zoom * 100.0),
            FontId::proportional(11.0),
            colors.muted,
        );
    }
}

fn draw_grid(painter: &egui::Painter, rect: Rect, editor: &EditorState, colors: Palette) {
    let min = canvas_min(rect);
    let spacing = 40.0;
    let screen_spacing = spacing * editor.zoom();
    if screen_spacing < 8.0 {
        return;
    }
    let top_left = editor.screen_to_world(Position::new(rect.min.x, rect.min.y), min);
    let bottom_right = editor.screen_to_world(Position::new(rect.max.x, rect.max.y), min);
    let stroke = Stroke::new(1.0_f32, colors.border.linear_multiply(0.45));
    let start_x = (top_left.x / spacing).floor() * spacing;
    let mut x = start_x;
    let mut guard = 0;
    while x <= bottom_right.x && guard < 200 {
        let screen_x = editor.world_to_screen(Position::new(x, 0.0), min).x;
        painter.line_segment(
            [
                egui::pos2(screen_x, rect.top()),
                egui::pos2(screen_x, rect.bottom()),
            ],
            stroke,
        );
        x += spacing;
        guard += 1;
    }
    let start_y = (top_left.y / spacing).floor() * spacing;
    let mut y = start_y;
    guard = 0;
    while y <= bottom_right.y && guard < 200 {
        let screen_y = editor.world_to_screen(Position::new(0.0, y), min).y;
        painter.line_segment(
            [
                egui::pos2(rect.left(), screen_y),
                egui::pos2(rect.right(), screen_y),
            ],
            stroke,
        );
        y += spacing;
        guard += 1;
    }
}

fn group_color(index: u8) -> Color32 {
    match index % 6 {
        0 => Color32::from_rgb(64, 148, 255),
        1 => Color32::from_rgb(74, 200, 120),
        2 => Color32::from_rgb(240, 190, 70),
        3 => Color32::from_rgb(190, 110, 240),
        4 => Color32::from_rgb(240, 120, 170),
        _ => Color32::from_rgb(90, 200, 210),
    }
}

fn draw_groups(painter: &egui::Painter, rect: Rect, editor: &EditorState, _colors: Palette) {
    let min = canvas_min(rect);
    let workflow = editor.workflow();
    for group in &workflow.groups {
        let mut bounds: Option<(f32, f32, f32, f32)> = None;
        for id in &group.node_ids {
            if let Some(node) = workflow.node(id) {
                let node_w = macro_studio::model::NODE_WIDTH;
                let node_h = macro_studio::model::NODE_HEIGHT;
                bounds = Some(match bounds {
                    Some((x0, y0, x1, y1)) => (
                        x0.min(node.position.x),
                        y0.min(node.position.y),
                        x1.max(node.position.x + node_w),
                        y1.max(node.position.y + node_h),
                    ),
                    None => (
                        node.position.x,
                        node.position.y,
                        node.position.x + node_w,
                        node.position.y + node_h,
                    ),
                });
            }
        }
        let Some((x0, y0, x1, y1)) = bounds else {
            continue;
        };
        let pad = 14.0;
        let top_left = editor.world_to_screen(Position::new(x0 - pad, y0 - pad), min);
        let bottom_right = editor.world_to_screen(Position::new(x1 + pad, y1 + pad), min);
        let screen = Rect::from_min_max(
            egui::pos2(top_left.x, top_left.y),
            egui::pos2(bottom_right.x, bottom_right.y),
        );
        let base = group_color(group.color);
        painter.rect_filled(
            screen,
            egui::CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), 28),
        );
        painter.rect_stroke(
            screen,
            egui::CornerRadius::same(10),
            Stroke::new(1.0_f32, base.linear_multiply(0.8)),
            StrokeKind::Inside,
        );
        painter.text(
            egui::pos2(screen.left() + 6.0, screen.top() + 4.0),
            Align2::LEFT_TOP,
            group.name.clone(),
            FontId::proportional((11.0 * editor.zoom()).clamp(8.0, 14.0)),
            base,
        );
    }
}

fn draw_arrow(painter: &egui::Painter, start: Pos2, end: Pos2, stroke: Stroke) {
    let mid_x = (start.x + end.x) * 0.5;
    let path = [
        start,
        egui::pos2(mid_x, start.y),
        egui::pos2(mid_x, end.y),
        end,
    ];
    for pair in path.windows(2) {
        painter.line_segment([pair[0], pair[1]], stroke);
    }
    let direction = end - path[2];
    if direction.length() > 0.5 {
        let dir = direction.normalized();
        let side = egui::vec2(-dir.y, dir.x);
        let size = 6.0;
        painter.line_segment([end, end - dir * size + side * size * 0.6], stroke);
        painter.line_segment([end, end - dir * size - side * size * 0.6], stroke);
    }
}

fn draw_minimap(painter: &egui::Painter, rect: Rect, editor: &EditorState, colors: Palette) {
    let size = egui::vec2(170.0, 100.0);
    let mini = Rect::from_min_max(
        egui::pos2(rect.right() - size.x - 12.0, rect.bottom() - size.y - 12.0),
        egui::pos2(rect.right() - 12.0, rect.bottom() - 12.0),
    );
    painter.rect_filled(mini, egui::CornerRadius::same(6), colors.panel);
    painter.rect_stroke(
        mini,
        egui::CornerRadius::same(6),
        Stroke::new(1.0_f32, colors.border),
        StrokeKind::Inside,
    );
    let workflow = editor.workflow();
    let (mut x0, mut y0, mut x1, mut y1) = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    for node in &workflow.nodes {
        x0 = x0.min(node.position.x);
        y0 = y0.min(node.position.y);
        x1 = x1.max(node.position.x + macro_studio::model::NODE_WIDTH);
        y1 = y1.max(node.position.y + macro_studio::model::NODE_HEIGHT);
    }
    let min = canvas_min(rect);
    let view_tl = editor.screen_to_world(Position::new(rect.min.x, rect.min.y), min);
    let view_br = editor.screen_to_world(Position::new(rect.max.x, rect.max.y), min);
    x0 = x0.min(view_tl.x);
    y0 = y0.min(view_tl.y);
    x1 = x1.max(view_br.x);
    y1 = y1.max(view_br.y);
    if !x0.is_finite() || !y0.is_finite() || x1 <= x0 || y1 <= y0 {
        return;
    }
    let inner = mini.shrink(7.0);
    let scale = (inner.width() / (x1 - x0)).min(inner.height() / (y1 - y0));
    let map = |x: f32, y: f32| -> Pos2 {
        egui::pos2(
            inner.left() + (x - x0) * scale,
            inner.top() + (y - y0) * scale,
        )
    };
    for node in &workflow.nodes {
        let a = map(node.position.x, node.position.y);
        let b = map(
            node.position.x + macro_studio::model::NODE_WIDTH,
            node.position.y + macro_studio::model::NODE_HEIGHT,
        );
        let r = Rect::from_min_max(a, b).expand(0.0);
        painter.rect_filled(
            r,
            egui::CornerRadius::same(1),
            if editor.is_selected(&node.id) {
                colors.accent
            } else {
                colors.muted
            },
        );
    }
    let a = map(view_tl.x, view_tl.y);
    let b = map(view_br.x, view_br.y);
    let view = Rect::from_min_max(a, b).intersect(inner.expand(2.0));
    if view.is_positive() {
        painter.rect_stroke(
            view,
            egui::CornerRadius::same(1),
            Stroke::new(1.0_f32, colors.accent),
            StrokeKind::Inside,
        );
    }
}

fn clip_text(text: &str, max_chars: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut clipped: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        clipped.push('…');
        clipped
    }
}

fn node_fill(kind: &NodeKind, colors: Palette) -> Color32 {
    match kind {
        NodeKind::Start => colors.success.linear_multiply(0.32),
        NodeKind::Stop { .. } => colors.danger.linear_multiply(0.32),
        NodeKind::Recovery { .. } => colors.warning.linear_multiply(0.30),
        NodeKind::Condition { .. }
        | NodeKind::Branch { .. }
        | NodeKind::ImageDetection { .. }
        | NodeKind::ColorDetection { .. } => colors.accent.linear_multiply(0.30),
        _ => colors.panel,
    }
}

// ------------------------------------------------------------- inspector

fn kind_editor(ui: &mut egui::Ui, kind: &mut NodeKind, colors: Palette) -> bool {
    let mut changed = false;
    ui.separator();
    match kind {
        NodeKind::Start => {
            ui.label(
                RichText::new("The entry point. Connect its Next output to the first action.")
                    .size(11.0)
                    .color(colors.muted),
            );
        }
        NodeKind::Key {
            key,
            mode,
            duration_min,
            duration_max,
        } => {
            ui.label(RichText::new("Key").size(11.0).color(colors.muted));
            changed |= ui.text_edit_singleline(key).changed();
            ui.label(RichText::new("Mode").size(11.0).color(colors.muted));
            egui::ComboBox::from_id_salt("studio_key_mode")
                .selected_text(mode.as_str())
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_value(mode, macro_studio::KeyMode::Tap, "tap")
                        .clicked()
                    {
                        changed = true;
                    }
                    if ui
                        .selectable_value(mode, macro_studio::KeyMode::Hold, "hold")
                        .clicked()
                    {
                        changed = true;
                    }
                });
            if *mode == macro_studio::KeyMode::Hold {
                ui.label(
                    RichText::new("Hold duration min / max (s)")
                        .size(11.0)
                        .color(colors.muted),
                );
                changed |= ui
                    .add(
                        egui::DragValue::new(duration_min)
                            .speed(0.05)
                            .range(0.0..=3600.0),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::DragValue::new(duration_max)
                            .speed(0.05)
                            .range(0.0..=3600.0),
                    )
                    .changed();
            }
        }
        NodeKind::Mouse {
            button,
            clicks,
            aim,
        } => {
            ui.label(RichText::new("Button").size(11.0).color(colors.muted));
            egui::ComboBox::from_id_salt("studio_mouse_button")
                .selected_text(button.clone())
                .show_ui(ui, |ui| {
                    for option in ["left", "right", "middle"] {
                        if ui
                            .selectable_value(button, option.to_string(), option)
                            .clicked()
                        {
                            changed = true;
                        }
                    }
                });
            ui.label(RichText::new("Clicks").size(11.0).color(colors.muted));
            changed |= ui.add(egui::DragValue::new(clicks).range(1..=5)).changed();
            ui.label(RichText::new("Aim").size(11.0).color(colors.muted));
            egui::ComboBox::from_id_salt("studio_mouse_aim")
                .selected_text(aim.as_str())
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_value(aim, macro_studio::Aim::Cursor, "cursor")
                        .clicked()
                    {
                        changed = true;
                    }
                    if ui
                        .selectable_value(
                            aim,
                            macro_studio::Aim::LastDetectionCenter,
                            "last_detection_center",
                        )
                        .clicked()
                    {
                        changed = true;
                    }
                });
        }
        NodeKind::Wait {
            min_seconds,
            max_seconds,
        } => {
            ui.label(
                RichText::new("Wait min / max (s)")
                    .size(11.0)
                    .color(colors.muted),
            );
            changed |= ui
                .add(
                    egui::DragValue::new(min_seconds)
                        .speed(0.05)
                        .range(0.0..=3600.0),
                )
                .changed();
            changed |= ui
                .add(
                    egui::DragValue::new(max_seconds)
                        .speed(0.05)
                        .range(0.0..=3600.0),
                )
                .changed();
        }
        NodeKind::Repeat { count } => {
            ui.label(RichText::new("Count").size(11.0).color(colors.muted));
            changed |= ui
                .add(egui::DragValue::new(count).range(1..=10_000))
                .changed();
        }
        NodeKind::Condition { condition } => {
            changed |= condition_editor(ui, condition, "studio_condition");
        }
        NodeKind::Branch { cases } => {
            let mut add_case = false;
            for (index, case) in cases.iter_mut().enumerate() {
                ui.label(
                    RichText::new(format!("Case {}", index + 1))
                        .strong()
                        .size(11.0)
                        .color(colors.muted),
                );
                changed |= ui.text_edit_singleline(&mut case.label).changed();
                changed |= condition_editor(
                    ui,
                    &mut case.condition,
                    &format!("studio_branch_case_{index}"),
                );
                ui.separator();
            }
            if cases.len() < 32 && ui.button("Add case").clicked() {
                add_case = true;
            }
            if add_case {
                let next = cases.len() + 1;
                cases.push(macro_studio::BranchCase {
                    label: format!("Case {next}"),
                    condition: macro_studio::ConditionSpec::LastDetection { expected: true },
                });
                changed = true;
            }
        }
        NodeKind::ImageDetection {
            template,
            threshold,
            timeout_seconds,
        } => {
            ui.label(
                RichText::new("Template file")
                    .size(11.0)
                    .color(colors.muted),
            );
            changed |= ui.text_edit_singleline(template).changed();
            ui.label(
                RichText::new("Threshold (0-1)")
                    .size(11.0)
                    .color(colors.muted),
            );
            changed |= ui
                .add(egui::DragValue::new(threshold).speed(0.01).range(0.0..=1.0))
                .changed();
            ui.label(RichText::new("Timeout (s)").size(11.0).color(colors.muted));
            changed |= ui
                .add(
                    egui::DragValue::new(timeout_seconds)
                        .speed(0.1)
                        .range(0.0..=600.0),
                )
                .changed();
        }
        NodeKind::ColorDetection {
            profile,
            min_confidence,
            timeout_seconds,
        } => {
            ui.label(
                RichText::new("Color profile")
                    .size(11.0)
                    .color(colors.muted),
            );
            changed |= ui.text_edit_singleline(profile).changed();
            ui.label(
                RichText::new("Minimum confidence (0-1)")
                    .size(11.0)
                    .color(colors.muted),
            );
            changed |= ui
                .add(
                    egui::DragValue::new(min_confidence)
                        .speed(0.01)
                        .range(0.0..=1.0),
                )
                .changed();
            ui.label(RichText::new("Timeout (s)").size(11.0).color(colors.muted));
            changed |= ui
                .add(
                    egui::DragValue::new(timeout_seconds)
                        .speed(0.1)
                        .range(0.0..=600.0),
                )
                .changed();
        }
        NodeKind::Recovery {
            max_retries,
            delay_ms,
        } => {
            ui.label(
                RichText::new("Max retries (0-100)")
                    .size(11.0)
                    .color(colors.muted),
            );
            changed |= ui
                .add(egui::DragValue::new(max_retries).range(0..=100))
                .changed();
            ui.label(RichText::new("Delay (ms)").size(11.0).color(colors.muted));
            changed |= ui
                .add(egui::DragValue::new(delay_ms).range(0..=60_000))
                .changed();
        }
        NodeKind::Stop { reason } => {
            ui.label(RichText::new("Stop reason").size(11.0).color(colors.muted));
            changed |= ui.text_edit_singleline(reason).changed();
        }
    }
    changed
}

fn condition_editor(
    ui: &mut egui::Ui,
    condition: &mut macro_studio::ConditionSpec,
    id: &str,
) -> bool {
    let mut changed = false;
    let is_detection = matches!(condition, macro_studio::ConditionSpec::Detection { .. });
    ui.label(
        RichText::new("Condition")
            .size(11.0)
            .color(ui.visuals().weak_text_color()),
    );
    egui::ComboBox::from_id_salt(format!("{id}_kind"))
        .selected_text(if is_detection {
            "Detection"
        } else {
            "Last detection"
        })
        .show_ui(ui, |ui| {
            if ui.selectable_label(is_detection, "Detection").clicked() && !is_detection {
                *condition = macro_studio::ConditionSpec::Detection {
                    target: macro_studio::DetectionTarget::Color {
                        profile: "Red".into(),
                    },
                    min_confidence: 0.5,
                };
                changed = true;
            }
            if ui
                .selectable_label(!is_detection, "Last detection")
                .clicked()
                && is_detection
            {
                *condition = macro_studio::ConditionSpec::LastDetection { expected: true };
                changed = true;
            }
        });
    match condition {
        macro_studio::ConditionSpec::LastDetection { expected } => {
            changed |= ui.checkbox(expected, "Expected detected").changed();
        }
        macro_studio::ConditionSpec::Detection {
            target,
            min_confidence,
        } => {
            let is_template = matches!(target, macro_studio::DetectionTarget::Template { .. });
            egui::ComboBox::from_id_salt(format!("{id}_target"))
                .selected_text(if is_template { "Template" } else { "Color" })
                .show_ui(ui, |ui| {
                    if ui.selectable_label(is_template, "Template").clicked() && !is_template {
                        *target = macro_studio::DetectionTarget::Template {
                            template: "bite_alert.png".into(),
                        };
                        changed = true;
                    }
                    if ui.selectable_label(!is_template, "Color").clicked() && is_template {
                        *target = macro_studio::DetectionTarget::Color {
                            profile: "Red".into(),
                        };
                        changed = true;
                    }
                });
            match target {
                macro_studio::DetectionTarget::Template { template } => {
                    ui.label(
                        RichText::new("Template file")
                            .size(11.0)
                            .color(ui.visuals().weak_text_color()),
                    );
                    changed |= ui.text_edit_singleline(template).changed();
                }
                macro_studio::DetectionTarget::Color { profile } => {
                    ui.label(
                        RichText::new("Color profile")
                            .size(11.0)
                            .color(ui.visuals().weak_text_color()),
                    );
                    changed |= ui.text_edit_singleline(profile).changed();
                }
            }
            ui.label(
                RichText::new("Minimum confidence")
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
            );
            changed |= ui
                .add(
                    egui::DragValue::new(min_confidence)
                        .speed(0.01)
                        .range(0.0..=1.0),
                )
                .changed();
        }
    }
    changed
}

// Helpers

fn panel(colors: Palette, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::default()
        .fill(colors.panel)
        .stroke(Stroke::new(1.0_f32, colors.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        });
}
