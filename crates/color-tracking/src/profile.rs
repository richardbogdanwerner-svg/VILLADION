//! Color profiles: versioned, validated configuration for color tracking.

use serde_json::{json, Value};

use crate::hsv::{rgb_to_hsv, Rgb};

pub const PROFILE_SCHEMA: &str = "villadion-color-profile/v1";
pub const PROFILE_VERSION: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("profile must be a JSON object")]
    NotAnObject,
    #[error("unsupported profile schema: {0}")]
    Schema(String),
    #[error("unsupported profile version: {0}")]
    Version(i64),
    #[error("profile name is required and may only contain letters, digits, spaces, dot, dash and underscore")]
    InvalidName,
    #[error("a profile needs at least one hue interval")]
    NoIntervals,
    #[error("invalid colour: {0}")]
    InvalidColor(String),
    #[error("invalid interval: {0}")]
    InvalidInterval(String),
}

/// Inclusive HSV interval. `low_h > high_h` means the hue crosses 0 (red wrap).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HueInterval {
    pub low_h: u8,
    pub low_s: u8,
    pub low_v: u8,
    pub high_h: u8,
    pub high_s: u8,
    pub high_v: u8,
}

impl HueInterval {
    /// Build an interval from two RGB corner colours.
    pub fn from_colors(low: Rgb, high: Rgb) -> Self {
        let a = rgb_to_hsv(low);
        let b = rgb_to_hsv(high);
        Self {
            low_h: a.h.min(179),
            low_s: a.s,
            low_v: a.v,
            high_h: b.h.min(179),
            high_s: b.s,
            high_v: b.v,
        }
    }

    pub fn from_hsv(low: (u8, u8, u8), high: (u8, u8, u8)) -> Self {
        Self {
            low_h: low.0.min(179),
            low_s: low.1,
            low_v: low.2,
            high_h: high.0.min(179),
            high_s: high.1,
            high_v: high.2,
        }
    }

    pub fn wraps(&self) -> bool {
        self.low_h > self.high_h
    }

    /// True when the HSV triple is inside this interval.
    pub fn contains(&self, h: u8, s: u8, v: u8) -> bool {
        if s < self.low_s || s > self.high_s || v < self.low_v || v > self.high_v {
            return false;
        }
        if self.low_h <= self.high_h {
            h >= self.low_h && h <= self.high_h
        } else {
            h >= self.low_h || h <= self.high_h
        }
    }

    pub fn to_value(&self) -> Value {
        let low = crate::hsv::hsv_to_rgb(crate::hsv::Hsv {
            h: self.low_h,
            s: self.low_s,
            v: self.low_v,
        });
        let high = crate::hsv::hsv_to_rgb(crate::hsv::Hsv {
            h: self.high_h,
            s: self.high_s,
            v: self.high_v,
        });
        json!({
            "low": [low.r, low.g, low.b],
            "high": [high.r, high.g, high.b],
            "low_hsv": [self.low_h, self.low_s, self.low_v],
            "high_hsv": [self.high_h, self.high_s, self.high_v],
        })
    }

    pub fn from_value(value: &Value) -> Result<Self, ProfileError> {
        let Some(obj) = value.as_object() else {
            return Err(ProfileError::InvalidInterval(
                "interval must be an object".into(),
            ));
        };
        if let (Some(low), Some(high)) = (obj.get("low_hsv"), obj.get("high_hsv")) {
            let l = parse_triplet(low)
                .ok_or_else(|| ProfileError::InvalidInterval("low_hsv".into()))?;
            let h = parse_triplet(high)
                .ok_or_else(|| ProfileError::InvalidInterval("high_hsv".into()))?;
            return Ok(Self::from_hsv(l, h));
        }
        if let (Some(low), Some(high)) = (obj.get("low"), obj.get("high")) {
            let l = parse_rgb(low).map_err(ProfileError::InvalidColor)?;
            let h = parse_rgb(high).map_err(ProfileError::InvalidColor)?;
            return Ok(Self::from_colors(l, h));
        }
        Err(ProfileError::InvalidInterval(
            "interval needs low/high or low_hsv/high_hsv".into(),
        ))
    }
}

