//! Integration tests for the vision pipeline: color tracking, template
//! matching, pixel detection and the fusion layer, with deterministic frames.

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use color_tracking::{ColorProfile, ColorTracker, ProfileStore, Rgb};
use detection_fusion::{FusionConfig, FusionEngine};
use villadion_core::frame::FrameSource;
use villadion_core::{Frame, Result as CoreResult};
use vision_engine::{detect_pixel, DetectionProvider, PixelTarget, StrategyKind, TemplateLibrary};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    villadion_workspace_tests::temp_dir(tag)
}

fn scene(with_object: bool, id: u64) -> Frame {
    let mut frame = Frame::black(160, 100, &AtomicU64::new(id));
    frame.id = id;
    // Textured background.
    let mut seed = 987_654u32.wrapping_add(id as u32);
    for y in 0..100 {
        for x in 0..160 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let v = (seed >> 24) as u8 / 3;
            frame.set_pixel(x, y, [v, v, v]);
        }
    }
    if with_object {
        // A red object with a white stripe: textured for NCC, red for HSV.
        frame.fill_rect(60, 40, 24, 24, [255, 0, 0]);
        frame.fill_rect(60, 40, 24, 5, [255, 255, 255]);
    }
    frame
}

/// Source that returns queued frames, then repeats the last one.
struct QueueSource {
    frames: Mutex<Vec<Frame>>,
    last: Mutex<Frame>,
}

impl QueueSource {
    fn new(frames: Vec<Frame>) -> Self {
        let last = frames.last().cloned().unwrap_or_else(|| scene(false, 0));
        Self {
            frames: Mutex::new(frames),
            last: Mutex::new(last),
        }
    }
}

impl FrameSource for QueueSource {
    fn capture(&self) -> CoreResult<Frame> {
        let mut queue = self.frames.lock().unwrap();
        if queue.is_empty() {
            let mut frame = self.last.lock().unwrap().clone();
            frame.captured_at = Instant::now();
            return Ok(frame);
        }
        let mut frame = queue.remove(0);
        // A live source stamps the frame when it captures it, not when the
        // test created the pixel buffer.
        frame.captured_at = Instant::now();
        *self.last.lock().unwrap() = frame.clone();
        Ok(frame)
    }
    fn name(&self) -> &str {
        "queue"
    }
    fn resolution(&self) -> Option<(u32, u32)> {
        Some((160, 100))
    }
}

fn setup(tag: &str, config: FusionConfig) -> (FusionEngine, std::path::PathBuf) {
    let dir = temp_dir(tag);
    let templates = TemplateLibrary::new(dir.join("templates")).unwrap();
    let store = ProfileStore::open(dir.join("profiles")).unwrap();
    let mut profile = ColorProfile::new("Red", Rgb::new(255, 0, 0)).unwrap();
    profile.morphology = 0;
    store.save(&profile).unwrap();
    let frame = scene(true, 1);
    let img = image::RgbImage::from_raw(160, 100, frame.rgb.clone()).unwrap();
    let crop = image::imageops::crop_imm(&img, 60, 40, 24, 24).to_image();
    crop.save(dir.join("templates").join("red.png")).unwrap();
    let engine = FusionEngine::new(Arc::new(QueueSource::new(vec![])), templates, store, config);
    (engine, dir)
}

#[test]
fn color_tracking_finds_object_and_keeps_tracking_id() {
    let mut profile = ColorProfile::new("Red", Rgb::new(255, 0, 0)).unwrap();
    profile.morphology = 0;
    let mut tracker = ColorTracker::new(profile);
    let t0 = Instant::now();
    let first = tracker.process(&scene(true, 1), t0);
    assert_eq!(first.objects.len(), 1);
    let id = first.objects[0].tracking_id;
    // Same object moved 6 px right.
    let mut moved = scene(true, 2);
    moved.fill_rect(60, 40, 24, 24, [40, 40, 40]);
    moved.fill_rect(66, 40, 24, 24, [255, 0, 0]);
    moved.fill_rect(66, 40, 24, 5, [255, 255, 255]);
    let second = tracker.process(&moved, t0 + Duration::from_millis(100));
    assert_eq!(second.objects.len(), 1);
    assert_eq!(
        second.objects[0].tracking_id, id,
        "the same object keeps its id"
    );
    assert!(second.objects[0].centroid.x > first.objects[0].centroid.x);
}

