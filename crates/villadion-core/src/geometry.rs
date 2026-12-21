//! Simple integer geometry used by all vision results.

use serde::{Deserialize, Serialize};

/// A pixel position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// An axis-aligned bounding box in screen pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Area in pixels. Saturates instead of overflowing on absurd boxes.
    pub fn area(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    /// Center point using integer division.
    pub fn center(&self) -> Point {
        Point::new(
            self.x + (self.width / 2) as i32,
            self.y + (self.height / 2) as i32,
        )
    }

    /// Euclidean distance between two centers.
    pub fn center_distance(&self, other: &Rect) -> f64 {
        let a = self.center();
        let b = other.center();
        let dx = f64::from(a.x - b.x);
        let dy = f64::from(a.y - b.y);
        (dx * dx + dy * dy).sqrt()
    }

    pub fn aspect_ratio(&self) -> f64 {
        if self.height == 0 {
            return 0.0;
        }
        f64::from(self.width) / f64::from(self.height)
    }

    pub fn contains_point(&self, point: Point) -> bool {
        point.x >= self.x
            && point.y >= self.y
            && point.x < self.x + self.width as i32
            && point.y < self.y + self.height as i32
    }

    pub fn intersection(&self, other: &Rect) -> Option<Rect> {
        let x1 = self.x.max(other.x);
        let y1 = self.y.max(other.y);
        let x2 = (self.x + self.width as i32).min(other.x + other.width as i32);
        let y2 = (self.y + self.height as i32).min(other.y + other.height as i32);
        if x2 <= x1 || y2 <= y1 {
            None
        } else {
            Some(Rect::new(x1, y1, (x2 - x1) as u32, (y2 - y1) as u32))
        }
    }

    /// Intersection over union in the range 0.0..=1.0.
    pub fn iou(&self, other: &Rect) -> f64 {
        let Some(inter) = self.intersection(other) else {
            return 0.0;
        };
        let union = self.area() + other.area() - inter.area();
        if union == 0 {
            0.0
        } else {
            inter.area() as f64 / union as f64
        }
    }

    pub fn offset(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.width, self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_math() {
        let r = Rect::new(10, 20, 40, 20);
        assert_eq!(r.area(), 800);
        assert_eq!(r.center(), Point::new(30, 30));
        assert!(r.contains_point(Point::new(10, 20)));
        assert!(!r.contains_point(Point::new(50, 40)));
        assert!((r.aspect_ratio() - 2.0).abs() < 1e-9);
        assert!((r.iou(&r) - 1.0).abs() < 1e-9);
        let shifted = Rect::new(60, 20, 40, 20);
        assert_eq!(r.intersection(&shifted), None);
        assert_eq!(r.center_distance(&shifted), 50.0);
    }
}
