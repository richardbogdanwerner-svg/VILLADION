//! Application state, navigation, top bar and the seven page entry points.

use std::sync::Arc;
use std::time::{Duration, Instant};

use automation_controller::{AutomationController, ControllerStatus};
use custom_macro as custom_macro_crate;
use diagnostics::{LogEntry, LogQuery};
use eframe::egui::{self, Color32, Context, RichText, Stroke};
use macro_engine::{Macro, MacroRepository, MacroState};
use villadion_configuration::AppSettings;

use crate::pages::{self, FishingForm, NewActionForm, ProfileDraft};
pub use crate::theme::{Palette, ThemeChoice};

mod pages_studio;
use pages_studio::{studio_pages, StudioPage};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    #[doc = "main::dashboard"]
    Dashboard,
    #[doc = "main::fishing_macro"]
    FishingMacro,
    #[doc = "main::macro_editor"]
    MacroEditor,
    #[doc = "main::image_recognition"]
    ImageRecognition,
    #[doc = "main::statistics"]
    Statistics,
    #[doc = "main::settings"]
    Settings,
    #[doc = "main::custom_macro_studio"]
    CustomMacroStudio,
}

impl Page {
    pub const ALL: [Page; 7] = [
        Page::Dashboard,
        Page::FishingMacro,
        Page::MacroEditor,
        Page::ImageRecognition,
        Page::Statistics,
        Page::Settings,
        Page::CustomMacroStudio,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Page::Dashboard => "Dashboard",
            Page::FishingMacro => "Fishing Macro",
            Page::MacroEditor => "Macro Editor",
            Page::ImageRecognition => "Image Recognition",
            Page::Statistics => "Statistics",
            Page::Settings => "Settings",
            Page::CustomMacroStudio => "CUSTOM MACRO STUDIO",
        }
    }

    pub fn tag(&self) -> &'static str {
        match self {
            Page::Dashboard => "Home",
            Page::FishingMacro => "Fishing",
            Page::MacroEditor => "Editor",
            Page::ImageRecognition => "Vision",
            Page::Statistics => "Stats",
            Page::Settings => "Config",
            Page::CustomMacroStudio => "Studio",
        }
    }

    pub fn from_label(label: &str) -> Page {
        Page::ALL
            .iter()
            .copied()
            .find(|p| p.label() == label)
            .unwrap_or(Page::Dashboard)
    }
}

impl StudioPage {
    pub const ALL: [StudioPage; 8] = [
        StudioPage::Library,
        StudioPage::Editor,
        StudioPage::ActionLibrary,
        StudioPage::Variables,
        StudioPage::Statistics,
        StudioPage::ExecutionHistory,
        StudioPage::Templates,
        StudioPage::Validation,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            StudioPage::Library => "Macro Library",
            StudioPage::Editor => "Visual Editor",
            StudioPage::ActionLibrary => "Action Library",
            StudioPage::Variables => "Variables",
            StudioPage::Statistics => "Statistics",
            StudioPage::ExecutionHistory => "Execution History",
            StudioPage::Templates => "Templates",
            StudioPage::Validation => "Validation",
        }
    }
}

#[derive(Clone)]
pub struct MacroDraft {
    pub id: String,
    pub name: String,
    pub description: String,
    pub repeat_count: u32,
    pub actions: Vec<macro_engine::Action>,
    pub created_at: String,
    pub updated_at: String,
    pub json_mode: bool,
    pub json_text: String,
}

impl MacroDraft {
    pub fn from_macro(model: &Macro) -> Self {
        Self {
            id: model.id.clone(),
            name: model.name.clone(),
            description: model.description.clone(),
            repeat_count: model.repeat_count,
            actions: model.actions.clone(),
            created_at: model.created_at.clone(),
            updated_at: model.updated_at.clone(),
            json_mode: false,
            json_text: String::new(),
        }
    }

