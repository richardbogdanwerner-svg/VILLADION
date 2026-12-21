//! Frame capture pipeline: bounded queue, latest-frame policy, staleness check.
//!
//! Capture and recognition are decoupled. The capture thread keeps only the
//! newest frame in a bounded slot. If recognition falls behind, older frames
//! are dropped instead of building up a stale queue.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tracing::{debug, warn};
use villadion_core::{Frame, FrameSource, Result};

pub struct FrameBuffer {
    capacity: usize,
    frames: Mutex<VecDeque<Frame>>,
    dropped: AtomicU64,
    pushed: AtomicU64,
}

impl FrameBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            frames: Mutex::new(VecDeque::new()),
            dropped: AtomicU64::new(0),
            pushed: AtomicU64::new(0),
        }
    }

    /// Add a frame. When the buffer is full the oldest frame is dropped.
    pub fn push(&self, frame: Frame) {
        let mut queue = self.frames.lock().expect("frame buffer lock");
        while queue.len() >= self.capacity {
            queue.pop_front();
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        queue.push_back(frame);
        self.pushed.fetch_add(1, Ordering::Relaxed);
    }

    /// Take the newest frame when it is not stale. Older frames are dropped.
    pub fn take_latest(&self, max_age: Duration) -> Option<Frame> {
        let mut queue = self.frames.lock().expect("frame buffer lock");
        let newest = queue.pop_back();
        let mut dropped = queue.len() as u64;
        queue.clear();
        let fresh = match newest {
            Some(frame) if !frame.is_stale(max_age) => Some(frame),
            Some(_) => {
                // A stale newest frame is discarded and counted.
                dropped += 1;
                None
            }
            None => None,
        };
        self.dropped.fetch_add(dropped, Ordering::Relaxed);
        fresh
    }

    /// Take the newest frame without an age check (used by the UI preview).
    pub fn take_latest_any(&self) -> Option<Frame> {
        let mut queue = self.frames.lock().expect("frame buffer lock");
        let newest = queue.pop_back();
        queue.clear();
        newest
    }

    pub fn len(&self) -> usize {
        self.frames.lock().expect("frame buffer lock").len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn stats(&self) -> BufferStats {
        BufferStats {
            pushed: self.pushed.load(Ordering::Relaxed),
            dropped: self.dropped.load(Ordering::Relaxed),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BufferStats {
    pub pushed: u64,
    pub dropped: u64,
}

/// Background capture thread. One thread per source, clean shutdown.
pub struct CaptureThread {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    buffer: Arc<FrameBuffer>,
}

impl CaptureThread {
    /// Start capturing at `fps` frames per second.
    pub fn start(source: Arc<dyn FrameSource>, buffer: Arc<FrameBuffer>, fps: f64) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let interval = Duration::from_secs_f64(1.0 / fps.clamp(1.0, 120.0));
        let thread_buffer = buffer.clone();
        let handle = thread::Builder::new()
            .name("villadion-capture".into())
            .spawn(move || {
                let mut next_deadline = Instant::now();
                let mut errors = 0u64;
                while !stop_flag.load(Ordering::Relaxed) {
                    let now = Instant::now();
                    if now < next_deadline {
                        // Sleep in small steps so a stop request wakes quickly.
                        let remaining = next_deadline - now;
                        thread::sleep(remaining.min(Duration::from_millis(10)));
                        continue;
                    }
                    // Deadline based scheduling: skip missed deadlines instead of
                    // catching up with a burst of captures.
                    next_deadline += interval;
                    if next_deadline < now {
                        next_deadline = now + interval;
                    }
                    match source.capture() {
                        Ok(frame) => {
                            errors = 0;
                            thread_buffer.push(frame);
                        }
                        Err(err) => {
                            errors += 1;
                            warn!(%err, errors, "frame capture failed");
                            if errors >= 5 {
                                debug!("capture keeps failing; backing off");
                                thread::sleep(Duration::from_millis(200));
                            }
                        }
                    }
                }
            })
            .expect("spawn capture thread");
        Self {
            stop,
            handle: Some(handle),
            buffer,
        }
    }

    pub fn buffer(&self) -> Arc<FrameBuffer> {
        self.buffer.clone()
    }

    /// Ask the thread to stop and wait for it.
    pub fn stop(mut self) -> BufferStats {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        self.buffer.stats()
    }

    pub fn is_running(&self) -> bool {
        self.handle
            .as_ref()
            .map(|h| !h.is_finished())
            .unwrap_or(false)
    }
}

impl Drop for CaptureThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Capture one frame from a source and wrap errors.
pub fn grab(source: &dyn FrameSource) -> Result<Frame> {
    source.capture()
}

#[cfg(test)]
mod tests {
    use super::*;
    use villadion_core::frame::SyntheticSource;

    fn frame(id: u64, width: u32) -> Frame {
        Frame::new(id, Instant::now(), width, 1, vec![0; width as usize * 3]).unwrap()
    }

    #[test]
    fn bounded_buffer_drops_oldest_frames() {
        let buffer = FrameBuffer::new(3);
        for id in 1..=6 {
            buffer.push(frame(id, 2));
        }
        assert_eq!(buffer.len(), 3);
        let stats = buffer.stats();
        assert_eq!(stats.pushed, 6);
        assert_eq!(stats.dropped, 3);
        let newest = buffer.take_latest(Duration::from_secs(5)).unwrap();
        assert_eq!(newest.id, 6);
        assert!(buffer.is_empty());
        assert_eq!(buffer.stats().dropped, 5);
    }

    #[test]
    fn stale_frame_is_rejected() {
        let buffer = FrameBuffer::new(2);
        let old = Frame::new(1, Instant::now() - Duration::from_secs(5), 2, 1, vec![0; 6]).unwrap();
        buffer.push(old);
        assert!(buffer.take_latest(Duration::from_millis(50)).is_none());
        assert_eq!(buffer.stats().dropped, 1);
    }

    #[test]
    fn capture_thread_produces_frames_and_stops_cleanly() {
        let source: Arc<dyn FrameSource> = Arc::new(SyntheticSource::new(16, 16));
        let buffer = Arc::new(FrameBuffer::new(2));
        let capture = CaptureThread::start(source, buffer.clone(), 50.0);
        thread::sleep(Duration::from_millis(120));
        assert!(!buffer.is_empty());
        let stats = capture.stop();
        assert!(stats.pushed >= 2);
        assert!(
            stats.pushed <= stats.dropped + 4 + 3,
            "queue must stay bounded"
        );
        assert!(buffer.len() <= buffer.capacity());
        assert_eq!(frame(1, 2).width, 2);
    }
}
