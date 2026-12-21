//! Performance smoke tests. They measure real work and print the numbers with
//! `--nocapture`. The limits are generous sanity bounds for debug builds, not
//! benchmark claims. Use `cargo test --release` for representative timings.

use std::sync::atomic::AtomicU64;
use std::time::Instant;

use color_tracking::{ColorProfile, ColorTracker, Rgb};
use villadion_core::Frame;
use vision_engine::{match_template, rgb_to_gray, GrayImage, Template};

fn synthetic_frame(width: u32, height: u32) -> Frame {
    let mut frame = Frame::black(width, height, &AtomicU64::new(1));
    let mut seed = 42u32;
    let stride = width as usize;
    for y in 0..height as usize {
        for x in 0..stride {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let v = (seed >> 24) as u8 / 3;
            frame.rgb[(y * stride + x) * 3] = v;
            frame.rgb[(y * stride + x) * 3 + 1] = v;
            frame.rgb[(y * stride + x) * 3 + 2] = v;
        }
    }
    frame.fill_rect(width / 2 - 20, height / 2 - 20, 40, 40, [255, 0, 0]);
    frame.fill_rect(width / 2 - 20, height / 2 - 20, 40, 6, [255, 255, 255]);
    frame
}

#[test]
fn color_tracking_latency_is_measured() {
    let frame = synthetic_frame(640, 360);
    let mut profile = ColorProfile::new("Red", Rgb::new(255, 0, 0)).unwrap();
    profile.morphology = 2;
    let mut tracker = ColorTracker::new(profile);
    let now = Instant::now();
    // Warm up caches and branch predictors.
    let first = tracker.process(&frame, now);
    assert_eq!(first.objects.len(), 1);
    let iterations = 20;
    let started = Instant::now();
    for i in 0..iterations {
        let result = tracker.process(&frame, now + std::time::Duration::from_millis(30 * (i + 1)));
        assert_eq!(result.objects.len(), 1);
    }
    let avg_ms = started.elapsed().as_secs_f64() * 1000.0 / iterations as f64;
    println!("color tracking 640x360 (mask+morphology+components+tracker): {avg_ms:.2} ms/frame (debug build)");
    assert!(
        avg_ms < 1500.0,
        "color tracking is unexpectedly slow: {avg_ms} ms"
    );
}

#[test]
fn template_matching_latency_is_measured() {
    let frame = synthetic_frame(320, 200);
    let gray = rgb_to_gray(&frame);
    let patch = gray;
    let mut pixels = Vec::new();
    for y in 80..104u32 {
        for x in 140..164u32 {
            pixels.push(patch.at(x, y));
        }
    }
    let template = Template::from_gray(
        "patch",
        GrayImage {
            width: 24,
            height: 24,
            pixels,
        },
    );
    // Warm up the integral images path.
    let found = match_template(&frame, &template, 0.8);
    assert!(found.matched, "score {}", found.score);
    let started = Instant::now();
    let iterations = 5;
    for _ in 0..iterations {
        let result = match_template(&frame, &template, 0.8);
        assert!(result.matched);
    }
    let avg_ms = started.elapsed().as_secs_f64() * 1000.0 / iterations as f64;
    println!("template matching 320x200 with 24x24 template: {avg_ms:.2} ms/frame (debug build)");
    assert!(
        avg_ms < 3000.0,
        "template matching is unexpectedly slow: {avg_ms} ms"
    );
}
