//! Temporal object tracking.
//!
//! Frame-by-frame colour detection gives a list of blobs with no identity.
//! The tracker associates blobs between frames by centroid distance and keeps
//! a stable tracking id per object. A track that disappears becomes `Lost`;
//! it is removed after the reacquisition window. A lost track can take its old
//! id back when a blob reappears near the last known position.

use std::time::{Duration, Instant};

use villadion_core::{Point, Rect};

use crate::segmentation::Blob;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackState {
    Active,
    Lost,
    Reacquired,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackedObject {
    pub tracking_id: u64,
    pub rect: Rect,
    pub centroid: Point,
    pub area: u32,
    pub state: TrackState,
    pub hits: u64,
    pub missed_frames: u32,
}

#[derive(Debug, Clone)]
struct Track {
    id: u64,
    rect: Rect,
    centroid: Point,
    area: u32,
    last_seen: Instant,
    hits: u64,
    missed_frames: u32,
    lost: bool,
}

#[derive(Debug, Clone, Default)]
pub struct TrackerStats {
    pub visible: usize,
    pub lost: usize,
    pub created: u64,
    pub reacquired: u64,
}

pub struct Tracker {
    next_id: u64,
    tracks: Vec<Track>,
    /// Maximum centroid distance (pixels) for an association.
    gate_pixels: f64,
}

impl Tracker {
    pub fn new(gate_pixels: f64) -> Self {
        Self {
            next_id: 1,
            tracks: Vec::new(),
            gate_pixels: gate_pixels.max(1.0),
        }
    }

    /// Forget every track and restart ids at 1.
    pub fn reset(&mut self) {
        self.tracks.clear();
        self.next_id = 1;
    }

    pub fn stats(&self) -> TrackerStats {
        let lost = self.tracks.iter().filter(|t| t.lost).count();
        TrackerStats {
            visible: self.tracks.len() - lost,
            lost,
            created: self.next_id.saturating_sub(1),
            reacquired: 0,
        }
    }

    fn gate_for(&self, track: &Track) -> f64 {
        let size = f64::from(track.rect.width.max(track.rect.height));
        self.gate_pixels.max(size * 0.75)
    }

    /// Associate blobs with tracks and return the visible objects.
    pub fn update(
        &mut self,
        blobs: Vec<Blob>,
        now: Instant,
        max_age: Duration,
        reacquire: Duration,
    ) -> Vec<TrackedObject> {
        // 1. Drop tracks beyond the reacquisition window.
        self.tracks
            .retain(|track| now.saturating_duration_since(track.last_seen) <= reacquire);

        // 2. Build candidate pairs (track index, blob index, distance), then pick
        //    greedily by distance. Active tracks win over lost tracks at the
        //    same distance because they sort first on equal distance.
        let mut pairs: Vec<(f64, usize, usize, bool)> = Vec::new();
        for (ti, track) in self.tracks.iter().enumerate() {
            let gate = self.gate_for(track);
            for (bi, blob) in blobs.iter().enumerate() {
                let dx = f64::from(track.centroid.x - blob.centroid.x);
                let dy = f64::from(track.centroid.y - blob.centroid.y);
                let distance = (dx * dx + dy * dy).sqrt();
                if distance <= gate {
                    pairs.push((distance, ti, bi, track.lost));
                }
            }
        }
        pairs.sort_by(|a, b| {
            a.3.cmp(&b.3)
                .then(a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        });

        let mut track_taken = vec![false; self.tracks.len()];
        let mut blob_taken = vec![false; blobs.len()];
        let mut reacquired_ids: Vec<u64> = Vec::new();
        for (_distance, ti, bi, was_lost) in pairs {
            if track_taken[ti] || blob_taken[bi] {
                continue;
            }
            track_taken[ti] = true;
            blob_taken[bi] = true;
            let blob = &blobs[bi];
            let track = &mut self.tracks[ti];
            if was_lost {
                reacquired_ids.push(track.id);
            }
            track.rect = blob.rect;
            track.centroid = blob.centroid;
            track.area = blob.area;
            track.last_seen = now;
            track.hits += 1;
            track.missed_frames = 0;
            track.lost = false;
        }

        // 3. Tracks with no blob: mark as lost after `max_age`.
        let mut results: Vec<TrackedObject> = Vec::new();
        for (ti, track) in self.tracks.iter_mut().enumerate() {
            if track_taken[ti] {
                let state = if reacquired_ids.contains(&track.id) {
                    TrackState::Reacquired
                } else {
                    TrackState::Active
                };
                results.push(TrackedObject {
                    tracking_id: track.id,
                    rect: track.rect,
                    centroid: track.centroid,
                    area: track.area,
                    state,
                    hits: track.hits,
                    missed_frames: 0,
                });
            } else {
                track.missed_frames = track.missed_frames.saturating_add(1);
                if now.saturating_duration_since(track.last_seen) > max_age {
                    track.lost = true;
                }
            }
        }

        // 4. New blobs become new tracks.
        for (bi, blob) in blobs.into_iter().enumerate() {
            if blob_taken[bi] {
                continue;
            }
            let id = self.next_id;
            self.next_id += 1;
            self.tracks.push(Track {
                id,
                rect: blob.rect,
                centroid: blob.centroid,
                area: blob.area,
                last_seen: now,
                hits: 1,
                missed_frames: 0,
                lost: false,
            });
            results.push(TrackedObject {
                tracking_id: id,
                rect: blob.rect,
                centroid: blob.centroid,
                area: blob.area,
                state: TrackState::Active,
                hits: 1,
                missed_frames: 0,
            });
        }

        results.sort_by_key(|item| item.tracking_id);
        results
    }

    /// True when a track with this id is visible right now.
    pub fn has_visible(&self, tracking_id: u64) -> bool {
        self.tracks.iter().any(|t| t.id == tracking_id && !t.lost)
    }

    /// True when the id is known, including lost tracks in the reacquisition window.
    pub fn knows(&self, tracking_id: u64) -> bool {
        self.tracks.iter().any(|t| t.id == tracking_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blob(x: i32, y: i32) -> Blob {
        Blob {
            rect: Rect::new(x - 5, y - 5, 10, 10),
            area: 100,
            centroid: Point::new(x, y),
        }
    }

    #[test]
    fn stable_id_across_frames() {
        let mut tracker = Tracker::new(40.0);
        let t0 = Instant::now();
        let first = tracker.update(
            vec![blob(50, 50)],
            t0,
            Duration::from_millis(600),
            Duration::from_secs(1),
        );
        assert_eq!(first.len(), 1);
        let id = first[0].tracking_id;
        let second = tracker.update(
            vec![blob(55, 52)],
            t0 + Duration::from_millis(100),
            Duration::from_millis(600),
            Duration::from_secs(1),
        );
        assert_eq!(second[0].tracking_id, id);
        assert_eq!(second[0].state, TrackState::Active);
        assert_eq!(second[0].hits, 2);
    }

    #[test]
    fn loss_and_reacquisition_keeps_id() {
        let mut tracker = Tracker::new(40.0);
        let t0 = Instant::now();
        let id = tracker.update(
            vec![blob(50, 50)],
            t0,
            Duration::from_millis(300),
            Duration::from_secs(2),
        )[0]
        .tracking_id;
        // Missing for 500 ms: older than max age, inside reacquire window.
        let gap = tracker.update(
            vec![],
            t0 + Duration::from_millis(500),
            Duration::from_millis(300),
            Duration::from_secs(2),
        );
        assert!(gap.is_empty());
        assert_eq!(tracker.stats().lost, 1);
        let back = tracker.update(
            vec![blob(52, 51)],
            t0 + Duration::from_millis(600),
            Duration::from_millis(300),
            Duration::from_secs(2),
        );
        assert_eq!(back[0].tracking_id, id);
        assert_eq!(back[0].state, TrackState::Reacquired);
    }

    #[test]
    fn expiry_creates_new_id() {
        let mut tracker = Tracker::new(40.0);
        let t0 = Instant::now();
        let first = tracker.update(
            vec![blob(50, 50)],
            t0,
            Duration::from_millis(200),
            Duration::from_millis(500),
        )[0]
        .tracking_id;
        let later = t0 + Duration::from_millis(700);
        let again = tracker.update(
            vec![blob(50, 50)],
            later,
            Duration::from_millis(200),
            Duration::from_millis(500),
        );
        assert_eq!(again[0].tracking_id, first + 1);
    }

    #[test]
    fn tracks_two_objects_and_reset() {
        let mut tracker = Tracker::new(30.0);
        let t0 = Instant::now();
        let out = tracker.update(
            vec![blob(20, 20), blob(200, 200)],
            t0,
            Duration::from_millis(500),
            Duration::from_secs(1),
        );
        assert_eq!(out.len(), 2);
        assert_ne!(out[0].tracking_id, out[1].tracking_id);
        let next = tracker.update(
            vec![blob(202, 198), blob(18, 22)],
            t0 + Duration::from_millis(50),
            Duration::from_millis(500),
            Duration::from_secs(1),
        );
        assert_eq!(next.len(), 2);
        assert_eq!(next[0].tracking_id, 1);
        assert_eq!(next[1].tracking_id, 2);
        tracker.reset();
        assert_eq!(tracker.stats().visible, 0);
        let fresh = tracker.update(
            vec![blob(20, 20)],
            t0 + Duration::from_millis(100),
            Duration::from_millis(500),
            Duration::from_secs(1),
        );
        assert_eq!(fresh[0].tracking_id, 1);
    }
}
