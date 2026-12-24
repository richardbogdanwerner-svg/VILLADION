//! The six pages of the desktop UI. Every control calls a real subsystem.

use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui::{Color32, RichText};
use macro_engine::{
    action_label, format_action_line, Action, Branch, KeyMode, Macro, OnFound, OnNotFound,
    OnTimeout, ACTION_TYPES,
};
use villadion_configuration::settings::{ALLOWED_HOTKEYS, LOG_LEVELS, THEMES};
use villadion_configuration::{sanitize_settings, AppSettings};
use vision_engine::DetectionProvider;

use crate::app::VilladionApp;

pub const ACTION_KINDS: [&str; 11] = ACTION_TYPES;

#[derive(Debug, Clone)]
pub struct FishingForm {
    pub cast_key: String,
    pub reel_key: String,
    pub cast_min: f64,
    pub cast_max: f64,
    pub reel_min: f64,
    pub reel_max: f64,
    pub cycle_min: f64,
    pub cycle_max: f64,
    pub randomize: bool,
    pub repeat_count: u32,
}

impl FishingForm {
    pub fn from_settings(settings: &AppSettings) -> Self {
        let f = &settings.fishing;
        Self {
            cast_key: f.cast_key.clone(),
            reel_key: f.reel_key.clone(),
            cast_min: f.cast_delay_min,
            cast_max: f.cast_delay_max,
            reel_min: f.reel_hold_min,
            reel_max: f.reel_hold_max,
            cycle_min: f.cycle_delay_min,
            cycle_max: f.cycle_delay_max,
            randomize: f.randomize,
            repeat_count: f.repeat_count,
        }
    }

    pub fn apply_to(&self, settings: &mut AppSettings) {
        let f = &mut settings.fishing;
        f.cast_key = self.cast_key.trim().to_string();
        f.reel_key = self.reel_key.trim().to_string();
        f.cast_delay_min = self.cast_min;
        f.cast_delay_max = self.cast_max;
        f.reel_hold_min = self.reel_min;
        f.reel_hold_max = self.reel_max;
        f.cycle_delay_min = self.cycle_min;
        f.cycle_delay_max = self.cycle_max;
        f.randomize = self.randomize;
        f.repeat_count = self.repeat_count;
    }
}

#[derive(Debug, Clone)]
pub struct NewActionForm {
    pub kind: usize,
    pub key: String,
    pub mode_hold: bool,
    pub duration_min: f64,
    pub duration_max: f64,
    pub wait_min: f64,
    pub wait_max: f64,
    pub button: String,
    pub clicks: u32,
    pub repeat_count: u32,
    pub template: String,
    pub threshold: f64,
    pub timeout: f64,
    pub on_found_click: bool,
    pub on_not_found_skip: bool,
    pub profile: String,
    pub on_timeout: usize,
    pub tracking_id: u64,
    pub min_confidence: f64,
    pub on_detected: usize,
    pub on_not_detected: usize,
    pub check_template: String,
    pub check_profile: String,
}

impl Default for NewActionForm {
    fn default() -> Self {
        Self {
            kind: 0,
            key: "1".into(),
            mode_hold: false,
            duration_min: 0.8,
            duration_max: 1.5,
            wait_min: 1.0,
            wait_max: 1.0,
            button: "left".into(),
            clicks: 1,
            repeat_count: 2,
            template: String::new(),
            threshold: 0.82,
            timeout: 5.0,
            on_found_click: true,
            on_not_found_skip: false,
            profile: String::new(),
            on_timeout: 2,
            tracking_id: 1,
            min_confidence: 0.6,
            on_detected: 0,
            on_not_detected: 0,
            check_template: String::new(),
            check_profile: String::new(),
        }
    }
}

fn branch_from_index(index: usize) -> Branch {
    match index {
        1 => Branch::SkipNext,
        2 => Branch::Stop,
        _ => Branch::Continue,
    }
}

fn timeout_from_index(index: usize) -> OnTimeout {
    match index {
        1 => OnTimeout::SkipNext,
        2 => OnTimeout::Stop,
        _ => OnTimeout::Continue,
    }
}

fn branch_index(branch: Branch) -> usize {
    match branch {
        Branch::Continue => 0,
        Branch::SkipNext => 1,
        Branch::Stop => 2,
    }
}

impl NewActionForm {
    /// Build and validate an action through the same JSON validation used on import.
    pub fn build(&self, is_last: bool, index: usize) -> Result<Action, String> {
        let kind = ACTION_KINDS[self.kind.min(ACTION_KINDS.len() - 1)];
        let action = match kind {
            "key" => Action::Key {
                key: self.key.trim().to_string(),
                mode: if self.mode_hold {
                    KeyMode::Hold
                } else {
                    KeyMode::Tap
                },
                duration_min: self.duration_min,
                duration_max: self.duration_max,
            },
            "wait" => Action::Wait {
                min_seconds: self.wait_min,
                max_seconds: self.wait_max,
            },
            "mouse_click" => Action::MouseClick {
                button: self.button.to_lowercase(),
                clicks: self.clicks,
            },
            "repeat" => Action::Repeat {
                count: self.repeat_count,
            },
            "image_condition" => Action::ImageCondition {
                template: self.template.trim().to_string(),
                threshold: self.threshold,
                timeout_seconds: self.timeout,
                on_found: if self.on_found_click {
                    OnFound::Click
                } else {
                    OnFound::Continue
                },
                on_not_found: if self.on_not_found_skip {
                    OnNotFound::SkipNext
                } else {
                    OnNotFound::Stop
                },
            },
            "stop" => Action::Stop,
            "detect_color" => Action::DetectColor {
                profile: self.profile.trim().to_string(),
            },
            "wait_color_appears" => Action::WaitColorAppears {
                profile: self.profile.trim().to_string(),
                timeout_seconds: self.timeout,
                on_timeout: timeout_from_index(self.on_timeout),
            },
            "wait_color_disappears" => Action::WaitColorDisappears {
                profile: self.profile.trim().to_string(),
                timeout_seconds: self.timeout,
                on_timeout: timeout_from_index(self.on_timeout),
            },
            "check_detection_status" => Action::CheckDetectionStatus {
                template: {
                    let t = self.check_template.trim();
                    if t.is_empty() {
                        None
                    } else {
                        Some(t.to_string())
                    }
                },
                profile: {
                    let p = self.check_profile.trim();
                    if p.is_empty() {
                        None
                    } else {
                        Some(p.to_string())
                    }
                },
                min_confidence: self.min_confidence,
                on_detected: branch_from_index(self.on_detected),
                on_not_detected: branch_from_index(self.on_not_detected),
            },
            _ => Action::WaitTrackingId {
                profile: self.profile.trim().to_string(),
                tracking_id: self.tracking_id,
                timeout_seconds: self.timeout,
                on_timeout: timeout_from_index(self.on_timeout),
            },
        };
        Action::from_value(&action.to_value(), is_last, Some(index)).map_err(|err| err.to_string())
    }
}

#[derive(Debug, Clone)]
pub struct ProfileDraft {
    pub id: String,
    pub name: String,
    pub hex: String,
    pub spread: i32,
    pub min_area: u32,
    pub max_area: u32,
    pub min_aspect: f64,
    pub max_aspect: f64,
    pub morphology: u32,
    pub max_age: f64,
    pub reacquire: f64,
    pub fps: f64,
    pub roi_enabled: bool,
    pub roi_x: i32,
    pub roi_y: i32,
    pub roi_w: i32,
    pub roi_h: i32,
}

impl ProfileDraft {
    pub fn from_profile(profile: &color_tracking::ColorProfile) -> Self {
        let rgb = profile.rgb;
        let roi = profile.roi.unwrap_or([0, 0, 0, 0]);
        Self {
            id: profile.id.clone(),
            name: profile.name.clone(),
            hex: format!("#{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b),
            spread: 18,
            min_area: profile.min_area,
            max_area: profile.max_area,
            min_aspect: profile.min_aspect_ratio,
            max_aspect: profile.max_aspect_ratio,
            morphology: profile.morphology,
            max_age: profile.max_age_seconds,
            reacquire: profile.reacquisition_seconds,
            fps: profile.fps,
            roi_enabled: profile.roi.is_some(),
            roi_x: roi[0],
            roi_y: roi[1],
            roi_w: roi[2],
            roi_h: roi[3],
        }
    }

    pub fn build(&self) -> Result<color_tracking::ColorProfile, String> {
        let rgb =
            parse_hex(&self.hex).ok_or_else(|| "colour must be a #rrggbb hex value".to_string())?;
        let mut profile = color_tracking::ColorProfile::new(self.name.trim(), rgb)
            .map_err(|err| err.to_string())?;
        profile.id = self.id.clone();
        profile.intervals = color_tracking::default_intervals_for(rgb, self.spread);
        profile.min_area = self.min_area;
        profile.max_area = self.max_area;
        profile.min_aspect_ratio = self.min_aspect;
        profile.max_aspect_ratio = self.max_aspect;
        profile.morphology = self.morphology;
        profile.max_age_seconds = self.max_age;
        profile.reacquisition_seconds = self.reacquire;
        profile.fps = self.fps;
        profile.roi = if self.roi_enabled && self.roi_w > 0 && self.roi_h > 0 {
            Some([self.roi_x, self.roi_y, self.roi_w, self.roi_h])
        } else {
            None
        };
        profile.validate().map_err(|err| err.to_string())?;
        Ok(profile)
    }
}

pub fn parse_hex(text: &str) -> Option<color_tracking::Rgb> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(color_tracking::Rgb::new(r, g, b))
}

fn state_label_color(colors: crate::theme::Palette, detected: bool) -> Color32 {
    if detected {
        colors.success
    } else {
        colors.muted
    }
}

fn show_detection(
    ui: &mut egui::Ui,
    colors: crate::theme::Palette,
    result: &vision_engine::DetectionResult,
) {
    let verdict = if result.detected {
        "DETECTED"
    } else {
        "NOT DETECTED"
    };
    ui.colored_label(
        state_label_color(colors, result.detected),
        RichText::new(verdict).strong(),
    );
    ui.label(format!("strategy: {}", result.strategy.as_str()));
    ui.label(format!(
        "quality: {}",
        result
            .quality
            .map(|q| format!("{q:.3}"))
            .unwrap_or_else(|| "n/a".into())
    ));
    ui.label(format!("processing: {:.2} ms", result.processing_time_ms));
    match (result.bounding_box, result.center, result.area) {
        (Some(rect), Some(center), Some(area)) => {
            ui.label(format!(
                "box: x={} y={} w={} h={}  center=({}, {})  area={area}",
                rect.x, rect.y, rect.width, rect.height, center.x, center.y
            ));
        }
        _ => {
            ui.label("box: none");
        }
    }
    if let Some(id) = result.tracking_id {
        ui.label(format!("tracking id: {id}"));
    }
    ui.label(format!("detail: {}", result.detail));
    if let Some(err) = &result.error {
        ui.colored_label(colors.danger, format!("error: {err}"));
    }
    ui.label(
        RichText::new(format!("frame age: {:.1} ms", result.frame_timestamp_ms))
            .size(10.0)
            .color(colors.muted),
    );
}