    pub fn to_macro(&self) -> Result<Macro, String> {
        let naive = Macro {
            id: self.id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            repeat_count: self.repeat_count,
            actions: self.actions.clone(),
            created_at: self.created_at.clone(),
            updated_at: villadion_core::utc_now_iso(),
        };
        Macro::from_value(naive.to_value()).map_err(|err| err.to_string())
    }
}

#[derive(Clone)]
pub struct CustomRunState {
    pub status: String,
    pub report: Option<custom_macro_crate::ExecutionReport>,
}

pub struct VilladionApp {
    pub controller: Arc<AutomationController>,
    pub page: Page,
    pub status: ControllerStatus,
    pub colors: Palette,
    pub theme_applied: Option<ThemeChoice>,
    pub message: String,
    pub message_is_error: bool,

    // Logs
    pub log_query: LogQuery,
    pub logs: Vec<LogEntry>,

    // Dashboard
    pub run_macro_id: Option<String>,

    // Macro editor
    pub macro_repo: Option<MacroRepository>,
    pub macros: Vec<Macro>,
    pub macro_warnings: Vec<String>,
    pub selected_macro: Option<String>,
    pub draft: Option<MacroDraft>,
    pub new_action: NewActionForm,
    pub import_path: String,
    pub export_path: String,

    // Fishing page
    pub fishing: FishingForm,
    pub bite_template: String,

    // Image recognition
    pub selected_template: Option<String>,
    pub template_import_path: String,
    pub template_message: String,
    pub selected_profile: Option<String>,
    pub profile_draft: Option<ProfileDraft>,
    pub new_profile_hex: String,
    pub new_profile_name: String,
    pub test_template: String,
    pub test_profile: String,
    pub test_threshold: f32,
    pub test_result: Option<vision_engine::DetectionResult>,
    pub fusion_result: Option<vision_engine::DetectionResult>,
    // Color tracking preview and profile files
    pub preview_mode: usize,
    pub preview_enabled: bool,
    pub preview_texture: Option<eframe::egui::TextureHandle>,
    pub preview_frame: Option<villadion_core::Frame>,
    pub preview_last: Instant,
    pub preview_info: String,
    pub profile_path: String,

    // Settings
    pub settings_draft: AppSettings,
    pub settings_message: String,
    pub log_export_path: String,

    // Custom Macro Studio
    pub studio_page: StudioPage,

    // Custom Macro Studio
    pub custom_macros: Vec<custom_macro_crate::CustomMacro>,
    pub selected_custom_macro: Option<String>,
    pub custom_run: Option<std::sync::Arc<std::sync::Mutex<CustomRunState>>>,
    pub custom_history: Option<std::sync::Arc<custom_macro_crate::ExecutionHistory>>,
}