/// Default interval set around one colour. Red-like hues get two intervals so
/// the wrap at 0/179 is covered.
pub fn default_intervals_for(rgb: Rgb, spread: i32) -> Vec<HueInterval> {
    let hsv = rgb_to_hsv(rgb);
    let spread = spread.clamp(0, 90);
    let low_s = (i32::from(hsv.s) - spread).clamp(0, 255) as u8;
    let high_s = (i32::from(hsv.s) + spread).clamp(0, 255) as u8;
    let low_v = (i32::from(hsv.v) - spread).clamp(0, 255) as u8;
    let high_v = (i32::from(hsv.v) + spread).clamp(0, 255) as u8;
    let hue = i32::from(hsv.h);
    if hue - spread < 0 {
        return vec![
            HueInterval::from_hsv(
                ((179 + (hue - spread)) as u8, low_s, low_v),
                (179, high_s, high_v),
            ),
            HueInterval::from_hsv((0, low_s, low_v), ((hue + spread) as u8, high_s, high_v)),
        ];
    }
    if hue + spread > 179 {
        return vec![
            HueInterval::from_hsv(((hue - spread) as u8, low_s, low_v), (179, high_s, high_v)),
            HueInterval::from_hsv(
                (0, low_s, low_v),
                ((hue + spread - 180) as u8, high_s, high_v),
            ),
        ];
    }
    vec![HueInterval::from_hsv(
        ((hue - spread) as u8, low_s, low_v),
        ((hue + spread) as u8, high_s, high_v),
    )]
}

fn parse_triplet(value: &Value) -> Option<(u8, u8, u8)> {
    let arr = value.as_array()?;
    if arr.len() != 3 {
        return None;
    }
    Some((
        arr[0].as_u64()?.min(255) as u8,
        arr[1].as_u64()?.min(255) as u8,
        arr[2].as_u64()?.min(255) as u8,
    ))
}

fn parse_rgb(value: &Value) -> Result<Rgb, String> {
    if let Some((r, g, b)) = parse_triplet(value) {
        return Ok(Rgb::new(r, g, b));
    }
    if let Some(text) = value.as_str() {
        let hex = text.trim().trim_start_matches('#');
        if hex.len() == 6 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&hex[0..2], 16),
                u8::from_str_radix(&hex[2..4], 16),
                u8::from_str_radix(&hex[4..6], 16),
            ) {
                return Ok(Rgb::new(r, g, b));
            }
        }
    }
    Err("colour must be an [r, g, b] list or a #rrggbb string".into())
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    name.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'))
}

/// A named, versioned color tracking profile.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorProfile {
    pub id: String,
    pub name: String,
    pub rgb: Rgb,
    pub intervals: Vec<HueInterval>,
    pub min_area: u32,
    pub max_area: u32,
    pub min_aspect_ratio: f64,
    pub max_aspect_ratio: f64,
    /// Morphology kernel size (0 disables it).
    pub morphology: u32,
    /// Optional ROI in pixels: x, y, width, height.
    pub roi: Option<[i32; 4]>,
    pub max_age_seconds: f64,
    pub reacquisition_seconds: f64,
    pub fps: f64,
}

impl ColorProfile {
    pub fn new(name: &str, rgb: Rgb) -> Result<Self, ProfileError> {
        if !valid_name(name) {
            return Err(ProfileError::InvalidName);
        }
        Ok(Self {
            id: new_profile_id(),
            name: name.to_string(),
            rgb,
            intervals: default_intervals_for(rgb, 18),
            min_area: 40,
            max_area: 200_000,
            min_aspect_ratio: 0.15,
            max_aspect_ratio: 6.67,
            morphology: 2,
            roi: None,
            max_age_seconds: 0.6,
            reacquisition_seconds: 1.0,
            fps: 10.0,
        })
    }

    pub fn validate(&self) -> Result<(), ProfileError> {
        if !valid_name(&self.name) {
            return Err(ProfileError::InvalidName);
        }
        if self.intervals.is_empty() {
            return Err(ProfileError::NoIntervals);
        }
        Ok(())
    }

    pub fn to_value(&self) -> Value {
        json!({
            "schema": PROFILE_SCHEMA,
            "version": PROFILE_VERSION,
            "id": self.id,
            "name": self.name,
            "color_rgb": [self.rgb.r, self.rgb.g, self.rgb.b],
            "intervals": self.intervals.iter().map(|i| i.to_value()).collect::<Vec<_>>(),
            "min_area": self.min_area,
            "max_area": self.max_area,
            "min_aspect_ratio": self.min_aspect_ratio,
            "max_aspect_ratio": self.max_aspect_ratio,
            "morphology": self.morphology,
            "roi": self.roi.map(|r| r.to_vec()),
            "max_age_seconds": self.max_age_seconds,
            "reacquisition_seconds": self.reacquisition_seconds,
            "fps": self.fps,
        })
    }

