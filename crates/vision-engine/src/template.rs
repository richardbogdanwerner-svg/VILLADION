//! Template matching with normalized cross-correlation (NCC).
//!
//! Everything here is pure Rust. Frames are converted to luma `f32` once per
//! capture. A template is cached in memory until its file changes.
//! The quality score is a real NCC value in 0.0..=1.0.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use tracing::warn;
use villadion_core::{Frame, Point, Rect};

use crate::types::{now_unix_ms, DetectionResult, StrategyKind};

pub const SUPPORTED_TEMPLATE_SUFFIXES: [&str; 5] = [".png", ".jpg", ".jpeg", ".bmp", ".webp"];

/// A grayscale image with values in 0.0..=1.0.
#[derive(Debug, Clone)]
pub struct GrayImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<f32>,
}

impl GrayImage {
    pub fn from_rgb(width: u32, height: u32, rgb: &[u8]) -> Self {
        let mut pixels = Vec::with_capacity((width * height) as usize);
        for chunk in rgb.chunks_exact(3) {
            let luma = 0.299 * f32::from(chunk[0])
                + 0.587 * f32::from(chunk[1])
                + 0.114 * f32::from(chunk[2]);
            pixels.push(luma / 255.0);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn at(&self, x: u32, y: u32) -> f32 {
        self.pixels[(y * self.width + x) as usize]
    }
}

pub fn rgb_to_gray(frame: &Frame) -> GrayImage {
    GrayImage::from_rgb(frame.width, frame.height, &frame.rgb)
}

/// A loaded template with precomputed statistics.
#[derive(Debug, Clone)]
pub struct Template {
    pub name: String,
    pub gray: GrayImage,
    mean: f64,
    norm: f64,
    pub modified: Option<std::time::SystemTime>,
}

impl Template {
    pub fn from_gray(name: &str, gray: GrayImage) -> Self {
        let n = gray.pixels.len().max(1) as f64;
        let mean = gray.pixels.iter().map(|&v| f64::from(v)).sum::<f64>() / n;
        let variance = gray
            .pixels
            .iter()
            .map(|&v| {
                let d = f64::from(v) - mean;
                d * d
            })
            .sum::<f64>();
        Self {
            name: name.to_string(),
            gray,
            mean,
            norm: variance.sqrt(),
            modified: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum TemplateError {
    #[error("template name must be a plain file name from the template library")]
    InvalidName,
    #[error("template '{0}' was not found in the template library")]
    NotFound(String),
    #[error("template file is too large (limit 20 MB)")]
    TooLarge,
    #[error("template could not be decoded: {0}")]
    Decode(String),
    #[error("template I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Validate a template file name. Paths and `..` are rejected.
pub fn validate_template_name(name: &str) -> Result<String, TemplateError> {
    let clean = name.trim();
    if clean.is_empty()
        || clean.len() > 120
        || clean.contains('/')
        || clean.contains('\\')
        || clean.contains("..")
        || clean.contains(':')
    {
        return Err(TemplateError::InvalidName);
    }
    Ok(clean.to_string())
}

pub fn is_supported_template(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let ext = format!(".{}", ext.to_ascii_lowercase());
            SUPPORTED_TEMPLATE_SUFFIXES.contains(&ext.as_str())
        })
        .unwrap_or(false)
}

/// Decode an image file to a `GrayImage` using the `image` crate.
pub fn load_gray_file(path: &Path) -> Result<GrayImage, TemplateError> {
    let meta = std::fs::metadata(path)?;
    if meta.len() > 20 * 1024 * 1024 {
        return Err(TemplateError::TooLarge);
    }
    let decoded = image::open(path).map_err(|err| TemplateError::Decode(err.to_string()))?;
    let rgb = decoded.to_rgb8();
    let (width, height) = rgb.dimensions();
    Ok(GrayImage::from_rgb(width, height, rgb.as_raw()))
}

/// Template library with an in-memory cache.
pub struct TemplateLibrary {
    directory: PathBuf,
    cache: HashMap<String, Template>,
}

impl TemplateLibrary {
    pub fn new(directory: impl Into<PathBuf>) -> std::io::Result<Self> {
        let directory = directory.into();
        std::fs::create_dir_all(&directory)?;
        Ok(Self {
            directory,
            cache: HashMap::new(),
        })
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn list(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.directory) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && is_supported_template(path)
                    && !path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with('.'))
                        .unwrap_or(false)
            })
            .filter_map(|path| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_string)
            })
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    pub fn resolve(&self, name: &str) -> Result<PathBuf, TemplateError> {
        let clean = validate_template_name(name)?;
        let path = self.directory.join(&clean);
        if !path.is_file() || !is_supported_template(&path) {
            return Err(TemplateError::NotFound(clean));
        }
        Ok(path)
    }

