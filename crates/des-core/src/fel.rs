//! Deterministic Future Event List ordered by `(Tick, priority, sequence_id)`.

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};

use des_ir::Tick;

/// Opaque handle returned when scheduling an event, allowing O(log N) lazy cancellation.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct EventSeq(u64);

/// Scheduled event entry popped from [`FutureEventList`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScheduledEvent<T> {
    /// Execution tick.
    pub at: Tick,
    /// Lower values execute earlier at identical ticks.
    pub priority: u32,
    /// Monotonic insertion sequence providing FIFO tie-breaking.
    pub seq: EventSeq,
    /// Event payload.
    pub payload: T,
}

impl<T> Ord for ScheduledEvent<T>
where
    T: Eq,
{
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.at, self.priority, self.seq).cmp(&(other.at, other.priority, other.seq))
    }
}

impl<T> PartialOrd for ScheduledEvent<T>
where
    T: Eq,
{
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Min-heap Future Event List with deterministic total ordering and cancellation.
#[derive(Debug)]
pub struct FutureEventList<T> {
    heap: BinaryHeap<Reverse<ScheduledEvent<T>>>,
    cancelled: BTreeSet<EventSeq>,
    next_seq: u64,
}

impl<T: Eq> Default for FutureEventList<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Eq> FutureEventList<T> {
    /// Creates an empty Future Event List.
    pub fn new() -> Self {
        Self {
            heap: BinaryHeap::new(),
            cancelled: BTreeSet::new(),
            next_seq: 0,
        }
    }

    /// Inserts an event at tick `at` with `priority` (lower runs first) and returns its handle.
    pub fn schedule(&mut self, at: Tick, priority: u32, payload: T) -> EventSeq {
        let seq = EventSeq(self.next_seq);
        self.next_seq += 1;
        self.heap.push(Reverse(ScheduledEvent {
            at,
            priority,
            seq,
            payload,
        }));
        seq
    }

    /// Lazily cancels a previously scheduled event handle.
    pub fn cancel(&mut self, seq: EventSeq) {
        self.cancelled.insert(seq);
    }

    /// Peeks the next non-cancelled event tick without removing it.
    pub fn peek_tick(&mut self) -> Option<Tick> {
        while let Some(Reverse(ev)) = self.heap.peek() {
            if self.cancelled.contains(&ev.seq) {
                let seq = ev.seq;
                self.heap.pop();
                self.cancelled.remove(&seq);
            } else {
                return Some(ev.at);
            }
        }
        None
    }

    /// Pops and returns the next non-cancelled event in deterministic order.
    pub fn pop_next(&mut self) -> Option<ScheduledEvent<T>> {
        while let Some(Reverse(ev)) = self.heap.pop() {
            if !self.cancelled.remove(&ev.seq) {
                return Some(ev);
            }
        }
        None
    }

    /// Returns `true` if no active events remain.
    pub fn is_empty(&mut self) -> bool {
        self.peek_tick().is_none()
    }
}