    pub fn from_value(value: Value) -> Result<Self, ProfileError> {
        let Some(obj) = value.as_object() else {
            return Err(ProfileError::NotAnObject);
        };
        if let Some(schema) = obj.get("schema").and_then(Value::as_str) {
            if schema != PROFILE_SCHEMA {
                return Err(ProfileError::Schema(schema.to_string()));
            }
        }
        if let Some(version) = obj.get("version").and_then(Value::as_i64) {
            if version != i64::from(PROFILE_VERSION) {
                return Err(ProfileError::Version(version));
            }
        }
        let name = obj.get("name").and_then(Value::as_str).unwrap_or("");
        if !valid_name(name) {
            return Err(ProfileError::InvalidName);
        }
        let rgb = match obj.get("color_rgb").or_else(|| obj.get("rgb")) {
            Some(v) => parse_rgb(v).map_err(ProfileError::InvalidColor)?,
            None => Rgb::new(0, 255, 0),
        };
        let intervals = match obj.get("intervals") {
            Some(Value::Array(items)) if !items.is_empty() => items
                .iter()
                .map(HueInterval::from_value)
                .collect::<Result<Vec<_>, _>>()?,
            Some(Value::Array(_)) => return Err(ProfileError::NoIntervals),
            Some(_) => return Err(ProfileError::NoIntervals),
            None => default_intervals_for(rgb, 18),
        };
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(new_profile_id);
        let f64_of = |key: &str, default: f64, low: f64, high: f64| -> f64 {
            obj.get(key)
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .unwrap_or(default)
                .clamp(low, high)
        };
        let u32_of = |key: &str, default: u32, low: u32, high: u32| -> u32 {
            obj.get(key)
                .and_then(Value::as_u64)
                .map(|v| v.min(u64::from(u32::MAX)) as u32)
                .unwrap_or(default)
                .clamp(low, high)
        };
        let roi = obj.get("roi").and_then(Value::as_array).and_then(|arr| {
            if arr.len() == 4 {
                let mut out = [0i32; 4];
                for (i, item) in arr.iter().enumerate() {
                    out[i] = item.as_i64().unwrap_or(0).clamp(0, 100_000) as i32;
                }
                if out[2] > 0 && out[3] > 0 {
                    return Some(out);
                }
            }
            None
        });
        Ok(Self {
            id,
            name: name.to_string(),
            rgb,
            intervals,
            min_area: u32_of("min_area", 40, 1, 20_000_000),
            max_area: u32_of("max_area", 200_000, 1, 200_000_000),
            min_aspect_ratio: f64_of("min_aspect_ratio", 0.15, 0.01, 100.0),
            max_aspect_ratio: f64_of("max_aspect_ratio", 6.67, 0.01, 100.0),
            morphology: u32_of("morphology", 2, 0, 5),
            roi,
            max_age_seconds: f64_of("max_age_seconds", 0.6, 0.05, 10.0),
            reacquisition_seconds: f64_of("reacquisition_seconds", 1.0, 0.1, 30.0),
            fps: f64_of("fps", 10.0, 1.0, 60.0),
        })
    }

    /// Build a profile from raw JSON text (import).
    pub fn from_json(text: &str) -> Result<Self, ProfileError> {
        let value: Value = serde_json::from_str(text)
            .map_err(|err| ProfileError::InvalidInterval(format!("invalid JSON: {err}")))?;
        Self::from_value(value)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.to_value()).unwrap_or_default()
    }

    pub fn label(&self) -> String {
        format!(
            "{} ({:02x}{:02x}{:02x})",
            self.name, self.rgb.r, self.rgb.g, self.rgb.b
        )
    }
}

pub fn new_profile_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:016x}{seq:04x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn red_profile_uses_two_intervals() {
        let profile = ColorProfile::new("Red fish", Rgb::new(255, 0, 0)).unwrap();
        assert_eq!(profile.intervals.len(), 2);
        assert!(!profile.intervals[0].wraps());
        assert_eq!(profile.intervals[1].low_h, 0);
        assert_eq!(profile.intervals[0].high_h, 179);
    }

    #[test]
    fn wrap_interval_contains_both_ends() {
        let interval = HueInterval::from_hsv((170, 100, 100), (10, 255, 255));
        assert!(interval.wraps());
        assert!(interval.contains(175, 200, 200));
        assert!(interval.contains(5, 200, 200));
        assert!(!interval.contains(90, 200, 200));
    }

    #[test]
    fn profile_json_round_trip() {
        let mut profile = ColorProfile::new("Blue bobber", Rgb::new(20, 90, 230)).unwrap();
        profile.roi = Some([10, 20, 300, 200]);
        profile.min_area = 25;
        let json = profile.to_json();
        let back = ColorProfile::from_json(&json).unwrap();
        assert_eq!(back, profile);
    }

    #[test]
    fn bad_profiles_are_rejected() {
        assert!(ColorProfile::from_value(json!({"name": "../bad"})).is_err());
        assert!(ColorProfile::from_value(json!({"name": "ok", "schema": "other/v9"})).is_err());
        assert!(ColorProfile::from_value(json!({"name": "ok", "version": 99})).is_err());
        assert!(ColorProfile::from_value(json!({"name": "ok", "intervals": []})).is_err());
    }
}