// --------------------------------------------------------------------- Dashboard

pub fn dashboard(app: &mut VilladionApp, ui: &mut egui::Ui) {
    let colors = app.colors;
    let engine = app.status.engine.clone();
    ui.columns(2, |columns| {
        // -- Macro control
        egui::Frame::default()
            .fill(colors.panel)
            .stroke(egui::Stroke::new(1.0_f32, colors.border))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(12))
            .show(&mut columns[0], |ui| {
                ui.label(RichText::new("Macro control").strong().size(14.0).color(colors.accent));
                ui.add_space(4.0);
                let selected_name = app
                    .macros
                    .iter()
                    .find(|m| Some(&m.id) == app.run_macro_id.as_ref())
                    .map(|m| m.name.clone())
                    .unwrap_or_else(|| "No macro selected".into());
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("run_macro_select")
                        .selected_text(selected_name)
                        .width(280.0)
                        .show_ui(ui, |ui| {
                            for model in &app.macros {
                                let label = format!(
                                    "{}  [{}]",
                                    model.name,
                                    if model.repeat_count == 0 { "unlimited".to_string() } else { format!("{}x", model.repeat_count) }
                                );
                                ui.selectable_value(&mut app.run_macro_id, Some(model.id.clone()), label);
                            }
                        });
                });
                ui.horizontal(|ui| {
                    let can_start = !engine.state.is_active();
                    if ui.add_enabled(can_start, egui::Button::new(RichText::new("▶ Start").strong())).clicked() {
                        if let Some(model) = app.macros.iter().find(|m| Some(&m.id) == app.run_macro_id.as_ref()).cloned() {
                            app.start_macro(model);
                        } else {
                            app.error("Select a macro first. Create one on the Macro Editor page.");
                        }
                    }
                    let pause_label = if matches!(engine.state, macro_engine::MacroState::Paused | macro_engine::MacroState::Pausing) { "Resume" } else { "Pause" };
                    if ui.add_enabled(matches!(engine.state, macro_engine::MacroState::Running | macro_engine::MacroState::Pausing | macro_engine::MacroState::Paused), egui::Button::new(pause_label)).clicked() {
                        let _ = app.controller.core().toggle_pause();
                    }
                    if ui.add_enabled(engine.state.is_active(), egui::Button::new("Stop")).clicked() {
                        let _ = app.controller.core().stop();
                    }
                    let emergency = egui::Button::new(RichText::new("EMERGENCY STOP").strong().color(Color32::WHITE)).fill(colors.danger);
                    if ui.add(emergency).clicked() {
                        let _ = app.controller.core().emergency_stop();
                    }
                });
                ui.add_space(6.0);
                ui.label(RichText::new(format!("State: {}", engine.state.as_str())).strong().size(16.0));
                ui.label(format!("Reason: {}", engine.state_reason));
                ui.label(format!(
                    "Macro: {}",
                    engine.macro_name.clone().unwrap_or_else(|| "-".into())
                ));
                ui.label(if engine.repeat_count == 0 {
                    format!("Cycle: {} (unlimited)", engine.cycle)
                } else {
                    format!("Cycle: {}/{}", engine.cycle, engine.repeat_count)
                });
                ui.label(format!("Elapsed: {:.1} s", engine.elapsed_seconds));
                ui.label(format!(
                    "Action: {}",
                    match engine.action_index {
                        Some(index) => format!("{:02} - {}", index + 1, engine.action_label),
                        None => "-".into(),
                    }
                ));
                ui.label(format!("Actions executed: {}", engine.actions_executed));
                ui.label(format!("Input events sent: {}", engine.input_events));
                ui.label(format!("Errors: {}", engine.errors));
                ui.label(format!("Cancellation: {}", engine.cancellation_status));
                if let Some(err) = &engine.last_error {
                    ui.colored_label(colors.warning, format!("Last error: {err}"));
                }
                if let Some(last) = &engine.last_result {
                    ui.label(RichText::new(format!(
                        "Last run: {:?} - {} ({} cycles, {} actions, {:.1} s)",
                        last.status, last.reason, last.cycles, last.actions_executed, last.elapsed_seconds
                    )).size(11.0).color(colors.muted));
                }
            });

        // -- Live telemetry
        egui::Frame::default()
            .fill(colors.panel)
            .stroke(egui::Stroke::new(1.0_f32, colors.border))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(12))
            .show(&mut columns[1], |ui| {
                ui.label(RichText::new("Live telemetry").strong().size(14.0).color(colors.accent));
                ui.add_space(4.0);
                if let Some(m) = app.status.metrics.clone() {
                    egui::Grid::new("metrics_grid").num_columns(2).spacing([18.0, 5.0]).show(ui, |ui| {
                        ui.label("Worker");
                        ui.label(if m.worker_status == "active" { "active" } else { "idle" });
                        ui.end_row();
                        ui.label("Detection success rate");
                        ui.label(format!("{:.1}% ({} evaluations)", m.detection_success_rate * 100.0, m.detection_evaluations));
                        ui.end_row();
                        ui.label("Average vision latency");
                        ui.label(format!("{:.2} ms", m.avg_processing_time_ms));
                        ui.end_row();
                        ui.label("Last frame processing");
                        ui.label(m.last_processing_time_ms.map(|v| format!("{v:.2} ms")).unwrap_or_else(|| "n/a".into()));
                        ui.end_row();
                        ui.label("Last confidence");
                        ui.label(m.last_confidence.map(|v| format!("{v:.3}")).unwrap_or_else(|| "n/a".into()));
                        ui.end_row();
                        ui.label("Frame acquisition");
                        ui.label(format!("{:.1} fps", m.frame_acquisition_fps));
                        ui.end_row();
                        ui.label("Frames captured / dropped");
                        ui.label(format!("{} / {}", m.frames_captured, m.frames_dropped));
                        ui.end_row();
                        ui.label("Stale frames rejected");
                        ui.label(m.rejected_stale_frames.to_string());
                        ui.end_row();
                        ui.label("Run errors");
                        ui.label(m.run_errors.to_string());
                        ui.end_row();
                        ui.label("Total runs");
                        ui.label(m.total_runs.to_string());
                        ui.end_row();
                        ui.label("Completed / failed actions");
                        ui.label(format!("{} / {}", m.completed_actions, m.failed_actions));
                        ui.end_row();
                        ui.label("Average action duration");
                        ui.label(format!("{:.2} ms", m.average_action_duration_ms));
                        ui.end_row();
                        ui.label("Last delay (requested / actual)");
                        ui.label(
                            match (m.last_requested_delay_ms, m.last_actual_delay_ms) {
                                (Some(req), Some(act)) => format!("{req:.1} / {act:.1} ms"),
                                _ => "n/a".into(),
                            },
                        );
                        ui.end_row();
                        ui.label("Timing deviation");
                        ui.label(
                            m.last_timing_deviation_ms
                                .map(|v| format!("{v:+.2} ms"))
                                .unwrap_or_else(|| "n/a".into()),
                        );
                        ui.end_row();
                        ui.label("Missed deadlines");
                        ui.label(m.missed_deadlines.to_string());
                        ui.end_row();
                        ui.label("Cancellation");
                        ui.label(m.cancellation_status.clone());
                        ui.end_row();
                        ui.label("Last error");
                        ui.label(m.last_error.clone().unwrap_or_else(|| "none".into()));
                        ui.end_row();
                    });
                } else {
                    ui.label("Waiting for the first monitoring sample...");
                }
                ui.add_space(8.0);
                ui.separator();
                ui.label(RichText::new("Fusion layer").strong().size(12.0));
                let fusion = &app.status.fusion;
                ui.label(format!(
                    "evaluations {} | accepted {} | low confidence {} | inconsistent {} | stale {}",
                    fusion.evaluations, fusion.accepted, fusion.rejected_low_confidence, fusion.rejected_inconsistent, fusion.rejected_stale
                ));
                ui.label(format!(
                    "config: max frame age {} ms, min confidence {:.2}, confirm {} frame(s), loss {} frame(s)",
                    fusion.config.max_frame_age_ms, fusion.config.min_confidence, fusion.config.confirm_frames, fusion.config.loss_frames
                ));
                if let Some(last) = &fusion.last {
                    ui.label(RichText::new(format!(
                        "last: key '{}' frame #{} age {:.1} ms confidence {:.2} consistent={} - {}",
                        last.key, last.frame_id, last.frame_age_ms, last.fused_confidence, last.consistent, last.detail
                    )).size(11.0).color(colors.muted));
                }
                if let Some(det) = &engine.last_detection {
                    ui.separator();
                    ui.label(RichText::new("Last detection result").strong().size(12.0));
                    show_detection(ui, colors, det);
                }
                ui.separator();
                ui.label(RichText::new(format!("Hotkeys: {}", app.status.hotkey_status)).size(11.0).color(colors.muted));
                for binding in &app.status.hotkeys {
                    ui.label(RichText::new(format!("  {binding}")).size(11.0).color(colors.muted));
                }
            });
    });

    ui.add_space(8.0);
    card(colors, ui, "Recent activity", |ui| {
        let events: Vec<String> = app
            .controller
            .status()
            .engine
            .last_result
            .map(|r| vec![format!("Last run finished: {:?} - {}", r.status, r.reason)])
            .unwrap_or_default();
        if let Some(ring) = app.controller.log_ring() {
            let entries = ring.query(&diagnostics::LogQuery {
                min_level: Some("INFO".into()),
                limit: Some(12),
                ..Default::default()
            });
            for entry in entries.iter().rev() {
                let color = match entry.level.as_str() {
                    "ERROR" => colors.danger,
                    "WARN" => colors.warning,
                    _ => colors.muted,
                };
                ui.label(
                    RichText::new(format!(
                        "{} [{}] {}",
                        entry.level, entry.target, entry.message
                    ))
                    .size(11.0)
                    .color(color),
                );
            }
        }
        for line in events {
            ui.label(RichText::new(line).size(11.0).color(colors.success));
        }
    });
}

