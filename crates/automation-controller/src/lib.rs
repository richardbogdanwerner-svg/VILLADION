//! Automation Controller: owns every subsystem, applies configuration and
//! coordinates start, pause, resume, stop, emergency stop, hotkeys, capture
//! and statistics.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use color_tracking::ProfileStore;
use detection_fusion::{FusionConfig, FusionEngine, FusionSnapshot};
use diagnostics::{LogConfig, LogQuery, LogRing, LoggingHandle};
use hotkey_manager::{HotkeyAction, HotkeyListener, HotkeyManager};
use input_manager::{FocusValidator, InputBackend};
use macro_engine::{
    fishing_macro, EngineEvent, EngineSnapshot, FishingRecipe, Macro, MacroEngine, MacroRepository,
    RunResult, RuntimeConfig,
};
use monitoring::{MetricsHub, MetricsSnapshot, StatisticsStore, StatsSummary};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use villadion_configuration::settings::normalize_hotkey;
use villadion_configuration::{AppSettings, ConfigManager, SettingsLoadReport};
use villadion_core::FrameSource;
use vision_engine::{CaptureThread, FrameBuffer, TemplateLibrary};

pub const CONTROLLER_SCHEMA: &str = "villadion-controller/v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControllerStatus {
    pub engine: EngineSnapshot,
    pub fusion: FusionSnapshot,
    pub metrics: Option<MetricsSnapshot>,
    pub hotkeys: Vec<String>,
    pub hotkey_status: String,
    pub hotkey_backend: String,
    pub source_name: String,
    pub source_resolution: Option<(u32, u32)>,
    pub capture_running: bool,
    pub templates: Vec<String>,
    pub profiles: Vec<String>,
    pub stats_summary: StatsSummary,
    pub fusion_config: FusionConfig,
    pub runtime_config: RuntimeConfig,
}

/// Everything the controller needs from the platform layer.
pub struct ControllerDeps {
    pub data_dir: PathBuf,
    pub source: Arc<dyn FrameSource>,
    pub backend: Arc<dyn InputBackend>,
    pub hotkey_listener: Arc<dyn HotkeyListener>,
    pub focus: Arc<dyn FocusValidator>,
}

struct CaptureState {
    thread: Option<CaptureThread>,
    fps: f64,
}

/// Shared subsystem bundle; hotkey callbacks hold a clone of this `Arc`.
pub struct AutomationCore {
    config: ConfigManager,
    engine: MacroEngine,
    fusion: Arc<FusionEngine>,
    metrics: MetricsHub,
    stats: StatisticsStore,
    buffer: Arc<FrameBuffer>,
    capture: Mutex<CaptureState>,
    focus: Arc<dyn FocusValidator>,
    load_report: SettingsLoadReport,
}

impl AutomationCore {
    pub fn settings(&self) -> AppSettings {
        self.config.settings()
    }

    pub fn runtime_config(&self) -> RuntimeConfig {
        let s = self.settings();
        RuntimeConfig {
            min_input_interval_ms: u64::from(s.automation.min_input_interval_ms),
            max_cycles_per_minute: s.automation.max_cycles_per_minute,
            detection_poll_interval_ms: u64::from(s.automation.detection_poll_interval_ms),
            verbose_actions: s.logging.verbose_actions,
            scheduling_precision_ms: u64::from(s.automation.scheduling_precision_ms),
        }
    }

    pub fn fusion_config(&self) -> FusionConfig {
        let s = self.settings();
        let defaults = FusionConfig::default();
        FusionConfig {
            max_frame_age_ms: u64::from(s.image_detection.frame_max_age_ms.max(50)),
            ..defaults
        }
    }

    fn apply_runtime_config(&self) {
        self.fusion.set_config(self.fusion_config());
    }

    /// Start a macro with the current runtime settings.
    pub fn start_macro(&self, macro_model: Macro) -> Result<(), String> {
        // Pre-run backup so a bad run can always be compared with the old state.
        if self.settings().startup.backup_on_launch {
            let _ = self.config.auto_backup("pre_run");
        }
        self.engine
            .start(macro_model, self.runtime_config())
            .map_err(|err| err.to_string())
    }

