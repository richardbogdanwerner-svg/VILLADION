//! Bounded, typed event communication for VILLADION subsystems.
//!
//! `EventBus<T>` is a thread-safe ring buffer. Publishing never blocks and
//! never grows without limit: when the queue is full the oldest event is
//! dropped and counted, so a slow consumer can see that it missed events.

use std::collections::VecDeque;
use std::sync::Mutex;

/// Default capacity for subsystem event queues.
pub const DEFAULT_CAPACITY: usize = 1000;

struct BusInner<T> {
    queue: VecDeque<T>,
    capacity: usize,
    dropped: u64,
    published: u64,
}

/// A bounded multi-producer / multi-consumer event queue.
pub struct EventBus<T> {
    inner: Mutex<BusInner<T>>,
}

impl<T> EventBus<T> {
    /// Create a bus. A capacity of zero is raised to one.
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            inner: Mutex::new(BusInner {
                queue: VecDeque::with_capacity(capacity),
                capacity,
                dropped: 0,
                published: 0,
            }),
        }
    }

    /// Add one event. If the queue is full, the oldest event is dropped.
    pub fn publish(&self, event: T) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if inner.queue.len() >= inner.capacity {
            inner.queue.pop_front();
            inner.dropped = inner.dropped.saturating_add(1);
        }
        inner.queue.push_back(event);
        inner.published = inner.published.saturating_add(1);
    }

    /// Remove and return every queued event, oldest first.
    pub fn drain(&self) -> Vec<T> {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner.queue.drain(..).collect()
    }

    /// Remove and return at most `max` events, oldest first.
    pub fn drain_batch(&self, max: usize) -> Vec<T> {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let count = max.min(inner.queue.len());
        inner.queue.drain(..count).collect()
    }

    /// Number of queued events.
    pub fn len(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .queue
            .len()
    }

    /// True when no event is queued.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Configured maximum number of queued events.
    pub fn capacity(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .capacity
    }

    /// Events dropped because the queue was full.
    pub fn dropped(&self) -> u64 {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).dropped
    }

    /// Total number of published events, including dropped ones.
    pub fn published(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .published
    }

    /// Remove all queued events. Counters stay intact.
    pub fn clear(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .queue
            .clear();
    }
}

impl<T> Default for EventBus<T> {
    fn default() -> Self {
        Self::new(DEFAULT_CAPACITY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drain_keeps_order_and_empties_queue() {
        let bus = EventBus::new(8);
        bus.publish(1);
        bus.publish(2);
        bus.publish(3);
        assert_eq!(bus.len(), 3);
        assert_eq!(bus.drain(), vec![1, 2, 3]);
        assert!(bus.is_empty());
        assert_eq!(bus.published(), 3);
        assert_eq!(bus.dropped(), 0);
    }

    #[test]
    fn full_queue_drops_oldest_and_counts_drops() {
        let bus = EventBus::new(3);
        for value in 0..5 {
            bus.publish(value);
        }
        assert_eq!(bus.len(), 3);
        assert_eq!(bus.dropped(), 2);
        assert_eq!(bus.published(), 5);
        assert_eq!(bus.drain(), vec![2, 3, 4]);
    }

    #[test]
    fn zero_capacity_is_clamped_to_one() {
        let bus = EventBus::<u8>::new(0);
        assert_eq!(bus.capacity(), 1);
        bus.publish(1);
        bus.publish(2);
        assert_eq!(bus.drain(), vec![2]);
        assert_eq!(bus.dropped(), 1);
    }

    #[test]
    fn batch_drain_leaves_the_rest() {
        let bus = EventBus::new(8);
        for value in 0..5 {
            bus.publish(value);
        }
        assert_eq!(bus.drain_batch(2), vec![0, 1]);
        assert_eq!(bus.len(), 3);
        assert_eq!(bus.drain_batch(10), vec![2, 3, 4]);
        assert!(bus.is_empty());
    }
}