// --------------------------------------------------------------------- Fishing

pub fn fishing_page(app: &mut VilladionApp, ui: &mut egui::Ui) {
    let colors = app.colors;
    card(colors, ui, "Fishing parameters", |ui| {
        egui::Grid::new("fishing_grid")
            .num_columns(2)
            .spacing([14.0, 6.0])
            .show(ui, |ui| {
                ui.label("Cast key");
                ui.add(egui::TextEdit::singleline(&mut app.fishing.cast_key).desired_width(80.0));
                ui.end_row();
                ui.label("Reel key");
                ui.add(egui::TextEdit::singleline(&mut app.fishing.reel_key).desired_width(80.0));
                ui.end_row();
                ui.label("Cast delay (min / max seconds)");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut app.fishing.cast_min)
                            .speed(0.05)
                            .range(0.0..=600.0),
                    );
                    ui.label("to");
                    ui.add(
                        egui::DragValue::new(&mut app.fishing.cast_max)
                            .speed(0.05)
                            .range(0.0..=600.0),
                    );
                });
                ui.end_row();
                ui.label("Reel hold (min / max seconds)");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut app.fishing.reel_min)
                            .speed(0.05)
                            .range(0.01..=600.0),
                    );
                    ui.label("to");
                    ui.add(
                        egui::DragValue::new(&mut app.fishing.reel_max)
                            .speed(0.05)
                            .range(0.01..=600.0),
                    );
                });
                ui.end_row();
                ui.label("Cycle delay (min / max seconds)");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut app.fishing.cycle_min)
                            .speed(0.05)
                            .range(0.0..=600.0),
                    );
                    ui.label("to");
                    ui.add(
                        egui::DragValue::new(&mut app.fishing.cycle_max)
                            .speed(0.05)
                            .range(0.0..=600.0),
                    );
                });
                ui.end_row();
                ui.label("Repeat count (0 = unlimited)");
                ui.add(
                    egui::DragValue::new(&mut app.fishing.repeat_count)
                        .speed(1.0)
                        .range(0..=100000),
                );
                ui.end_row();
                ui.label("Randomise delays");
                ui.checkbox(
                    &mut app.fishing.randomize,
                    "Use a random value inside each range",
                );
                ui.end_row();
            });
        ui.add_space(6.0);
        ui.label(RichText::new("Delays are always applied in the macro as min/max ranges. The randomise switch documents the intent; the macro engine randomises between min and max for every wait and hold.").size(11.0).color(colors.muted));
    });

    ui.add_space(8.0);
    card(colors, ui, "Bite detection (optional)", |ui| {
        let templates = app.status.templates.clone();
        let selected = if app.bite_template.is_empty() {
            "No bite alert (timed loop)".to_string()
        } else {
            app.bite_template.clone()
        };
        egui::ComboBox::from_id_salt("bite_template_select")
            .selected_text(selected)
            .width(280.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut app.bite_template,
                    String::new(),
                    "No bite alert (timed loop)",
                );
                for name in &templates {
                    ui.selectable_value(&mut app.bite_template, name.clone(), name.clone());
                }
            });
        ui.label(RichText::new(format!(
            "When a template is selected, the macro waits for it up to {:.1} s (threshold {:.2}) and clicks when it appears; if it does not appear, the macro stops cleanly.",
            app.settings_draft.image_detection.timeout_seconds, app.settings_draft.image_detection.threshold
        )).size(11.0).color(colors.muted));
        if templates.is_empty() {
            ui.colored_label(
                colors.warning,
                "No templates imported yet. Import one on the Image Recognition page.",
            );
        }
    });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("Save fishing settings").clicked() {
            app.fishing.apply_to(&mut app.settings_draft);
            app.save_settings();
        }
        if ui.button("Generate macro (save to library)").clicked() {
            app.fishing.apply_to(&mut app.settings_draft);
            app.save_settings();
            let bite = if app.bite_template.is_empty() {
                None
            } else {
                Some(app.bite_template.clone())
            };
            match app.controller.generate_fishing_macro(bite) {
                Ok(model) => {
                    app.reload_macros();
                    app.selected_macro = Some(model.id.clone());
                    app.draft = Some(crate::app::MacroDraft::from_macro(&model));
                    app.run_macro_id = Some(model.id.clone());
                    app.info(format!("Macro '{}' saved to the library", model.name));
                }
                Err(err) => app.error(format!("Could not generate the macro: {err}")),
            }
        }
        if ui
            .button(RichText::new("Generate and start").strong())
            .clicked()
        {
            app.fishing.apply_to(&mut app.settings_draft);
            app.save_settings();
            let bite = if app.bite_template.is_empty() {
                None
            } else {
                Some(app.bite_template.clone())
            };
            match app.controller.generate_fishing_macro(bite) {
                Ok(model) => {
                    app.reload_macros();
                    app.selected_macro = Some(model.id.clone());
                    app.draft = Some(crate::app::MacroDraft::from_macro(&model));
                    app.run_macro_id = Some(model.id.clone());
                    app.start_macro(model);
                }
                Err(err) => app.error(format!("Could not generate the macro: {err}")),
            }
        }
    });

    ui.add_space(8.0);
    card(colors, ui, "How the fishing loop works", |ui| {
        ui.label("1. Tap the cast key.");
        ui.label("2. Wait the cast delay range.");
        if app.bite_template.is_empty() {
            ui.label("3. Hold the reel key for the reel hold range.");
        } else {
            ui.label(format!(
                "3. Wait for the bite template '{}' and click the match.",
                app.bite_template
            ));
            ui.label("4. Hold the reel key for the reel hold range.");
        }
        ui.label("Then wait the cycle delay and repeat. Stop or emergency stop ends the run at any time.");
    });
}

// --------------------------------------------------------------------- Macro editor

