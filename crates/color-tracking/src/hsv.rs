//! HSV colour math in the OpenCV convention: H in 0..=179, S and V in 0..=255.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn from_slice(values: &[u8]) -> Option<Self> {
        if values.len() < 3 {
            None
        } else {
            Some(Self::new(values[0], values[1], values[2]))
        }
    }

    pub fn to_hsv(self) -> Hsv {
        rgb_to_hsv(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Hsv {
    pub h: u8,
    pub s: u8,
    pub v: u8,
}

/// Convert RGB (0..=255 each) to HSV with H scaled to 0..=179.
pub fn rgb_to_hsv(rgb: Rgb) -> Hsv {
    let r = f64::from(rgb.r) / 255.0;
    let g = f64::from(rgb.g) / 255.0;
    let b = f64::from(rgb.b) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;

    let sector = if delta == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / delta) % 6.0
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    let mut hue = sector * 60.0;
    if hue < 0.0 {
        hue += 360.0;
    }
    let saturation = if max == 0.0 { 0.0 } else { delta / max };
    Hsv {
        h: ((hue / 360.0) * 179.0).round().clamp(0.0, 179.0) as u8,
        s: (saturation * 255.0).round().clamp(0.0, 255.0) as u8,
        v: (max * 255.0).round().clamp(0.0, 255.0) as u8,
    }
}

/// Convert HSV (OpenCV scale) back to RGB.
pub fn hsv_to_rgb(hsv: Hsv) -> Rgb {
    let h = f64::from(hsv.h.min(179)) / 179.0 * 360.0;
    let s = f64::from(hsv.s) / 255.0;
    let v = f64::from(hsv.v) / 255.0;
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = match h {
        h if (0.0..60.0).contains(&h) => (c, x, 0.0),
        h if (60.0..120.0).contains(&h) => (x, c, 0.0),
        h if (120.0..180.0).contains(&h) => (0.0, c, x),
        h if (180.0..240.0).contains(&h) => (0.0, x, c),
        h if (240.0..300.0).contains(&h) => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Rgb::new(
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_colors_convert() {
        assert_eq!(
            rgb_to_hsv(Rgb::new(255, 0, 0)),
            Hsv {
                h: 0,
                s: 255,
                v: 255
            }
        );
        assert_eq!(
            rgb_to_hsv(Rgb::new(0, 255, 0)),
            Hsv {
                h: 60,
                s: 255,
                v: 255
            }
        );
        assert_eq!(
            rgb_to_hsv(Rgb::new(0, 0, 255)),
            Hsv {
                h: 119,
                s: 255,
                v: 255
            }
        );
        assert_eq!(rgb_to_hsv(Rgb::new(0, 0, 0)), Hsv { h: 0, s: 0, v: 0 });
    }

    #[test]
    fn round_trip_stays_close() {
        for &(r, g, b) in &[
            (255u8, 0u8, 0u8),
            (10, 200, 30),
            (99, 99, 99),
            (250, 240, 10),
        ] {
            let back = hsv_to_rgb(rgb_to_hsv(Rgb::new(r, g, b)));
            assert!((i32::from(back.r) - i32::from(r)).abs() <= 3);
            assert!((i32::from(back.g) - i32::from(g)).abs() <= 3);
            assert!((i32::from(back.b) - i32::from(b)).abs() <= 3);
        }
    }
}
