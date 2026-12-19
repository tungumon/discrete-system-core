//! Kernel clock, CalendarAnchor, FEL determinism, RNG isolation, and arena tests (TDD RED step for task 4.1).

use des_core::clock::SimClock;
use des_core::fel::FutureEventList;
use des_core::rng::RngStreams;
use des_ir::{BlockId, CalendarAnchor, Tick, TickUnit};

#[test]
fn clock_jumps_directly_to_scheduled_ticks_without_drift() {
    let mut clock = SimClock::new(None).expect("unanchored clock");
    assert_eq!(clock.now(), Tick(0));
    clock.advance_to(Tick(100));
    assert_eq!(clock.now(), Tick(100));
    clock.advance_to(Tick(250));
    assert_eq!(clock.now(), Tick(250));
    clock.advance_to(Tick(1000));
    assert_eq!(clock.now(), Tick(1000));
}

#[test]
fn calendar_anchor_maps_wall_clock_to_exact_integer_tick() {
    let anchor = CalendarAnchor {
        start_utc: "2026-01-05T08:00:00Z".to_string(),
        tick_unit: TickUnit::Millisecond,
    };
    let clock = SimClock::new(Some(&anchor)).expect("valid calendar anchor");
    let tick = clock
        .wall_clock_to_tick("2026-01-05T09:00:00Z")
        .expect("resolve 09:00 UTC");
    assert_eq!(tick, Tick(3_600_000));
    assert_eq!(
        clock.tick_to_wall_clock(Tick(3_600_000)).as_deref(),
        Some("2026-01-05T09:00:00+00:00")
    );
}

#[test]
fn fel_executes_in_deterministic_timestamp_priority_sequence_order() {
    let mut fel = FutureEventList::new();
    fel.schedule(Tick(100), 10, "t100_p10_a");
    fel.schedule(Tick(100), 10, "t100_p10_b");
    fel.schedule(Tick(100), 1, "t100_p1");
    fel.schedule(Tick(50), 99, "t50_p99");
    let cancelled_id = fel.schedule(Tick(75), 0, "cancelled");
    fel.cancel(cancelled_id);

    let mut seen = Vec::new();
    while let Some(ev) = fel.pop_next() {
        seen.push(ev.payload);
    }
    assert_eq!(seen, vec!["t50_p99", "t100_p1", "t100_p10_a", "t100_p10_b"]);
}

#[test]
fn per_block_rng_streams_are_isolated_and_deterministic() {
    let mut run1 = RngStreams::new(42);
    let mut run2 = RngStreams::new(42);

    // Draw extra samples from BlockId(1) in run1 only.
    let _ = run1.next_f64(BlockId(1));
    let _ = run1.next_f64(BlockId(1));

    // BlockId(2) must still produce identical sequence in both runs!
    let s1: Vec<f64> = (0..5).map(|_| run1.next_f64(BlockId(2))).collect();
    let s2: Vec<f64> = (0..5).map(|_| run2.next_f64(BlockId(2))).collect();
    assert_eq!(s1, s2);

    // Different blocks must receive distinct streams.
    let mut run3 = RngStreams::new(42);
    assert_ne!(run3.next_f64(BlockId(1)), run3.next_f64(BlockId(2)));
}