impl VilladionApp {
    pub fn new(cc: &eframe::CreationContext<'_>, controller: Arc<AutomationController>) -> Self {
        let settings = controller.settings();
        let status = controller.status();
        let theme = ThemeChoice::from_settings(&settings.theme, settings.ui.dark_theme);
        let colors = crate::theme::apply_theme(&cc.egui_ctx, theme);
        cc.egui_ctx.style_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8.0, 6.0);
            style.spacing.button_padding = egui::vec2(10.0, 5.0);
        });
        let mut app = Self {
            controller,
            page: Page::from_label(&settings.ui.last_page),
            status,
            colors,
            theme_applied: Some(theme),

            message: String::new(),
            message_is_error: false,
            log_query: LogQuery::default(),
            logs: Vec::new(),
            run_macro_id: None,
            macro_repo: None,
            macros: Vec::new(),
            macro_warnings: Vec::new(),
            selected_macro: None,
            draft: None,
            new_action: NewActionForm::default(),
            import_path: String::new(),
            export_path: String::new(),
            fishing: FishingForm::from_settings(&settings),
            bite_template: String::new(),
            selected_template: None,
            template_import_path: String::new(),
            template_message: String::new(),
            selected_profile: None,
            profile_draft: None,
            new_profile_hex: "#ff2020".into(),
            new_profile_name: String::new(),
            test_template: String::new(),
            test_profile: String::new(),
            test_threshold: settings.image_detection.threshold as f32,
            test_result: None,
            fusion_result: None,
            preview_mode: 0,
            preview_enabled: false,
            preview_texture: None,
            preview_frame: None,
            preview_last: Instant::now() - Duration::from_secs(1),
            preview_info: String::new(),
            profile_path: String::new(),
            settings_draft: settings,
            settings_message: String::new(),
            log_export_path: String::new(),
            studio_page: StudioPage::Library,
            custom_macros: Vec::new(),
            selected_custom_macro: None,
            custom_run: None,
            custom_history: None,
        };
        app.custom_history = Some(std::sync::Arc::new(
            custom_macro_crate::ExecutionHistory::open(
                app.controller.data_dir().join("custom-macro-history.json"),
            ),
        ));
        app.reload_macros();
        app.reload_custom_macros();
        if app.run_macro_id.is_none() {
            app.run_macro_id = app.macros.first().map(|m| m.id.clone());
        }
        app
    }

    pub fn info(&mut self, message: impl Into<String>) {
        self.message = message.into();
        self.message_is_error = false;
    }

    pub fn error(&mut self, message: impl Into<String>) {
        self.message = message.into();
        self.message_is_error = true;
    }

    pub fn reload_macros(&mut self) {
        let data_dir = self.controller.data_dir().to_path_buf();
        let repo = match MacroRepository::open(data_dir.join("macros")) {
            Ok(repo) => repo,
            Err(err) => {
                self.error(format!("Could not open the macro folder: {err}"));
                return;
            }
        };
        self.macro_repo = Some(repo);
        if let Some(repo) = self.macro_repo.as_mut() {
            self.macros = repo.list();
            self.macro_warnings = repo.warnings.clone();
        }
        if let Some(selected) = &self.selected_macro {
            if !self.macros.iter().any(|m| &m.id == selected) {
                self.selected_macro = None;
                self.draft = None;
            }
        }
    }

    pub fn reload_custom_macros(&mut self) {
        let dir = self.controller.data_dir().join("custom-macros");
        let mut macros = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) == Some("json") {
                    if let Ok(text) = std::fs::read_to_string(&path) {
                        if let Ok(m) =
                            serde_json::from_str::<custom_macro_crate::CustomMacro>(&text)
                        {
                            macros.push(m);
                        }
                    }
                }
            }
        }
        self.custom_macros = macros;
        if let Some(selected) = &self.selected_custom_macro {
            if !self
                .custom_macros
                .iter()
                .any(|m| m.metadata.id == *selected)
            {
                self.selected_custom_macro = None;
            }
        }
    }

    pub fn save_custom_macro(
        &mut self,
        model: &custom_macro_crate::CustomMacro,
    ) -> Result<(), String> {
        let dir = self.controller.data_dir().join("custom-macros");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("{}.json", model.metadata.id));
        let text = serde_json::to_string_pretty(model).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())?;
        self.reload_custom_macros();
        Ok(())
    }

    pub fn delete_custom_macro(&mut self, id: &str) -> Result<(), String> {
        let path = self
            .controller
            .data_dir()
            .join("custom-macros")
            .join(format!("{}.json", id));
        let _ = std::fs::remove_file(path);
        if self.selected_custom_macro.as_deref() == Some(id) {
            self.selected_custom_macro = None;
        }
        self.reload_custom_macros();
        Ok(())
    }

    pub fn start_macro(&mut self, model: Macro) {
        match self.controller.core().start_macro(model.clone()) {
            Ok(()) => self.info(format!("Starting '{}'", model.name)),
            Err(err) => self.error(format!("Could not start '{}': {err}", model.name)),
        }
    }

    pub fn refresh(&mut self) {
        self.controller.tick();
        self.status = self.controller.status();
        if let Some(ring) = self.controller.log_ring() {
            self.logs = ring.query(&self.log_query);
        }
    }

    pub fn save_settings(&mut self) {
        self.settings_draft.ui.last_page = self.page.label().to_string();
        match self.controller.update_settings(self.settings_draft.clone()) {
            Ok(saved) => {
                self.settings_message = "Settings saved.".into();
                self.settings_draft = saved.clone();
                self.fishing = FishingForm::from_settings(&saved);
                self.info("Settings saved");
            }
            Err(err) => {
                self.settings_message = format!("Could not save settings: {err}");
                self.error(format!("Could not save settings: {err}"));
            }
        }
    }
}

