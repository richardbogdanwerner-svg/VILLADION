//! Unified vision engine: runs template matching and color tracking, fuses
//! the results with temporal validation and exposes diagnostics.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use color_tracking::{ColorProfile, ColorTracker, ProfileStore, TrackState};
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};
use villadion_core::{Frame, FrameSource, Rect};
use vision_engine::{
    detect_template, now_unix_ms, DetectionProvider, DetectionResult, StrategyKind, TemplateLibrary,
};

pub const FUSION_SCHEMA: &str = "villadion-fusion/v1";

/// Tunable parameters of the fusion layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FusionConfig {
    /// A frame older than this is rejected as stale.
    pub max_frame_age_ms: u64,
    /// Minimum weighted confidence before a fused detection can be positive.
    pub min_confidence: f32,
    /// Weight of the template score in the fused confidence.
    pub template_weight: f32,
    /// Weight of the color coverage score in the fused confidence.
    pub color_weight: f32,
    /// Both strategies count as agreeing when their boxes overlap with at least this IoU.
    pub min_agreement_iou: f32,
    /// Number of consecutive positive frames before the fused state turns true.
    pub confirm_frames: u32,
    /// Number of consecutive misses before the fused state turns false.
    pub loss_frames: u32,
}

impl Default for FusionConfig {
    fn default() -> Self {
        Self {
            max_frame_age_ms: 250,
            min_confidence: 0.55,
            template_weight: 0.5,
            color_weight: 0.5,
            min_agreement_iou: 0.1,
            confirm_frames: 2,
            loss_frames: 3,
        }
    }
}

impl FusionConfig {
    fn weights(&self) -> (f32, f32) {
        let tw = self.template_weight.max(0.0);
        let cw = self.color_weight.max(0.0);
        if tw + cw <= f64::EPSILON as f32 {
            (0.5, 0.5)
        } else {
            (tw / (tw + cw), cw / (tw + cw))
        }
    }
}

/// Temporal validation state for one fusion key (template + profile).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TemporalState {
    pub consecutive_hits: u32,
    pub consecutive_misses: u32,
    pub confirmed: bool,
    pub last_confidence: f32,
    /// Exponentially smoothed confidence, 0.3 new / 0.7 old.
    pub smoothed_confidence: f32,
}

/// Diagnostic record of the latest fused evaluation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FusionDiagnostic {
    pub key: String,
    pub frame_id: u64,
    pub frame_age_ms: f64,
    pub template: DetectionResult,
    pub color: DetectionResult,
    pub fused_confidence: f32,
    pub consistent: bool,
    pub temporal: TemporalState,
    pub evaluated: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FusionSnapshot {
    pub config: FusionConfig,
    pub last: Option<FusionDiagnostic>,
    pub evaluations: u64,
    pub accepted: u64,
    pub rejected_stale: u64,
    pub rejected_inconsistent: u64,
    pub rejected_low_confidence: u64,
    /// Mean frame processing time over all fused evaluations, in milliseconds.
    pub avg_processing_time_ms: f64,
    /// Detection success rate (accepted / evaluations), 0.0 when no evaluation ran.
    pub detection_success_rate: f64,
}

#[derive(Default)]
struct FusionState {
    temporal: TemporalState,
    last: Option<FusionDiagnostic>,
}

/// The unified vision engine. It implements `DetectionProvider`.
pub struct FusionEngine {
    source: Arc<dyn FrameSource>,
    templates: Mutex<TemplateLibrary>,
    profiles: Mutex<ProfileStore>,
    trackers: Mutex<HashMap<String, ColorTracker>>,
    profile_cache: Mutex<HashMap<String, ColorProfile>>,
    config: Mutex<FusionConfig>,
    states: Mutex<HashMap<String, FusionState>>,
    counters: Mutex<Counters>,
    last_frame: Mutex<Option<Frame>>,
    started: Instant,
}

#[derive(Default)]
struct Counters {
    evaluations: u64,
    accepted: u64,
    rejected_stale: u64,
    rejected_inconsistent: u64,
    rejected_low_confidence: u64,
    total_processing_ms: f64,
}