    /// Start a validated compiled plan (used by the Macro Studio preview).
    pub fn start_plan(&self, plan: macro_engine::CompiledPlan) -> Result<(), String> {
        self.start_plan_with_timeout(plan, None)
    }

    /// Start a validated compiled plan with an optional overall timeout.
    pub fn start_plan_with_timeout(
        &self,
        plan: macro_engine::CompiledPlan,
        timeout: Option<std::time::Duration>,
    ) -> Result<(), String> {
        if self.settings().startup.backup_on_launch {
            let _ = self.config.auto_backup("pre_run");
        }
        self.engine
            .start_plan_with_timeout(plan, self.runtime_config(), timeout)
            .map_err(|err| err.to_string())
    }

    pub fn start_plan_with_options(
        &self,
        plan: macro_engine::CompiledPlan,
        options: macro_engine::ExecutionOptions,
    ) -> Result<(), String> {
        self.start_plan_with_timeout(plan, options.overall_timeout)
    }

    pub fn pause(&self) -> bool {
        self.engine.pause()
    }

    pub fn resume(&self) -> bool {
        self.engine.resume()
    }

    pub fn toggle_pause(&self) -> Option<macro_engine::MacroState> {
        self.engine.toggle_pause()
    }

    pub fn stop(&self) -> bool {
        self.engine.stop("Stopped by user")
    }

    pub fn emergency_stop(&self) -> bool {
        self.engine.emergency_stop()
    }

    pub fn handle_hotkey(&self, action: HotkeyAction) {
        info!(?action, "hotkey pressed");
        match action {
            HotkeyAction::EmergencyStop => {
                if !self.engine.emergency_stop() {
                    info!("emergency stop hotkey pressed while no macro was active");
                }
            }
            HotkeyAction::StopMacro => {
                if !self.engine.stop("Stopped by hotkey") {
                    info!("stop hotkey pressed while no macro was active");
                }
            }
            HotkeyAction::PauseResume => {
                if self.engine.toggle_pause().is_none() {
                    info!("pause hotkey pressed while no macro was active");
                }
            }
        }
    }

    /// Periodic work: drain events into statistics, enforce focus safety and
    /// take a monitoring sample. The UI calls this a few times per second.
    pub fn tick(&self) -> Vec<EngineEvent> {
        let events = self.engine.drain_events();
        for event in &events {
            if let EngineEvent::Finished { result } = event {
                self.record_result(result);
            }
        }
        let settings = self.settings();
        if settings.safety.pause_on_focus_loss
            && self.engine.state() == macro_engine::MacroState::Running
            && !self.focus.is_target_focused()
            && self.engine.pause()
        {
            warn!(
                target = %self.focus.target_name(),
                "focus lost; macro paused automatically"
            );
        }
        let snapshot = self.engine.snapshot();
        let fusion = self.fusion.snapshot();
        let buffer = self.buffer.stats();
        self.metrics.sample(&snapshot, &fusion, buffer);
        events
    }

    fn record_result(&self, result: &RunResult) {
        self.stats.record(result);
        info!(
            macro_name = %result.macro_name,
            status = ?result.status,
            cycles = result.cycles,
            "run recorded in statistics"
        );
    }

    pub fn statistics(&self) -> &StatisticsStore {
        &self.stats
    }

    pub fn fusion(&self) -> &Arc<FusionEngine> {
        &self.fusion
    }

    pub fn engine(&self) -> &MacroEngine {
        &self.engine
    }

    /// Newest captured frame for the UI preview (no age check).
    pub fn latest_frame(&self) -> Option<villadion_core::Frame> {
        self.buffer.take_latest_any()
    }