impl eframe::App for VilladionApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let settings = self.controller.settings();
        let wanted = ThemeChoice::from_settings(&settings.theme, settings.ui.dark_theme);
        if self.theme_applied != Some(wanted) {
            self.colors = crate::theme::apply_theme(ctx, wanted);
            self.theme_applied = Some(wanted);
        }
        top_bar(self, ctx);
        nav_bar(self, ctx);
        message_bar(self, ctx);

        let colors = self.colors;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(colors.background)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.heading(RichText::new(self.page.label()).color(colors.text));
                        });
                        ui.add_space(6.0);
                        match self.page {
                            Page::Dashboard => pages::dashboard(self, ui),
                            Page::FishingMacro => pages::fishing_page(self, ui),
                            Page::MacroEditor => pages::macro_editor(self, ui),
                            Page::ImageRecognition => pages::image_recognition(self, ui),
                            Page::Statistics => pages::statistics_page(self, ui),
                            Page::Settings => pages::settings_page(self, ui),
                            Page::CustomMacroStudio => studio_pages(self, ui),
                        }
                    });
            });
    }
}

fn top_bar(app: &mut VilladionApp, ctx: &Context) {
    let colors = app.colors;

    egui::TopBottomPanel::top("top_bar")
        .frame(
            egui::Frame::default()
                .fill(colors.panel)
                .inner_margin(egui::Margin::symmetric(14, 10))
                .stroke(Stroke::new(1.0_f32, colors.border)),
        )
        .show(ctx, |ui| {
            let c = colors;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("VILLADION")
                        .strong()
                        .size(20.0)
                        .color(c.accent),
                );
                ui.label(RichText::new("REBORN").size(12.0).color(c.muted));
                ui.separator();
                let state = app.status.engine.state;
                let state_color = match state {
                    MacroState::Running => c.success,
                    MacroState::Pausing | MacroState::Paused => c.warning,
                    MacroState::Failed | MacroState::EmergencyStopped => c.danger,
                    MacroState::Starting | MacroState::Stopping => c.accent,
                    _ => c.muted,
                };
                ui.label(
                    RichText::new(format!("● {}", state.as_str()))
                        .strong()
                        .color(state_color),
                );
                if let Some(name) = &app.status.engine.macro_name {
                    ui.label(RichText::new(name).color(c.text));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let emergency = egui::Button::new(
                        RichText::new("EMERGENCY STOP")
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(c.danger);
                    if ui
                        .add(emergency)
                        .on_hover_text("Immediately stop the macro and release all held inputs")
                        .clicked()
                    {
                        if app.controller.core().emergency_stop() {
                            app.info("Emergency stop requested");
                        } else {
                            app.info("No macro is active");
                        }
                    }
                    let can_stop = app.status.engine.state.is_active();
                    if ui
                        .add_enabled(can_stop, egui::Button::new("Stop"))
                        .clicked()
                        && app.controller.core().stop()
                    {
                        app.info("Stopping macro");
                    }
                    let pause_label = if matches!(
                        app.status.engine.state,
                        MacroState::Paused | MacroState::Pausing
                    ) {
                        "Resume"
                    } else {
                        "Pause"
                    };
                    let can_pause = matches!(
                        app.status.engine.state,
                        MacroState::Running | MacroState::Pausing | MacroState::Paused
                    );
                    if ui
                        .add_enabled(can_pause, egui::Button::new(pause_label))
                        .clicked()
                    {
                        let _ = app.controller.core().toggle_pause();
                    }
                });
            });
            if !app.status.engine.state_reason.is_empty() {
                ui.label(
                    RichText::new(app.status.engine.state_reason.clone())
                        .size(11.0)
                        .color(c.muted),
                );
            }
        });
}

