//! Event-driven Schedule tests: shifts, lunch breaks, vacation blackouts, periodic intervals, and staffing curves (TDD RED step for task 6.1).

use des_core::availability::schedule::ScheduleController;
use des_core::clock::SimClock;
use des_ir::{CalendarAnchor, ScheduleRule, ScheduleSpec, Tick, TickUnit, Weekday};

#[test]
fn weekly_shift_with_lunch_break_and_vacation_blackout_jumps_analytically() {
    let anchor = CalendarAnchor {
        // 2026-01-05 is Monday!
        start_utc: "2026-01-05T08:00:00Z".into(),
        tick_unit: TickUnit::Minute,
    };
    let clock = SimClock::new(Some(&anchor)).expect("clock");
    let spec = ScheduleSpec {
        id: "office_9_to_5".into(),
        default_available: false,
        rules: vec![
            ScheduleRule::WeeklyShift {
                days: vec![Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri],
                start_minute: 9 * 60,
                end_minute: 17 * 60,
                capacity: Some(5),
            },
            ScheduleRule::WeeklyBreak {
                days: vec![Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri],
                start_minute: 12 * 60,
                end_minute: 12 * 60 + 30,
            },
            ScheduleRule::BlackoutDate {
                // Friday 2026-01-09 is a full-day vacation!
                date: "2026-01-09".into(),
            },
        ],
    };

    let ctrl = ScheduleController::new(spec);
    // At tick 0 (Mon 08:00): unavailable. Next transition is Mon 09:00 = tick 60.
    let s0 = ctrl.state_at(Tick(0), &clock);
    assert!(!s0.available);
    let t1 = ctrl.next_transition_after(Tick(0), &clock).expect("09:00");
    assert_eq!(t1, Tick(60));
    assert!(ctrl.state_at(t1, &clock).available);
    assert_eq!(ctrl.state_at(t1, &clock).capacity_override, Some(5));

    // From Mon 09:00 (tick 60): next transition is lunch break start at Mon 12:00 = tick 240.
    let t2 = ctrl.next_transition_after(t1, &clock).expect("12:00");
    assert_eq!(t2, Tick(240));
    assert!(!ctrl.state_at(t2, &clock).available);

    // Next transition is lunch break end at Mon 12:30 = tick 270.
    let t3 = ctrl.next_transition_after(t2, &clock).expect("12:30");
    assert_eq!(t3, Tick(270));
    assert!(ctrl.state_at(t3, &clock).available);

    // Next transition is shift end at Mon 17:00 = tick 540.
    let t4 = ctrl.next_transition_after(t3, &clock).expect("17:00");
    assert_eq!(t4, Tick(540));
    assert!(!ctrl.state_at(t4, &clock).available);

    // Check Friday 2026-01-09 10:00 UTC (4 days + 2 hours = 96h + 2h = 5880 minutes):
    let fri_tick = clock.wall_clock_to_tick("2026-01-09T10:00:00Z").unwrap();
    assert!(!ctrl.state_at(fri_tick, &clock).available);

    // Next transition after Thursday 17:00 (3d + 9h = 4860m) must skip Friday blackout + weekend to Monday 2026-01-12 09:00!
    let thu_end = clock.wall_clock_to_tick("2026-01-08T17:00:00Z").unwrap();
    let mon_next = clock.wall_clock_to_tick("2026-01-12T09:00:00Z").unwrap();
    assert_eq!(ctrl.next_transition_after(thu_end, &clock), Some(mon_next));
}