#[test]
fn missing_object_is_not_detected_and_loss_is_reported() {
    let mut profile = ColorProfile::new("Red", Rgb::new(255, 0, 0)).unwrap();
    profile.morphology = 0;
    profile.max_age_seconds = 0.1;
    profile.reacquisition_seconds = 0.5;
    let mut tracker = ColorTracker::new(profile);
    let t0 = Instant::now();
    assert_eq!(tracker.process(&scene(true, 1), t0).objects.len(), 1);
    let empty = tracker.process(&scene(false, 2), t0 + Duration::from_millis(200));
    assert!(empty.objects.is_empty());
    assert_eq!(empty.tracker.lost, 1);
}

#[test]
fn template_matching_finds_and_misses() {
    let (engine, dir) = setup("template", FusionConfig::default());
    let found = {
        let mut library = engine.template_library();
        vision_engine::detect_template(&scene(true, 1), &mut library, "red.png", 0.8)
    };
    assert!(found.detected, "{}", found.detail);
    assert!(found.quality.unwrap() > 0.95);
    let rect = found.bounding_box.unwrap();
    assert_eq!((rect.x, rect.y), (60, 40));

    let missing = {
        let mut library = engine.template_library();
        vision_engine::detect_template(&scene(false, 2), &mut library, "red.png", 0.8)
    };
    assert!(!missing.detected);
    assert!(missing.error.is_none(), "a miss is not an error");
    std::fs::remove_dir_all(&dir).ok();
    let _ = engine;
}