pub fn macro_editor(app: &mut VilladionApp, ui: &mut egui::Ui) {
    let colors = app.colors;
    let profiles: Vec<String> = app.status.profiles.clone();
    let templates: Vec<String> = app.status.templates.clone();
    ui.columns(2, |columns| {
        // Left: macro library
        egui::Frame::default()
            .fill(colors.panel)
            .stroke(egui::Stroke::new(1.0_f32, colors.border))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(12))
            .show(&mut columns[0], |ui| {
                ui.label(
                    RichText::new("Macro library")
                        .strong()
                        .size(14.0)
                        .color(colors.accent),
                );
                let macro_list = app.macros.clone();
                let mut pick: Option<String> = None;
                for model in &macro_list {
                    let selected = app.selected_macro.as_deref() == Some(model.id.as_str());
                    let text = format!(
                        "{}  |  {}",
                        model.name,
                        if model.repeat_count == 0 {
                            "unlimited".to_string()
                        } else {
                            format!("{}x", model.repeat_count)
                        }
                    );
                    if ui.selectable_label(selected, text).clicked() {
                        pick = Some(model.id.clone());
                    }
                }
                if let Some(id) = pick {
                    if let Some(model) = macro_list.iter().find(|m| m.id == id) {
                        app.draft = Some(crate::app::MacroDraft::from_macro(model));
                        app.selected_macro = Some(id);
                    }
                }
                for warning in &app.macro_warnings {
                    ui.colored_label(colors.warning, warning);
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui.button("New").clicked() {
                        match Macro::create("New macro", "", 1, vec![Action::Stop]) {
                            Ok(model) => {
                                if let Some(repo) = app.macro_repo.as_ref() {
                                    match repo.save(&model) {
                                        Ok(_) => {
                                            app.reload_macros();
                                            app.selected_macro = Some(model.id.clone());
                                            app.draft =
                                                Some(crate::app::MacroDraft::from_macro(&model));
                                            app.run_macro_id = Some(model.id.clone());
                                            app.info(format!("Macro '{}' created", model.name));
                                        }
                                        Err(err) => app.error(format!("Could not save: {err}")),
                                    }
                                }
                            }
                            Err(err) => app.error(err.to_string()),
                        }
                    }
                    let can_duplicate = app.selected_macro.is_some();
                    if ui
                        .add_enabled(can_duplicate, egui::Button::new("Duplicate"))
                        .clicked()
                    {
                        if let (Some(id), Some(repo)) =
                            (app.selected_macro.clone(), app.macro_repo.as_mut())
                        {
                            match repo.duplicate(&id) {
                                Ok(copy) => {
                                    app.reload_macros();
                                    app.selected_macro = Some(copy.id.clone());
                                    app.draft = Some(crate::app::MacroDraft::from_macro(&copy));
                                    app.info(format!("Duplicated as '{}'", copy.name));
                                }
                                Err(err) => app.error(format!("Could not duplicate: {err}")),
                            }
                        }
                    }
                    if ui
                        .add_enabled(can_duplicate, egui::Button::new("Delete"))
                        .clicked()
                    {
                        if let (Some(id), Some(repo)) =
                            (app.selected_macro.clone(), app.macro_repo.as_ref())
                        {
                            match repo.delete(&id) {
                                Ok(true) => {
                                    app.selected_macro = None;
                                    app.draft = None;
                                    app.reload_macros();
                                    app.info("Macro deleted");
                                }
                                Ok(false) => app.error("Macro file was not found"),
                                Err(err) => app.error(format!("Could not delete: {err}")),
                            }
                        }
                    }
                });
                ui.separator();
                ui.label(RichText::new("Import / export").strong().size(12.0));
                ui.horizontal(|ui| {
                    ui.label("Import file:");
                    ui.add(
                        egui::TextEdit::singleline(&mut app.import_path)
                            .desired_width(150.0)
                            .hint_text("/path/to/macro.json"),
                    );
                    if ui.button("Import").clicked() {
                        let path = app.import_path.trim().to_string();
                        if path.is_empty() {
                            app.error("Enter a path to a macro JSON file");
                        } else if let Some(repo) = app.macro_repo.as_ref() {
                            match repo.import_file(Path::new(&path)) {
                                Ok(model) => {
                                    app.reload_macros();
                                    app.selected_macro = Some(model.id.clone());
                                    app.draft = Some(crate::app::MacroDraft::from_macro(&model));
                                    app.info(format!("Imported '{}'", model.name));
                                }
                                Err(err) => app.error(format!("Import failed: {err}")),
                            }
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Export file:");
                    ui.add(
                        egui::TextEdit::singleline(&mut app.export_path)
                            .desired_width(150.0)
                            .hint_text("/path/to/export.json"),
                    );
                    let can_export = app.selected_macro.is_some();
                    if ui
                        .add_enabled(can_export, egui::Button::new("Export"))
                        .clicked()
                    {
                        let path = app.export_path.trim().to_string();
                        if path.is_empty() {
                            app.error("Enter an export file path");
                        } else if let (Some(id), Some(repo)) =
                            (app.selected_macro.clone(), app.macro_repo.as_ref())
                        {
                            match repo.export_file(&id, Path::new(&path)) {
                                Ok(()) => app.info(format!("Exported to {path}")),
                                Err(err) => app.error(format!("Export failed: {err}")),
                            }
                        }
                    }
                });
            });

        // Right: editor
        egui::Frame::default()
            .fill(colors.panel)
            .stroke(egui::Stroke::new(1.0_f32, colors.border))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(12))
            .show(&mut columns[1], |ui| {
                ui.label(
                    RichText::new("Action editor")
                        .strong()
                        .size(14.0)
                        .color(colors.accent),
                );
                let Some(mut draft) = app.draft.clone() else {
                    ui.label("Select a macro on the left, or create a new one.");
                    return;
                };
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.add(egui::TextEdit::singleline(&mut draft.name).desired_width(260.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Description");
                    ui.add(egui::TextEdit::singleline(&mut draft.description).desired_width(260.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Repeat count (0 = unlimited)");
                    ui.add(
                        egui::DragValue::new(&mut draft.repeat_count)
                            .speed(1.0)
                            .range(0..=100000),
                    );
                    ui.checkbox(&mut draft.json_mode, "Edit as JSON");
                });
                ui.separator();

                let mut add_action = false;
                let mut save_macro = false;
                let mut apply_json = false;
                if draft.json_mode {
                    if draft.json_text.is_empty() {
                        let naive = Macro {
                            id: draft.id.clone(),
                            name: draft.name.clone(),
                            description: draft.description.clone(),
                            repeat_count: draft.repeat_count,
                            actions: draft.actions.clone(),
                            created_at: draft.created_at.clone(),
                            updated_at: draft.updated_at.clone(),
                        };
                        draft.json_text = naive.to_json();
                    }
                    ui.label(
                        RichText::new(
                            "Full macro JSON (validated with villadion-macro/v1 rules on apply)",
                        )
                        .size(11.0)
                        .color(colors.muted),
                    );
                    ui.add(
                        egui::TextEdit::multiline(&mut draft.json_text)
                            .code_editor()
                            .desired_rows(18)
                            .desired_width(f32::INFINITY),
                    );
                    apply_json = ui.button("Apply JSON").clicked();
                } else {
                    let mut move_up: Option<usize> = None;
                    let mut move_down: Option<usize> = None;
                    let mut remove: Option<usize> = None;
                    for (index, action) in draft.actions.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{:02}", index + 1))
                                    .color(colors.muted)
                                    .monospace(),
                            );
                            let (title, detail) = action_label(action);
                            ui.label(RichText::new(format!("{title} - {detail}")).size(12.0));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button("X")
                                        .on_hover_text("Remove action")
                                        .clicked()
                                    {
                                        remove = Some(index);
                                    }
                                    if ui
                                        .add_enabled(
                                            index + 1 < draft.actions.len(),
                                            egui::Button::new("v").small(),
                                        )
                                        .clicked()
                                    {
                                        move_down = Some(index);
                                    }
                                    if ui
                                        .add_enabled(index > 0, egui::Button::new("^").small())
                                        .clicked()
                                    {
                                        move_up = Some(index);
                                    }
                                },
                            );
                        });
                    }
                    if let Some(i) = move_up {
                        draft.actions.swap(i, i - 1);
                    }
                    if let Some(i) = move_down {
                        draft.actions.swap(i, i + 1);
                    }
                    if let Some(i) = remove {
                        draft.actions.remove(i);
                    }

                    ui.separator();
                    ui.label(RichText::new("Add action").strong().size(12.0));
                    new_action_form(&mut app.new_action, ui, colors, &profiles, &templates);

                    ui.separator();
                    let can_add = draft.actions.len() < 200;
                    ui.horizontal(|ui| {
                        add_action = ui
                            .add_enabled(can_add, egui::Button::new("Add action"))
                            .clicked();
                        save_macro = ui.button(RichText::new("Save macro").strong()).clicked();
                    });
                }

                if apply_json {
                    match Macro::from_json(&draft.json_text) {
                        Ok(model) => {
                            draft = crate::app::MacroDraft::from_macro(&model);
                            app.info("JSON applied");
                        }
                        Err(err) => app.error(format!("Invalid macro JSON: {err}")),
                    }
                }
                if add_action {
                    let index = draft.actions.len();
                    match app.new_action.build(false, index) {
                        Ok(action) => {
                            draft.actions.push(action);
                            app.info("Action added");
                        }
                        Err(err) => app.error(err),
                    }
                }
                if save_macro {
                    match draft.to_macro() {
                        Ok(model) => {
                            let saved = app.macro_repo.as_ref().map(|repo| repo.save(&model));
                            match saved {
                                Some(Ok(_)) => {
                                    app.reload_macros();
                                    app.selected_macro = Some(model.id.clone());
                                    app.run_macro_id = Some(model.id.clone());
                                    draft = crate::app::MacroDraft::from_macro(&model);
                                    app.info(format!("Macro '{}' saved", model.name));
                                }
                                Some(Err(err)) => app.error(format!("Could not save: {err}")),
                                None => app.error("Macro repository is not open"),
                            }
                        }
                        Err(err) => app.error(format!("Macro is not valid: {err}")),
                    }
                }
                app.draft = Some(draft);
            });
    });
}

fn new_action_form(
    form: &mut NewActionForm,
    ui: &mut egui::Ui,
    colors: crate::theme::Palette,
    profiles: &[String],
    templates: &[String],
) {
    let kind = ACTION_KINDS[form.kind.min(ACTION_KINDS.len() - 1)];
    egui::ComboBox::from_id_salt("new_action_kind")
        .selected_text(kind)
        .width(220.0)
        .show_ui(ui, |ui| {
            for (index, name) in ACTION_KINDS.iter().enumerate() {
                ui.selectable_value(&mut form.kind, index, *name);
            }
        });
    egui::Grid::new("new_action_params")
        .num_columns(2)
        .spacing([12.0, 5.0])
        .show(ui, |ui| match kind {
            "key" => {
                ui.label("Key");
                ui.add(egui::TextEdit::singleline(&mut form.key).desired_width(70.0));
                ui.end_row();
                ui.label("Mode");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut form.mode_hold, false, "tap");
                    ui.selectable_value(&mut form.mode_hold, true, "hold");
                });
                ui.end_row();
                if form.mode_hold {
                    ui.label("Hold min / max (s)");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut form.duration_min)
                                .speed(0.05)
                                .range(0.01..=600.0),
                        );
                        ui.label("to");
                        ui.add(
                            egui::DragValue::new(&mut form.duration_max)
                                .speed(0.05)
                                .range(0.01..=600.0),
                        );
                    });
                    ui.end_row();
                }
            }
            "wait" => {
                ui.label("Wait min / max (s)");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut form.wait_min)
                            .speed(0.05)
                            .range(0.0..=3600.0),
                    );
                    ui.label("to");
                    ui.add(
                        egui::DragValue::new(&mut form.wait_max)
                            .speed(0.05)
                            .range(0.0..=3600.0),
                    );
                });
                ui.end_row();
            }
            "mouse_click" => {
                ui.label("Button");
                egui::ComboBox::from_id_salt("new_action_button")
                    .selected_text(form.button.clone())
                    .show_ui(ui, |ui| {
                        for button in ["left", "right", "middle"] {
                            ui.selectable_value(&mut form.button, button.to_string(), button);
                        }
                    });
                ui.end_row();
                ui.label("Clicks");
                ui.add(
                    egui::DragValue::new(&mut form.clicks)
                        .speed(1.0)
                        .range(1..=5),
                );
                ui.end_row();
            }
            "repeat" => {
                ui.label("Repeat next action");
                ui.add(
                    egui::DragValue::new(&mut form.repeat_count)
                        .speed(1.0)
                        .range(1..=10000),
                );
                ui.label("times");
                ui.end_row();
            }
            "image_condition" => {
                ui.label("Template");
                egui::ComboBox::from_id_salt("new_action_template")
                    .selected_text(if form.template.is_empty() {
                        "(choose)".to_string()
                    } else {
                        form.template.clone()
                    })
                    .width(200.0)
                    .show_ui(ui, |ui| {
                        for name in templates {
                            ui.selectable_value(&mut form.template, name.clone(), name.clone());
                        }
                    });
                ui.end_row();
                ui.label("Threshold / timeout");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut form.threshold)
                            .speed(0.01)
                            .range(0.30..=0.99),
                    );
                    ui.add(
                        egui::DragValue::new(&mut form.timeout)
                            .speed(0.5)
                            .range(0.0..=600.0),
                    );
                    ui.label("s");
                });
                ui.end_row();
                ui.label("When found");
                ui.checkbox(&mut form.on_found_click, "Click the match (else continue)");
                ui.end_row();
                ui.label("When missing");
                ui.checkbox(
                    &mut form.on_not_found_skip,
                    "Skip next action (else stop macro)",
                );
                ui.end_row();
                if templates.is_empty() {
                    ui.label(
                        RichText::new("No templates imported yet.")
                            .size(11.0)
                            .color(colors.warning),
                    );
                    ui.end_row();
                }
            }
            "stop" => {
                ui.label("Ends the run cleanly.");
                ui.end_row();
            }
            "detect_color" => {
                ui.label("Color profile");
                profile_combo(ui, "new_action_profile", &mut form.profile, profiles);
                ui.end_row();
            }
            "wait_color_appears" | "wait_color_disappears" | "wait_tracking_id" => {
                ui.label("Color profile");
                profile_combo(ui, "new_action_profile", &mut form.profile, profiles);
                ui.end_row();
                if kind == "wait_tracking_id" {
                    ui.label("Tracking id");
                    ui.add(
                        egui::DragValue::new(&mut form.tracking_id)
                            .speed(1.0)
                            .range(1..=1_000_000_000),
                    );
                    ui.end_row();
                }
                ui.label("Timeout (s)");
                ui.add(
                    egui::DragValue::new(&mut form.timeout)
                        .speed(0.5)
                        .range(0.0..=600.0),
                );
                ui.end_row();
                ui.label("On timeout");
                branch_combo(ui, "new_action_on_timeout", &mut form.on_timeout);
                ui.end_row();
            }
            "check_detection_status" => {
                ui.label("Template (optional)");
                egui::ComboBox::from_id_salt("new_action_check_template")
                    .selected_text(if form.check_template.is_empty() {
                        "(none)".to_string()
                    } else {
                        form.check_template.clone()
                    })
                    .width(200.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut form.check_template, String::new(), "(none)");
                        for name in templates {
                            ui.selectable_value(
                                &mut form.check_template,
                                name.clone(),
                                name.clone(),
                            );
                        }
                    });
                ui.end_row();
                ui.label("Color profile (optional)");
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("new_action_check_profile")
                        .selected_text(if form.check_profile.is_empty() {
                            "(none)".to_string()
                        } else {
                            form.check_profile.clone()
                        })
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut form.check_profile, String::new(), "(none)");
                            for name in profiles {
                                ui.selectable_value(
                                    &mut form.check_profile,
                                    name.clone(),
                                    name.clone(),
                                );
                            }
                        });
                });
                ui.end_row();
                ui.label("Minimum confidence");
                ui.add(
                    egui::DragValue::new(&mut form.min_confidence)
                        .speed(0.01)
                        .range(0.0..=1.0),
                );
                ui.end_row();
                ui.label("If detected");
                branch_combo(ui, "new_action_on_detected", &mut form.on_detected);
                ui.end_row();
                ui.label("If not detected");
                branch_combo(ui, "new_action_on_not_detected", &mut form.on_not_detected);
                ui.end_row();
            }
            _ => {}
        });
    let _ = format_action_line(0, &Action::Stop);
}