    /// Restart the capture thread when the FPS setting changes.
    fn sync_capture(&self, fps: f64) {
        let mut capture = self.capture.lock().unwrap_or_else(|p| p.into_inner());
        let fps = fps.clamp(1.0, 60.0);
        if let Some(thread) = capture.thread.take() {
            let stats = thread.stop();
            info!(
                pushed = stats.pushed,
                dropped = stats.dropped,
                "capture stopped for restart"
            );
        }
        let source = self.fusion.source_arc();
        capture.thread = Some(CaptureThread::start(source, self.buffer.clone(), fps));
        capture.fps = fps;
        info!(fps, "capture started");
    }

    fn stop_capture(&self) {
        let mut capture = self.capture.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(thread) = capture.thread.take() {
            let stats = thread.stop();
            info!(
                pushed = stats.pushed,
                dropped = stats.dropped,
                "capture stopped"
            );
        }
    }
}

/// The public controller handle used by the desktop application.
pub struct AutomationController {
    core: Arc<AutomationCore>,
    hotkeys: HotkeyManager,
    logging: Option<LoggingHandle>,
    data_dir: PathBuf,
}

impl AutomationController {
    /// Build every subsystem from the data folder and platform dependencies.
    pub fn new(deps: ControllerDeps) -> Result<Self, String> {
        let (config, load_report) = ConfigManager::open(&deps.data_dir)
            .map_err(|err| format!("could not open the data folder: {err}"))?;
        for note in &load_report.notes {
            warn!(note = %note, "settings note");
        }
        let settings = config.settings();

        let logging = match diagnostics::init_logging(&LogConfig {
            level: settings.logging.level.clone(),
            logs_dir: config.logs_dir().to_path_buf(),
            file_logging: settings.logging.file_logging,
            max_file_mb: settings.logging.max_file_mb,
            backup_count: settings.logging.backup_count,
        }) {
            Ok(handle) => Some(handle),
            Err(diagnostics::DiagnosticsError::AlreadyInitialised) => None,
            Err(err) => return Err(format!("could not start logging: {err}")),
        };
        info!(version = villadion_core::APP_VERSION, "VILLADION starting");

        // Macros and profiles: corrupt files are moved aside, never deleted.
        let macro_repo = MacroRepository::open(config.macros_dir())
            .map_err(|err| format!("could not open the macro folder: {err}"))?;
        let _ = macro_repo.seed_defaults();
        for warning in &macro_repo.warnings {
            warn!(warning = %warning, "macro repository warning");
        }
        let mut profile_store = ProfileStore::open(config.profiles_dir())
            .map_err(|err| format!("could not open the profile folder: {err}"))?;
        let _ = profile_store.list();
        for warning in &profile_store.warnings {
            warn!(warning = %warning, "profile store warning");
        }
        let templates = TemplateLibrary::new(config.templates_dir())
            .map_err(|err| format!("could not open the template folder: {err}"))?;

        let fusion_config = FusionConfig {
            max_frame_age_ms: u64::from(settings.image_detection.frame_max_age_ms.max(50)),
            ..FusionConfig::default()
        };
        let fusion = Arc::new(FusionEngine::new(
            deps.source,
            templates,
            profile_store,
            fusion_config,
        ));
        let buffer = Arc::new(FrameBuffer::new(4));
        let engine = MacroEngine::new(deps.backend, fusion.clone());
        let stats = StatisticsStore::open(config.stats_path());
        let core = Arc::new(AutomationCore {
            config,
            engine,
            fusion,
            metrics: MetricsHub::default(),
            stats,
            buffer,
            capture: Mutex::new(CaptureState {
                thread: None,
                fps: 0.0,
            }),
            focus: deps.focus,
            load_report,
        });

        // Initial capture thread.
        core.sync_capture(core.settings().image_detection.color_fps);

        let hotkeys = HotkeyManager::new(deps.hotkey_listener);
        let callback_core = core.clone();
        let settings = core.settings();
        if let Err(err) = hotkeys.register(
            &settings.hotkeys.emergency_stop,
            &settings.hotkeys.stop_macro,
            &settings.hotkeys.pause_resume,
            Arc::new(move |action| callback_core.handle_hotkey(action)),
        ) {
            warn!(%err, "global hotkeys were not registered");
        }

        Ok(Self {
            data_dir: core.config.data_dir().to_path_buf(),
            core,
            hotkeys,
            logging,
        })
    }