#[test]
fn fusion_rejects_stale_frames_and_handles_capture_failures() {
    let dir = temp_dir("stale");
    let templates = TemplateLibrary::new(dir.join("templates")).unwrap();
    let store = ProfileStore::open(dir.join("profiles")).unwrap();
    let mut profile = ColorProfile::new("Red", Rgb::new(255, 0, 0)).unwrap();
    profile.morphology = 0;
    store.save(&profile).unwrap();

    // Frame captured 2 seconds ago: older than max_frame_age_ms = 250.
    struct OldSource(Frame);
    impl FrameSource for OldSource {
        fn capture(&self) -> CoreResult<Frame> {
            Ok(self.0.clone())
        }
        fn name(&self) -> &str {
            "old"
        }
        fn resolution(&self) -> Option<(u32, u32)> {
            Some((160, 100))
        }
    }
    let old_frame = Frame::new(
        1,
        Instant::now() - Duration::from_secs(2),
        160,
        100,
        scene(true, 1).rgb,
    )
    .unwrap();
    let source = Arc::new(OldSource(old_frame));
    let engine = FusionEngine::new(source, templates, store, FusionConfig::default());
    let result = engine.color_detect("Red");
    assert!(!result.detected);
    assert!(
        result.error.as_deref().unwrap_or("").contains("stale"),
        "{:?}",
        result.error
    );
    assert_eq!(engine.snapshot().rejected_stale, 1);
    std::fs::remove_dir_all(&dir).ok();

    // Capture failure is reported as an error, never as a detection.
    let dir = temp_dir("failing");
    let templates = TemplateLibrary::new(dir.join("templates")).unwrap();
    let store = ProfileStore::open(dir.join("profiles")).unwrap();
    let engine = FusionEngine::new(
        Arc::new(villadion_core::frame::FailingSource),
        templates,
        store,
        FusionConfig::default(),
    );
    let result = engine.template_match("x.png", 0.8);
    assert!(!result.detected);
    assert!(result.error.unwrap().contains("capture failed"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn fused_detection_requires_agreement_and_confirmation() {
    let (engine, dir) = setup(
        "fused",
        FusionConfig {
            confirm_frames: 1,
            ..FusionConfig::default()
        },
    );
    // Replace the source by using an engine with a scripted queue.
    drop(engine);
    let templates = TemplateLibrary::new(dir.join("templates")).unwrap();
    let mut store = ProfileStore::open(dir.join("profiles")).unwrap();
    let profiles = store.list();
    assert_eq!(profiles.len(), 1);
    // Frames: one with the object, repeated.
    let source = Arc::new(QueueSource::new(vec![
        scene(true, 1),
        scene(true, 2),
        scene(false, 3),
        scene(false, 4),
        scene(false, 5),
    ]));
    let engine = FusionEngine::new(
        source,
        templates,
        store,
        FusionConfig {
            confirm_frames: 1,
            loss_frames: 2,
            ..FusionConfig::default()
        },
    );
    let first = engine.fused_detect("red.png", 0.8, "Red");
    assert!(first.detected, "{}", first.detail);
    assert_eq!(first.strategy, StrategyKind::Fusion);
    assert!(first.quality.unwrap() > 0.6);
    assert!(first.tracking_id.is_some());
    let second = engine.fused_detect("red.png", 0.8, "Red");
    assert!(
        second.detected,
        "second frame: {} | diag {:?}",
        second.detail,
        engine.snapshot().last.map(|d| (
            d.template.detected,
            d.template.quality,
            d.color.detected,
            d.color.quality,
            d.detail
        ))
    );
    // One miss holds the confirmed state, the second miss drops it.
    let held = engine.fused_detect("red.png", 0.8, "Red");
    assert!(held.detected, "held: {}", held.detail);
    let dropped = engine.fused_detect("red.png", 0.8, "Red");
    assert!(!dropped.detected, "dropped: {}", dropped.detail);
    assert!(!engine.fused_detect("red.png", 0.8, "Red").detected);
    let snapshot = engine.snapshot();
    assert!(snapshot.evaluations >= 5);
    assert!(snapshot.accepted >= 2);
    let diagnostic = snapshot.last.unwrap();
    assert!(!diagnostic.detail.is_empty());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn pixel_detection_checks_exact_location() {
    let frame = scene(true, 1);
    let hit = detect_pixel(&frame, &PixelTarget::new(70, 50, [255, 0, 0], 8));
    assert!(hit.detected);
    assert_eq!(hit.bounding_box.unwrap().x, 70);
    let miss = detect_pixel(&frame, &PixelTarget::new(70, 50, [0, 255, 0], 8));
    assert!(!miss.detected);
    let outside = detect_pixel(&frame, &PixelTarget::new(500, 500, [0, 0, 0], 8));
    assert!(!outside.detected);
    assert!(outside.error.is_some());
}

#[test]
fn profile_import_export_validation() {
    let dir = temp_dir("profile-io");
    let store = ProfileStore::open(dir.join("profiles")).unwrap();
    let mut profile = ColorProfile::new("Bobber", Rgb::new(230, 40, 40)).unwrap();
    profile.morphology = 1;
    profile.roi = Some([10, 20, 300, 180]);
    let export = dir.join("bobber.json");
    store.export_file(&profile, &export).unwrap();
    let mut imported = store.import_file(&export).unwrap();
    assert_eq!(imported.name, "Bobber");
    assert_eq!(imported.roi, profile.roi);
    assert_eq!(imported.intervals, profile.intervals);
    // Importing again creates a second profile instead of overwriting.
    imported = store.import_file(&export).unwrap();
    assert_ne!(imported.id, profile.id);
    let listed = {
        let mut store = ProfileStore::open(dir.join("profiles")).unwrap();
        store.list()
    };
    assert_eq!(listed.len(), 2);
    std::fs::remove_dir_all(&dir).ok();
}