fn profile_combo(ui: &mut egui::Ui, id: &str, value: &mut String, profiles: &[String]) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(if value.is_empty() {
            "(choose profile)".to_string()
        } else {
            value.clone()
        })
        .width(200.0)
        .show_ui(ui, |ui| {
            for name in profiles {
                ui.selectable_value(value, name.clone(), name.clone());
            }
        });
}

fn branch_combo(ui: &mut egui::Ui, id: &str, value: &mut usize) {
    let labels = ["continue", "skip_next", "stop"];
    egui::ComboBox::from_id_salt(id)
        .selected_text(labels[(*value).min(2)])
        .show_ui(ui, |ui| {
            for (index, label) in labels.iter().enumerate() {
                ui.selectable_value(value, index, *label);
            }
        });
    let _ = branch_index;
}

// --------------------------------------------------------------------- Vision

fn set_preview_pixel(rgb: &mut [u8], width: usize, height: usize, x: i32, y: i32, color: [u8; 3]) {
    if x < 0 || y < 0 || x as usize >= width || y as usize >= height {
        return;
    }
    let index = (y as usize * width + x as usize) * 3;
    if index + 2 < rgb.len() {
        rgb[index..index + 3].copy_from_slice(&color);
    }
}

/// Build the RGB bytes for one preview mode and a short status line.
fn build_color_preview(
    frame: &villadion_core::Frame,
    profile: Option<&color_tracking::ColorProfile>,
    mode: usize,
) -> (Vec<u8>, String) {
    match mode {
        1 => match profile {
            Some(profile) => {
                let (mask, (ox, oy)) = color_tracking::mask_image(frame, profile);
                let (x0, y0, rw, rh) = match profile.roi {
                    Some([rx, ry, rw, rh]) => {
                        let x0 = rx.clamp(0, frame.width as i32);
                        let y0 = ry.clamp(0, frame.height as i32);
                        let x1 = (rx + rw).clamp(x0, frame.width as i32);
                        let y1 = (ry + rh).clamp(y0, frame.height as i32);
                        (x0, y0, (x1 - x0).max(1) as usize, (y1 - y0).max(1) as usize)
                    }
                    None => (0, 0, frame.width as usize, frame.height as usize),
                };
                let mut rgb = vec![0u8; frame.width as usize * frame.height as usize * 3];
                for row in 0..rh {
                    for col in 0..rw {
                        let value = mask.get(row * rw + col).copied().unwrap_or(0);
                        set_preview_pixel(
                            &mut rgb,
                            frame.width as usize,
                            frame.height as usize,
                            x0 + col as i32,
                            y0 + row as i32,
                            [value, value, value],
                        );
                    }
                }
                (
                    rgb,
                    format!(
                        "Mask for '{}' in region {}x{} at ({}, {})",
                        profile.name, rw, rh, ox, oy
                    ),
                )
            }
            None => (
                frame.rgb.clone(),
                "Select or create a color profile first.".into(),
            ),
        },
        2 => match profile {
            Some(profile) => {
                let mut tracker = color_tracking::ColorTracker::new(profile.clone());
                let result = tracker.process(frame, Instant::now());
                let mut rgb = frame.rgb.clone();
                let width = frame.width as usize;
                let height = frame.height as usize;
                let mut ids = Vec::new();
                for object in &result.objects {
                    ids.push(format!(
                        "{} at ({},{})",
                        object.tracking_id, object.centroid.x, object.centroid.y
                    ));
                    let left = object.rect.x;
                    let top = object.rect.y;
                    let right = object.rect.x + object.rect.width as i32 - 1;
                    let bottom = object.rect.y + object.rect.height as i32 - 1;
                    for x in left..=right {
                        set_preview_pixel(&mut rgb, width, height, x, top, [0, 255, 0]);
                        set_preview_pixel(&mut rgb, width, height, x, bottom, [0, 255, 0]);
                    }
                    for y in top..=bottom {
                        set_preview_pixel(&mut rgb, width, height, left, y, [0, 255, 0]);
                        set_preview_pixel(&mut rgb, width, height, right, y, [0, 255, 0]);
                    }
                    let cx = object.centroid.x;
                    let cy = object.centroid.y;
                    for delta in -3..=3 {
                        set_preview_pixel(&mut rgb, width, height, cx + delta, cy, [255, 255, 0]);
                        set_preview_pixel(&mut rgb, width, height, cx, cy + delta, [255, 255, 0]);
                    }
                }
                let id_text = if ids.is_empty() {
                    "-".to_string()
                } else {
                    ids.join(", ")
                };
                (
                    rgb,
                    format!(
                        "{} object(s) {}; processing {:.2} ms",
                        result.objects.len(),
                        id_text,
                        result.processing_ms
                    ),
                )
            }
            None => (
                frame.rgb.clone(),
                "Select or create a color profile first.".into(),
            ),
        },
        _ => (
            frame.rgb.clone(),
            format!("Frame #{} ({}x{})", frame.id, frame.width, frame.height),
        ),
    }
}

fn color_tracking_preview(app: &mut VilladionApp, ui: &mut egui::Ui) {
    let colors = app.colors;
    egui::Frame::default()
        .fill(colors.panel)
        .stroke(egui::Stroke::new(1.0_f32, colors.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Color tracking preview")
                        .strong()
                        .size(14.0)
                        .color(colors.accent),
                );
                ui.separator();
                let modes = ["Original screenshot", "Color mask", "Detection overlay"];
                egui::ComboBox::from_id_salt("preview_mode_select")
                    .selected_text(modes[app.preview_mode.min(2)])
                    .width(170.0)
                    .show_ui(ui, |ui| {
                        for (index, label) in modes.iter().enumerate() {
                            ui.selectable_value(&mut app.preview_mode, index, *label);
                        }
                    });
                ui.checkbox(&mut app.preview_enabled, "Live");
                if ui.button("Refresh frame").clicked() {
                    app.preview_texture = None;
                    app.preview_last = Instant::now() - Duration::from_secs(1);
                }
            });
            let due = app.preview_enabled
                && (app.preview_texture.is_none()
                    || app.preview_last.elapsed() >= Duration::from_millis(200));
            if due {
                let profile: Option<color_tracking::ColorProfile> =
                    if let Some(draft) = &app.profile_draft {
                        draft.build().ok()
                    } else if let Some(id) = &app.selected_profile {
                        let core = app.controller.core();
                        let loaded = core.fusion().profile_store().load(id).ok().flatten();
                        loaded
                    } else {
                        None
                    };
                let core = app.controller.core();
                if let Some(frame) = core.latest_frame() {
                    let (rgb, info) =
                        build_color_preview(&frame, profile.as_ref(), app.preview_mode);
                    let image = egui::ColorImage::from_rgb(
                        [frame.width as usize, frame.height as usize],
                        &rgb,
                    );
                    app.preview_texture = Some(ui.ctx().load_texture(
                        format!("villadion-preview-{}", frame.id),
                        image,
                        egui::TextureOptions::NEAREST,
                    ));
                    app.preview_info = info;
                    app.preview_frame = Some(frame);
                    app.preview_last = Instant::now();
                } else {
                    app.preview_info =
                        "No captured frame yet (capture source is off or slow).".into();
                }
            }
            if !app.preview_info.is_empty() {
                ui.label(
                    RichText::new(app.preview_info.clone())
                        .size(11.0)
                        .color(colors.muted),
                );
            }
            let texture = app
                .preview_texture
                .as_ref()
                .map(|texture| (texture.id(), texture.size_vec2()));
            if let Some((texture_id, size_vec)) = texture {
                let scale = (640.0_f32 / size_vec.x.max(1.0)).clamp(0.05, 1.0);
                let size = egui::vec2(size_vec.x * scale, size_vec.y * scale);
                let response =
                    ui.add(egui::Image::new((texture_id, size)).sense(egui::Sense::click()));
                if response.clicked() {
                    let picked = response.interact_pointer_pos().and_then(|pos| {
                        let rx = (pos.x - response.rect.min.x) / response.rect.width().max(1.0);
                        let ry = (pos.y - response.rect.min.y) / response.rect.height().max(1.0);
                        app.preview_frame.as_ref().map(|frame| {
                            let x = ((rx.clamp(0.0, 0.999) * frame.width as f32) as u32)
                                .min(frame.width.saturating_sub(1));
                            let y = ((ry.clamp(0.0, 0.999) * frame.height as f32) as u32)
                                .min(frame.height.saturating_sub(1));
                            (frame.pixel(x, y), x, y)
                        })
                    });
                    if let Some((rgb, x, y)) = picked {
                        let hex = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
                        app.new_profile_hex = hex.clone();
                        if let Some(draft) = app.profile_draft.as_mut() {
                            draft.hex = hex.clone();
                        }
                        app.info(format!("Eyedropper picked {hex} at ({x}, {y})"));
                    }
                }
                ui.label(
                    RichText::new("Click the preview to pick a pixel colour (eyedropper).")
                        .size(10.0)
                        .color(colors.muted),
                );
            } else if !app.preview_enabled {
                ui.label(
                    RichText::new("Preview is off. Turn on 'Live' or click 'Refresh frame'.")
                        .size(11.0)
                        .color(colors.muted),
                );
            }
        });
    ui.add_space(8.0);
}

