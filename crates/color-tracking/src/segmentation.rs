//! HSV segmentation, morphology and connected-component analysis.

use std::time::Instant;

use villadion_core::{Frame, Point, Rect};

use crate::hsv::rgb_to_hsv;
use crate::profile::ColorProfile;

/// One colour blob found in a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blob {
    pub rect: Rect,
    pub area: u32,
    pub centroid: Point,
}

/// Build the binary mask (255 = match) for a profile. The mask is the size of
/// the region of interest, and `origin` is the ROI offset inside the frame.
pub fn mask_image(frame: &Frame, profile: &ColorProfile) -> (Vec<u8>, (i32, i32)) {
    let (x0, y0, rw, rh) = roi_bounds(frame, profile);
    let width = rw as usize;
    let height = rh as usize;
    let mut mask = vec![0u8; width * height];
    let source = &frame.rgb;
    let frame_width = frame.width as usize;
    for row in 0..height {
        let sy = y0 as usize + row;
        let frame_row = sy * frame_width * 3;
        let mask_row = row * width;
        for col in 0..width {
            let sx = x0 as usize + col;
            let index = frame_row + sx * 3;
            let hsv = rgb_to_hsv(crate::hsv::Rgb::new(
                source[index],
                source[index + 1],
                source[index + 2],
            ));
            if profile
                .intervals
                .iter()
                .any(|interval| interval.contains(hsv.h, hsv.s, hsv.v))
            {
                mask[mask_row + col] = 255;
            }
        }
    }
    (mask, (x0, y0))
}

fn roi_bounds(frame: &Frame, profile: &ColorProfile) -> (i32, i32, u32, u32) {
    let Some([rx, ry, rw, rh]) = profile.roi else {
        return (0, 0, frame.width, frame.height);
    };
    let x0 = rx.clamp(0, frame.width as i32);
    let y0 = ry.clamp(0, frame.height as i32);
    let x1 = (rx + rw).clamp(x0, frame.width as i32);
    let y1 = (ry + rh).clamp(y0, frame.height as i32);
    let width = (x1 - x0).max(1) as u32;
    let height = (y1 - y0).max(1) as u32;
    (x0, y0, width, height)
}

/// Separate erosion (max over window) or dilation (min over window).
fn morph(mask: &mut [u8], width: usize, height: usize, radius: usize, dilate: bool) {
    if radius == 0 || width == 0 || height == 0 {
        return;
    }
    let mut temp = vec![0u8; mask.len()];
    // Horizontal pass.
    for y in 0..height {
        for x in 0..width {
            let mut value = if dilate { 255u8 } else { 0u8 };
            let start = x.saturating_sub(radius);
            let end = (x + radius).min(width - 1);
            for xx in start..=end {
                let candidate = mask[y * width + xx];
                value = if dilate {
                    value.min(candidate)
                } else {
                    value.max(candidate)
                };
            }
            temp[y * width + x] = value;
        }
    }
    // Vertical pass.
    for y in 0..height {
        for x in 0..width {
            let mut value = if dilate { 255u8 } else { 0u8 };
            let start = y.saturating_sub(radius);
            let end = (y + radius).min(height - 1);
            for yy in start..=end {
                let candidate = temp[yy * width + x];
                value = if dilate {
                    value.min(candidate)
                } else {
                    value.max(candidate)
                };
            }
            mask[y * width + x] = value;
        }
    }
}

/// Apply an opening (remove noise) and a closing (fill holes).
pub fn apply_morphology(mask: &mut [u8], width: usize, height: usize, kernel: u32) {
    if kernel == 0 {
        return;
    }
    let radius = (kernel / 2).max(1) as usize;
    // Opening: erosion then dilation. Dilation takes the minimum so a single
    // zero pixel removes a thin feature; erosion takes the maximum.
    morph(mask, width, height, radius, true);
    morph(mask, width, height, radius, false);
    // Closing: dilation then erosion.
    morph(mask, width, height, radius, false);
    morph(mask, width, height, radius, true);
}

/// Find connected components on a binary mask and filter them.
pub fn components(
    mask: &[u8],
    width: u32,
    height: u32,
    origin: (i32, i32),
    profile: &ColorProfile,
) -> Vec<Blob> {
    let w = width as usize;
    let h = height as usize;
    let mut seen = vec![false; w * h];
    let mut blobs = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..w * h {
        if mask[start] == 0 || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.clear();
        stack.push(start);
        let mut area = 0u32;
        let mut min_x = usize::MAX;
        let mut min_y = usize::MAX;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        let mut sum_x = 0u64;
        let mut sum_y = 0u64;
        while let Some(index) = stack.pop() {
            let x = index % w;
            let y = index / w;
            area += 1;
            sum_x += x as u64;
            sum_y += y as u64;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            let neighbours = [
                (x.wrapping_sub(1), y, x > 0),
                (x + 1, y, x + 1 < w),
                (x, y.wrapping_sub(1), y > 0),
                (x, y + 1, y + 1 < h),
            ];
            for (nx, ny, valid) in neighbours {
                if !valid {
                    continue;
                }
                let neighbour = ny * w + nx;
                if mask[neighbour] != 0 && !seen[neighbour] {
                    seen[neighbour] = true;
                    stack.push(neighbour);
                }
            }
        }
        if area < profile.min_area || area > profile.max_area {
            continue;
        }
        let bw = (max_x - min_x + 1) as u32;
        let bh = (max_y - min_y + 1) as u32;
        let rect = Rect::new(min_x as i32 + origin.0, min_y as i32 + origin.1, bw, bh);
        let ratio = rect.aspect_ratio();
        if ratio < profile.min_aspect_ratio || ratio > profile.max_aspect_ratio {
            continue;
        }
        let centroid = Point::new(
            (sum_x as f64 / f64::from(area)).round() as i32 + origin.0,
            (sum_y as f64 / f64::from(area)).round() as i32 + origin.1,
        );
        blobs.push(Blob {
            rect,
            area,
            centroid,
        });
    }
    // Stable order: largest first.
    blobs.sort_by(|a, b| b.area.cmp(&a.area).then(a.rect.x.cmp(&b.rect.x)));
    blobs
}