#[test]
fn periodic_interval_transitions_in_constant_time() {
    let clock = SimClock::new(None).unwrap();
    let spec = ScheduleSpec {
        id: "cycle".into(),
        default_available: false,
        rules: vec![ScheduleRule::PeriodicInterval {
            active_ticks: 100,
            off_ticks: 50,
            offset_ticks: 0,
        }],
    };
    let ctrl = ScheduleController::new(spec);
    assert!(ctrl.state_at(Tick(0), &clock).available);
    assert_eq!(ctrl.next_transition_after(Tick(0), &clock), Some(Tick(100)));
    assert!(!ctrl.state_at(Tick(100), &clock).available);
    assert_eq!(ctrl.next_transition_after(Tick(100), &clock), Some(Tick(150)));
    assert!(ctrl.state_at(Tick(150), &clock).available);
}

#[test]
fn simulation_applies_schedule_and_pool_capacity_curve_without_polling() {
    use std::collections::BTreeMap;
    use des_core::Simulation;
    use des_ir::{
        BlockHooks, BlockKind, BlockSpec, BlockStateKind, EdgeSpec, Expr, ModelIR, PortSpec,
        ResourcePoolSpec, TransitionPolicy, SCHEMA_VERSION,
    };

    let shift = ScheduleSpec {
        id: "day_shift".into(),
        default_available: false,
        rules: vec![
            ScheduleRule::WeeklyShift {
                days: vec![Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri],
                start_minute: 9 * 60,
                end_minute: 17 * 60,
                capacity: Some(5),
            },
            ScheduleRule::WeeklyBreak {
                days: vec![Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri],
                start_minute: 12 * 60,
                end_minute: 12 * 60 + 30,
            },
            ScheduleRule::BlackoutDate {
                date: "2026-01-09".into(),
            },
        ],
    };

    let model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "sched_sim".into(),
        calendar_anchor: Some(CalendarAnchor {
            start_utc: "2026-01-05T08:00:00Z".into(),
            tick_unit: TickUnit::Minute,
        }),
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![ResourcePoolSpec {
            name: "crew".into(),
            capacity: 2,
            schedule: Some("day_shift".into()),
            failures: vec![],
            transition_policy: TransitionPolicy::Drain,
        }],
        schedules: vec![shift],
        blueprints: BTreeMap::new(),
        blocks: vec![
            BlockSpec {
                id: "src".into(),
                kind: BlockKind::Source {
                    entity_type: "P".into(),
                    interarrival: Expr::lit_duration(1000),
                    max_entities: Some(1),
                    initial_attrs: BTreeMap::new(),
                    batch_size: 1,
                },
                ports: vec![PortSpec::output("out")],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "proc".into(),
                kind: BlockKind::Processor {
                    capacity: 1,
                    duration: Expr::lit_duration(10),
                    schedule: Some("day_shift".into()),
                    failures: vec![],
                    interrupt_policy: Default::default(),
                },
                ports: vec![PortSpec::input("in"), PortSpec::output("out")],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "sink".into(),
                kind: BlockKind::Sink,
                ports: vec![PortSpec::input("in")],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
        ],
        edges: vec![
            EdgeSpec {
                boundary_contract: None,
                from_block: "src".into(),
                from_port: "out".into(),
                to_block: "proc".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "proc".into(),
                from_port: "out".into(),
                to_block: "sink".into(),
                to_port: "in".into(),
                active: true,
            },
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    // At t=30 (08:30 Mon): before shift start -> OffShift & crew capacity 0.
    sim.run_until(Tick(30));
    assert_eq!(sim.block_state("proc"), Some(BlockStateKind::OffShift));
    assert_eq!(sim.pool_state("global::crew").map(|t| t.2), Some(0));

    // At t=90 (09:30 Mon): during shift -> Available & crew capacity 5!
    sim.run_until(Tick(90));
    assert_ne!(sim.block_state("proc"), Some(BlockStateKind::OffShift));
    assert_eq!(sim.pool_state("global::crew").map(|t| t.2), Some(5));

    // At t=250 (12:10 Mon): lunch break -> OffShift!
    sim.run_until(Tick(250));
    assert_eq!(sim.block_state("proc"), Some(BlockStateKind::OffShift));
    assert_eq!(sim.polling_events_count(), 0);
}