pub fn image_recognition(app: &mut VilladionApp, ui: &mut egui::Ui) {
    let colors = app.colors;
    color_tracking_preview(app, ui);
    ui.columns(2, |columns| {
        // Template matching card
        egui::Frame::default()
            .fill(colors.panel)
            .stroke(egui::Stroke::new(1.0_f32, colors.border))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(12))
            .show(&mut columns[0], |ui| {
                ui.label(
                    RichText::new("Template matching")
                        .strong()
                        .size(14.0)
                        .color(colors.accent),
                );
                let templates = app.status.templates.clone();
                for name in &templates {
                    if ui
                        .selectable_label(
                            app.selected_template.as_deref() == Some(name.as_str()),
                            name,
                        )
                        .clicked()
                    {
                        app.selected_template = Some(name.clone());
                        app.test_template = name.clone();
                    }
                }
                if templates.is_empty() {
                    ui.label(
                        RichText::new("No templates yet.")
                            .size(11.0)
                            .color(colors.muted),
                    );
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Import from:");
                    ui.add(
                        egui::TextEdit::singleline(&mut app.template_import_path)
                            .desired_width(170.0)
                            .hint_text("/path/to/image.png"),
                    );
                    if ui.button("Import").clicked() {
                        let path = app.template_import_path.trim().to_string();
                        if path.is_empty() {
                            app.template_message = "Enter the path of an image file".into();
                        } else {
                            let core = app.controller.core();
                            let mut library = core.fusion().template_library();
                            match library.import(Path::new(&path), None, false) {
                                Ok(name) => {
                                    app.template_message = format!("Imported '{name}'");
                                    app.selected_template = Some(name.clone());
                                    app.test_template = name;
                                }
                                Err(err) => app.template_message = format!("Import failed: {err}"),
                            }
                        }
                    }
                });
                if !app.template_message.is_empty() {
                    ui.label(
                        RichText::new(app.template_message.clone())
                            .size(11.0)
                            .color(colors.muted),
                    );
                }
                ui.horizontal(|ui| {
                    let can_delete = app.selected_template.is_some();
                    if ui
                        .add_enabled(can_delete, egui::Button::new("Delete selected template"))
                        .clicked()
                    {
                        if let Some(name) = app.selected_template.clone() {
                            let core = app.controller.core();
                            let mut library = core.fusion().template_library();
                            match library.remove(&name) {
                                Ok(()) => {
                                    app.selected_template = None;
                                    app.template_message = format!("Deleted '{name}'");
                                }
                                Err(err) => app.template_message = format!("Delete failed: {err}"),
                            }
                        }
                    }
                });
                ui.separator();
                ui.label(RichText::new("Test").strong().size(12.0));
                ui.horizontal(|ui| {
                    ui.label("Template");
                    egui::ComboBox::from_id_salt("test_template_select")
                        .selected_text(if app.test_template.is_empty() {
                            "(choose)".to_string()
                        } else {
                            app.test_template.clone()
                        })
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for name in &templates {
                                ui.selectable_value(
                                    &mut app.test_template,
                                    name.clone(),
                                    name.clone(),
                                );
                            }
                        });
                    ui.label("Threshold");
                    ui.add(
                        egui::DragValue::new(&mut app.test_threshold)
                            .speed(0.01)
                            .range(0.30..=0.99),
                    );
                });
                ui.horizontal(|ui| {
                    if ui.button("Test template match").clicked() {
                        if app.test_template.is_empty() {
                            app.error("Choose a template to test");
                        } else {
                            let result = app
                                .controller
                                .core()
                                .fusion()
                                .template_match(&app.test_template, app.test_threshold);
                            app.test_result = Some(result);
                        }
                    }
                    if ui.button("Test fused (template + profile)").clicked() {
                        if app.test_template.is_empty() || app.test_profile.is_empty() {
                            app.error("Choose a template and a color profile for the fused test");
                        } else {
                            let result = app.controller.core().fusion().fused_detect(
                                &app.test_template,
                                app.test_threshold,
                                &app.test_profile,
                            );
                            app.fusion_result = Some(result);
                        }
                    }
                });
                if let Some(result) = &app.test_result {
                    ui.separator();
                    show_detection(ui, colors, result);
                }
                if let Some(result) = &app.fusion_result {
                    ui.separator();
                    ui.label(RichText::new("Fused result").strong().size(12.0));
                    show_detection(ui, colors, result);
                }
            });

        // Color tracking card
        egui::Frame::default()
            .fill(colors.panel)
            .stroke(egui::Stroke::new(1.0_f32, colors.border))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(12))
            .show(&mut columns[1], |ui| {
                ui.label(
                    RichText::new("Color tracking")
                        .strong()
                        .size(14.0)
                        .color(colors.accent),
                );
                let listed: Vec<color_tracking::ColorProfile> = {
                    let core = app.controller.core();
                    let mut store = core.fusion().profile_store();
                    store.list()
                };
                for profile in &listed {
                    let label = format!("{}  ({})", profile.name, profile.label());
                    if ui
                        .selectable_label(
                            app.selected_profile.as_deref() == Some(profile.id.as_str()),
                            label,
                        )
                        .clicked()
                    {
                        app.selected_profile = Some(profile.id.clone());
                        app.test_profile = profile.name.clone();
                        app.profile_draft = Some(ProfileDraft::from_profile(profile));
                    }
                }
                if listed.is_empty() {
                    ui.label(
                        RichText::new("No color profiles yet. Create one below.")
                            .size(11.0)
                            .color(colors.muted),
                    );
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("New profile:");
                    ui.add(
                        egui::TextEdit::singleline(&mut app.new_profile_name)
                            .desired_width(130.0)
                            .hint_text("name"),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.new_profile_hex)
                            .desired_width(80.0)
                            .hint_text("#rrggbb"),
                    );
                    if ui.button("Create").clicked() {
                        match parse_hex(&app.new_profile_hex) {
                            Some(rgb) => match color_tracking::ColorProfile::new(
                                app.new_profile_name.trim(),
                                rgb,
                            ) {
                                Ok(profile) => {
                                    app.profile_draft = Some(ProfileDraft::from_profile(&profile));
                                    app.selected_profile = Some(profile.id.clone());
                                    app.new_profile_name.clear();
                                }
                                Err(err) => app.error(format!("Invalid profile: {err}")),
                            },
                            None => app.error("Colour must be a #rrggbb hex value"),
                        }
                    }
                });
                if let Some(draft) = app.profile_draft.as_mut() {
                    ui.separator();
                    egui::Grid::new("profile_grid")
                        .num_columns(2)
                        .spacing([10.0, 5.0])
                        .show(ui, |ui| {
                            ui.label("Name");
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.name).desired_width(170.0),
                            );
                            ui.end_row();
                            ui.label("Colour hex");
                            ui.add(egui::TextEdit::singleline(&mut draft.hex).desired_width(90.0));
                            ui.end_row();
                            ui.label("Hue/S/V spread");
                            ui.add(
                                egui::DragValue::new(&mut draft.spread)
                                    .speed(1.0)
                                    .range(0..=90),
                            );
                            ui.end_row();
                            ui.label("Min / max area (px)");
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut draft.min_area)
                                        .speed(1.0)
                                        .range(1..=20_000_000),
                                );
                                ui.add(
                                    egui::DragValue::new(&mut draft.max_area)
                                        .speed(1.0)
                                        .range(1..=200_000_000),
                                );
                            });
                            ui.end_row();
                            ui.label("Aspect ratio min / max");
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut draft.min_aspect)
                                        .speed(0.01)
                                        .range(0.01..=100.0),
                                );
                                ui.add(
                                    egui::DragValue::new(&mut draft.max_aspect)
                                        .speed(0.01)
                                        .range(0.01..=100.0),
                                );
                            });
                            ui.end_row();
                            ui.label("Morphology kernel (0 = off)");
                            ui.add(
                                egui::DragValue::new(&mut draft.morphology)
                                    .speed(1.0)
                                    .range(0..=5),
                            );
                            ui.end_row();
                            ui.label("Loss / reacquire (s)");
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut draft.max_age)
                                        .speed(0.05)
                                        .range(0.05..=10.0),
                                );
                                ui.add(
                                    egui::DragValue::new(&mut draft.reacquire)
                                        .speed(0.05)
                                        .range(0.1..=30.0),
                                );
                            });
                            ui.end_row();
                            ui.label("FPS");
                            ui.add(
                                egui::DragValue::new(&mut draft.fps)
                                    .speed(0.5)
                                    .range(1.0..=60.0),
                            );
                            ui.end_row();
                            ui.label("Region of interest");
                            ui.checkbox(&mut draft.roi_enabled, "Limit search area");
                            ui.end_row();
                            if draft.roi_enabled {
                                ui.label("x / y / w / h");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut draft.roi_x)
                                            .speed(1.0)
                                            .range(0..=100_000),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut draft.roi_y)
                                            .speed(1.0)
                                            .range(0..=100_000),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut draft.roi_w)
                                            .speed(1.0)
                                            .range(0..=100_000),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut draft.roi_h)
                                            .speed(1.0)
                                            .range(0..=100_000),
                                    );
                                });
                                ui.end_row();
                            }
                        });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(RichText::new("Save profile").strong()).clicked() {
                            let built = app.profile_draft.as_ref().map(ProfileDraft::build);
                            match built {
                                Some(Ok(profile)) => {
                                    let result = app
                                        .controller
                                        .core()
                                        .fusion()
                                        .profile_store()
                                        .save(&profile);
                                    match result {
                                        Ok(_) => {
                                            app.controller.core().fusion().invalidate_profiles();
                                            app.selected_profile = Some(profile.id.clone());
                                            app.test_profile = profile.name.clone();
                                            app.info(format!("Profile '{}' saved", profile.name));
                                        }
                                        Err(err) => {
                                            app.error(format!("Could not save profile: {err}"))
                                        }
                                    }
                                }
                                Some(Err(err)) => app.error(format!("Invalid profile: {err}")),
                                None => {}
                            }
                        }
                        if ui.button("Delete").clicked() {
                            if let Some(id) = app.selected_profile.clone() {
                                let result =
                                    app.controller.core().fusion().profile_store().delete(&id);
                                match result {
                                    Ok(_) => {
                                        app.controller.core().fusion().invalidate_profiles();
                                        app.selected_profile = None;
                                        app.profile_draft = None;
                                        app.info("Profile deleted");
                                    }
                                    Err(err) => {
                                        app.error(format!("Could not delete profile: {err}"))
                                    }
                                }
                            }
                        }
                        if ui.button("Test color detection").clicked() {
                            let target = app
                                .profile_draft
                                .as_ref()
                                .map(|d| d.name.clone())
                                .filter(|name| !name.is_empty())
                                .unwrap_or_else(|| app.test_profile.clone());
                            if target.is_empty() {
                                app.error("Choose or enter a profile to test");
                            } else {
                                let saved = app.profile_draft.as_ref().map(ProfileDraft::build);
                                if let Some(Ok(profile)) = saved {
                                    let _ = app
                                        .controller
                                        .core()
                                        .fusion()
                                        .profile_store()
                                        .save(&profile);
                                    app.controller.core().fusion().invalidate_profiles();
                                }
                                let result = app.controller.core().fusion().color_detect(&target);
                                app.test_result = Some(result);
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Profile JSON path");
                        ui.add(
                            egui::TextEdit::singleline(&mut app.profile_path)
                                .desired_width(190.0)
                                .hint_text("/path/to/profile.json"),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        let built = app
                            .profile_draft
                            .as_ref()
                            .and_then(|draft| draft.build().ok());
                        if ui.button("Duplicate").clicked() {
                            if let Some(profile) = &built {
                                let core = app.controller.core();
                                let result = core.fusion().profile_store().duplicate(profile);
                                drop(core);
                                match result {
                                    Ok(clone) => {
                                        app.controller.core().fusion().invalidate_profiles();
                                        app.selected_profile = Some(clone.id.clone());
                                        app.test_profile = clone.name.clone();
                                        app.profile_draft =
                                            Some(ProfileDraft::from_profile(&clone));
                                        app.info(format!("Profile '{}' duplicated", clone.name));
                                    }
                                    Err(err) => {
                                        app.error(format!("Could not duplicate profile: {err}"))
                                    }
                                }
                            } else {
                                app.error("Select a profile to duplicate");
                            }
                        }
                        if ui.button("Import JSON").clicked() {
                            let path = app.profile_path.trim().to_string();
                            if path.is_empty() {
                                app.error("Enter the path of a profile JSON file");
                            } else {
                                let core = app.controller.core();
                                let result =
                                    core.fusion().profile_store().import_file(Path::new(&path));
                                drop(core);
                                match result {
                                    Ok(profile) => {
                                        app.controller.core().fusion().invalidate_profiles();
                                        app.selected_profile = Some(profile.id.clone());
                                        app.test_profile = profile.name.clone();
                                        app.profile_draft =
                                            Some(ProfileDraft::from_profile(&profile));
                                        app.info(format!("Profile '{}' imported", profile.name));
                                    }
                                    Err(err) => app.error(format!("Import failed: {err}")),
                                }
                            }
                        }
                        if ui.button("Export JSON").clicked() {
                            let path = app.profile_path.trim().to_string();
                            if path.is_empty() {
                                app.error("Enter a path for the exported profile JSON file");
                            } else if let Some(profile) = &built {
                                let core = app.controller.core();
                                let result = core
                                    .fusion()
                                    .profile_store()
                                    .export_file(profile, Path::new(&path));
                                drop(core);
                                match result {
                                    Ok(()) => app.info(format!("Profile exported to {path}")),
                                    Err(err) => app.error(format!("Export failed: {err}")),
                                }
                            } else {
                                app.error("Select a profile to export");
                            }
                        }
                    });
                }
                ui.separator();
                ui.label(
                    RichText::new("Test profile for fused detection")
                        .size(11.0)
                        .color(colors.muted),
                );
                egui::ComboBox::from_id_salt("test_profile_select")
                    .selected_text(if app.test_profile.is_empty() {
                        "(choose)".to_string()
                    } else {
                        app.test_profile.clone()
                    })
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for profile in &listed {
                            ui.selectable_value(
                                &mut app.test_profile,
                                profile.name.clone(),
                                profile.name.clone(),
                            );
                        }
                    });
            });
    });
}

