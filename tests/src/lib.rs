//! Shared helpers for the VILLADION workspace tests.

// Re-export the controller so the package-level unused-dependency lint sees it.
pub use automation_controller as automation;
// Re-export the compiler for integration tests so the dependency is used.
pub use macro_compiler as compiler;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use input_manager::{InputBackend, InputError, InputResult, RecordingBackend};
use macro_engine::{Action, KeyMode, Macro};
use vision_engine::{now_unix_ms, DetectionProvider, DetectionResult, StrategyKind};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Unique temporary folder for a test. Removed by the caller when finished.
pub fn temp_dir(tag: &str) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "villadion-test-{tag}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Provider with scripted answers: each strategy returns a fixed state.
#[derive(Clone, Default)]
pub struct ScriptedProvider {
    pub template_detected: bool,
    pub color_detected: bool,
    pub tracking_detected: bool,
    pub force_error: bool,
}

impl ScriptedProvider {
    fn base(&self, strategy: StrategyKind) -> DetectionResult {
        let mut result = DetectionResult::empty(strategy);
        result.timestamp_unix_ms = now_unix_ms();
        result.frame_id = Some(1);
        if self.force_error {
            result.error = Some("scripted detector error".into());
            result.detail = "error".into();
            return result;
        }
        result
    }
}

impl DetectionProvider for ScriptedProvider {
    fn template_match(&self, _template: &str, _threshold: f32) -> DetectionResult {
        let mut result = self.base(StrategyKind::TemplateMatching);
        result.detected = self.template_detected && !self.force_error;
        result.quality = Some(if self.template_detected { 0.95 } else { 0.2 });
        if result.detected {
            result.bounding_box = Some(villadion_core::Rect::new(10, 10, 20, 20));
            result.center = Some(villadion_core::Point::new(20, 20));
            result.area = Some(400);
        }
        result.detail = "scripted".into();
        result
    }

    fn color_detect(&self, _profile: &str) -> DetectionResult {
        let mut result = self.base(StrategyKind::ColorTracking);
        result.detected = self.color_detected && !self.force_error;
        result.quality = Some(if self.color_detected { 0.8 } else { 0.0 });
        if result.detected {
            result.tracking_id = Some(42);
            result.bounding_box = Some(villadion_core::Rect::new(12, 12, 16, 16));
            result.center = Some(villadion_core::Point::new(20, 20));
            result.area = Some(256);
        }
        result.detail = "scripted".into();
        result
    }

    fn tracking_id_present(&self, _profile: &str, tracking_id: u64) -> DetectionResult {
        let mut result = self.color_detect(_profile);
        result.detected = result.detected && result.tracking_id == Some(tracking_id);
        result
    }

    fn fused_detect(&self, template: &str, threshold: f32, profile: &str) -> DetectionResult {
        let mut result = DetectionResult::empty(StrategyKind::Fusion);
        let template_result = self.template_match(template, threshold);
        let color_result = self.color_detect(profile);
        result.detected = template_result.detected || color_result.detected;
        result.quality = Some(f32::max(
            template_result.quality.unwrap_or(0.0),
            color_result.quality.unwrap_or(0.0),
        ));
        result.bounding_box = color_result.bounding_box.or(template_result.bounding_box);
        result.center = result.bounding_box.map(|rect| rect.center());
        result.area = result.bounding_box.map(|rect| rect.area() as u32);
        result.error = template_result.error.or(color_result.error);
        result.detail = "scripted fused".into();
        result
    }
}

/// Backend that fails the first `failures_remaining` input calls, then records
/// events like `RecordingBackend`. Used for bounded recovery tests.
pub struct FlakyBackend {
    failures_remaining: AtomicU64,
    inner: RecordingBackend,
}

impl FlakyBackend {
    pub fn new(failures: u64) -> Self {
        Self {
            failures_remaining: AtomicU64::new(failures),
            inner: RecordingBackend::new(),
        }
    }

    pub fn events(&self) -> Vec<input_manager::InputEvent> {
        self.inner.events()
    }

    fn fail_if_needed(&self) -> InputResult<()> {
        let remaining = self.failures_remaining.load(Ordering::SeqCst);
        if remaining > 0 {
            self.failures_remaining.fetch_sub(1, Ordering::SeqCst);
            Err(InputError::Backend("simulated transient failure".into()))
        } else {
            Ok(())
        }
    }
}

impl InputBackend for FlakyBackend {
    fn key_down(&self, key: &str) -> InputResult<()> {
        self.fail_if_needed()?;
        self.inner.key_down(key)
    }
    fn key_up(&self, key: &str) -> InputResult<()> {
        self.fail_if_needed()?;
        self.inner.key_up(key)
    }
    fn key_tap(&self, key: &str) -> InputResult<()> {
        self.fail_if_needed()?;
        self.inner.key_tap(key)
    }
    fn mouse_down(&self, button: &str) -> InputResult<()> {
        self.fail_if_needed()?;
        self.inner.mouse_down(button)
    }
    fn mouse_up(&self, button: &str) -> InputResult<()> {
        self.fail_if_needed()?;
        self.inner.mouse_up(button)
    }
    fn mouse_click(&self, button: &str, clicks: u32) -> InputResult<()> {
        self.fail_if_needed()?;
        self.inner.mouse_click(button, clicks)
    }
    fn mouse_move(&self, x: i32, y: i32) -> InputResult<()> {
        self.fail_if_needed()?;
        self.inner.mouse_move(x, y)
    }
    fn name(&self) -> &str {
        "flaky"
    }
}

/// Small macro that taps key "1" and waits briefly.
pub fn quick_macro(name: &str, repeat_count: u32) -> Macro {
    Macro::create(
        name,
        "integration test macro",
        repeat_count,
        vec![
            Action::Key {
                key: "1".into(),
                mode: KeyMode::Tap,
                duration_min: 0.0,
                duration_max: 0.0,
            },
            Action::Wait {
                min_seconds: 0.01,
                max_seconds: 0.01,
            },
        ],
    )
    .expect("valid test macro")
}