    pub fn core(&self) -> Arc<AutomationCore> {
        self.core.clone()
    }

    pub fn start_plan(&self, plan: macro_engine::CompiledPlan) -> Result<(), String> {
        self.core.start_plan(plan)
    }

    pub fn start_plan_with_timeout(
        &self,
        plan: macro_engine::CompiledPlan,
        timeout: Option<std::time::Duration>,
    ) -> Result<(), String> {
        self.core.start_plan_with_timeout(plan, timeout)
    }

    pub fn start_plan_with_options(
        &self,
        plan: macro_engine::CompiledPlan,
        options: macro_engine::ExecutionOptions,
    ) -> Result<(), String> {
        self.core.start_plan_with_options(plan, options)
    }

    pub fn data_dir(&self) -> &std::path::Path {
        &self.data_dir
    }

    pub fn settings(&self) -> AppSettings {
        self.core.settings()
    }

    pub fn load_report(&self) -> &SettingsLoadReport {
        &self.core.load_report
    }

    pub fn log_ring(&self) -> Option<LogRing> {
        self.logging.as_ref().map(|handle| handle.ring.clone())
    }

    pub fn tick(&self) -> Vec<EngineEvent> {
        self.core.tick()
    }

    pub fn status(&self) -> ControllerStatus {
        // `AutomationCore::tick` is the single owner of engine event draining
        // and finished-run recording. `status()` only reports the current state.
        let engine = self.core.engine.snapshot();
        let fusion = self.core.fusion.snapshot();
        let metrics = self
            .core
            .metrics
            .sample(&engine, &fusion, self.core.buffer.stats());
        let templates = self.core.fusion.template_library().list();
        let profiles: Vec<String> = self
            .core
            .fusion
            .profile_store()
            .list()
            .into_iter()
            .map(|p| p.name)
            .collect();
        let capture_running = self
            .core
            .capture
            .lock()
            .map(|c| c.thread.is_some())
            .unwrap_or(false);
        ControllerStatus {
            engine,
            fusion,
            metrics: Some(metrics),
            hotkeys: self
                .hotkeys
                .registry()
                .bindings()
                .iter()
                .map(|b| format!("{} = {}", b.label, b.hotkey))
                .collect(),
            hotkey_status: self.hotkeys.status(),
            hotkey_backend: self.hotkeys.backend_name(),
            source_name: self.core.fusion.source_name().to_string(),
            source_resolution: self.core.fusion.source_resolution(),
            capture_running,
            templates,
            profiles,
            stats_summary: self.core.stats.summary(),
            fusion_config: self.core.fusion.config(),
            runtime_config: self.core.runtime_config(),
        }
    }

    /// Validate, persist and apply new settings.
    pub fn update_settings(&self, settings: AppSettings) -> Result<AppSettings, String> {
        let previous = self.core.settings();
        let saved = self.core.config.save_settings(&settings)?;
        self.core.apply_runtime_config();

        if saved.image_detection.color_fps != previous.image_detection.color_fps {
            self.core.sync_capture(saved.image_detection.color_fps);
        }
        if saved.hotkeys != previous.hotkeys {
            let emergency = normalize_hotkey(&saved.hotkeys.emergency_stop);
            let stop = normalize_hotkey(&saved.hotkeys.stop_macro);
            let pause = normalize_hotkey(&saved.hotkeys.pause_resume);
            let callback_core = self.core.clone();
            match self.hotkeys.register(
                &emergency,
                &stop,
                &pause,
                Arc::new(move |action| callback_core.handle_hotkey(action)),
            ) {
                Ok(()) => info!("hotkeys updated"),
                Err(err) => warn!(%err, "new hotkeys could not be registered; keeping old state"),
            }
        }
        info!("settings saved");
        Ok(saved)
    }