fn nav_bar(app: &mut VilladionApp, ctx: &Context) {
    let colors = app.colors;

    egui::SidePanel::left("nav")
        .resizable(false)
        .exact_width(176.0)
        .frame(
            egui::Frame::default()
                .fill(colors.panel)
                .inner_margin(egui::Margin::same(10))
                .stroke(Stroke::new(1.0_f32, colors.border)),
        )
        .show(ctx, |ui| {
            let c = colors;
            ui.add_space(4.0);
            for page in Page::ALL {
                let selected = app.page == page;
                let text = if selected {
                    RichText::new(format!("  {}   {}", page.tag(), page.label()))
                        .strong()
                        .color(c.text)
                } else {
                    RichText::new(format!("  {}   {}", page.tag(), page.label())).color(c.muted)
                };
                let button = egui::Button::new(text)
                    .fill(if selected {
                        c.accent_soft
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(if selected {
                        Stroke::new(1.0_f32, c.accent)
                    } else {
                        Stroke::NONE
                    })
                    .min_size(egui::vec2(156.0, 34.0))
                    .corner_radius(6);
                if ui.add(button).clicked() {
                    if matches!(page, Page::CustomMacroStudio) {
                        app.studio_page = StudioPage::Library;
                    }
                    app.page = page;
                    app.settings_message.clear();
                }
            }
            ui.add_space(12.0);
            ui.separator();
            ui.label(RichText::new("QUICK STATUS").size(10.0).color(c.muted));
            let metrics = app.status.metrics.clone();

            if let Some(m) = metrics {
                ui.label(
                    RichText::new(format!("Capture: {:.1} fps", m.frame_acquisition_fps))
                        .size(11.0)
                        .color(c.text),
                );
                ui.label(
                    RichText::new(format!("Vision: {:.1} ms avg", m.avg_processing_time_ms))
                        .size(11.0)
                        .color(c.text),
                );
                ui.label(
                    RichText::new(format!(
                        "Hit rate: {:.0}%",
                        m.detection_success_rate * 100.0
                    ))
                    .size(11.0)
                    .color(c.text),
                );
                ui.label(
                    RichText::new(format!("Runs: {}", m.total_runs))
                        .size(11.0)
                        .color(c.text),
                );
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("Source: {}", app.status.source_name))
                    .size(10.0)
                    .color(c.muted),
            );
            match app.status.source_resolution {
                Some((w, h)) => ui.label(
                    RichText::new(format!("Resolution: {w}x{h}"))
                        .size(10.0)
                        .color(c.muted),
                ),
                None => ui.label(RichText::new("Resolution: n/a").size(10.0).color(c.muted)),
            };
            ui.label(
                RichText::new(format!("Hotkeys: {}", app.status.hotkey_status))
                    .size(10.0)
                    .color(c.muted),
            );
        });
}

fn message_bar(app: &mut VilladionApp, ctx: &Context) {
    if app.message.is_empty() {
        return;
    }
    let colors = app.colors;

    let color = if app.message_is_error {
        colors.danger
    } else {
        colors.success
    };
    egui::TopBottomPanel::bottom("message_bar")
        .frame(
            egui::Frame::default()
                .fill(colors.panel)
                .inner_margin(egui::Margin::symmetric(12, 6)),
        )
        .show(ctx, |ui| {
            let msg = app.message.clone();
            ui.horizontal(|ui| {
                ui.label(RichText::new(msg).color(color).size(12.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Dismiss").clicked() {
                        app.message.clear();
                    }
                });
            });
        });
}