impl FusionEngine {
    pub fn new(
        source: Arc<dyn FrameSource>,
        templates: TemplateLibrary,
        profiles: ProfileStore,
        config: FusionConfig,
    ) -> Self {
        Self {
            source,
            templates: Mutex::new(templates),
            profiles: Mutex::new(profiles),
            trackers: Mutex::new(HashMap::new()),
            profile_cache: Mutex::new(HashMap::new()),
            config: Mutex::new(config),
            states: Mutex::new(HashMap::new()),
            counters: Mutex::new(Counters::default()),
            last_frame: Mutex::new(None),
            started: Instant::now(),
        }
    }

    pub fn source_name(&self) -> &str {
        self.source.name()
    }

    /// Shared handle to the underlying frame source (used by the capture thread).
    pub fn source_arc(&self) -> Arc<dyn FrameSource> {
        self.source.clone()
    }

    pub fn source_resolution(&self) -> Option<(u32, u32)> {
        self.source.resolution()
    }

    pub fn config(&self) -> FusionConfig {
        self.config.lock().expect("fusion config lock").clone()
    }

    pub fn set_config(&self, config: FusionConfig) {
        *self.config.lock().expect("fusion config lock") = config;
    }

    pub fn template_library(&self) -> std::sync::MutexGuard<'_, TemplateLibrary> {
        self.templates.lock().expect("template library lock")
    }

    pub fn profile_store(&self) -> std::sync::MutexGuard<'_, ProfileStore> {
        self.profiles.lock().expect("profile store lock")
    }

    /// Drop cached profiles and trackers. Call after profile edits.
    pub fn invalidate_profiles(&self) {
        self.profile_cache
            .lock()
            .expect("profile cache lock")
            .clear();
        self.trackers.lock().expect("tracker lock").clear();
    }

    /// Forget temporal state and trackers. Call when a macro stops.
    pub fn reset_tracking(&self) {
        self.trackers.lock().expect("tracker lock").clear();
        self.states.lock().expect("fusion state lock").clear();
        self.last_frame.lock().expect("frame lock").take();
    }

    pub fn snapshot(&self) -> FusionSnapshot {
        let counters = self.counters.lock().expect("fusion counters lock");
        let states = self.states.lock().expect("fusion state lock");
        FusionSnapshot {
            config: self.config(),
            last: states
                .values()
                .filter_map(|s| s.last.clone())
                .max_by_key(|d| d.frame_id),
            evaluations: counters.evaluations,
            accepted: counters.accepted,
            rejected_stale: counters.rejected_stale,
            rejected_inconsistent: counters.rejected_inconsistent,
            rejected_low_confidence: counters.rejected_low_confidence,
            avg_processing_time_ms: if counters.evaluations > 0 {
                counters.total_processing_ms / counters.evaluations as f64
            } else {
                0.0
            },
            detection_success_rate: if counters.evaluations > 0 {
                counters.accepted as f64 / counters.evaluations as f64
            } else {
                0.0
            },
        }
    }

    /// Grab a fresh frame. Returns Err(text) for capture failure or staleness.
    fn fresh_frame(&self) -> Result<Frame, String> {
        let frame = self
            .source
            .capture()
            .map_err(|err| format!("capture failed: {err}"))?;
        let max_age = Duration::from_millis(self.config().max_frame_age_ms.max(1));
        if frame.is_stale(max_age) {
            self.counters
                .lock()
                .expect("fusion counters lock")
                .rejected_stale += 1;
            return Err(format!(
                "stale frame {} (age {:.1} ms > {} ms)",
                frame.id,
                frame.age().as_secs_f64() * 1000.0,
                max_age.as_millis()
            ));
        }
        *self.last_frame.lock().expect("frame lock") = Some(frame.clone());
        Ok(frame)
    }

    fn resolve_profile(&self, key: &str) -> Option<ColorProfile> {
        if let Some(profile) = self
            .profile_cache
            .lock()
            .expect("profile cache lock")
            .get(key)
            .cloned()
        {
            return Some(profile);
        }
        let listed = self.profiles.lock().expect("profile store lock").list();
        let mut cache = self.profile_cache.lock().expect("profile cache lock");
        let mut found = None;
        for profile in listed {
            if profile.id == key || profile.name.eq_ignore_ascii_case(key) {
                found = Some(profile.clone());
            }
            cache.insert(profile.id.clone(), profile.clone());
            cache.insert(profile.name.to_lowercase(), profile);
        }
        if found.is_none() {
            found = cache.get(key).cloned();
        }
        found
    }

    /// Run color tracking on an existing frame.
    fn color_on_frame(&self, frame: &Frame, profile_key: &str) -> DetectionResult {
        let Some(profile) = self.resolve_profile(profile_key) else {
            return DetectionResult::failed(
                StrategyKind::ColorTracking,
                format!("color profile '{profile_key}' not found"),
            );
        };
        let mut result = DetectionResult::empty(StrategyKind::ColorTracking);
        result.frame_id = Some(frame.id);
        result.timestamp_unix_ms = now_unix_ms();
        let mut trackers = self.trackers.lock().expect("tracker lock");
        let tracker = trackers
            .entry(profile.id.clone())
            .or_insert_with(|| ColorTracker::new(profile.clone()));
        if tracker.profile() != &profile {
            tracker.set_profile(profile.clone());
        }
        let now = Instant::now();
        let output = tracker.process(frame, now);
        result.frame_timestamp_ms =
            now.saturating_duration_since(self.started).as_secs_f64() * 1000.0;
        result.processing_time_ms = output.processing_ms;
        result.detail = format!(
            "{} object(s), {} blob(s), {} lost",
            output.objects.len(),
            output.total_blobs,
            output.tracker.lost
        );
        if let Some(best) = output
            .objects
            .iter()
            .filter(|o| o.state != TrackState::Lost)
            .max_by_key(|o| o.area)
        {
            result.detected = true;
            result.tracking_id = Some(best.tracking_id);
            result.bounding_box = Some(best.rect);
            result.center = Some(best.centroid);
            result.area = Some(best.area);
            let box_area = best.rect.area().max(1) as f32;
            // Pixel coverage inside the bounding box: a real, measured score.
            result.quality = Some((best.area as f32 / box_area).clamp(0.0, 1.0));
            result
                .detail
                .push_str(&format!(", best id {}", best.tracking_id));
        }
        result
    }

    /// Run template matching on an existing frame.
    fn template_on_frame(&self, frame: &Frame, template: &str, threshold: f32) -> DetectionResult {
        let mut templates = self.templates.lock().expect("template library lock");
        detect_template(frame, &mut templates, template, threshold)
    }

    /// Fuse two results for the same frame and apply temporal validation.
    fn fuse_results(
        &self,
        key: &str,
        frame: &Frame,
        template: DetectionResult,
        color: DetectionResult,
    ) -> DetectionResult {
        let config = self.config();
        let (tw, cw) = config.weights();
        let mut fused = DetectionResult::empty(StrategyKind::Fusion);
        fused.frame_id = Some(frame.id);
        fused.timestamp_unix_ms = now_unix_ms();
        fused.frame_timestamp_ms = color.frame_timestamp_ms;
        fused.processing_time_ms = template.processing_time_ms + color.processing_time_ms;

        {
            let mut counters = self.counters.lock().expect("fusion counters lock");
            counters.evaluations += 1;
            counters.total_processing_ms += template.processing_time_ms + color.processing_time_ms;
        }

        if template.error.is_some() || color.error.is_some() {
            let mut errors = Vec::new();
            if let Some(err) = &template.error {
                errors.push(format!("template: {err}"));
            }
            if let Some(err) = &color.error {
                errors.push(format!("color: {err}"));
            }
            fused.error = Some(errors.join("; "));
            fused.detail = "strategy error".into();
            self.record_miss(
                key,
                &config,
                frame,
                template,
                color,
                fused.clone(),
                false,
                "strategy error",
            );
            return fused;
        }

        let template_ok = template.detected;
        let color_ok = color.detected;
        let template_score = template.quality.unwrap_or(0.0).clamp(0.0, 1.0);
        let color_score = color.quality.unwrap_or(0.0).clamp(0.0, 1.0);

        // Agreement check when both strategies see something.
        let mut consistent = true;
        if template_ok && color_ok {
            if let (Some(a), Some(b)) = (template.bounding_box, color.bounding_box) {
                consistent = a.iou(&b) >= f64::from(config.min_agreement_iou);
                if !consistent {
                    // Close centres still agree even when boxes have different sizes.
                    let distance = a.center_distance(&b);
                    let tolerance =
                        f64::from(a.width.max(a.height).max(b.width.max(b.height))) * 0.75;
                    consistent = distance <= tolerance.max(8.0);
                }
            }
        }

        // Confidence: weighted mean over the strategies that produced a score.
        let mut confidence = 0.0f32;
        if template_ok || color_ok {
            if template_ok && color_ok {
                confidence = template_score * tw + color_score * cw;
            } else if template_ok {
                confidence = template_score * tw;
            } else {
                confidence = color_score * cw;
            }
        }

        let mut detail = String::new();
        let candidate = if !consistent {
            detail.push_str("inconsistent strategies; ");
            self.counters
                .lock()
                .expect("fusion counters lock")
                .rejected_inconsistent += 1;
            false
        } else if !(template_ok || color_ok) {
            detail.push_str("no strategy detected; ");
            false
        } else if confidence < config.min_confidence {
            detail.push_str(&format!(
                "confidence {:.2} below minimum {:.2}; ",
                confidence, config.min_confidence
            ));
            self.counters
                .lock()
                .expect("fusion counters lock")
                .rejected_low_confidence += 1;
            false
        } else {
            true
        };

        // Box selection: intersection when both agree, else the detecting strategy.
        if candidate {
            let chosen = match (template_ok, color_ok) {
                (true, true) => template
                    .bounding_box
                    .zip(color.bounding_box)
                    .and_then(|(a, b)| a.intersection(&b).or(Some(a)))
                    .or(template.bounding_box),
                (true, false) => template.bounding_box,
                (false, true) => color.bounding_box,
                (false, false) => None,
            };
            if let Some(rect) = chosen {
                fused = fused.with_box(rect);
            }
            fused.tracking_id = color.tracking_id;
            detail.push_str("candidate accepted; ");
        }
        fused.quality = Some(confidence);

        // Temporal validation.
        let temporal = {
            let mut states = self.states.lock().expect("fusion state lock");
            let state = states.entry(key.to_string()).or_default();
            let temporal = &mut state.temporal;
            if candidate {
                temporal.consecutive_hits = temporal.consecutive_hits.saturating_add(1);
                temporal.consecutive_misses = 0;
                if temporal.consecutive_hits >= config.confirm_frames.max(1) {
                    temporal.confirmed = true;
                }
            } else {
                temporal.consecutive_misses = temporal.consecutive_misses.saturating_add(1);
                temporal.consecutive_hits = 0;
                if temporal.consecutive_misses >= config.loss_frames.max(1) {
                    temporal.confirmed = false;
                }
            }
            temporal.last_confidence = confidence;
            temporal.smoothed_confidence =
                if temporal.consecutive_misses == 1 && temporal.smoothed_confidence == 0.0 {
                    confidence
                } else {
                    temporal.smoothed_confidence * 0.7 + confidence * 0.3
                };
            temporal.clone()
        };

        fused.detected = temporal.confirmed;
        if fused.detected {
            self.counters.lock().expect("fusion counters lock").accepted += 1;
            if !candidate {
                detail.push_str("confirmed by temporal hold; ");
                // During the loss hysteresis the last box is kept for reference.
                if let Some(rect) = self.last_box(key) {
                    fused = fused.with_box(rect);
                }
            }
        }
        detail.push_str(&format!(
            "confidence {:.2}, hits {}, misses {}",
            confidence, temporal.consecutive_hits, temporal.consecutive_misses
        ));
        fused.detail = detail;

        self.store_diagnostic(key, frame, template, color, &fused, consistent, temporal);
        debug!(key, detected = fused.detected, confidence, "fusion result");
        fused
    }

    fn last_box(&self, key: &str) -> Option<Rect> {
        let states = self.states.lock().expect("fusion state lock");
        states.get(key).and_then(|s| s.last.as_ref()).and_then(|d| {
            if d.fused_confidence > 0.0 {
                d.template
                    .bounding_box
                    .filter(|_| d.template.detected)
                    .or(d.color.bounding_box.filter(|_| d.color.detected))
            } else {
                None
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn record_miss(
        &self,
        key: &str,
        config: &FusionConfig,
        frame: &Frame,
        template: DetectionResult,
        color: DetectionResult,
        mut fused: DetectionResult,
        consistent: bool,
        reason: &str,
    ) {
        let temporal = {
            let mut states = self.states.lock().expect("fusion state lock");
            let state = states.entry(key.to_string()).or_default();
            let temporal = &mut state.temporal;
            temporal.consecutive_hits = 0;
            temporal.consecutive_misses = temporal.consecutive_misses.saturating_add(1);
            if temporal.consecutive_misses >= config.loss_frames.max(1) {
                temporal.confirmed = false;
            }
            temporal.last_confidence = 0.0;
            temporal.smoothed_confidence *= 0.7;
            temporal.clone()
        };
        fused.detected = false;
        fused.detail = format!("{reason}; misses {}", temporal.consecutive_misses);
        self.store_diagnostic(key, frame, template, color, &fused, consistent, temporal);
    }

    #[allow(clippy::too_many_arguments)]
    fn store_diagnostic(
        &self,
        key: &str,
        frame: &Frame,
        template: DetectionResult,
        color: DetectionResult,
        fused: &DetectionResult,
        consistent: bool,
        temporal: TemporalState,
    ) {
        let diagnostic = FusionDiagnostic {
            key: key.to_string(),
            frame_id: frame.id,
            frame_age_ms: frame.age().as_secs_f64() * 1000.0,
            template,
            color,
            fused_confidence: fused.quality.unwrap_or(0.0),
            consistent,
            temporal,
            evaluated: fused.error.is_none(),
            detail: fused.detail.clone(),
        };
        let mut states = self.states.lock().expect("fusion state lock");
        let state = states.entry(key.to_string()).or_default();
        state.last = Some(diagnostic);
    }
}

impl DetectionProvider for FusionEngine {
    fn template_match(&self, template: &str, threshold: f32) -> DetectionResult {
        match self.fresh_frame() {
            Ok(frame) => self.template_on_frame(&frame, template, threshold),
            Err(err) => DetectionResult::failed(StrategyKind::TemplateMatching, err),
        }
    }

    fn color_detect(&self, profile: &str) -> DetectionResult {
        match self.fresh_frame() {
            Ok(frame) => self.color_on_frame(&frame, profile),
            Err(err) => DetectionResult::failed(StrategyKind::ColorTracking, err),
        }
    }

    fn tracking_id_present(&self, profile: &str, tracking_id: u64) -> DetectionResult {
        let mut result = self.color_detect(profile);
        let present = result.detected && result.tracking_id == Some(tracking_id);
        result.detected = present;
        result.detail = format!("{}; requested id {tracking_id}", result.detail);
        if !present && result.error.is_none() {
            // Keep the box of the visible object for diagnostics, but report no match.
            result.tracking_id = Some(tracking_id);
        }
        result
    }

    fn reset(&self) {
        self.reset_tracking();
    }

    fn fused_detect(&self, template: &str, threshold: f32, profile: &str) -> DetectionResult {
        let frame = match self.fresh_frame() {
            Ok(frame) => frame,
            Err(err) => return DetectionResult::failed(StrategyKind::Fusion, err),
        };
        let template_result = self.template_on_frame(&frame, template, threshold);
        let color_result = self.color_on_frame(&frame, profile);
        let key = format!(
            "{}|{}",
            template.trim().to_lowercase(),
            profile.trim().to_lowercase()
        );
        self.fuse_results(&key, &frame, template_result, color_result)
    }
}

impl Drop for FusionEngine {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.trackers.lock() {
            guard.clear();
        }
    }
}

/// Small helper to log the start of a detection run.
pub fn log_profile_missing(key: &str) {
    warn!(profile = key, "color profile not available");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use image as _;
    use std::sync::atomic::AtomicU64;
    use std::sync::Mutex as StdMutex;
    use villadion_core::frame::FrameSource;
    use villadion_core::Result as CoreResult;

    /// Source that returns a scripted sequence of frames.
    struct ScriptedSource {
        frames: StdMutex<Vec<Frame>>,
        fallback: Frame,
    }

    impl ScriptedSource {
        fn new(frames: Vec<Frame>, fallback: Frame) -> Self {
            Self {
                frames: StdMutex::new(frames),
                fallback,
            }
        }
    }

    impl FrameSource for ScriptedSource {
        fn capture(&self) -> CoreResult<Frame> {
            let mut frames = self.frames.lock().unwrap();
            if frames.is_empty() {
                Ok(self.fallback.clone())
            } else {
                Ok(frames.remove(0))
            }
        }
        fn name(&self) -> &str {
            "scripted"
        }
        fn resolution(&self) -> Option<(u32, u32)> {
            Some((self.fallback.width, self.fallback.height))
        }
    }

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("villadion-fusion-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn screen_frame(id: u64, with_object: bool) -> Frame {
        let mut frame = Frame::black(120, 90, &AtomicU64::new(id));
        frame.id = id;
        if with_object {
            frame.fill_rect(40, 30, 20, 20, [255, 0, 0]);
            frame.fill_rect(40, 30, 20, 4, [255, 255, 255]);
        }
        frame
    }

    fn engine_with(
        source: Arc<dyn FrameSource>,
        dir: &std::path::Path,
        config: FusionConfig,
    ) -> FusionEngine {
        let templates = TemplateLibrary::new(dir.join("templates")).unwrap();
        let store = ProfileStore::open(dir.join("profiles")).unwrap();
        let mut profile = ColorProfile::new("Red", color_tracking::Rgb::new(255, 0, 0)).unwrap();
        profile.morphology = 0;
        store.save(&profile).unwrap();
        // Template of a red patch with a white stripe (a flat colour has no
        // texture, so normalized cross-correlation is undefined).
        let mut template_frame = Frame::black(120, 90, &AtomicU64::new(1));
        template_frame.fill_rect(40, 30, 20, 20, [255, 0, 0]);
        template_frame.fill_rect(40, 30, 20, 4, [255, 255, 255]);
        let img = image::RgbImage::from_raw(120, 90, template_frame.rgb.clone()).unwrap();
        let cropped = image::imageops::crop_imm(&img, 40, 30, 20, 20).to_image();
        cropped.save(dir.join("templates").join("red.png")).unwrap();
        FusionEngine::new(source, templates, store, config)
    }

    #[test]
    fn fused_detection_requires_confirmation() {
        let dir = temp_root("confirm");
        let source = Arc::new(ScriptedSource::new(vec![], screen_frame(1, true)));
        let engine = engine_with(source, &dir, FusionConfig::default());
        let first = engine.fused_detect("red.png", 0.8, "Red");
        assert!(
            !first.detected,
            "first frame only arms the temporal filter: {}",
            first.detail
        );
        let second = engine.fused_detect("red.png", 0.8, "Red");
        assert!(second.detected, "{}", second.detail);
        assert_eq!(second.strategy, StrategyKind::Fusion);
        assert!(second.quality.unwrap() > 0.5);
        assert!(second.tracking_id.is_some());
        let diagnostic = engine.snapshot().last.unwrap();
        assert!(diagnostic.template.detected && diagnostic.color.detected);
        assert!(diagnostic.consistent);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn loss_hysteresis_keeps_state_then_drops() {
        let dir = temp_root("loss");
        // Frame 1 has the object, frames 2 and 3 are empty.
        let source = Arc::new(ScriptedSource::new(
            vec![
                screen_frame(1, true),
                screen_frame(2, false),
                screen_frame(3, false),
            ],
            screen_frame(9, false),
        ));
        let config = FusionConfig {
            confirm_frames: 1,
            loss_frames: 2,
            ..FusionConfig::default()
        };
        let engine = engine_with(source, &dir, config);
        assert!(engine.fused_detect("red.png", 0.8, "Red").detected);
        let held = engine.fused_detect("red.png", 0.8, "Red");
        assert!(held.detected, "one miss must not drop the confirmed state");
        let dropped = engine.fused_detect("red.png", 0.8, "Red");
        assert!(
            !dropped.detected,
            "the second miss must drop the state: {}",
            dropped.detail
        );
        assert!(!engine.fused_detect("red.png", 0.8, "Red").detected);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_profile_and_template_report_errors() {
        let dir = temp_root("errors");
        let source = Arc::new(ScriptedSource::new(vec![], screen_frame(1, true)));
        let engine = engine_with(source, &dir, FusionConfig::default());
        let missing_profile = engine.color_detect("DoesNotExist");
        assert!(!missing_profile.detected);
        assert!(missing_profile.error.unwrap().contains("not found"));
        let missing_template = engine.template_match("nope.png", 0.8);
        assert!(!missing_template.detected);
        assert!(missing_template.error.is_some());
        let fused = engine.fused_detect("nope.png", 0.8, "Red");
        assert!(!fused.detected);
        assert!(fused.error.is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn tracking_id_present_checks_identity() {
        let dir = temp_root("tracking");
        let source = Arc::new(ScriptedSource::new(vec![], screen_frame(1, true)));
        let engine = engine_with(source, &dir, FusionConfig::default());
        let first = engine.color_detect("Red");
        assert!(first.detected);
        let id = first.tracking_id.unwrap();
        assert!(engine.tracking_id_present("Red", id).detected);
        assert!(!engine.tracking_id_present("Red", id + 100).detected);
        std::fs::remove_dir_all(&dir).ok();
    }
}