    /// Load (or return the cached) template.
    pub fn get(&mut self, name: &str) -> Result<Template, TemplateError> {
        let path = self.resolve(name)?;
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let clean = validate_template_name(name)?;
        if let Some(cached) = self.cache.get(&clean) {
            if cached.modified == modified {
                return Ok(cached.clone());
            }
        }
        let gray = load_gray_file(&path)?;
        let mut template = Template::from_gray(&clean, gray);
        template.modified = modified;
        self.cache.insert(clean, template.clone());
        Ok(template)
    }

    pub fn invalidate(&mut self, name: &str) {
        self.cache.remove(name);
    }

    /// Copy an image file into the library after checking that it decodes.
    pub fn import(
        &mut self,
        source: &Path,
        wanted_name: Option<&str>,
        overwrite: bool,
    ) -> Result<String, TemplateError> {
        if !source.is_file() {
            return Err(TemplateError::NotFound(source.display().to_string()));
        }
        let raw_name = wanted_name.map(str::to_string).unwrap_or_else(|| {
            source
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("template.png")
                .to_string()
        });
        let mut name = validate_template_name(&raw_name)?;
        if !is_supported_template(Path::new(&name)) {
            let stem = Path::new(&name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("template");
            name = format!("{stem}.png");
        }
        let target = self.directory.join(&name);
        if target.exists() && !overwrite {
            return Err(TemplateError::Decode(format!(
                "a template named '{name}' already exists"
            )));
        }
        load_gray_file(source)?;
        std::fs::copy(source, &target)?;
        self.cache.remove(&name);
        Ok(name)
    }

    pub fn remove(&mut self, name: &str) -> Result<(), TemplateError> {
        let path = self.resolve(name)?;
        std::fs::remove_file(path)?;
        self.cache.remove(name);
        Ok(())
    }
}

/// Result of one template search before it becomes a `DetectionResult`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchBox {
    pub matched: bool,
    pub score: f32,
    pub rect: Rect,
}

impl MatchBox {
    pub fn center(&self) -> Point {
        self.rect.center()
    }
}

/// Find `template` inside `frame` with normalized cross-correlation.
/// The search returns the best match above `threshold`.
pub fn match_template(frame: &Frame, template: &Template, threshold: f32) -> MatchBox {
    let screen = rgb_to_gray(frame);
    match_gray(&screen, template, threshold)
}

/// Same as `match_template` on an already converted grayscale frame.
pub fn match_gray(screen: &GrayImage, template: &Template, threshold: f32) -> MatchBox {
    let tw = template.gray.width as usize;
    let th = template.gray.height as usize;
    let sw = screen.width as usize;
    let sh = screen.height as usize;
    let empty = MatchBox {
        matched: false,
        score: 0.0,
        rect: Rect::new(0, 0, tw as u32, th as u32),
    };
    if tw == 0 || th == 0 || tw > sw || th > sh || template.norm < 1e-6 {
        return empty;
    }

    // Integral images of the screen for fast window mean and variance.
    let stride = sw + 1;
    let mut integral = vec![0f64; stride * (sh + 1)];
    let mut integral_sq = vec![0f64; stride * (sh + 1)];
    for y in 0..sh {
        let mut row_sum = 0.0;
        let mut row_sq = 0.0;
        for x in 0..sw {
            let value = f64::from(screen.at(x as u32, y as u32));
            row_sum += value;
            row_sq += value * value;
            integral[(y + 1) * stride + x + 1] = integral[y * stride + x + 1] + row_sum;
            integral_sq[(y + 1) * stride + x + 1] = integral_sq[y * stride + x + 1] + row_sq;
        }
    }
    let window_sum = |x: usize, y: usize| -> f64 {
        integral[(y + th) * stride + x + tw]
            - integral[y * stride + x + tw]
            - integral[(y + th) * stride + x]
            + integral[y * stride + x]
    };
    let window_sq = |x: usize, y: usize| -> f64 {
        integral_sq[(y + th) * stride + x + tw]
            - integral_sq[y * stride + x + tw]
            - integral_sq[(y + th) * stride + x]
            + integral_sq[y * stride + x]
    };

    let n = (tw * th) as f64;
    let mut best_score = f32::NEG_INFINITY;
    let mut best_x = 0usize;
    let mut best_y = 0usize;

    for y in 0..=(sh - th) {
        for x in 0..=(sw - tw) {
            let sum = window_sum(x, y);
            let sum_sq = window_sq(x, y);
            let mean = sum / n;
            let variance = (sum_sq - n * mean * mean).max(0.0);
            let norm = variance.sqrt();
            if norm < 1e-6 {
                continue;
            }
            let mut cross = 0.0f64;
            for ty in 0..th {
                let screen_row = (y + ty) * sw + x;
                let template_row = ty * tw;
                for tx in 0..tw {
                    cross += f64::from(screen.pixels[screen_row + tx])
                        * f64::from(template.gray.pixels[template_row + tx]);
                }
            }
            let numerator = cross - n * mean * template.mean;
            let score = (numerator / (norm * template.norm)) as f32;
            if score > best_score {
                best_score = score;
                best_x = x;
                best_y = y;
            }
        }
    }

    if !best_score.is_finite() {
        return empty;
    }
    let score = best_score.clamp(0.0, 1.0);
    MatchBox {
        matched: score >= threshold.clamp(0.0, 1.0),
        score,
        rect: Rect::new(best_x as i32, best_y as i32, tw as u32, th as u32),
    }
}