// --------------------------------------------------------------------- Statistics

pub fn statistics_page(app: &mut VilladionApp, ui: &mut egui::Ui) {
    let colors = app.colors;
    let summary = app.status.stats_summary.clone();
    card(colors, ui, "Run summary", |ui| {
        ui.horizontal_wrapped(|ui| {
            stat_box(ui, colors, "Total runs", &summary.total_runs.to_string());
            stat_box(ui, colors, "Completed", &summary.completed.to_string());
            stat_box(ui, colors, "Stopped", &summary.stopped.to_string());
            stat_box(ui, colors, "Cancelled", &summary.cancelled.to_string());
            stat_box(
                ui,
                colors,
                "Emergency stops",
                &summary.emergency_stopped.to_string(),
            );
            stat_box(ui, colors, "Failed", &summary.failed.to_string());
            stat_box(
                ui,
                colors,
                "Total actions",
                &summary.total_actions.to_string(),
            );
            stat_box(
                ui,
                colors,
                "Skipped actions",
                &summary.total_skipped_actions.to_string(),
            );
            stat_box(
                ui,
                colors,
                "Recovery attempts",
                &summary.total_recovery_attempts.to_string(),
            );
            stat_box(
                ui,
                colors,
                "Total errors",
                &summary.total_errors.to_string(),
            );
            stat_box(
                ui,
                colors,
                "Average duration",
                &format!("{:.1} s", summary.average_duration_seconds),
            );
        });
    });
    ui.add_space(8.0);
    card(colors, ui, "Live detection metrics", |ui| {
        if let Some(m) = app.status.metrics.clone() {
            ui.label(format!(
                "Detection evaluations: {}",
                m.detection_evaluations
            ));
            ui.label(format!(
                "Detection success rate: {:.1}%",
                m.detection_success_rate * 100.0
            ));
            ui.label(format!(
                "Average processing latency: {:.2} ms",
                m.avg_processing_time_ms
            ));
            ui.label(format!(
                "Frame acquisition rate: {:.1} fps",
                m.frame_acquisition_fps
            ));
            ui.label(format!(
                "Frames captured: {} | dropped: {} | stale rejected: {}",
                m.frames_captured, m.frames_dropped, m.rejected_stale_frames
            ));
            ui.label(format!(
                "Current state: {} | worker: {}",
                m.macro_state.as_str(),
                m.worker_status
            ));
            ui.label(format!(
                "Current run duration: {:.1} s | actions: {} | errors: {}",
                m.execution_duration_seconds, m.actions_executed, m.run_errors
            ));
        }
    });
    ui.add_space(8.0);
    card(colors, ui, "Run history", |ui| {
        let records = app.controller.core().statistics().records();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} recorded run(s), newest first", records.len()))
                    .size(11.0)
                    .color(colors.muted),
            );
            let can_clear = !records.is_empty();
            if ui
                .add_enabled(can_clear, egui::Button::new("Clear history"))
                .clicked()
            {
                app.controller.core().statistics().clear();
                app.info("Statistics cleared");
            }
        });
        if records.is_empty() {
            ui.label("No runs recorded yet. Start a macro on the Dashboard.");
            return;
        }
        egui::Grid::new("history_grid")
            .num_columns(7)
            .striped(true)
            .spacing([14.0, 4.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Macro").strong());
                ui.label(RichText::new("Status").strong());
                ui.label(RichText::new("Cycles").strong());
                ui.label(RichText::new("Actions").strong());
                ui.label(RichText::new("Skipped").strong());
                ui.label(RichText::new("Duration").strong());
                ui.label(RichText::new("Reason").strong());
                ui.end_row();
                for record in records.iter().rev().take(100) {
                    ui.label(&record.macro_name);
                    let color = match record.status {
                        macro_engine::RunStatus::Completed => colors.success,
                        macro_engine::RunStatus::Failed
                        | macro_engine::RunStatus::EmergencyStopped => colors.danger,
                        _ => colors.warning,
                    };
                    ui.colored_label(color, format!("{:?}", record.status));
                    ui.label(record.cycles.to_string());
                    ui.label(record.actions_executed.to_string());
                    ui.label(record.skipped_actions.to_string());
                    ui.label(format!("{:.1} s", record.duration_seconds));
                    ui.label(&record.reason);
                    ui.end_row();
                }
            });
    });
}

fn stat_box(ui: &mut egui::Ui, colors: crate::theme::Palette, label: &str, value: &str) {
    egui::Frame::default()
        .fill(colors.accent_soft.linear_multiply(0.45_f32))
        .stroke(egui::Stroke::new(1.0_f32, colors.border))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(value).strong().size(18.0).color(colors.text));
                ui.label(RichText::new(label).size(10.0).color(colors.muted));
            });
        });
}

// --------------------------------------------------------------------- Settings