    /// Apply partial JSON settings.
    pub fn patch_settings(&self, patch: &serde_json::Value) -> Result<AppSettings, String> {
        let current = self.core.settings();
        let mut value = serde_json::to_value(&current).map_err(|err| err.to_string())?;
        merge_json(&mut value, patch);
        let (clean, _notes) = villadion_configuration::sanitize_settings(&value);
        self.update_settings(clean)
    }

    pub fn backup_now(&self, prefix: &str) -> Result<PathBuf, String> {
        self.core.config.create_backup(prefix)
    }

    pub fn list_backups(&self) -> Vec<PathBuf> {
        self.core.config.list_backups()
    }

    pub fn restore_backup(&self, path: &std::path::Path) -> Result<(), String> {
        self.core.config.restore_backup(path)?;
        self.core.fusion.invalidate_profiles();
        let settings = self.core.settings();
        self.core.apply_runtime_config();
        let _ = self.core.config.auto_backup("post_restore");
        info!(restored_settings_level = %settings.logging.level, "backup restored");
        Ok(())
    }

    /// Build a fishing macro from the current Fishing settings and optional
    /// bite alert template, then save it into the macro repository.
    pub fn generate_fishing_macro(&self, bite_template: Option<String>) -> Result<Macro, String> {
        let s = self.core.settings();
        let bite = match bite_template {
            Some(name) if !name.trim().is_empty() => Some(name.trim().to_string()),
            _ => None,
        };
        let recipe = FishingRecipe {
            cast_key: s.fishing.cast_key.clone(),
            reel_key: s.fishing.reel_key.clone(),
            cast_delay_min: s.fishing.cast_delay_min,
            cast_delay_max: s.fishing.cast_delay_max,
            reel_hold_min: s.fishing.reel_hold_min,
            reel_hold_max: s.fishing.reel_hold_max,
            cycle_delay_min: s.fishing.cycle_delay_min,
            cycle_delay_max: s.fishing.cycle_delay_max,
            repeat_count: s.fishing.repeat_count,
            bite_template: bite,
            bite_threshold: s.image_detection.threshold,
            bite_timeout_seconds: s.image_detection.timeout_seconds,
        };
        let mut macro_model = fishing_macro(&recipe).map_err(|err| err.to_string())?;
        macro_model.name = format!(
            "Fishing Macro ({} cast)",
            if recipe.cast_key.is_empty() {
                "?"
            } else {
                &recipe.cast_key
            }
        );
        let repo =
            MacroRepository::open(self.core.config.macros_dir()).map_err(|err| err.to_string())?;
        repo.save(&macro_model).map_err(|err| err.to_string())?;
        info!(name = %macro_model.name, "fishing macro generated");
        Ok(macro_model)
    }

    /// Export the filtered diagnostic log to a text file.
    pub fn export_logs(&self, path: &std::path::Path, query: &LogQuery) -> Result<usize, String> {
        let ring = self
            .logging
            .as_ref()
            .map(|h| h.ring.clone())
            .unwrap_or_default();
        ring.export(path, query).map_err(|err| err.to_string())
    }

    /// Stop everything in a controlled order. Called before the app exits.
    pub fn shutdown(&self) {
        info!("VILLADION shutting down");
        self.core.engine.shutdown();
        self.core.stop_capture();
        if self.core.settings().startup.backup_on_exit {
            let _ = self.core.config.auto_backup("on_exit");
        }
        self.hotkeys.unregister();
    }
}

impl Drop for AutomationController {
    fn drop(&mut self) {
        self.core.engine.shutdown();
        self.core.stop_capture();
        self.hotkeys.unregister();
    }
}

fn merge_json(base: &mut serde_json::Value, patch: &serde_json::Value) {
    match (base, patch) {
        (serde_json::Value::Object(base_map), serde_json::Value::Object(patch_map)) => {
            for (key, value) in patch_map {
                let entry = base_map
                    .entry(key.clone())
                    .or_insert(serde_json::Value::Null);
                merge_json(entry, value);
            }
        }
        (base, patch) => *base = patch.clone(),
    }
}