/// Search the screen for a template and build a standard detection result.
pub fn detect_template(
    frame: &Frame,
    library: &mut TemplateLibrary,
    template_name: &str,
    threshold: f32,
) -> DetectionResult {
    let started = Instant::now();
    let mut result = DetectionResult::empty(StrategyKind::TemplateMatching);
    result.frame_id = Some(frame.id);
    result.frame_timestamp_ms = frame.age().as_secs_f64() * 1000.0;
    match library.get(template_name) {
        Ok(template) => {
            let found = match_template(frame, &template, threshold);
            result.processing_time_ms = started.elapsed().as_secs_f64() * 1000.0;
            result.detected = found.matched;
            result.quality = Some(found.score);
            result.bounding_box = Some(found.rect);
            result.center = Some(found.rect.center());
            result.area = Some(found.rect.area() as u32);
            result.detail = format!("{} score {:.3}", template_name, found.score);
            result.timestamp_unix_ms = now_unix_ms();
            result
        }
        Err(err) => {
            warn!(template = template_name, %err, "template detection failed");
            let mut failed =
                DetectionResult::failed(StrategyKind::TemplateMatching, err.to_string());
            failed.frame_id = Some(frame.id);
            failed.processing_time_ms = started.elapsed().as_secs_f64() * 1000.0;
            failed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    fn synthetic_screen() -> (Frame, GrayImage) {
        let mut frame = Frame::black(200, 140, &AtomicU64::new(1));
        // Pseudo-random background.
        let mut seed = 12345u32;
        for y in 0..140 {
            for x in 0..200 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let v = (seed >> 24) as u8 / 4;
                frame.set_pixel(x, y, [v, v, v]);
            }
        }
        // Distinct bright patch.
        frame.fill_rect(92, 46, 42, 26, [240, 235, 225]);
        frame.fill_rect(92, 46, 42, 6, [20, 200, 220]);
        let _ = synthetic_screen;
        (frame.clone(), rgb_to_gray(&frame))
    }

    fn template_from_patch(frame: &Frame) -> Template {
        let gray = rgb_to_gray(frame);
        let mut pixels = Vec::new();
        for y in 46..72u32 {
            for x in 92..134u32 {
                pixels.push(gray.at(x, y));
            }
        }
        Template::from_gray(
            "patch",
            GrayImage {
                width: 42,
                height: 26,
                pixels,
            },
        )
    }

    #[test]
    fn finds_exact_patch() {
        let (frame, gray) = synthetic_screen();
        let template = template_from_patch(&frame);
        let found = match_gray(&gray, &template, 0.8);
        assert!(found.matched);
        assert_eq!((found.rect.x, found.rect.y), (92, 46));
        assert!((found.score - 1.0).abs() < 0.01, "score {}", found.score);
    }

    #[test]
    fn missing_patch_scores_below_threshold() {
        let (frame, _) = synthetic_screen();
        let template = template_from_patch(&frame);
        let mut other = Frame::black(200, 140, &AtomicU64::new(9));
        let mut seed = 999u32;
        for y in 0..140 {
            for x in 0..200 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let v = (seed >> 24) as u8 / 4;
                other.set_pixel(x, y, [v, v, v]);
            }
        }
        let found = match_template(&other, &template, 0.8);
        assert!(!found.matched);
        assert!(found.score < 0.8);
    }

    #[test]
    fn template_larger_than_screen_is_not_matched() {
        let template = Template::from_gray(
            "big",
            GrayImage::from_rgb(300, 300, &vec![128; 300 * 300 * 3]),
        );
        let frame = Frame::black(50, 50, &AtomicU64::new(3));
        let found = match_template(&frame, &template, 0.5);
        assert!(!found.matched);
        assert_eq!(found.score, 0.0);
    }

    #[test]
    fn unsafe_template_names_are_rejected() {
        assert!(validate_template_name("../evil.png").is_err());
        assert!(validate_template_name("sub/file.png").is_err());
        assert!(validate_template_name("").is_err());
        assert_eq!(validate_template_name("bite.png").unwrap(), "bite.png");
    }
}