pub fn settings_page(app: &mut VilladionApp, ui: &mut egui::Ui) {
    let colors = app.colors;
    ui.columns(2, |columns| {
        // General settings
        egui::Frame::default()
            .fill(colors.panel)
            .stroke(egui::Stroke::new(1.0_f32, colors.border))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(12))
            .show(&mut columns[0], |ui| {
                ui.label(RichText::new("Application settings").strong().size(14.0).color(colors.accent));
                let s = &mut app.settings_draft;

                ui.label(RichText::new("Appearance").strong().size(12.0));
                egui::Grid::new("settings_appearance").num_columns(2).spacing([12.0, 5.0]).show(ui, |ui| {
                    ui.label("Theme");
                    egui::ComboBox::from_id_salt("theme_select")
                        .selected_text(s.theme.clone())
                        .show_ui(ui, |ui| {
                            for theme in THEMES {
                                ui.selectable_value(&mut s.theme, theme.to_string(), theme);
                            }
                        });
                    ui.end_row();
                    ui.label("Dark colours");
                    ui.checkbox(&mut s.ui.dark_theme, "Use the dark palette (off = light palette)");
                    ui.end_row();
                    ui.label("Page transitions");
                    ui.checkbox(&mut s.ui.page_transitions, "Animate page changes");
                    ui.end_row();
                });

                ui.separator();
                ui.label(RichText::new("Hotkeys").strong().size(12.0));
                ui.label(RichText::new(format!("Backend: {} | {}", app.status.hotkey_backend, app.status.hotkey_status)).size(11.0).color(colors.muted));
                egui::Grid::new("settings_hotkeys").num_columns(2).spacing([12.0, 5.0]).show(ui, |ui| {
                    for (label, slot) in [
                        ("Emergency stop", &mut s.hotkeys.emergency_stop),
                        ("Stop macro", &mut s.hotkeys.stop_macro),
                        ("Pause / Resume", &mut s.hotkeys.pause_resume),
                    ] {
                        ui.label(label);
                        egui::ComboBox::from_id_salt(format!("hotkey_{label}"))
                            .selected_text(slot.clone())
                            .show_ui(ui, |ui| {
                                for key in ALLOWED_HOTKEYS {
                                    ui.selectable_value(slot, key.to_string(), key);
                                }
                            });
                        ui.end_row();
                    }
                });

                ui.separator();
                ui.label(RichText::new("Automation").strong().size(12.0));
                egui::Grid::new("settings_automation").num_columns(2).spacing([12.0, 5.0]).show(ui, |ui| {
                    ui.label("Minimum input interval (ms)");
                    ui.add(egui::DragValue::new(&mut s.automation.min_input_interval_ms).speed(5.0).range(0..=5000));
                    ui.end_row();
                    ui.label("Maximum cycles per minute (0 = no limit)");
                    ui.add(egui::DragValue::new(&mut s.automation.max_cycles_per_minute).speed(1.0).range(0..=3600));
                    ui.end_row();
                    ui.label("Detection poll interval (ms)");
                    ui.add(egui::DragValue::new(&mut s.automation.detection_poll_interval_ms).speed(10.0).range(20..=5000));
                    ui.end_row();
                    ui.label("Scheduling precision (ms)");
                    ui.add(egui::DragValue::new(&mut s.automation.scheduling_precision_ms).speed(1.0).range(1..=50));
                    ui.end_row();
                });

                ui.separator();
                ui.label(RichText::new("Safety").strong().size(12.0));
                egui::Grid::new("settings_safety").num_columns(2).spacing([12.0, 5.0]).show(ui, |ui| {
                    ui.label("Start countdown (s)");
                    ui.add(egui::DragValue::new(&mut s.safety.start_countdown_seconds).speed(1.0).range(0..=10));
                    ui.end_row();
                    ui.label("Pause on focus loss");
                    ui.checkbox(&mut s.safety.pause_on_focus_loss, "Pause when the target window is not focused");
                    ui.end_row();
                    ui.label("Target window title");
                    ui.add(egui::TextEdit::singleline(&mut s.safety.target_window_title).desired_width(180.0));
                    ui.end_row();
                });

                ui.separator();
                ui.label(RichText::new("Image detection").strong().size(12.0));
                egui::Grid::new("settings_vision").num_columns(2).spacing([12.0, 5.0]).show(ui, |ui| {
                    ui.label("Template threshold");
                    ui.add(egui::DragValue::new(&mut s.image_detection.threshold).speed(0.01).range(0.30..=0.99));
                    ui.end_row();
                    ui.label("Detection timeout (s)");
                    ui.add(egui::DragValue::new(&mut s.image_detection.timeout_seconds).speed(0.1).range(0.0..=120.0));
                    ui.end_row();
                    ui.label("Frame maximum age (ms)");
                    ui.add(egui::DragValue::new(&mut s.image_detection.frame_max_age_ms).speed(10.0).range(50..=5000));
                    ui.end_row();
                    ui.label("Color capture FPS");
                    ui.add(egui::DragValue::new(&mut s.image_detection.color_fps).speed(0.5).range(1.0..=60.0));
                    ui.end_row();
                    ui.label("Test poll interval (ms)");
                    ui.add(egui::DragValue::new(&mut s.image_detection.test_poll_interval_ms).speed(10.0).range(50..=2000));
                    ui.end_row();
                    ui.label("Show preview");
                    ui.checkbox(&mut s.image_detection.show_preview, "Show the preview setting (see known limitations)");
                    ui.end_row();
                });

                ui.separator();
                ui.label(RichText::new("Logging and startup").strong().size(12.0));
                egui::Grid::new("settings_logging").num_columns(2).spacing([12.0, 5.0]).show(ui, |ui| {
                    ui.label("Log level (applies on next start)");
                    egui::ComboBox::from_id_salt("log_level_select")
                        .selected_text(s.logging.level.clone())
                        .show_ui(ui, |ui| {
                            for level in LOG_LEVELS {
                                ui.selectable_value(&mut s.logging.level, level.to_string(), level);
                            }
                        });
                    ui.end_row();
                    ui.label("File logging");
                    ui.checkbox(&mut s.logging.file_logging, "Write logs to the log file");
                    ui.end_row();
                    ui.label("Max log file (MB) / backups");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut s.logging.max_file_mb).speed(1.0).range(1..=50));
                        ui.add(egui::DragValue::new(&mut s.logging.backup_count).speed(1.0).range(1..=20));
                    });
                    ui.end_row();
                    ui.label("Verbose actions");
                    ui.checkbox(&mut s.logging.verbose_actions, "Log every key press and click");
                    ui.end_row();
                    ui.label("Backup on launch");
                    ui.checkbox(&mut s.startup.backup_on_launch, "Create an automatic backup before each run");
                    ui.end_row();
                    ui.label("Backup on exit");
                    ui.checkbox(&mut s.startup.backup_on_exit, "Create an automatic backup when the app exits");
                    ui.end_row();
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Save settings").strong()).clicked() {
                        app.save_settings();
                    }
                    if ui.button("Reset to defaults").clicked() {
                        let (clean, _) = sanitize_settings(&serde_json::to_value(AppSettings::default()).unwrap_or(serde_json::Value::Null));
                        app.settings_draft = clean.clone();
                        app.settings_draft.ui.last_page = app.page.label().to_string();
                        app.fishing = FishingForm::from_settings(&clean);
                        app.settings_message = "Defaults loaded into the form. Press Save settings to apply.".into();
                    }
                });
                if !app.settings_message.is_empty() {
                    ui.label(RichText::new(app.settings_message.clone()).size(11.0).color(colors.muted));
                }
                for note in &app.controller.load_report().notes {
                    ui.colored_label(colors.warning, format!("Load note: {note}"));
                }
                if let Some(copy) = &app.controller.load_report().corrupt_copy {
                    ui.colored_label(colors.warning, format!("Broken settings were preserved at {}", copy.display()));
                }
                ui.label(RichText::new(format!("Data folder: {}", app.controller.data_dir().display())).size(10.0).color(colors.muted));
            });

        // Backups + diagnostics console
        egui::Frame::default()
            .fill(colors.panel)
            .stroke(egui::Stroke::new(1.0_f32, colors.border))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(12))
            .show(&mut columns[1], |ui| {
                ui.label(RichText::new("Backups").strong().size(14.0).color(colors.accent));
                if ui.button("Create backup now").clicked() {
                    match app.controller.backup_now("manual") {
                        Ok(path) => app.info(format!("Backup created: {}", path.display())),
                        Err(err) => app.error(format!("Backup failed: {err}")),
                    }
                }
                let backups = app.controller.list_backups();
                if backups.is_empty() {
                    ui.label(RichText::new("No backups yet. A backup is created before each run and on exit (see Startup settings).").size(11.0).color(colors.muted));
                }
                let mut restore: Option<std::path::PathBuf> = None;
                for path in backups.iter().take(10) {
                    ui.horizontal(|ui| {
                        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("backup").to_string();
                        ui.label(RichText::new(name).size(11.0));
                        if ui.small_button("Restore").clicked() {
                            restore = Some(path.clone());
                        }
                    });
                }
                if let Some(path) = restore {
                    match app.controller.restore_backup(&path) {
                        Ok(()) => {
                            app.reload_macros();
                            app.settings_draft = app.controller.settings();
                            app.fishing = FishingForm::from_settings(&app.settings_draft);
                            app.info("Backup restored. A pre-restore backup was saved first.");
                        }
                        Err(err) => app.error(format!("Restore failed: {err}")),
                    }
                }

                ui.separator();
                ui.label(RichText::new("Diagnostic console").strong().size(14.0).color(colors.accent));
                ui.horizontal(|ui| {
                    let current = app.log_query.min_level.clone().unwrap_or_else(|| "DEBUG".into());
                    egui::ComboBox::from_id_salt("log_min_level")
                        .selected_text(current.clone())
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            for level in ["DEBUG", "INFO", "WARN", "ERROR"] {
                                ui.selectable_value(&mut app.log_query.min_level, Some(level.to_string()), level);
                            }
                            ui.selectable_value(&mut app.log_query.min_level, None, "ALL");
                        });
                    let mut search = app.log_query.search.clone().unwrap_or_default();
                    if ui.add(egui::TextEdit::singleline(&mut search).desired_width(140.0).hint_text("search")).changed() {
                        app.log_query.search = if search.is_empty() { None } else { Some(search) };
                    }
                    if ui.button("Refresh").clicked() {
                        app.refresh();
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut app.log_export_path).desired_width(200.0).hint_text("export file path (e.g. logs/export.txt)"));
                    if ui.button("Export logs").clicked() {
                        let path = app.log_export_path.trim().to_string();
                        if path.is_empty() {
                            app.error("Enter an export file path");
                        } else {
                            match app.controller.export_logs(Path::new(&path), &app.log_query) {
                                Ok(count) => app.info(format!("{count} log line(s) exported to {path}")),
                                Err(err) => app.error(format!("Export failed: {err}")),
                            }
                        }
                    }
                });
                let lines: Vec<String> = app
                    .logs
                    .iter()
                    .rev()
                    .take(60)
                    .map(|entry| format!("[{}] {} {}: {}", entry.level, entry.timestamp_unix_ms % 100_000, entry.target, entry.message))
                    .collect();
                egui::ScrollArea::vertical().max_height(260.0).id_salt("log_console").show(ui, |ui| {
                    if lines.is_empty() {
                        ui.label(RichText::new("No log lines match the filter.").size(11.0).color(colors.muted));
                    }
                    for line in lines {
                        let color = if line.starts_with("[ERROR]") {
                            colors.danger
                        } else if line.starts_with("[WARN]") {
                            colors.warning
                        } else {
                            colors.text
                        };
                        ui.label(RichText::new(line).monospace().size(10.5).color(color));
                    }
                });
            });
    });
}

// Keep branch_index referenced for round-trips in future UI edits.
#[allow(dead_code)]
fn _branch_index(branch: Branch) -> usize {
    branch_index(branch)
}

pub fn card(
    colors: crate::theme::Palette,
    ui: &mut egui::Ui,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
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
            add_contents(ui);
        });
}