/// Run the full pipeline: mask, morphology, connected components.
pub fn detect_blobs(frame: &Frame, profile: &ColorProfile) -> Vec<Blob> {
    let (mut mask, origin) = mask_image(frame, profile);
    let (x0, y0, rw, rh) = roi_bounds(frame, profile);
    debug_assert_eq!((x0, y0), origin);
    apply_morphology(&mut mask, rw as usize, rh as usize, profile.morphology);
    components(&mask, rw, rh, origin, profile)
}

/// Run a detection and time it.
pub fn detect_timed(frame: &Frame, profile: &ColorProfile) -> (Vec<Blob>, f64) {
    let started = Instant::now();
    let blobs = detect_blobs(frame, profile);
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    (blobs, elapsed_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hsv::Rgb;
    use std::sync::atomic::AtomicU64;

    fn frame_with_boxes(size: (u32, u32), boxes: &[(u32, u32, u32, u32, Rgb)]) -> Frame {
        let mut frame = Frame::black(size.0, size.1, &AtomicU64::new(1));
        for &(x, y, w, h, color) in boxes {
            frame.fill_rect(x, y, w, h, [color.r, color.g, color.b]);
        }
        frame
    }

    #[test]
    fn finds_red_box_at_expected_rect() {
        let mut profile = ColorProfile::new("red", Rgb::new(255, 0, 0)).unwrap();
        profile.morphology = 0;
        let frame = frame_with_boxes((120, 80), &[(30, 20, 20, 10, Rgb::new(255, 0, 0))]);
        let blobs = detect_blobs(&frame, &profile);
        assert_eq!(blobs.len(), 1);
        assert_eq!(blobs[0].rect, Rect::new(30, 20, 20, 10));
        assert_eq!(blobs[0].area, 200);
        assert_eq!(blobs[0].centroid, Point::new(40, 25));
    }

    #[test]
    fn finds_multiple_objects() {
        let mut profile = ColorProfile::new("green", Rgb::new(0, 255, 0)).unwrap();
        profile.morphology = 0;
        let frame = frame_with_boxes(
            (160, 100),
            &[
                (10, 10, 12, 12, Rgb::new(0, 255, 0)),
                (80, 50, 16, 16, Rgb::new(0, 255, 0)),
            ],
        );
        let blobs = detect_blobs(&frame, &profile);
        assert_eq!(blobs.len(), 2);
        assert_eq!(blobs[0].area, 256); // largest first
    }

    #[test]
    fn rejects_small_and_skewed_noise() {
        let mut profile = ColorProfile::new("red", Rgb::new(255, 0, 0)).unwrap();
        profile.morphology = 0;
        profile.min_area = 20;
        let frame = frame_with_boxes(
            (160, 100),
            &[
                (10, 10, 3, 3, Rgb::new(255, 0, 0)),  // area 9 -> too small
                (70, 10, 40, 2, Rgb::new(255, 0, 0)), // ratio 20 -> rejected
            ],
        );
        assert!(detect_blobs(&frame, &profile).is_empty());
    }

    #[test]
    fn roi_limits_search_area() {
        let mut profile = ColorProfile::new("blue", Rgb::new(0, 0, 255)).unwrap();
        profile.morphology = 0;
        profile.roi = Some([0, 0, 50, 50]);
        let frame = frame_with_boxes(
            (120, 120),
            &[
                (10, 10, 10, 10, Rgb::new(0, 0, 255)),
                (80, 80, 10, 10, Rgb::new(0, 0, 255)),
            ],
        );
        let blobs = detect_blobs(&frame, &profile);
        assert_eq!(blobs.len(), 1);
        assert_eq!(blobs[0].rect.x, 10);
    }

    #[test]
    fn morphology_removes_single_pixel_noise() {
        let mut profile = ColorProfile::new("red", Rgb::new(255, 0, 0)).unwrap();
        profile.morphology = 2;
        let frame = frame_with_boxes(
            (80, 80),
            &[
                (5, 5, 1, 1, Rgb::new(255, 0, 0)),
                (30, 30, 14, 14, Rgb::new(255, 0, 0)),
            ],
        );
        let blobs = detect_blobs(&frame, &profile);
        assert_eq!(blobs.len(), 1);
        assert_eq!(blobs[0].rect.x, 30);
    }

    #[test]
    fn hue_wrap_color_is_detected() {
        let mut profile = ColorProfile::new("magenta", Rgb::new(255, 0, 200)).unwrap();
        profile.morphology = 0;
        let frame = frame_with_boxes((60, 60), &[(20, 20, 10, 10, Rgb::new(255, 0, 220))]);
        let blobs = detect_blobs(&frame, &profile);
        assert_eq!(blobs.len(), 1);
    }
}
