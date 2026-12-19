//! Encapsulated discrete-event `Simulation` kernel driving all primitives reactively.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use des_ir::{
    extract_dependencies, AllKpisSnapshot, BlockHooks, BlockId, BlockKind, BlockStateKind,
    CalendarAnchor, CombinerMode, Dependency, DependencyExpr, DependencyRule, DependencyScope,
    EdgeSpec, Effect, EntityId, Expr, FailureTrigger, InterruptPolicy, KpiTimePoint, LayoutHint,
    ModelIR, ModuleId, ModuleNode, PoolId, PoolKpiSnapshot, PortDirection, PortId, QueueDiscipline,
    RoutingPolicy, SplitterMode, TaktLineKpi, Tick, TraceEvent, TraceEventKind, TransitionPolicy,
    Value, ViolationPolicy, VizBundle, VizEntitySummary, VizEventDelta, VizKeyframe,
    VizTopologyBlock,
};
use des_validator::{validate_dynamic_connect, Diagnostic, TopologyView, ValidationReport};

use crate::arena::Arena;
use crate::availability::failure::FailureRuntime;
use crate::availability::interrupt::{resolve_interrupt, InterruptAction};
use crate::availability::schedule::ScheduleController;
use crate::clock::SimClock;
use crate::command::{CommandQueue, RuntimeCommand};
use crate::compiler::{compile_model, ModuleTree};
use crate::entity::{Entity, EntityPhase, EntitySnapshot};
use crate::expr_vm::{as_bool, as_duration_ticks, as_f64, eval_expr, EvalCtx};
use crate::fel::{EventSeq, FutureEventList};
use crate::observability::{compute_block_kpis, filter_trace_events, Observability, TraceFilter};
use crate::pool::{ResourcePoolRuntime, WaiterTarget};
use crate::ports::PortGraph;
use crate::reactive::{Signal, SubscriptionTable};
use crate::rng::RngStreams;
use crate::routing::{select_route_with_ctx, RouteCandidate, RoutingState};
use crate::signal_broker::{Address, Payload, SignalBroker};
use crate::stats::{BlockStats, BlockStatsSnapshot};
use crate::takt::{EolJob, TaktEntity, TaktLineState, TaskProgress, TaskStatus};
use crate::variables::VariableStore;
use crate::viz_recorder::{VizConfig, VizRecorder};

#[derive(Clone, Debug, Eq, PartialEq)]
enum SimEvent {
    SourceArrival {
        block: BlockId,
    },
    ProcessComplete {
        block: BlockId,
        job_id: u64,
    },
    ScheduledCommand {
        index: usize,
    },
    ProcessorScheduleTransition {
        block: BlockId,
    },
    PoolScheduleTransition {
        pool: PoolId,
    },
    FailureTrigger {
        block: BlockId,
        failure_idx: usize,
    },
    RepairComplete {
        block: BlockId,
        failure_idx: usize,
    },
    TaktPulse {
        block: BlockId,
    },
    TaktTaskComplete {
        block: BlockId,
        station_idx: usize,
        job_id: u64,
    },
    TaktEolComplete {
        block: BlockId,
        job_id: u64,
    },
    QueueTimeout {
        block: BlockId,
        entity_id: EntityId,
    },
    ActionComplete {
        block: BlockId,
    },
    SignalDelivered {
        id: u64,
    },
    AwaitTimeout {
        block: BlockId,
        entity_id: EntityId,
    },
}

#[derive(Clone, Debug)]
struct InFlightJob {
    job_id: u64,
    entity: Entity,
    event_seq: EventSeq,
    ends_at: Tick,
    paused_remaining: Option<u64>,
}

#[derive(Clone, Debug)]
struct SourceState {
    entity_type: String,
    interarrival: Expr,
    max_entities: Option<u64>,
    emitted: u64,
    initial_attrs: BTreeMap<String, Expr>,
    batch_size: u32,
    pending: VecDeque<Entity>,
    arrival_scheduled: bool,
}

#[derive(Clone, Debug)]
struct QueueState {
    capacity: Option<u32>,
    discipline: QueueDiscipline,
    timeout: Option<Expr>,
    items: VecDeque<Entity>,
    timeout_events: BTreeMap<EntityId, EventSeq>,
    exception_pending: VecDeque<Entity>,
}

#[derive(Clone, Debug)]
struct ProcessorState {
    capacity: u32,
    duration: Expr,
    schedule_key: Option<String>,
    schedule_event: Option<EventSeq>,
    scheduled_available: bool,
    deferred_off_shift: bool,
    interrupt_policy: InterruptPolicy,
    failures: Vec<FailureRuntime>,
    in_flight: Vec<InFlightJob>,
    retry_queue: VecDeque<Entity>,
    completed: VecDeque<Entity>,
    exception_pending: VecDeque<Entity>,
    next_job_id: u64,
}

impl ProcessorState {
    fn is_down(&self) -> bool {
        self.failures.iter().any(|f| f.is_down())
    }

    fn has_active_running_job(&self) -> bool {
        self.in_flight.iter().any(|j| j.paused_remaining.is_none())
    }
}

#[derive(Clone, Debug)]
struct SinkState {
    count: u64,
    exited: Vec<EntitySnapshot>,
}

#[derive(Clone, Debug)]
struct CombinerState {
    mode: CombinerMode,
    recipe: BTreeMap<String, u32>,
    buffers: BTreeMap<String, VecDeque<Entity>>,
    output_pending: VecDeque<Entity>,
}

#[derive(Clone, Debug)]
struct SplitterState {
    mode: SplitterMode,
    output_pending: VecDeque<(PortId, Entity)>,
}

#[derive(Clone, Debug)]
struct SeizeState {
    pool: PoolId,
    units: u32,
    priority: u32,
    reserved_units: bool,
    pending: Option<Entity>,
}

#[derive(Clone, Debug)]
struct ReleaseState {
    pool: PoolId,
    units: u32,
    pending: Option<Entity>,
}

#[derive(Debug, Default)]
struct DependencyGate {
    rules: Vec<DependencyRule>,
    by_port: BTreeMap<PortId, Vec<(usize, ModuleId)>>,
    steps: BTreeMap<String, StepTrigger>,
    signals: BTreeMap<String, SignalTrigger>,
    conflict_waiters: BTreeMap<BlockId, BTreeSet<BlockId>>,
    conflict_members: BTreeMap<String, Vec<BlockId>>,
    module_exits: BTreeMap<PortId, Vec<String>>,
    terminal_modules: BTreeMap<BlockId, Vec<String>>,
}

#[derive(Debug, Default)]
struct StepTrigger {
    waiters: BTreeSet<BlockId>,
    completed: bool,
    correlation_attrs: BTreeSet<String>,
    completed_keys: BTreeSet<(String, String)>,
}

#[derive(Debug, Default)]
struct SignalTrigger {
    waiters: BTreeSet<BlockId>,
    received: bool,
    received_keys: BTreeSet<String>,
    track_keys: bool,
}

#[derive(Clone, Debug)]
struct ControlState {
    kind: BlockKind,
    action: Option<Entity>,
    waiting: BTreeMap<EntityId, AwaitingEntity>,
    pending: VecDeque<(PortId, Entity, bool)>,
}

#[derive(Clone, Debug)]
struct AwaitingEntity {
    entity: Entity,
    address: Address,
    timeout: Option<EventSeq>,
}

#[derive(Clone, Debug)]
enum BlockBehavior {
    Source(SourceState),
    Queue(QueueState),
    Processor(ProcessorState),
    Sink(SinkState),
    Combiner(CombinerState),
    Splitter(SplitterState),
    Seize(SeizeState),
    Release(ReleaseState),
    TaktLine(TaktLineState),
    Control(ControlState),
}

#[derive(Clone, Debug)]
struct BlockRuntime {
    id: BlockId,
    path: String,
    module: ModuleId,
    enabled: bool,
    hooks: BlockHooks,
    input_ports: BTreeMap<String, PortId>,
    output_ports: BTreeMap<String, PortId>,
    exception_output: Option<PortId>,
    guards: BTreeMap<PortId, Expr>,
    routing: BTreeMap<PortId, RoutingPolicy>,
    routing_state: BTreeMap<PortId, RoutingState>,
    behavior: BlockBehavior,
    stats: BlockStats,
    layout: Option<LayoutHint>,
    description: Option<String>,
    code_ref: Option<des_ir::CodeRef>,
    domain: Option<des_ir::SystemDomain>,
    reality_binding: Option<des_ir::RealityBinding>,
}

impl BlockRuntime {
    fn kind_str(&self) -> &'static str {
        match &self.behavior {
            BlockBehavior::Source(_) => "source",
            BlockBehavior::Queue(_) => "queue",
            BlockBehavior::Processor(_) => "processor",
            BlockBehavior::Sink(_) => "sink",
            BlockBehavior::Combiner(_) => "combiner",
            BlockBehavior::Splitter(_) => "splitter",
            BlockBehavior::Seize(_) => "seize",
            BlockBehavior::Release(_) => "release",
            BlockBehavior::TaktLine(_) => "takt_line",
            BlockBehavior::Control(control) => match &control.kind {
                BlockKind::Action { .. } => "action",
                BlockKind::Decision { .. } => "decision",
                BlockKind::Signal { .. } => "signal",
                BlockKind::Await { .. } => "await",
                _ => unreachable!("only control kinds have control state"),
            },
        }
    }

    fn capacity_opt(&self) -> Option<u32> {
        match &self.behavior {
            BlockBehavior::Queue(q) => q.capacity,
            BlockBehavior::Processor(p) => Some(p.capacity),
            BlockBehavior::TaktLine(tl) => Some(tl.slots.len() as u32),
            _ => None,
        }
    }

    fn live_entities(&self) -> Vec<VizEntitySummary> {
        let mut out = Vec::new();
        let mut push = |e: &Entity| {
            out.push(VizRecorder::make_entity_summary(
                e.id().0,
                e.entity_type(),
                &self.path,
            ));
        };
        match &self.behavior {
            BlockBehavior::Source(s) => s.pending.iter().for_each(&mut push),
            BlockBehavior::Queue(q) => {
                q.items.iter().for_each(&mut push);
                q.exception_pending.iter().for_each(&mut push);
            }
            BlockBehavior::Processor(p) => {
                p.in_flight.iter().for_each(|j| push(&j.entity));
                p.retry_queue.iter().for_each(&mut push);
                p.completed.iter().for_each(&mut push);
                p.exception_pending.iter().for_each(&mut push);
            }
            BlockBehavior::Control(control) => {
                control.action.iter().for_each(&mut push);
                control
                    .waiting
                    .values()
                    .for_each(|waiter| push(&waiter.entity));
                control
                    .pending
                    .iter()
                    .for_each(|(_, entity, _)| push(entity));
            }
            BlockBehavior::Sink(_) => {}
            BlockBehavior::Combiner(c) => {
                for buf in c.buffers.values() {
                    buf.iter().for_each(&mut push);
                }
                c.output_pending.iter().for_each(&mut push);
            }
            BlockBehavior::Splitter(sp) => {
                sp.output_pending.iter().for_each(|(_, e)| push(e));
            }
            BlockBehavior::Seize(sz) => {
                if let Some(e) = &sz.pending {
                    push(e);
                }
            }
            BlockBehavior::Release(rl) => {
                if let Some(e) = &rl.pending {
                    push(e);
                }
            }
            BlockBehavior::TaktLine(tl) => {
                for slot in &tl.slots {
                    if let Some(occ) = &slot.occupant {
                        push(&occ.entity);
                    }
                }
                tl.eol_waiting.iter().for_each(|te| push(&te.entity));
                tl.eol_in_flight.iter().for_each(|j| push(&j.entity));
                tl.completed.iter().for_each(&mut push);
                tl.exception_pending.iter().for_each(&mut push);
            }
        }
        out
    }

    fn primary_output(&self) -> Option<PortId> {
        self.output_ports
            .get("out")
            .copied()
            .or_else(|| {
                self.output_ports
                    .values()
                    .copied()
                    .find(|pid| Some(*pid) != self.exception_output)
            })
            .or_else(|| self.output_ports.values().next().copied())
    }

    fn occupancy(&self) -> u32 {
        match &self.behavior {
            BlockBehavior::Source(s) => s.pending.len() as u32,
            BlockBehavior::Queue(q) => q.items.len() as u32,
            BlockBehavior::Processor(p) => {
                (p.in_flight.len() + p.retry_queue.len() + p.completed.len() + p.exception_pending.len()) as u32
            }
            BlockBehavior::Sink(_) => 0,
            BlockBehavior::Combiner(c) => {
                c.buffers.values().map(|b| b.len() as u32).sum::<u32>()
                    + c.output_pending.len() as u32
            }
            BlockBehavior::Splitter(sp) => sp.output_pending.len() as u32,
            BlockBehavior::Seize(sz) => sz.pending.is_some() as u32,
            BlockBehavior::Release(rl) => rl.pending.is_some() as u32,
            BlockBehavior::TaktLine(tl) => tl.total_wip(),
            BlockBehavior::Control(control) => {
                (control.waiting.len() + control.pending.len()) as u32
                    + u32::from(control.action.is_some())
            }
        }
    }

    fn is_zero_time(&self) -> bool {
        !matches!(
            self.behavior,
            BlockBehavior::Processor(_) | BlockBehavior::TaktLine(_)
        ) && !matches!(&self.behavior, BlockBehavior::Control(control) if control.kind.has_timed_processing())
    }

    fn compute_state(&self) -> BlockStateKind {
        if !self.enabled {
            return BlockStateKind::Disabled;
        }
        match &self.behavior {
            BlockBehavior::Control(control) => {
                if !control.pending.is_empty() {
                    BlockStateKind::Blocked
                } else if control.action.is_some() || !control.waiting.is_empty() {
                    BlockStateKind::Busy
                } else {
                    BlockStateKind::Idle
                }
            }
            BlockBehavior::Source(s) => {
                if !s.pending.is_empty() {
                    BlockStateKind::Blocked
                } else {
                    BlockStateKind::Idle
                }
            }
            BlockBehavior::Queue(q) => {
                if q.items.is_empty() {
                    BlockStateKind::Starved
                } else {
                    BlockStateKind::Busy
                }
            }
            BlockBehavior::Processor(p) => {
                if p.is_down() {
                    BlockStateKind::Down
                } else if !p.completed.is_empty() {
                    BlockStateKind::Blocked
                } else if !p.in_flight.is_empty() {
                    BlockStateKind::Busy
                } else if !p.scheduled_available {
                    BlockStateKind::OffShift
                } else {
                    BlockStateKind::Idle
                }
            }
            BlockBehavior::Sink(_) => BlockStateKind::Idle,
            BlockBehavior::Combiner(c) => {
                if !c.output_pending.is_empty() {
                    BlockStateKind::Blocked
                } else if c.buffers.values().any(|b| !b.is_empty()) {
                    BlockStateKind::Starved
                } else {
                    BlockStateKind::Idle
                }
            }
            BlockBehavior::Splitter(sp) => {
                if !sp.output_pending.is_empty() {
                    BlockStateKind::Blocked
                } else {
                    BlockStateKind::Idle
                }
            }
            BlockBehavior::Seize(sz) => {
                if sz.pending.is_some() {
                    BlockStateKind::Blocked
                } else {
                    BlockStateKind::Idle
                }
            }
            BlockBehavior::Release(rl) => {
                if rl.pending.is_some() {
                    BlockStateKind::Blocked
                } else {
                    BlockStateKind::Idle
                }
            }
            BlockBehavior::TaktLine(tl) => {
                if tl.blocked_hold_since.is_some() || !tl.completed.is_empty() {
                    BlockStateKind::Blocked
                } else if tl.is_actively_working() || tl.has_any_station_occupant() {
                    BlockStateKind::Busy
                } else {
                    BlockStateKind::Idle
                }
            }
        }
    }
}

/// Encapsulated discrete-event simulation engine.
///
/// External callers interact strictly through methods, opaque IDs, validated commands,
/// and read-only snapshots.
pub struct Simulation {
    clock: SimClock,
    fel: FutureEventList<SimEvent>,
    rng: RngStreams,
    ports: PortGraph,
    module_tree: ModuleTree,
    vars: VariableStore,
    pools: Arena<PoolId, ResourcePoolRuntime>,
    pool_by_key: BTreeMap<String, PoolId>,
    pool_name_map: BTreeMap<(ModuleId, String), PoolId>,
    base_pool_capacity: BTreeMap<PoolId, u32>,
    pool_schedules: BTreeMap<PoolId, (String, Option<EventSeq>)>,
    schedules: BTreeMap<String, ScheduleController>,
    schedule_name_map: BTreeMap<(ModuleId, String), String>,
    subs: SubscriptionTable,
    blocks: Arena<BlockId, BlockRuntime>,
    block_by_path: BTreeMap<String, BlockId>,
    ext_in: BTreeMap<(String, String), Vec<(String, String)>>,
    ext_out: BTreeMap<(String, String), Vec<(String, String)>>,
    commands: CommandQueue,
    signal_broker: SignalBroker,
    dependencies: DependencyGate,
    signal_contracts: BTreeMap<String, des_ir::BoundaryContract>,
    scheduled_commands: Vec<RuntimeCommand>,
    rejected_commands: Vec<Diagnostic>,
    next_entity_id: u64,
    wake_queue: VecDeque<BlockId>,
    polling_events: u64,
    exception_events: u64,
    tracing_enabled: bool,
    trace_log: Vec<TraceEvent>,
    model_name: String,
    calendar_anchor: Option<CalendarAnchor>,
    viz_recorder: Option<VizRecorder>,
    sink_invariants: BTreeMap<String, Vec<SinkInvariantTracker>>,
}

#[derive(Clone, Debug)]
struct SinkInvariantTracker {
    id: String,
    predicate: Expr,
    matched: u64,
    total: u64,
}

impl Simulation {
    /// Validates, compiles, and initializes a new simulation from `model` and `seed`.
    pub fn from_model(model: &ModelIR, seed: u64) -> Result<Self, ValidationReport> {
        let compiled = compile_model(model)?;
        let clock = match SimClock::new(model.calendar_anchor.as_ref()) {
            Ok(c) => c,
            Err(msg) => {
                let mut report = ValidationReport::new();
                report.push(Diagnostic::new(
                    des_validator::DiagnosticCode::InvalidCalendarTimestamp,
                    "calendar_anchor.start_utc",
                    msg.to_string(),
                ));
                return Err(report);
            }
        };
        let vars = compiled.vars;
        let pool_name_map = compiled.pool_name_map;
        let schedule_name_map = compiled.schedule_name_map;

        let mut schedules = BTreeMap::new();
        for cs in &compiled.schedules {
            schedules.insert(cs.key.clone(), ScheduleController::new(cs.spec.clone()));
        }

        let mut pools = Arena::new();
        let mut pool_by_key = BTreeMap::new();
        let mut base_pool_capacity = BTreeMap::new();
        let mut pool_schedules = BTreeMap::new();
        let mut fel = FutureEventList::new();

        for cp in &compiled.pools {
            let pid = PoolId(pools.len() as u32);
            let mut runtime = ResourcePoolRuntime::new(
                pid,
                &cp.spec.name,
                cp.spec.capacity,
                cp.spec.transition_policy,
            );
            base_pool_capacity.insert(pid, cp.spec.capacity);
            if let Some(sname) = &cp.spec.schedule {
                if let Some(skey) = resolve_schedule_key(&schedule_name_map, cp.module, sname) {
                    if let Some(ctrl) = schedules.get(&skey) {
                        let st = ctrl.state_at(Tick(0), &clock);
                        let cap = if st.available {
                            st.capacity_override.unwrap_or(cp.spec.capacity)
                        } else {
                            0
                        };
                        runtime.set_capacity(cap, cp.spec.transition_policy, Tick(0));
                        let ev = ctrl
                            .next_transition_after(Tick(0), &clock)
                            .map(|t| fel.schedule(t, 2, SimEvent::PoolScheduleTransition { pool: pid }));
                        pool_schedules.insert(pid, (skey, ev));
                    }
                }
            }
            pools.push(runtime, |i| PoolId(i as u32));
            pool_by_key.insert(cp.key.clone(), pid);
        }

        let mut ports = PortGraph::new();
        let mut blocks = Arena::new();
        let mut block_by_path = BTreeMap::new();

        for cb in &compiled.blocks {
            let b = &cb.spec;
            let id = BlockId(blocks.len() as u32);
            let mut input_ports = BTreeMap::new();
            let mut output_ports = BTreeMap::new();
            let mut exception_output = None;
            let mut guards = BTreeMap::new();
            let mut routing = BTreeMap::new();
            let mut routing_state = BTreeMap::new();

            for p in &b.ports {
                let pid = ports.add_port(id, &p.name, p.direction, p.entity_type.clone());
                match p.direction {
                    PortDirection::Input => {
                        input_ports.insert(p.name.clone(), pid);
                    }
                    PortDirection::Output => {
                        output_ports.insert(p.name.clone(), pid);
                        if p.is_exception {
                            exception_output = Some(pid);
                        }
                        if let Some(rp) = &p.routing {
                            routing.insert(pid, rp.clone());
                            routing_state.insert(pid, RoutingState::default());
                        }
                    }
                }
                if let Some(g) = &p.guard {
                    guards.insert(pid, g.clone());
                }
            }

            let behavior = match &b.kind {
                BlockKind::Source {
                    entity_type,
                    interarrival,
                    max_entities,
                    initial_attrs,
                    batch_size,
                } => {
                    fel.schedule(Tick(0), 10, SimEvent::SourceArrival { block: id });
                    BlockBehavior::Source(SourceState {
                        entity_type: entity_type.clone(),
                        interarrival: interarrival.clone(),
                        max_entities: *max_entities,
                        emitted: 0,
                        initial_attrs: initial_attrs.clone(),
                        batch_size: *batch_size,
                        pending: VecDeque::new(),
                        arrival_scheduled: true,
                    })
                }
                BlockKind::Queue {
                    capacity,
                    discipline,
                    timeout,
                } => BlockBehavior::Queue(QueueState {
                    capacity: *capacity,
                    discipline: discipline.clone(),
                    timeout: timeout.clone(),
                    items: VecDeque::new(),
                    timeout_events: BTreeMap::new(),
                    exception_pending: VecDeque::new(),
                }),
                BlockKind::Processor {
                    capacity,
                    duration,
                    schedule,
                    failures,
                    interrupt_policy,
                } => {
                    let schedule_key = schedule
                        .as_ref()
                        .and_then(|sn| resolve_schedule_key(&schedule_name_map, cb.module, sn));
                    let (scheduled_available, schedule_event) = match &schedule_key {
                        Some(skey) => {
                            let ctrl = &schedules[skey];
                            let avail = ctrl.state_at(Tick(0), &clock).available;
                            let ev = ctrl.next_transition_after(Tick(0), &clock).map(|t| {
                                fel.schedule(
                                    t,
                                    2,
                                    SimEvent::ProcessorScheduleTransition { block: id },
                                )
                            });
                            (avail, ev)
                        }
                        None => (true, None),
                    };
                    let failure_runtimes = failures
                        .iter()
                        .map(|fs| {
                            let mpool = fs.maintenance_pool.as_ref().and_then(|mp| {
                                pool_name_map
                                    .get(&(cb.module, mp.clone()))
                                    .or_else(|| pool_name_map.get(&(ModuleId(0), mp.clone())))
                                    .copied()
                            });
                            FailureRuntime::new(fs.clone(), mpool)
                        })
                        .collect();
                    BlockBehavior::Processor(ProcessorState {
                        capacity: *capacity,
                        duration: duration.clone(),
                        schedule_key,
                        schedule_event,
                        scheduled_available,
                        deferred_off_shift: false,
                        interrupt_policy: *interrupt_policy,
                        failures: failure_runtimes,
                        in_flight: Vec::new(),
                        retry_queue: VecDeque::new(),
                        completed: VecDeque::new(),
                        exception_pending: VecDeque::new(),
                        next_job_id: 0,
                    })
                }
                BlockKind::Sink => BlockBehavior::Sink(SinkState {
                    count: 0,
                    exited: Vec::new(),
                }),
                BlockKind::Combiner { mode, recipe } => {
                    let buffers = recipe
                        .keys()
                        .map(|k| (k.clone(), VecDeque::new()))
                        .collect();
                    BlockBehavior::Combiner(CombinerState {
                        mode: mode.clone(),
                        recipe: recipe.clone(),
                        buffers,
                        output_pending: VecDeque::new(),
                    })
                }
                BlockKind::Splitter { mode } => BlockBehavior::Splitter(SplitterState {
                    mode: mode.clone(),
                    output_pending: VecDeque::new(),
                }),
                BlockKind::Seize {
                    pool,
                    units,
                    priority,
                } => {
                    let Some(&pool_id) = pool_name_map.get(&(cb.module, pool.clone())) else {
                        let mut report = ValidationReport::new();
                        report.push(Diagnostic::new(
                            des_validator::DiagnosticCode::UnknownResourcePool,
                            &cb.path,
                            format!("Unknown resource pool '{pool}'"),
                        ));
                        return Err(report);
                    };
                    BlockBehavior::Seize(SeizeState {
                        pool: pool_id,
                        units: *units,
                        priority: *priority,
                        reserved_units: false,
                        pending: None,
                    })
                }
                BlockKind::Release { pool, units } => {
                    let Some(&pool_id) = pool_name_map.get(&(cb.module, pool.clone())) else {
                        let mut report = ValidationReport::new();
                        report.push(Diagnostic::new(
                            des_validator::DiagnosticCode::UnknownResourcePool,
                            &cb.path,
                            format!("Unknown resource pool '{pool}'"),
                        ));
                        return Err(report);
                    };
                    BlockBehavior::Release(ReleaseState {
                        pool: pool_id,
                        units: *units,
                        pending: None,
                    })
                }
                BlockKind::TaktLine(spec) => {
                    BlockBehavior::TaktLine(TaktLineState::new(spec.clone()))
                }
                kind @ (BlockKind::Action { .. }
                | BlockKind::Decision { .. }
                | BlockKind::Signal { .. }
                | BlockKind::Await { .. }) => BlockBehavior::Control(ControlState {
                    kind: kind.clone(),
                    action: None,
                    waiting: BTreeMap::new(),
                    pending: VecDeque::new(),
                }),
                BlockKind::Composite { .. } => continue,
            };

            let mut runtime = BlockRuntime {
                id,
                path: cb.path.clone(),
                module: cb.module,
                enabled: b.enabled,
                hooks: b.hooks.clone(),
                input_ports,
                output_ports,
                exception_output,
                guards,
                routing,
                routing_state,
                behavior,
                stats: BlockStats::new(BlockStateKind::Idle),
                layout: b.layout,
                description: b.description.clone(),
                code_ref: b.code_ref.clone(),
                domain: b.domain,
                reality_binding: b.effective_binding(),
            };
            let initial_state = runtime.compute_state();
            runtime.stats = BlockStats::new(initial_state);
            block_by_path.insert(cb.path.clone(), id);
            blocks.push(runtime, |i| BlockId(i as u32));
        }

        for edge in &compiled.edges {
            if let (Some(&fb), Some(&tb)) = (
                block_by_path.get(&edge.from_block),
                block_by_path.get(&edge.to_block),
            ) {
                let fp = blocks
                    .get(fb.0 as usize)
                    .and_then(|b| b.output_ports.get(&edge.from_port))
                    .copied();
                let tp = blocks
                    .get(tb.0 as usize)
                    .and_then(|b| b.input_ports.get(&edge.to_port))
                    .copied();
                if let (Some(fp), Some(tp)) = (fp, tp) {
                    let id = ports.connect(fp, tp, edge.active);
                    if let Some(contract) = &edge.boundary_contract {
                        ports.set_boundary_contract(id, contract);
                    }
                }
            }
        }

        let mut scheduled_commands = Vec::new();
        for (idx, sc) in model.scheduled_commands.iter().enumerate() {
            scheduled_commands.push(RuntimeCommand::from(sc.command.clone()));
            fel.schedule(Tick(sc.at_tick), 0, SimEvent::ScheduledCommand { index: idx });
        }

        let mut sim = Self {
            clock,
            fel,
            rng: RngStreams::new(seed),
            ports,
            module_tree: compiled.module_tree,
            vars,
            pools,
            pool_by_key,
            pool_name_map,
            base_pool_capacity,
            pool_schedules,
            schedules,
            schedule_name_map,
            subs: SubscriptionTable::new(),
            blocks,
            block_by_path,
            ext_in: compiled.ext_in,
            ext_out: compiled.ext_out,
            commands: CommandQueue::new(),
            signal_broker: SignalBroker::default(),
            dependencies: DependencyGate::default(),
            signal_contracts: model.signal_contracts.clone(),
            scheduled_commands,
            rejected_commands: Vec::new(),
            next_entity_id: 1,
            wake_queue: VecDeque::new(),
            polling_events: 0,
            exception_events: 0,
            tracing_enabled: false,
            trace_log: Vec::new(),
            model_name: model.name.clone(),
            calendar_anchor: model.calendar_anchor.clone(),
            viz_recorder: None,
            sink_invariants: BTreeMap::new(),
        };
        sim.dependencies = sim.compile_dependencies(&model.dependencies);
        sim.rebuild_subscriptions();
        sim.arm_initial_failures();
        Ok(sim)
    }

    /// Registers a compiled boolean invariant `predicate` to be evaluated on every entity
    /// exiting the sink at `sink_path` (evaluated in O(1) memory with zero polling).
    pub fn register_sink_invariant(
        &mut self,
        sink_path: impl Into<String>,
        id: impl Into<String>,
        predicate: Expr,
    ) {
        self.sink_invariants
            .entry(sink_path.into())
            .or_default()
            .push(SinkInvariantTracker {
                id: id.into(),
                predicate,
                matched: 0,
                total: 0,
            });
    }

    /// Returns `(matched, total)` counts for a registered sink invariant, or `None` if unregistered.
    pub fn sink_invariant_counts(&self, sink_path: &str, id: &str) -> Option<(u64, u64)> {
        self.sink_invariants
            .get(sink_path)?
            .iter()
            .find(|t| t.id == id)
            .map(|t| (t.matched, t.total))
    }

    /// Returns the pass ratio `matched / total` in `[0.0, 1.0]` for a registered sink invariant,
    /// or `None` if unregistered or if zero entities exited the sink.
    pub fn sink_invariant_ratio(&self, sink_path: &str, id: &str) -> Option<f64> {
        let (matched, total) = self.sink_invariant_counts(sink_path, id)?;
        if total == 0 {
            None
        } else {
            Some(matched as f64 / total as f64)
        }
    }

    /// Enables keyframe-indexed, scoped post-run `VizBundle` recording without adding FEL polling events.
    pub fn enable_viz_recording(&mut self, config: VizConfig) {
        self.viz_recorder = Some(VizRecorder::new(
            config,
            self.model_name.clone(),
            self.calendar_anchor.clone(),
            self.clock.now().0,
        ));
    }

    /// Exports the recorded Level 2 `VizBundle`, or `None` if recording was not enabled.
    pub fn export_viz_bundle(&self) -> Option<VizBundle> {
        let viz = self.viz_recorder.as_ref()?;
        let blocks: Vec<VizTopologyBlock> = self
            .blocks
            .iter()
            .filter(|b| viz.in_module_scope(&b.path))
            .map(|b| {
                let mut ports: Vec<String> = b
                    .input_ports
                    .keys()
                    .chain(b.output_ports.keys())
                    .cloned()
                    .collect();
                ports.sort();
                ports.dedup();
                VizTopologyBlock {
                    path: b.path.clone(),
                    kind: b.kind_str().to_string(),
                    module: self
                        .module_tree
                        .entries()
                        .get(b.module.0 as usize)
                        .map(|m| m.path.clone())
                        .unwrap_or_else(|| "root".to_string()),
                    capacity: b.capacity_opt(),
                    layout: b.layout,
                    ports,
                    description: b.description.clone(),
                    code_ref: b.code_ref.clone(),
                    domain: b.domain,
                    reality_binding: b.reality_binding.clone(),
                    signal_channel: match &b.behavior {
                        BlockBehavior::Control(ControlState { kind: BlockKind::Signal { channel, .. } | BlockKind::Await { channel, .. }, .. }) => Some(channel.clone()),
                        _ => None,
                    },
                }
            })
            .collect();

        let mut edges = Vec::new();
        for b in self.blocks.iter() {
            if !viz.in_module_scope(&b.path) {
                continue;
            }
            for (fname, &fp) in &b.output_ports {
                for (active, tp) in self.ports.all_targets(fp) {
                    if let (Some(to_b), Some(tname)) = (
                        self.ports
                            .owner(tp)
                            .and_then(|id| self.blocks.get(id.0 as usize)),
                        self.ports.name(tp),
                    ) {
                        if viz.in_module_scope(&to_b.path) {
                            edges.push(EdgeSpec {
                                from_block: b.path.clone(),
                                from_port: fname.clone(),
                                to_block: to_b.path.clone(),
                                to_port: tname.to_string(),
                                active,
                                boundary_contract: self.ports.boundary_contract(fp, tp).cloned(),
                            });
                        }
                    }
                }
            }
        }

        let pools: Vec<String> = self.pool_by_key.keys().cloned().collect();
        let module_tree: Vec<ModuleNode> = self
            .module_tree
            .entries()
            .iter()
            .map(|m| ModuleNode {
                path: m.path.clone(),
                blueprint: m.blueprint.clone(),
                parent: m.parent.and_then(|pid| {
                    self.module_tree
                        .entries()
                        .get(pid.0 as usize)
                        .map(|pm| pm.path.clone())
                }),
                child_modules: m.child_modules.clone(),
                direct_blocks: m.direct_blocks.clone(),
                description: m.description.clone(),
                code_ref: m.code_ref.clone(),
                domain: m.domain,
                reality_binding: m.reality_binding.clone(),
            })
            .collect();

        let mut bundle = viz.build_bundle(self.clock.now().0, blocks, edges, pools, module_tree);
        bundle.dependencies.clone_from(&self.dependencies.rules);
        bundle.signal_contracts.clone_from(&self.signal_contracts);
        Some(bundle)
    }

    /// Runs the simulation until `stop_tick` (inclusive) or until no events remain.
    pub fn run_until(&mut self, stop_tick: Tick) {
        self.drain_commands();
        while let Some(next_tick) = self.fel.peek_tick() {
            if next_tick > stop_tick {
                break;
            }
            self.flush_viz_samples_up_to(next_tick.0);
            let Some(ev) = self.fel.pop_next() else {
                break;
            };
            self.clock.advance_to(ev.at);
            self.dispatch_event(ev.payload);
            self.drain_wake_queue();
            self.drain_commands();
        }
        self.flush_viz_samples_up_to(stop_tick.0);
        if stop_tick > self.clock.now() {
            self.clock.advance_to(stop_tick);
        }
        if self
            .viz_recorder
            .as_ref()
            .is_some_and(|v| v.last_kpi_tick() != Some(stop_tick.0))
        {
            self.sample_viz_at(stop_tick.0, true);
        }
    }

    fn flush_viz_samples_up_to(&mut self, target_tick: u64) {
        loop {
            let next_sample = match self.viz_recorder.as_ref() {
                Some(v) => v.next_sample_tick(),
                None => return,
            };
            if next_sample > target_tick {
                return;
            }
            self.sample_viz_at(next_sample, false);
            if let Some(v) = self.viz_recorder.as_mut() {
                v.advance_sample_tick();
            }
        }
    }

    fn sample_viz_at(&mut self, sample_tick: u64, kpi_only: bool) {
        let Some(ref viz) = self.viz_recorder else {
            return;
        };
        let t = Tick(sample_tick);
        let need_kf = !kpi_only && viz.in_tick_window(sample_tick);

        let mut total_wip = 0_u32;
        let mut total_exits = 0_u64;
        let mut eff_sum = 0.0_f64;
        let mut oee_sum = 0.0_f64;
        let mut lat_sum = 0.0_f64;
        let mut lat_count = 0_usize;
        let mut block_utilization = BTreeMap::new();
        let mut kf_blocks = Vec::new();
        let mut kf_entities = Vec::new();

        for b in self.blocks.iter() {
            let snap = b.stats.snapshot(t);
            let kpi = compute_block_kpis(&b.path, &snap);
            total_wip += kpi.current_wip;
            if matches!(b.behavior, BlockBehavior::Sink(_)) {
                total_exits += kpi.entries;
            }
            eff_sum += kpi.effective_efficiency;
            oee_sum += kpi.oee;
            if let Some(la) = kpi.latency_avg {
                lat_sum += la;
                lat_count += 1;
            }
            block_utilization.insert(b.path.clone(), kpi.utilization);

            if need_kf && viz.in_module_scope(&b.path) {
                kf_blocks.push(VizRecorder::make_block_snapshot(
                    b.path.clone(),
                    snap.current_state,
                    b.occupancy(),
                    b.capacity_opt(),
                    &kpi,
                ));
                kf_entities.extend(b.live_entities());
            }
        }

        let n = block_utilization.len().max(1) as f64;
        let throughput_per_tick = if sample_tick > 0 {
            total_exits as f64 / sample_tick as f64
        } else {
            0.0
        };
        let kpi_point = KpiTimePoint {
            tick: sample_tick,
            throughput_per_tick,
            total_wip,
            avg_effective_efficiency: eff_sum / n,
            avg_oee: oee_sum / n,
            avg_latency: if lat_count > 0 {
                Some(lat_sum / lat_count as f64)
            } else {
                None
            },
            block_utilization,
        };

        let keyframe = if need_kf {
            let kf_pools = self
                .pools
                .iter()
                .map(|p| {
                    let key = self
                        .pool_by_key
                        .iter()
                        .find(|(_, &pid)| pid == p.id())
                        .map(|(k, _)| k.clone())
                        .unwrap_or_else(|| p.name().to_string());
                    VizRecorder::make_pool_snapshot(key, p.capacity(), p.in_use(), p.waiter_len())
                })
                .collect();

            let mut active_edges = Vec::new();
            for b in self.blocks.iter() {
                if !viz.in_module_scope(&b.path) {
                    continue;
                }
                for (fname, &fp) in &b.output_ports {
                    for (_, tp) in self.ports.active_targets(fp) {
                        if let (Some(to_b), Some(tname)) = (
                            self.ports
                                .owner(tp)
                                .and_then(|id| self.blocks.get(id.0 as usize)),
                            self.ports.name(tp),
                        ) {
                            if viz.in_module_scope(&to_b.path) {
                                active_edges.push((
                                    b.path.clone(),
                                    fname.clone(),
                                    to_b.path.clone(),
                                    tname.to_string(),
                                ));
                            }
                        }
                    }
                }
            }
            Some(VizKeyframe {
                tick: sample_tick,
                blocks: kf_blocks,
                pools: kf_pools,
                active_edges,
                entities: kf_entities,
            })
        } else {
            None
        };

        if let Some(viz_mut) = self.viz_recorder.as_mut() {
            viz_mut.record_kpi_point(kpi_point);
            if let Some(kf) = keyframe {
                viz_mut.record_keyframe(kf);
            }
        }
    }

    fn record_pool_delta(&mut self, pool_id: PoolId) {
        if self.viz_recorder.is_none() {
            return;
        }
        let now = self.clock.now().0;
        let Some(p) = self.pools.get(pool_id.0 as usize) else {
            return;
        };
        let key = self
            .pool_by_key
            .iter()
            .find(|(_, &pid)| pid == pool_id)
            .map(|(k, _)| k.clone())
            .unwrap_or_else(|| p.name().to_string());
        let delta = VizEventDelta::PoolChanged {
            tick: now,
            key,
            capacity: p.capacity(),
            in_use: p.in_use(),
            waiting: p.waiter_len(),
        };
        if let Some(viz) = self.viz_recorder.as_mut() {
            viz.record_event(now, delta);
        }
    }

    /// Returns the current integer clock tick.
    pub fn now(&self) -> Tick {
        self.clock.now()
    }

    /// Returns the count of polling events executed (always `0`).
    pub fn polling_events_count(&self) -> u64 {
        self.polling_events + self.subs.polling_events_count()
    }

    /// Returns the total count of raised exception events.
    pub fn exception_events_count(&self) -> u64 {
        self.exception_events
    }

    /// Enqueues a dynamic runtime mutation to be validated and applied atomically.
    pub fn enqueue_command(&mut self, command: RuntimeCommand) {
        self.commands.push(command);
    }

    /// Returns diagnostics for any dynamic commands rejected at runtime.
    pub fn rejected_commands(&self) -> &[Diagnostic] {
        &self.rejected_commands
    }

    /// Returns the current entity occupancy of `block_path`.
    pub fn block_occupancy(&self, block_path: &str) -> Option<u32> {
        let id = self.block_by_path.get(block_path)?;
        self.blocks.get(id.0 as usize).map(|b| b.occupancy())
    }

    /// Returns the current operational state of `block_path`.
    pub fn block_state(&self, block_path: &str) -> Option<BlockStateKind> {
        let id = self.block_by_path.get(block_path)?;
        self.blocks.get(id.0 as usize).map(|b| b.stats.current_state())
    }

    /// Returns the number of entities exited at `sink_path`.
    pub fn sink_count(&self, sink_path: &str) -> Option<u64> {
        let id = self.block_by_path.get(sink_path)?;
        match &self.blocks.get(id.0 as usize)?.behavior {
            BlockBehavior::Sink(s) => Some(s.count),
            _ => None,
        }
    }

    /// Returns read-only snapshots of entities exited at `sink_path`.
    pub fn sink_entities(&self, sink_path: &str) -> Option<Vec<EntitySnapshot>> {
        let id = self.block_by_path.get(sink_path)?;
        match &self.blocks.get(id.0 as usize)?.behavior {
            BlockBehavior::Sink(s) => Some(s.exited.clone()),
            _ => None,
        }
    }

    /// Returns a read-only reference to the immutable composite [`ModuleTree`].
    pub fn module_tree(&self) -> &ModuleTree {
        &self.module_tree
    }

    /// Returns the current value of variable `name` in module `module_path`.
    pub fn variable_value(&self, module_path: &str, name: &str) -> Option<Value> {
        let module = self.module_tree.id_of(module_path)?;
        let vid = self
            .vars
            .resolve(module, des_ir::VarScope::Local, name)
            .or_else(|| self.vars.resolve(module, des_ir::VarScope::Global, name))?;
        self.vars.get(vid).cloned()
    }

    /// Returns `(available, in_use, capacity)` for the resolved pool key (e.g., `"global::operator"`).
    pub fn pool_state(&self, pool_key: &str) -> Option<(u32, u32, u32)> {
        let pid = self.pool_by_key.get(pool_key)?;
        let pool = self.pools.get(pid.0 as usize)?;
        Some((pool.available(), pool.in_use(), pool.capacity()))
    }

    /// Returns a read-only virtual-flushed raw stats snapshot for `block_path` at arbitrary tick `now`.
    pub fn block_stats_snapshot(&self, block_path: &str, now: Tick) -> Option<BlockStatsSnapshot> {
        let id = self.block_by_path.get(block_path)?;
        let b = self.blocks.get(id.0 as usize)?;
        Some(b.stats.snapshot(now))
    }

    /// Returns precalculated KPIs for `pool_key` at arbitrary tick `now`.
    pub fn pool_kpis(&self, pool_key: &str, now: Tick) -> Option<PoolKpiSnapshot> {
        let pid = self.pool_by_key.get(pool_key)?;
        let pool = self.pools.get(pid.0 as usize)?;
        let (busy, cap, seizes, contention, wait_sum, wait_samples, _) = pool.stats_snapshot(now);
        let utilization = if cap > 0 {
            (busy as f64 / cap as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let avg_wait_ticks = if wait_samples > 0 {
            wait_sum as f64 / wait_samples as f64
        } else {
            0.0
        };
        Some(PoolKpiSnapshot {
            pool_key: pool_key.to_string(),
            at_tick: now.0,
            capacity: pool.capacity(),
            in_use: pool.in_use(),
            available: pool.available(),
            utilization,
            total_seizes: seizes,
            contention_count: contention,
            avg_wait_ticks,
        })
    }

    /// Resets all block and pool statistics at warm-up tick `at_tick` without disturbing in-flight entities.
    pub fn reset_stats(&mut self, at_tick: Tick) {
        for b in self.blocks.iter_mut() {
            b.stats.reset(at_tick);
        }
        for p in self.pools.iter_mut() {
            p.reset_stats(at_tick);
        }
        for trackers in self.sink_invariants.values_mut() {
            for t in trackers {
                t.matched = 0;
                t.total = 0;
            }
        }
    }

    /// Enables or disables structured event trace recording.
    pub fn enable_tracing(&mut self, enabled: bool) {
        self.tracing_enabled = enabled;
    }

    /// Returns structured trace events matching `filter`.
    pub fn trace_events(&self, filter: &TraceFilter) -> Vec<TraceEvent> {
        filter_trace_events(&self.trace_log, filter)
    }

    /// Returns the read-only [`Observability`] KPI lens.
    pub fn observability(&self) -> Observability {
        Observability
    }

    /// Returns a complete KPI snapshot across all blocks, composite modules, and pools.
    pub fn all_kpis(&self) -> AllKpisSnapshot {
        Observability.all_kpis(self)
    }

    /// Returns all flattened primitive block paths in deterministic sorted order.
    pub fn block_paths(&self) -> Vec<String> {
        self.block_by_path.keys().cloned().collect()
    }

    /// Returns all resolved resource pool keys in deterministic sorted order.
    pub fn pool_keys(&self) -> Vec<String> {
        self.pool_by_key.keys().cloned().collect()
    }

    fn record_trace(&mut self, kind: TraceEventKind, block: &str, details: impl Into<String>) {
        if self.tracing_enabled {
            self.trace_log.push(TraceEvent {
                tick: self.clock.now().0,
                kind,
                block: block.to_string(),
                details: details.into(),
            });
        }
    }

    fn arm_initial_failures(&mut self) {
        let targets: Vec<(BlockId, ModuleId, usize, FailureTrigger)> = {
            let mut list = Vec::new();
            for b in self.blocks.iter() {
                if let BlockBehavior::Processor(p) = &b.behavior {
                    for (idx, f) in p.failures.iter().enumerate() {
                        list.push((b.id, b.module, idx, f.trigger().clone()));
                    }
                }
            }
            list
        };
        for (bid, module, idx, trig) in targets {
            match trig {
                FailureTrigger::CalendarTime { mtbf } => {
                    let val = self.eval_for(bid, module, &mtbf, None);
                    let dt = as_duration_ticks(&val).unwrap_or(1).max(1);
                    let seq = self.fel.schedule(
                        Tick(dt),
                        3,
                        SimEvent::FailureTrigger {
                            block: bid,
                            failure_idx: idx,
                        },
                    );
                    if let Some(BlockBehavior::Processor(p)) =
                        self.blocks.get_mut(bid.0 as usize).map(|b| &mut b.behavior)
                    {
                        p.failures[idx].set_cal_event(seq);
                    }
                }
                FailureTrigger::CycleCount {
                    cycles_between_failures,
                } => {
                    let val = self.eval_for(bid, module, &cycles_between_failures, None);
                    let cycles = as_duration_ticks(&val).unwrap_or(1).max(1);
                    if let Some(BlockBehavior::Processor(p)) =
                        self.blocks.get_mut(bid.0 as usize).map(|b| &mut b.behavior)
                    {
                        p.failures[idx].set_cycles_remaining_if_none(cycles);
                    }
                }
                FailureTrigger::BusyTime { .. } => {}
            }
        }
    }

    fn arm_busy_failures(&mut self, block_id: BlockId) {
        let now = self.clock.now();
        let (module, to_arm) = {
            let Some(b) = self.blocks.get(block_id.0 as usize) else {
                return;
            };
            let BlockBehavior::Processor(p) = &b.behavior else {
                return;
            };
            if p.is_down() || !p.has_active_running_job() {
                return;
            }
            let list: Vec<(usize, Expr, Option<u64>)> = p
                .failures
                .iter()
                .enumerate()
                .filter_map(|(i, f)| match f.trigger() {
                    FailureTrigger::BusyTime { mtbf } if !f.is_down() => {
                        Some((i, mtbf.clone(), f.busy_remaining()))
                    }
                    _ => None,
                })
                .collect();
            (b.module, list)
        };
        for (idx, mtbf_expr, existing_rem) in to_arm {
            let rem = match existing_rem {
                Some(r) => r,
                None => {
                    let v = self.eval_for(block_id, module, &mtbf_expr, None);
                    as_duration_ticks(&v).unwrap_or(1).max(1)
                }
            };
            if let Some(BlockBehavior::Processor(p)) =
                self.blocks.get_mut(block_id.0 as usize).map(|b| &mut b.behavior)
            {
                p.failures[idx].set_busy_remaining_if_none(rem);
                if let Some(old) = p.failures[idx].pause_busy(now) {
                    self.fel.cancel(old);
                }
                let latest_rem = p.failures[idx].busy_remaining().unwrap_or(rem);
                let seq = self.fel.schedule(
                    Tick(now.0 + latest_rem),
                    3,
                    SimEvent::FailureTrigger {
                        block: block_id,
                        failure_idx: idx,
                    },
                );
                p.failures[idx].mark_busy_armed(now, seq);
            }
        }
    }

    fn pause_busy_failures(&mut self, block_id: BlockId) {
        let now = self.clock.now();
        if let Some(BlockBehavior::Processor(p)) =
            self.blocks.get_mut(block_id.0 as usize).map(|b| &mut b.behavior)
        {
            for f in &mut p.failures {
                if matches!(f.trigger(), FailureTrigger::BusyTime { .. }) {
                    if let Some(seq) = f.pause_busy(now) {
                        self.fel.cancel(seq);
                    }
                }
            }
        }
    }

    fn compile_dependencies(&self, rules: &[DependencyRule]) -> DependencyGate {
        let mut gate = DependencyGate {
            rules: rules.to_vec(),
            ..Default::default()
        };
        for (index, rule) in rules.iter().enumerate() {
            let mut ports = BTreeSet::new();
            let module = if let Some(&block) = self.block_by_path.get(&rule.target) {
                let Some(b) = self.blocks.get(block.0 as usize) else {
                    continue;
                };
                ports.extend(b.input_ports.values().copied());
                if matches!(b.behavior, BlockBehavior::Source(_)) {
                    ports.extend(b.primary_output());
                }
                b.module
            } else {
                for (path, port) in self.ext_in.keys().filter(|(path, _)| path == &rule.target) {
                    self.collect_boundary_ports(
                        &self.ext_in,
                        path,
                        port,
                        PortDirection::Input,
                        &mut ports,
                    );
                }
                for b in self
                    .blocks
                    .iter()
                    .filter(|b| path_in_module(&b.path, &rule.target))
                {
                    if matches!(b.behavior, BlockBehavior::Source(_)) {
                        ports.extend(b.primary_output());
                    }
                }
                let Some(module) = self.module_tree.id_of(&rule.target) else {
                    continue;
                };
                module
            };
            let targets: BTreeSet<_> = ports
                .iter()
                .filter_map(|&port| self.ports.owner(port))
                .collect();
            for port in ports {
                gate.by_port.entry(port).or_default().push((index, module));
            }
            rule.requires.visit(&mut |expr| match expr {
                DependencyExpr::StepCompleted { path } => {
                    let trigger = gate.steps.entry(path.clone()).or_default();
                    trigger.waiters.extend(&targets);
                    if let DependencyScope::PerCorrelationAttr { attr } = &rule.scope {
                        trigger.correlation_attrs.insert(attr.clone());
                    }
                }
                DependencyExpr::SignalReceived { channel } => {
                    let trigger = gate.signals.entry(channel.clone()).or_default();
                    trigger.waiters.extend(&targets);
                    trigger.track_keys |=
                        matches!(rule.scope, DependencyScope::PerCorrelationAttr { .. });
                }
                DependencyExpr::ConflictsWith { path } => {
                    let members = gate
                        .conflict_members
                        .entry(path.clone())
                        .or_insert_with(|| {
                            if let Some(&block) = self.block_by_path.get(path) {
                                vec![block]
                            } else {
                                self.module_tree
                                    .child_blocks(path)
                                    .iter()
                                    .filter_map(|block| self.block_by_path.get(block).copied())
                                    .collect()
                            }
                        });
                    for &member in members.iter() {
                        gate.conflict_waiters
                            .entry(member)
                            .or_default()
                            .extend(&targets);
                    }
                }
                _ => {}
            });
        }
        for (path, port) in self
            .ext_out
            .keys()
            .filter(|(path, _)| gate.steps.contains_key(path))
        {
            let mut outputs = BTreeSet::new();
            self.collect_boundary_ports(
                &self.ext_out,
                path,
                port,
                PortDirection::Output,
                &mut outputs,
            );
            for output in outputs {
                gate.module_exits
                    .entry(output)
                    .or_default()
                    .push(path.clone());
            }
        }
        let modules_with_outputs: BTreeSet<_> = self.ext_out.keys().map(|(path, _)| path).collect();
        for path in gate
            .steps
            .keys()
            .filter(|path| self.module_tree.contains(path) && !modules_with_outputs.contains(path))
        {
            for block in self.blocks.iter().filter(|b| {
                matches!(b.behavior, BlockBehavior::Sink(_)) && path_in_module(&b.path, path)
            }) {
                gate.terminal_modules
                    .entry(block.id)
                    .or_default()
                    .push(path.clone());
            }
        }
        gate
    }

    fn collect_boundary_ports(
        &self,
        mappings: &BTreeMap<(String, String), Vec<(String, String)>>,
        path: &str,
        port: &str,
        direction: PortDirection,
        ports: &mut BTreeSet<PortId>,
    ) {
        if let Some(children) = mappings.get(&(path.to_owned(), port.to_owned())) {
            for (child, port) in children {
                self.collect_boundary_ports(mappings, child, port, direction, ports);
            }
        } else if let Some(b) = self
            .block_by_path
            .get(path)
            .and_then(|id| self.blocks.get(id.0 as usize))
        {
            let named_ports = match direction {
                PortDirection::Input => &b.input_ports,
                PortDirection::Output => &b.output_ports,
            };
            ports.extend(named_ports.get(port).copied());
        }
    }

    fn dependencies_allow(&mut self, port: PortId, from: Option<BlockId>, attrs: &Payload) -> bool {
        let Some(gates) = self.dependencies.by_port.get(&port) else {
            return true;
        };
        let Some(block) = self.ports.owner(port) else {
            return false;
        };
        let source = from.and_then(|id| self.blocks.get(id.0 as usize));
        let applicable: Vec<_> = gates
            .iter()
            .filter_map(|&(id, module)| {
                let rule = &self.dependencies.rules[id];
                let internal_transfer = self.module_tree.contains(&rule.target)
                    && source.is_some_and(|b| path_in_module(&b.path, &rule.target));
                (!internal_transfer).then(|| (rule.scope.clone(), rule.requires.clone(), module))
            })
            .collect();
        applicable.iter().all(|(scope, expr, module)| {
            self.evaluate_dependency(expr, scope, block, *module, attrs)
        })
    }

    fn evaluate_dependency(
        &mut self,
        expr: &DependencyExpr,
        scope: &DependencyScope,
        block: BlockId,
        module: ModuleId,
        attrs: &Payload,
    ) -> bool {
        match expr {
            DependencyExpr::StepCompleted { path } => self
                .dependencies
                .steps
                .get(path)
                .is_some_and(|step| match scope {
                    DependencyScope::Global => step.completed,
                    DependencyScope::PerCorrelationAttr { attr } => {
                        attrs.get(attr).is_some_and(|value| {
                            step.completed_keys
                                .contains(&(attr.clone(), correlation_value(value)))
                        })
                    }
                }),
            DependencyExpr::SignalReceived { channel } => self
                .dependencies
                .signals
                .get(channel)
                .is_some_and(|signal| match scope {
                    DependencyScope::Global => signal.received,
                    DependencyScope::PerCorrelationAttr { attr } => {
                        attrs.get(attr).is_some_and(|value| {
                            signal.received_keys.contains(&correlation_value(value))
                        })
                    }
                }),
            DependencyExpr::ExprGuard { expr } => matches!(
                self.eval_for(block, module, expr, Some(attrs)),
                Value::Bool(true)
            ),
            DependencyExpr::AllOf { rules } => rules
                .iter()
                .all(|rule| self.evaluate_dependency(rule, scope, block, module, attrs)),
            DependencyExpr::AnyOf { rules } => rules
                .iter()
                .any(|rule| self.evaluate_dependency(rule, scope, block, module, attrs)),
            DependencyExpr::AtLeast { k, of } => {
                of.iter()
                    .filter(|rule| self.evaluate_dependency(rule, scope, block, module, attrs))
                    .take(*k as usize)
                    .count()
                    == *k as usize
            }
            DependencyExpr::Not { rule } => {
                !self.evaluate_dependency(rule, scope, block, module, attrs)
            }
            DependencyExpr::ConflictsWith { path } => self
                .dependencies
                .conflict_members
                .get(path)
                .is_some_and(|members| {
                    members.iter().all(|id| {
                        self.blocks
                            .get(id.0 as usize)
                            .is_some_and(|b| b.occupancy() == 0)
                    })
                }),
        }
    }

    fn record_step_completion(&mut self, block: BlockId, attrs: &Payload) {
        if let Some(b) = self.blocks.get(block.0 as usize) {
            if self.dependencies.steps.contains_key(&b.path) {
                self.record_path_completion(&b.path.clone(), attrs);
            }
        }
    }

    fn record_path_completion(&mut self, path: &str, attrs: &Payload) {
        if let Some(trigger) = self.dependencies.steps.get_mut(path) {
            let mut changed = !trigger.completed;
            trigger.completed = true;
            for attr in &trigger.correlation_attrs {
                if let Some(value) = attrs.get(attr) {
                    changed |= trigger
                        .completed_keys
                        .insert((attr.clone(), correlation_value(value)));
                }
            }
            if changed {
                let targets = trigger.waiters.clone();
                self.wake_dependency_targets(targets);
            }
        }
    }

    fn wake_dependency_targets(&mut self, targets: BTreeSet<BlockId>) {
        for target in targets {
            self.wake_queue.push_back(target);
            self.notify_upstream_of(target);
        }
    }

    fn rebuild_subscriptions(&mut self) {
        let mut subs = SubscriptionTable::new();
        for b in self.blocks.iter() {
            let mut guards: Vec<_> = b
                .guards
                .iter()
                .map(|(&port, expr)| (port, b.module, expr))
                .collect();
            for &port in b.input_ports.values().chain(b.output_ports.values()) {
                if let Some(rules) = self.dependencies.by_port.get(&port) {
                    for &(index, module) in rules {
                        self.dependencies.rules[index].requires.visit(&mut |node| {
                            if let DependencyExpr::ExprGuard { expr } = node {
                                guards.push((port, module, expr));
                            }
                        });
                    }
                }
            }
            for (pid, module, expr) in guards {
                let deps = extract_dependencies(expr);
                for dep in deps.iter() {
                    match dep {
                        Dependency::Var { scope, name } => {
                            if let Some(vid) = self.vars.resolve(module, *scope, name) {
                                subs.subscribe_var(vid, pid);
                            }
                        }
                        Dependency::Pool { name } => {
                            if let Some(&pool_id) = self
                                .pool_name_map
                                .get(&(module, name.clone()))
                                .or_else(|| self.pool_name_map.get(&(ModuleId(0), name.clone())))
                            {
                                subs.subscribe_pool(pool_id, pid);
                            }
                        }
                        Dependency::Port { block, port } => {
                            if let Some(&bid) = self.block_by_path.get(block) {
                                if let Some(target_b) = self.blocks.get(bid.0 as usize) {
                                    if let Some(&watched) = target_b
                                        .input_ports
                                        .get(port)
                                        .or_else(|| target_b.output_ports.get(port))
                                    {
                                        subs.subscribe_port(watched, pid);
                                    }
                                }
                            }
                        }
                        Dependency::BlockState { block } => {
                            if let Some(&bid) = self.block_by_path.get(block) {
                                subs.subscribe_block_state(bid, pid);
                            }
                        }
                        Dependency::BlockOccupancy { block } => {
                            if let Some(&bid) = self.block_by_path.get(block) {
                                subs.subscribe_block_occupancy(bid, pid);
                            }
                        }
                    }
                }
            }
            if let BlockBehavior::Seize(sz) = &b.behavior {
                for &inp in b.input_ports.values() {
                    subs.subscribe_pool(sz.pool, inp);
                }
            }
        }
        self.subs = subs;
    }

    fn dispatch_event(&mut self, event: SimEvent) {
        match event {
            SimEvent::SourceArrival { block } => self.handle_source_arrival(block),
            SimEvent::ProcessComplete { block, job_id } => {
                self.handle_process_complete(block, job_id)
            }
            SimEvent::ScheduledCommand { index } => {
                if let Some(cmd) = self.scheduled_commands.get(index).cloned() {
                    self.commands.push(cmd);
                }
            }
            SimEvent::ProcessorScheduleTransition { block } => {
                self.handle_processor_schedule_transition(block)
            }
            SimEvent::PoolScheduleTransition { pool } => {
                self.handle_pool_schedule_transition(pool)
            }
            SimEvent::FailureTrigger { block, failure_idx } => {
                self.trigger_failure(block, failure_idx)
            }
            SimEvent::RepairComplete { block, failure_idx } => {
                self.handle_repair_complete(block, failure_idx)
            }
            SimEvent::TaktPulse { block } => self.handle_takt_pulse(block),
            SimEvent::TaktTaskComplete {
                block,
                station_idx,
                job_id,
            } => self.handle_takt_task_complete(block, station_idx, job_id),
            SimEvent::TaktEolComplete { block, job_id } => {
                self.handle_takt_eol_complete(block, job_id)
            }
            SimEvent::ActionComplete { block } => self.finish_timed_action(block),
            SimEvent::SignalDelivered { id } => self.deliver_control_signal(id),
            SimEvent::AwaitTimeout { block, entity_id } => {
                self.finish_await(block, entity_id, None)
            }
            SimEvent::QueueTimeout { block, entity_id } => {
                self.handle_queue_timeout(block, entity_id)
            }
        }
    }

    fn handle_processor_schedule_transition(&mut self, block_id: BlockId) {
        let now = self.clock.now();
        let (skey, policy, has_in_flight) = {
            let Some(b) = self.blocks.get_mut(block_id.0 as usize) else {
                return;
            };
            let BlockBehavior::Processor(p) = &mut b.behavior else {
                return;
            };
            p.schedule_event = None;
            let Some(skey) = p.schedule_key.clone() else {
                return;
            };
            (skey, p.interrupt_policy, !p.in_flight.is_empty())
        };

        let Some(ctrl) = self.schedules.get(&skey) else {
            return;
        };
        let state = ctrl.state_at(now, &self.clock);
        let next_tick = ctrl.next_transition_after(now, &self.clock);
        let next_ev = next_tick
            .map(|t| self.fel.schedule(t, 2, SimEvent::ProcessorScheduleTransition { block: block_id }));

        if let Some(BlockBehavior::Processor(p)) =
            self.blocks.get_mut(block_id.0 as usize).map(|b| &mut b.behavior)
        {
            p.schedule_event = next_ev;
            if state.available {
                p.scheduled_available = true;
                p.deferred_off_shift = false;
            } else if has_in_flight && resolve_interrupt(policy) == InterruptAction::DeferUntilIdle {
                p.deferred_off_shift = true;
            } else {
                p.scheduled_available = false;
                p.deferred_off_shift = false;
            }
        }

        if state.available {
            self.resume_processor_if_available(block_id);
        } else if !has_in_flight || resolve_interrupt(policy) != InterruptAction::DeferUntilIdle {
            self.pause_busy_failures(block_id);
            self.apply_interrupt_to_jobs(block_id, policy);
        }

        self.refresh_block_state(block_id);
        self.wake_queue.push_back(block_id);
        if state.available {
            self.notify_upstream_of(block_id);
        }
    }

    fn handle_pool_schedule_transition(&mut self, pool_id: PoolId) {
        let now = self.clock.now();
        let Some((skey, _)) = self.pool_schedules.get(&pool_id).cloned() else {
            return;
        };
        let Some(ctrl) = self.schedules.get(&skey) else {
            return;
        };
        let state = ctrl.state_at(now, &self.clock);
        let next_ev = ctrl
            .next_transition_after(now, &self.clock)
            .map(|t| self.fel.schedule(t, 2, SimEvent::PoolScheduleTransition { pool: pool_id }));
        self.pool_schedules.insert(pool_id, (skey, next_ev));

        let base_cap = self.base_pool_capacity.get(&pool_id).copied().unwrap_or(0);
        let new_cap = if state.available {
            state.capacity_override.unwrap_or(base_cap)
        } else {
            0
        };
        let woken = if let Some(pool) = self.pools.get_mut(pool_id.0 as usize) {
            let pol = pool.transition_policy();
            let _ = pool.set_capacity(new_cap, pol, now);
            pool.grant_waiters_typed(now)
        } else {
            Vec::new()
        };
        self.dispatch_woken_pool_targets(pool_id, woken);
    }

    fn trigger_failure(&mut self, block_id: BlockId, failure_idx: usize) {
        let now = self.clock.now();
        self.pause_busy_failures(block_id);

        let (module, mttr_expr, maint_pool, maint_units, policy) = {
            let Some(b) = self.blocks.get_mut(block_id.0 as usize) else {
                return;
            };
            let BlockBehavior::Processor(p) = &mut b.behavior else {
                return;
            };
            let Some(f) = p.failures.get_mut(failure_idx) else {
                return;
            };
            if matches!(f.trigger(), FailureTrigger::BusyTime { .. }) {
                f.clear_busy_fired();
            }
            if matches!(f.trigger(), FailureTrigger::CalendarTime { .. }) {
                let _ = f.take_cal_event();
            }
            (
                b.module,
                f.spec().mttr.clone(),
                f.maintenance_pool(),
                f.spec().maintenance_units,
                p.interrupt_policy,
            )
        };

        let mut acquired_maint = false;
        let mut awaiting_maint = false;
        if let Some(mpid) = maint_pool {
            if let Some(pool) = self.pools.get_mut(mpid.0 as usize) {
                if pool.try_acquire(maint_units, now) {
                    acquired_maint = true;
                } else {
                    awaiting_maint = true;
                    pool.enqueue_maintenance_waiter(block_id, failure_idx, maint_units, 0, now);
                }
            }
        }

        if let Some(BlockBehavior::Processor(p)) =
            self.blocks.get_mut(block_id.0 as usize).map(|b| &mut b.behavior)
        {
            p.failures[failure_idx].enter_down(awaiting_maint, acquired_maint);
        }

        if !awaiting_maint {
            let mttr_val = self.eval_for(block_id, module, &mttr_expr, None);
            let mttr_ticks = as_duration_ticks(&mttr_val).unwrap_or(1).max(1);
            let seq = self.fel.schedule(
                Tick(now.0 + mttr_ticks),
                3,
                SimEvent::RepairComplete {
                    block: block_id,
                    failure_idx,
                },
            );
            if let Some(BlockBehavior::Processor(p)) =
                self.blocks.get_mut(block_id.0 as usize).map(|b| &mut b.behavior)
            {
                p.failures[failure_idx].start_repair(seq, acquired_maint);
            }
        }

        self.apply_interrupt_to_jobs(block_id, policy);
        self.refresh_block_state(block_id);
        self.wake_queue.push_back(block_id);
    }

    fn handle_repair_complete(&mut self, block_id: BlockId, failure_idx: usize) {
        let now = self.clock.now();
        let (module, maint_pool, maint_units, had_maint, trig) = {
            let Some(b) = self.blocks.get_mut(block_id.0 as usize) else {
                return;
            };
            let BlockBehavior::Processor(p) = &mut b.behavior else {
                return;
            };
            let Some(f) = p.failures.get_mut(failure_idx) else {
                return;
            };
            let had = f.recover();
            (
                b.module,
                f.maintenance_pool(),
                f.spec().maintenance_units,
                had,
                f.trigger().clone(),
            )
        };

        if had_maint {
            if let Some(mpid) = maint_pool {
                let woken = if let Some(pool) = self.pools.get_mut(mpid.0 as usize) {
                    pool.release_typed(maint_units, now)
                } else {
                    Vec::new()
                };
                self.dispatch_woken_pool_targets(mpid, woken);
            }
        }

        // Re-arm recovered trigger.
        match trig {
            FailureTrigger::CalendarTime { mtbf } => {
                let v = self.eval_for(block_id, module, &mtbf, None);
                let dt = as_duration_ticks(&v).unwrap_or(1).max(1);
                let seq = self.fel.schedule(
                    Tick(now.0 + dt),
                    3,
                    SimEvent::FailureTrigger {
                        block: block_id,
                        failure_idx,
                    },
                );
                if let Some(BlockBehavior::Processor(p)) =
                    self.blocks.get_mut(block_id.0 as usize).map(|b| &mut b.behavior)
                {
                    p.failures[failure_idx].set_cal_event(seq);
                }
            }
            FailureTrigger::CycleCount {
                cycles_between_failures,
            } => {
                let v = self.eval_for(block_id, module, &cycles_between_failures, None);
                let cycles = as_duration_ticks(&v).unwrap_or(1).max(1);
                if let Some(BlockBehavior::Processor(p)) =
                    self.blocks.get_mut(block_id.0 as usize).map(|b| &mut b.behavior)
                {
                    p.failures[failure_idx].set_cycles_remaining_if_none(cycles);
                }
            }
            FailureTrigger::BusyTime { .. } => {}
        }

        self.resume_processor_if_available(block_id);
        self.refresh_block_state(block_id);
        self.wake_queue.push_back(block_id);
        self.notify_upstream_of(block_id);
    }

    fn dispatch_woken_pool_targets(&mut self, pool_id: PoolId, targets: Vec<WaiterTarget>) {
        let now = self.clock.now();
        for target in targets {
            match target {
                WaiterTarget::Seize(wb) => {
                    if let Some(BlockBehavior::Seize(sz)) =
                        self.blocks.get_mut(wb.0 as usize).map(|b| &mut b.behavior)
                    {
                        sz.reserved_units = true;
                    }
                    self.notify_upstream_of(wb);
                }
                WaiterTarget::Maintenance { block, failure_idx } => {
                    let (module, mttr_expr) = match self.blocks.get(block.0 as usize) {
                        Some(b) => match &b.behavior {
                            BlockBehavior::Processor(p) => {
                                (b.module, p.failures[failure_idx].spec().mttr.clone())
                            }
                            _ => continue,
                        },
                        None => continue,
                    };
                    let v = self.eval_for(block, module, &mttr_expr, None);
                    let dt = as_duration_ticks(&v).unwrap_or(1).max(1);
                    let seq = self.fel.schedule(
                        Tick(now.0 + dt),
                        3,
                        SimEvent::RepairComplete { block, failure_idx },
                    );
                    if let Some(BlockBehavior::Processor(p)) =
                        self.blocks.get_mut(block.0 as usize).map(|b| &mut b.behavior)
                    {
                        p.failures[failure_idx].start_repair(seq, true);
                    }
                }
            }
        }
        self.emit_signal(&Signal::PoolChanged(pool_id));
    }

    fn apply_interrupt_to_jobs(&mut self, block_id: BlockId, policy: InterruptPolicy) {
        let action = resolve_interrupt(policy);
        if action == InterruptAction::DeferUntilIdle {
            return;
        }
        let now = self.clock.now();
        let (module, exc_hooks, aborted_entities) = {
            let Some(b) = self.blocks.get_mut(block_id.0 as usize) else {
                return;
            };
            let BlockBehavior::Processor(p) = &mut b.behavior else {
                return;
            };
            let mut exc_entities = Vec::new();
            match action {
                InterruptAction::PauseInPlace => {
                    for job in &mut p.in_flight {
                        if job.paused_remaining.is_none() {
                            self.fel.cancel(job.event_seq);
                            let rem = job.ends_at.0.saturating_sub(now.0);
                            job.paused_remaining = Some(rem);
                            job.entity.transition_phase(EntityPhase::Wait, now);
                        }
                    }
                }
                InterruptAction::AbortAndRequeue => {
                    let jobs = std::mem::take(&mut p.in_flight);
                    for mut job in jobs {
                        self.fel.cancel(job.event_seq);
                        b.stats.record_abort();
                        job.entity.transition_phase(EntityPhase::Wait, now);
                        p.retry_queue.push_back(job.entity);
                    }
                }
                InterruptAction::AbortToException => {
                    let jobs = std::mem::take(&mut p.in_flight);
                    for mut job in jobs {
                        self.fel.cancel(job.event_seq);
                        b.stats.record_abort();
                        b.stats.record_exception();
                        job.entity.transition_phase(EntityPhase::Blocked, now);
                        exc_entities.push(job.entity);
                    }
                }
                InterruptAction::DeferUntilIdle => {}
            }
            (b.module, b.hooks.on_exception.clone(), exc_entities)
        };

        for mut ent in aborted_entities {
            self.exception_events += 1;
            self.apply_effects(block_id, module, &exc_hooks, Some(&mut ent));
            if let Some(BlockBehavior::Processor(p)) =
                self.blocks.get_mut(block_id.0 as usize).map(|b| &mut b.behavior)
            {
                p.exception_pending.push_back(ent);
            }
            self.emit_signal(&Signal::ExceptionRaised {
                block: block_id,
                code: "INTERRUPT_ABORT".to_string(),
            });
            if let Some(viz) = self.viz_recorder.as_mut() {
                let block_path = self
                    .blocks
                    .get(block_id.0 as usize)
                    .map(|b| b.path.clone())
                    .unwrap_or_default();
                viz.record_event(
                    now.0,
                    VizEventDelta::ExceptionRaised {
                        tick: now.0,
                        block: block_path,
                        code: "INTERRUPT_ABORT".to_string(),
                        message: "Job aborted by interrupt policy".to_string(),
                    },
                );
            }
        }
    }

    fn resume_processor_if_available(&mut self, block_id: BlockId) {
        let now = self.clock.now();
        let (module, dur_expr, retry_items) = {
            let Some(b) = self.blocks.get_mut(block_id.0 as usize) else {
                return;
            };
            let BlockBehavior::Processor(p) = &mut b.behavior else {
                return;
            };
            if !b.enabled || p.is_down() || !p.scheduled_available {
                return;
            }
            for job in &mut p.in_flight {
                if let Some(rem) = job.paused_remaining.take() {
                    let ends_at = Tick(now.0 + rem);
                    let seq = self.fel.schedule(
                        ends_at,
                        5,
                        SimEvent::ProcessComplete {
                            block: block_id,
                            job_id: job.job_id,
                        },
                    );
                    job.event_seq = seq;
                    job.ends_at = ends_at;
                    job.entity.transition_phase(EntityPhase::ValueAdd, now);
                }
            }
            let room = p.capacity.saturating_sub((p.in_flight.len() + p.completed.len()) as u32) as usize;
            let mut take = Vec::new();
            for _ in 0..room {
                if let Some(ent) = p.retry_queue.pop_front() {
                    take.push(ent);
                } else {
                    break;
                }
            }
            (b.module, p.duration.clone(), take)
        };

        for mut ent in retry_items {
            let val = self.eval_for(block_id, module, &dur_expr, Some(ent.attrs()));
            let dt = as_duration_ticks(&val).unwrap_or(0);
            let ends_at = Tick(now.0 + dt);
            ent.transition_phase(EntityPhase::ValueAdd, now);
            if let Some(BlockBehavior::Processor(p)) =
                self.blocks.get_mut(block_id.0 as usize).map(|b| &mut b.behavior)
            {
                let job_id = p.next_job_id;
                p.next_job_id += 1;
                let seq = self.fel.schedule(
                    ends_at,
                    5,
                    SimEvent::ProcessComplete {
                        block: block_id,
                        job_id,
                    },
                );
                p.in_flight.push(InFlightJob {
                    job_id,
                    entity: ent,
                    event_seq: seq,
                    ends_at,
                    paused_remaining: None,
                });
            }
        }
        self.arm_busy_failures(block_id);
    }

    fn handle_source_arrival(&mut self, block_id: BlockId) {
        let now = self.clock.now();
        let (batch_size, entity_type, initial_attrs, interarrival, max_entities, emitted, module, enabled) = {
            let Some(b) = self.blocks.get_mut(block_id.0 as usize) else {
                return;
            };
            let BlockBehavior::Source(s) = &mut b.behavior else {
                return;
            };
            s.arrival_scheduled = false;
            (
                s.batch_size,
                s.entity_type.clone(),
                s.initial_attrs.clone(),
                s.interarrival.clone(),
                s.max_entities,
                s.emitted,
                b.module,
                b.enabled,
            )
        };
        if !enabled {
            return;
        }
        let mut produced = 0_u32;
        for _ in 0..batch_size {
            if max_entities.is_some_and(|m| emitted + produced as u64 >= m) {
                break;
            }
            let mut attrs = BTreeMap::new();
            for (k, expr) in &initial_attrs {
                let val = self.eval_for(block_id, module, expr, Some(&attrs));
                attrs.insert(k.clone(), val);
            }
            let eid = EntityId(self.next_entity_id);
            self.next_entity_id += 1;
            let mut entity = Entity::new(eid, &entity_type, attrs, now);
            let hooks = self
                .blocks
                .get(block_id.0 as usize)
                .map(|b| b.hooks.on_enter.clone())
                .unwrap_or_default();
            self.apply_effects(block_id, module, &hooks, Some(&mut entity));
            let created_info = (entity.id().0, entity.entity_type().to_string());
            let mut block_path = String::new();
            if let Some(b) = self.blocks.get_mut(block_id.0 as usize) {
                block_path = b.path.clone();
                if let BlockBehavior::Source(s) = &mut b.behavior {
                    s.pending.push_back(entity);
                    s.emitted += 1;
                    b.stats.record_entry();
                }
            }
            if let Some(viz) = self.viz_recorder.as_mut() {
                viz.record_event(
                    now.0,
                    VizEventDelta::EntityCreated {
                        tick: now.0,
                        entity_id: created_info.0,
                        entity_type: created_info.1,
                        block: block_path,
                    },
                );
            }
            produced += 1;
        }

        let total_emitted = emitted + produced as u64;
        if max_entities.is_none_or(|m| total_emitted < m) {
            let dt_val = self.eval_for(block_id, module, &interarrival, None);
            let dt = as_duration_ticks(&dt_val).unwrap_or(1).max(1);
            self.fel
                .schedule(Tick(now.0 + dt), 10, SimEvent::SourceArrival { block: block_id });
            if let Some(b) = self.blocks.get_mut(block_id.0 as usize) {
                if let BlockBehavior::Source(s) = &mut b.behavior {
                    s.arrival_scheduled = true;
                }
            }
        }

        self.refresh_block_state(block_id);
        self.wake_queue.push_back(block_id);
    }

    fn handle_process_complete(&mut self, block_id: BlockId, job_id: u64) {
        let now = self.clock.now();
        let (module, hooks, mut entity, still_busy, fired_cycles, finished_deferred) = {
            let Some(b) = self.blocks.get_mut(block_id.0 as usize) else {
                return;
            };
            let BlockBehavior::Processor(p) = &mut b.behavior else {
                return;
            };
            let Some(pos) = p.in_flight.iter().position(|j| j.job_id == job_id) else {
                return;
            };
            let job = p.in_flight.remove(pos);
            let mut fired = Vec::new();
            for (idx, f) in p.failures.iter_mut().enumerate() {
                if matches!(f.trigger(), FailureTrigger::CycleCount { .. }) && f.record_cycle() {
                    fired.push(idx);
                }
            }
            let deferred = p.deferred_off_shift && p.in_flight.is_empty();
            if deferred {
                p.deferred_off_shift = false;
                p.scheduled_available = false;
            }
            (
                b.module,
                b.hooks.on_complete.clone(),
                job.entity,
                p.has_active_running_job(),
                fired,
                deferred,
            )
        };
        entity.transition_phase(EntityPhase::Blocked, now);
        self.apply_effects(block_id, module, &hooks, Some(&mut entity));
        self.record_step_completion(block_id, entity.attrs());
        if let Some(BlockBehavior::Processor(p)) = self
            .blocks
            .get_mut(block_id.0 as usize)
            .map(|b| &mut b.behavior)
        {
            p.completed.push_back(entity);
        }
        if !still_busy || finished_deferred {
            self.pause_busy_failures(block_id);
        }
        for idx in fired_cycles {
            self.trigger_failure(block_id, idx);
        }
        self.refresh_block_state(block_id);
        self.wake_queue.push_back(block_id);
        self.notify_upstream_of(block_id);
    }

    fn drain_wake_queue(&mut self) {
        while let Some(block_id) = self.wake_queue.pop_front() {
            while self.try_push_from(block_id) {
                // Continue pushing while ready entities can transfer downstream.
            }
        }
    }

    fn try_push_from(&mut self, from_id: BlockId) -> bool {
        let now = self.clock.now();
        let (out_port, entity_peek, module, policy, out_guard, is_exception_push) = {
            let Some(b) = self.blocks.get(from_id.0 as usize) else {
                return false;
            };
            if !b.enabled {
                return false;
            }
            let (out_port, peek, is_exc) = match &b.behavior {
                BlockBehavior::Control(control) => match control.pending.front() {
                    Some((port, entity, exception)) => {
                        (Some(*port), Some(entity.attrs().clone()), *exception)
                    }
                    None => (None, None, false),
                },
                BlockBehavior::Source(s) => (
                    b.primary_output(),
                    s.pending.front().map(|e| e.attrs().clone()),
                    false,
                ),
                BlockBehavior::Queue(q) => {
                    if let (Some(exc_pid), Some(exc_ent)) =
                        (b.exception_output, q.exception_pending.front())
                    {
                        (Some(exc_pid), Some(exc_ent.attrs().clone()), true)
                    } else {
                        (
                            b.primary_output(),
                            peek_queue_front(q).map(|e| e.attrs().clone()),
                            false,
                        )
                    }
                }
                BlockBehavior::Processor(p) => {
                    if let (Some(exc_pid), Some(exc_ent)) =
                        (b.exception_output, p.exception_pending.front())
                    {
                        (Some(exc_pid), Some(exc_ent.attrs().clone()), true)
                    } else {
                        (
                            b.primary_output(),
                            p.completed.front().map(|e| e.attrs().clone()),
                            false,
                        )
                    }
                }
                BlockBehavior::Combiner(c) => (
                    b.primary_output(),
                    c.output_pending.front().map(|e| e.attrs().clone()),
                    false,
                ),
                BlockBehavior::Splitter(sp) => match sp.output_pending.front() {
                    Some((pid, e)) => (Some(*pid), Some(e.attrs().clone()), false),
                    None => (None, None, false),
                },
                BlockBehavior::Seize(sz) => (
                    b.primary_output(),
                    sz.pending.as_ref().map(|e| e.attrs().clone()),
                    false,
                ),
                BlockBehavior::Release(rl) => (
                    b.primary_output(),
                    rl.pending.as_ref().map(|e| e.attrs().clone()),
                    false,
                ),
                BlockBehavior::TaktLine(tl) => {
                    if let (Some(exc_pid), Some(exc_ent)) =
                        (b.exception_output, tl.exception_pending.front())
                    {
                        (Some(exc_pid), Some(exc_ent.attrs().clone()), true)
                    } else {
                        (
                            b.primary_output(),
                            tl.completed.front().map(|e| e.attrs().clone()),
                            false,
                        )
                    }
                }
                BlockBehavior::Sink(_) => return false,
            };
            let (Some(out_port), Some(attrs)) = (out_port, peek) else {
                return false;
            };
            (
                out_port,
                attrs,
                b.module,
                b.routing.get(&out_port).cloned().unwrap_or_default(),
                b.guards.get(&out_port).cloned(),
                is_exc,
            )
        };

        if !self.dependencies_allow(out_port, None, &entity_peek) {
            return false;
        }
        if let Some(g) = out_guard {
            if !as_bool(&self.eval_for(from_id, module, &g, Some(&entity_peek))).unwrap_or(false) {
                return false;
            }
        }

        if !is_exception_push {
            if self.blocks.get(from_id.0 as usize).is_some_and(|b| {
                !matches!(
                    b.behavior,
                    BlockBehavior::Processor(_) | BlockBehavior::Control(_)
                )
            }) {
                self.record_step_completion(from_id, &entity_peek);
            }
            if let Some(paths) = self.dependencies.module_exits.get(&out_port).cloned() {
                for path in paths {
                    self.record_path_completion(&path, &entity_peek);
                }
            }
        }

        let targets = self.ports.active_targets(out_port);
        if targets.is_empty() {
            return false;
        }

        let mut candidates = Vec::with_capacity(targets.len());
        for (edge_idx, (_, to_port)) in targets.iter().enumerate() {
            let ready = self.can_accept(to_port, from_id, &entity_peek);
            let occ = self
                .ports
                .owner(*to_port)
                .and_then(|bid| self.blocks.get(bid.0 as usize))
                .map(|b| b.occupancy())
                .unwrap_or(0);
            candidates.push(RouteCandidate {
                edge_idx,
                ready,
                occupancy: occ,
            });
        }

        let chosen_idx = {
            let block_occ = self.occupancy_snapshot();
            let block_st = self.state_snapshot();
            let port_rd = self.port_ready_snapshot();
            let pool_stats = self.pool_stats_snapshot(module);
            let ctx = EvalCtx {
                now,
                module,
                vars: &self.vars,
                entity_attrs: Some(&entity_peek),
                pool_stats: &pool_stats,
                port_ready: &port_rd,
                block_occupancy: &block_occ,
                block_states: &block_st,
            };
            let Some(b) = self.blocks.get_mut(from_id.0 as usize) else {
                return false;
            };
            let rstate = b.routing_state.entry(out_port).or_default();
            let rng = self.rng.stream_for(from_id);
            select_route_with_ctx(&policy, &candidates, rstate, Some(&entity_peek), Some(&ctx), rng)
        };

        let Some(edge_idx) = chosen_idx else {
            return false;
        };
        let to_port = targets[edge_idx].1;
        let Some(to_id) = self.ports.owner(to_port) else {
            return false;
        };

        let mut cancel_timeout_seq: Option<EventSeq> = None;
        let (mut entity, exit_hooks) = {
            let Some(b) = self.blocks.get_mut(from_id.0 as usize) else {
                return false;
            };
            let e = match &mut b.behavior {
                BlockBehavior::Control(control) => {
                    control.pending.pop_front().map(|(_, entity, _)| entity)
                }
                BlockBehavior::Source(s) => s.pending.pop_front(),
                BlockBehavior::Queue(q) => {
                    if is_exception_push {
                        q.exception_pending.pop_front()
                    } else {
                        let popped = pop_queue_front(q);
                        if let Some(ref ent) = popped {
                            cancel_timeout_seq = q.timeout_events.remove(&ent.id());
                        }
                        popped
                    }
                }
                BlockBehavior::Processor(p) => {
                    if is_exception_push {
                        p.exception_pending.pop_front()
                    } else {
                        p.completed.pop_front()
                    }
                }
                BlockBehavior::Combiner(c) => c.output_pending.pop_front(),
                BlockBehavior::Splitter(sp) => sp.output_pending.pop_front().map(|(_, e)| e),
                BlockBehavior::Seize(sz) => sz.pending.take(),
                BlockBehavior::Release(rl) => rl.pending.take(),
                BlockBehavior::TaktLine(tl) => {
                    if is_exception_push {
                        tl.exception_pending.pop_front()
                    } else {
                        tl.completed.pop_front()
                    }
                }
                BlockBehavior::Sink(_) => None,
            };
            let Some(e) = e else {
                return false;
            };
            if !is_exception_push {
                let sojourn = now.0.saturating_sub(e.entered_block_at().0);
                b.stats.record_exit(sojourn);
            }
            (e, b.hooks.on_exit.clone())
        };
        if let Some(seq) = cancel_timeout_seq {
            self.fel.cancel(seq);
        }
        self.apply_effects(from_id, module, &exit_hooks, Some(&mut entity));
        if let Some(viz) = self.viz_recorder.as_mut() {
            let from_block = self
                .blocks
                .get(from_id.0 as usize)
                .map(|b| b.path.clone())
                .unwrap_or_default();
            let to_block = self
                .blocks
                .get(to_id.0 as usize)
                .map(|b| b.path.clone())
                .unwrap_or_default();
            let from_port_name = self.ports.name(out_port).unwrap_or("out").to_string();
            let to_port_name = self.ports.name(to_port).unwrap_or("in").to_string();
            viz.record_event(
                now.0,
                VizEventDelta::EntityTransfer {
                    tick: now.0,
                    entity_id: entity.id().0,
                    entity_type: entity.entity_type().to_string(),
                    from_block,
                    from_port: from_port_name,
                    to_block,
                    to_port: to_port_name,
                },
            );
        }
        self.refresh_block_state(from_id);
        self.notify_upstream_of(from_id);

        // Reactively release TaktLine if it was waiting on a blocked downstream output.
        let release_blocked_takt = self
            .blocks
            .get(from_id.0 as usize)
            .is_some_and(|b| match &b.behavior {
                BlockBehavior::TaktLine(tl) => {
                    tl.blocked_hold_since.is_some()
                        && !tl.must_hold_for_blocked_output()
                        && !tl.must_hold_for_andon()
                }
                _ => false,
            });
        if release_blocked_takt {
            self.takt_execute_shift(from_id);
        }

        self.accept_entity(to_id, to_port, entity);
        self.wake_queue.push_back(to_id);
        true
    }

    fn can_accept(
        &mut self,
        to_port: &PortId,
        from: BlockId,
        attrs: &BTreeMap<String, Value>,
    ) -> bool {
        let Some(to_id) = self.ports.owner(*to_port) else {
            return false;
        };
        if !self.dependencies_allow(*to_port, Some(from), attrs) {
            return false;
        }
        let port_name = self.ports.name(*to_port).unwrap_or("").to_string();
        let now = self.clock.now();
        let (has_room, module, guard, register_waiter) = {
            let Some(b) = self.blocks.get(to_id.0 as usize) else {
                return false;
            };
            if !b.enabled {
                return false;
            }
            let mut wait_info = None;
            let room = match &b.behavior {
                BlockBehavior::Queue(q) => q.capacity.is_none_or(|c| (q.items.len() as u32) < c),
                BlockBehavior::Processor(p) => {
                    p.scheduled_available
                        && !p.deferred_off_shift
                        && !p.is_down()
                        && ((p.in_flight.len() + p.retry_queue.len() + p.completed.len()) as u32)
                            < p.capacity
                }
                BlockBehavior::Sink(_) => true,
                BlockBehavior::Combiner(c) => {
                    if !c.output_pending.is_empty() {
                        false
                    } else if let Some(&needed) = c.recipe.get(&port_name) {
                        c.buffers
                            .get(&port_name)
                            .is_some_and(|buf| (buf.len() as u32) < needed)
                    } else {
                        false
                    }
                }
                BlockBehavior::Splitter(sp) => sp.output_pending.is_empty(),
                BlockBehavior::Seize(sz) => {
                    if sz.pending.is_some() {
                        false
                    } else if sz.reserved_units {
                        true
                    } else if let Some(pool) = self.pools.get(sz.pool.0 as usize) {
                        if pool.available() >= sz.units && !pool.has_waiters() {
                            true
                        } else {
                            wait_info = Some((sz.pool, to_id, sz.units, sz.priority));
                            false
                        }
                    } else {
                        false
                    }
                }
                BlockBehavior::Release(rl) => rl.pending.is_none(),
                BlockBehavior::Control(control) => {
                    matches!(control.kind, BlockKind::Await { .. })
                        || (control.action.is_none() && control.pending.is_empty())
                }
                BlockBehavior::TaktLine(tl) => tl.can_accept_entry(),
                BlockBehavior::Source(_) => false,
            };
            (room, b.module, b.guards.get(to_port).cloned(), wait_info)
        };
        if let Some((pool_id, block_id, units, priority)) = register_waiter {
            if let Some(pool) = self.pools.get_mut(pool_id.0 as usize) {
                pool.enqueue_waiter(block_id, units, priority, now);
            }
        }
        if !has_room {
            return false;
        }
        if let Some(g) = guard {
            as_bool(&self.eval_for(to_id, module, &g, Some(attrs))).unwrap_or(false)
        } else {
            true
        }
    }

    fn accept_entity(&mut self, to_id: BlockId, to_port: PortId, mut entity: Entity) {
        let now = self.clock.now();
        let port_name = self.ports.name(to_port).unwrap_or("").to_string();
        entity.mark_block_entry(now);
        let (module, hooks) = {
            let Some(b) = self.blocks.get_mut(to_id.0 as usize) else {
                return;
            };
            b.stats.record_entry();
            (b.module, b.hooks.on_enter.clone())
        };
        self.apply_effects(to_id, module, &hooks, Some(&mut entity));

        let mut control_entry = None;
        let mut proc_start: Option<(Expr, Entity)> = None;
        let mut queue_timeout_start: Option<(Expr, EntityId, BTreeMap<String, Value>)> = None;
        let mut takt_entry: Option<Entity> = None;
        struct ExitedSinkEntity {
            entity_id: u64,
            block: String,
            sink_id: BlockId,
            sink_mod: ModuleId,
            attrs: BTreeMap<String, Value>,
        }
        let mut released_pool: Option<(PoolId, Vec<WaiterTarget>)> = None;
        let mut exited_entity: Option<ExitedSinkEntity> = None;
        let mut seized_pool: Option<PoolId> = None;

        if let Some(b) = self.blocks.get_mut(to_id.0 as usize) {
            let primary_out = b.primary_output();
            let out_ports = b.output_ports.clone();
            match &mut b.behavior {
                BlockBehavior::Control(control) => {
                    control_entry = Some((control.kind.clone(), entity))
                }
                BlockBehavior::Queue(q) => {
                    entity.transition_phase(EntityPhase::Wait, now);
                    if let Some(t_expr) = &q.timeout {
                        queue_timeout_start =
                            Some((t_expr.clone(), entity.id(), entity.attrs().clone()));
                    }
                    q.items.push_back(entity);
                }
                BlockBehavior::Processor(p) => {
                    proc_start = Some((p.duration.clone(), entity));
                }
                BlockBehavior::Sink(s) => {
                    s.count += 1;
                    exited_entity = Some(ExitedSinkEntity {
                        entity_id: entity.id().0,
                        block: b.path.clone(),
                        sink_id: b.id,
                        sink_mod: b.module,
                        attrs: entity.attrs().clone(),
                    });
                    s.exited.push(entity.snapshot_at_exit(now));
                    b.stats.record_exit(0);
                }
                BlockBehavior::Combiner(c) => {
                    entity.transition_phase(EntityPhase::Wait, now);
                    c.buffers.entry(port_name).or_default().push_back(entity);
                    let ready = c.recipe.iter().all(|(pname, &qty)| {
                        c.buffers
                            .get(pname)
                            .is_some_and(|buf| buf.len() >= qty as usize)
                    });
                    if ready {
                        let mut collected = Vec::new();
                        for (pname, &qty) in &c.recipe {
                            if let Some(buf) = c.buffers.get_mut(pname) {
                                for _ in 0..qty {
                                    if let Some(item) = buf.pop_front() {
                                        collected.push(item);
                                    }
                                }
                            }
                        }
                        let eid = EntityId(self.next_entity_id);
                        self.next_entity_id += 1;
                        let combined = match &c.mode {
                            CombinerMode::Container => {
                                let mut ent = Entity::new(eid, "Container", BTreeMap::new(), now);
                                ent.set_contents(collected);
                                ent
                            }
                            CombinerMode::Transform {
                                output_entity_type,
                                merge_attrs,
                            } => {
                                let mut attrs = BTreeMap::new();
                                if *merge_attrs {
                                    for item in &collected {
                                        for (k, v) in item.attrs() {
                                            attrs.insert(k.clone(), v.clone());
                                        }
                                    }
                                }
                                Entity::new(eid, output_entity_type, attrs, now)
                            }
                        };
                        c.output_pending.push_back(combined);
                    }
                }
                BlockBehavior::Splitter(sp) => match &sp.mode {
                    SplitterMode::Unpack => {
                        let children = entity.take_contents();
                        if let Some(out_pid) = primary_out {
                            for child in children {
                                sp.output_pending.push_back((out_pid, child));
                            }
                        }
                    }
                    SplitterMode::Disassemble {
                        outputs,
                        preserve_attrs,
                    } => {
                        let parent_attrs = if *preserve_attrs {
                            entity.attrs().clone()
                        } else {
                            BTreeMap::new()
                        };
                        for spec in outputs {
                            if let Some(&out_pid) = out_ports.get(&spec.port) {
                                for _ in 0..spec.count {
                                    let eid = EntityId(self.next_entity_id);
                                    self.next_entity_id += 1;
                                    let item = Entity::new(
                                        eid,
                                        &spec.entity_type,
                                        parent_attrs.clone(),
                                        now,
                                    );
                                    sp.output_pending.push_back((out_pid, item));
                                }
                            }
                        }
                    }
                },
                BlockBehavior::Seize(sz) => {
                    let acquired = if sz.reserved_units {
                        sz.reserved_units = false;
                        true
                    } else if let Some(pool) = self.pools.get_mut(sz.pool.0 as usize) {
                        let ok = pool.try_acquire(sz.units, now);
                        if ok {
                            seized_pool = Some(sz.pool);
                        }
                        ok
                    } else {
                        false
                    };
                    if acquired {
                        entity.record_seize(sz.pool, sz.units);
                    }
                    sz.pending = Some(entity);
                }
                BlockBehavior::Release(rl) => {
                    entity.record_release(rl.pool, rl.units);
                    if let Some(pool) = self.pools.get_mut(rl.pool.0 as usize) {
                        let woken = pool.release_typed(rl.units, now);
                        released_pool = Some((rl.pool, woken));
                    }
                    rl.pending = Some(entity);
                }
                BlockBehavior::TaktLine(_) => {
                    takt_entry = Some(entity);
                }
                BlockBehavior::Source(_) => {}
            }
        }
        if let Some(ExitedSinkEntity {
            entity_id,
            block,
            sink_id,
            sink_mod,
            attrs,
        }) = exited_entity
        {
            self.record_step_completion(sink_id, &attrs);
            if let Some(paths) = self.dependencies.terminal_modules.get(&sink_id).cloned() {
                for path in paths {
                    self.record_path_completion(&path, &attrs);
                }
            }
            if let Some(viz) = self.viz_recorder.as_mut() {
                viz.record_event(
                    now.0,
                    VizEventDelta::EntityExited {
                        tick: now.0,
                        entity_id,
                        block: block.clone(),
                    },
                );
            }
            if let Some(trackers) = self.sink_invariants.get(&block).cloned() {
                let mut results = Vec::with_capacity(trackers.len());
                for tracker in &trackers {
                    let val = self.eval_for(sink_id, sink_mod, &tracker.predicate, Some(&attrs));
                    results.push(matches!(val, Value::Bool(true)));
                }
                if let Some(live) = self.sink_invariants.get_mut(&block) {
                    for (tracker, passed) in live.iter_mut().zip(results) {
                        tracker.total += 1;
                        if passed {
                            tracker.matched += 1;
                        }
                    }
                }
            }
        }
        if let Some(pid) = seized_pool {
            self.record_pool_delta(pid);
        }
        if let Some((pid, _)) = &released_pool {
            self.record_pool_delta(*pid);
        }

        if let Some((t_expr, ent_id, ent_attrs)) = queue_timeout_start {
            let val = self.eval_for(to_id, module, &t_expr, Some(&ent_attrs));
            let dt = as_duration_ticks(&val).unwrap_or(0);
            let seq = self.fel.schedule(
                Tick(now.0 + dt),
                3,
                SimEvent::QueueTimeout {
                    block: to_id,
                    entity_id: ent_id,
                },
            );
            if let Some(BlockBehavior::Queue(q)) =
                self.blocks.get_mut(to_id.0 as usize).map(|b| &mut b.behavior)
            {
                q.timeout_events.insert(ent_id, seq);
            }
        }

        if let Some((dur_expr, mut ent)) = proc_start {
            let val = self.eval_for(to_id, module, &dur_expr, Some(ent.attrs()));
            let dt = as_duration_ticks(&val).unwrap_or(0);
            let ends_at = Tick(now.0 + dt);
            ent.transition_phase(EntityPhase::ValueAdd, now);
            if let Some(BlockBehavior::Processor(p)) =
                self.blocks.get_mut(to_id.0 as usize).map(|b| &mut b.behavior)
            {
                let job_id = p.next_job_id;
                p.next_job_id += 1;
                let seq = self.fel.schedule(
                    ends_at,
                    5,
                    SimEvent::ProcessComplete {
                        block: to_id,
                        job_id,
                    },
                );
                p.in_flight.push(InFlightJob {
                    job_id,
                    entity: ent,
                    event_seq: seq,
                    ends_at,
                    paused_remaining: None,
                });
            }
            self.arm_busy_failures(to_id);
        }

        if let Some((kind, entity)) = control_entry {
            self.accept_control(to_id, module, kind, entity);
        }

        if let Some(ent) = takt_entry {
            self.takt_accept_entry(to_id, module, ent);
        }

        if let Some((pool_id, woken_targets)) = released_pool {
            self.dispatch_woken_pool_targets(pool_id, woken_targets);
        }

        self.refresh_block_state(to_id);
    }

    fn accept_control(
        &mut self,
        block: BlockId,
        module: ModuleId,
        kind: BlockKind,
        mut entity: Entity,
    ) {
        let now = self.clock.now();
        match kind {
            BlockKind::Action { duration, effects } => {
                if let Some(duration) = duration {
                    let ticks = self.control_ticks(block, module, &duration, &entity);
                    entity.transition_phase(EntityPhase::ValueAdd, now);
                    if let Some(BlockBehavior::Control(control)) = self
                        .blocks
                        .get_mut(block.0 as usize)
                        .map(|b| &mut b.behavior)
                    {
                        control.action = Some(entity);
                    }
                    self.fel.schedule(
                        Tick(now.0.saturating_add(ticks)),
                        5,
                        SimEvent::ActionComplete { block },
                    );
                } else {
                    self.complete_action(block, module, &effects, entity);
                }
            }
            BlockKind::Decision {
                branches,
                default_port,
            } => {
                let port = branches
                    .iter()
                    .find(|branch| {
                        matches!(
                            self.eval_for(block, module, &branch.condition, Some(entity.attrs())),
                            Value::Bool(true)
                        )
                    })
                    .map_or(default_port.as_str(), |branch| branch.port.as_str());
                self.queue_control_output(block, port, entity);
            }
            BlockKind::Signal {
                channel,
                correlation_key,
                payload,
                delivery_latency,
            } => {
                let key = self.correlation_key(block, module, correlation_key.as_ref(), &entity);
                let payload = payload
                    .into_iter()
                    .map(|(name, expr)| {
                        (
                            name,
                            self.eval_for(block, module, &expr, Some(entity.attrs())),
                        )
                    })
                    .collect();
                let ticks = delivery_latency.as_ref().map_or(0, |latency| {
                    self.control_ticks(block, module, latency, &entity)
                });
                let id = self.signal_broker.enqueue((channel, key), payload);
                self.fel.schedule(
                    Tick(now.0.saturating_add(ticks)),
                    5,
                    SimEvent::SignalDelivered { id },
                );
                self.queue_control_output(block, "out", entity);
            }
            BlockKind::Await {
                channel,
                correlation_key,
                timeout,
                ..
            } => {
                let key = self.correlation_key(block, module, correlation_key.as_ref(), &entity);
                let address = (channel, key);
                let id = entity.id();
                entity.transition_phase(EntityPhase::Wait, now);
                let buffered = self.signal_broker.wait(address.clone(), (block, id));
                let deadline = if buffered.is_none() {
                    timeout.as_ref().map(|expr| {
                        let ticks = self.control_ticks(block, module, expr, &entity);
                        self.fel.schedule(
                            Tick(now.0.saturating_add(ticks)),
                            12,
                            SimEvent::AwaitTimeout {
                                block,
                                entity_id: id,
                            },
                        )
                    })
                } else {
                    None
                };
                if let Some(BlockBehavior::Control(control)) = self
                    .blocks
                    .get_mut(block.0 as usize)
                    .map(|b| &mut b.behavior)
                {
                    control.waiting.insert(
                        id,
                        AwaitingEntity {
                            entity,
                            address,
                            timeout: deadline,
                        },
                    );
                }
                if let Some(payload) = buffered {
                    self.finish_await(block, id, Some(payload));
                }
            }
            _ => unreachable!("only control kinds have control state"),
        }
    }

    fn control_ticks(
        &mut self,
        block: BlockId,
        module: ModuleId,
        expr: &Expr,
        entity: &Entity,
    ) -> u64 {
        as_duration_ticks(&self.eval_for(block, module, expr, Some(entity.attrs()))).unwrap_or(0)
    }

    fn correlation_key(
        &mut self,
        block: BlockId,
        module: ModuleId,
        expr: Option<&Expr>,
        entity: &Entity,
    ) -> Option<String> {
        expr.map(|expr| {
            let value = self.eval_for(block, module, expr, Some(entity.attrs()));
            correlation_value(&value)
        })
    }

    fn queue_control_output(&mut self, block: BlockId, port: &str, entity: Entity) {
        let Some(b) = self.blocks.get_mut(block.0 as usize) else {
            return;
        };
        if let (BlockBehavior::Control(control), Some(output)) =
            (&mut b.behavior, b.output_ports.get(port))
        {
            let exception = Some(*output) == b.exception_output
                || (port == "exception" && matches!(control.kind, BlockKind::Await { .. }));
            let completed = (!exception && self.dependencies.steps.contains_key(&b.path))
                .then(|| entity.attrs().clone());
            control.pending.push_back((*output, entity, exception));
            if let Some(attrs) = completed {
                self.record_step_completion(block, &attrs);
            }
            self.wake_queue.push_back(block);
        }
        self.refresh_block_state(block);
    }

    fn finish_timed_action(&mut self, block: BlockId) {
        let Some(b) = self.blocks.get_mut(block.0 as usize) else {
            return;
        };
        if let BlockBehavior::Control(ControlState {
            kind: BlockKind::Action { effects, .. },
            action: Some(_),
            ..
        }) = &b.behavior
        {
            let effects = effects.clone();
            let module = b.module;
            if let BlockBehavior::Control(control) = &mut b.behavior {
                if let Some(entity) = control.action.take() {
                    self.complete_action(block, module, &effects, entity);
                }
            }
        }
    }

    fn complete_action(
        &mut self,
        block: BlockId,
        module: ModuleId,
        effects: &[Effect],
        mut entity: Entity,
    ) {
        self.apply_effects(block, module, effects, Some(&mut entity));
        let Some(b) = self.blocks.get(block.0 as usize) else {
            return;
        };
        let hooks = b.hooks.on_complete.clone();
        self.apply_effects(block, module, &hooks, Some(&mut entity));
        entity.transition_phase(EntityPhase::Blocked, self.clock.now());
        self.queue_control_output(block, "out", entity);
    }

    fn deliver_control_signal(&mut self, id: u64) {
        if let Some((address, payload)) = self.signal_broker.take_delivery(id) {
            if let Some(trigger) = self.dependencies.signals.get_mut(&address.0) {
                let mut changed = !trigger.received;
                trigger.received = true;
                if trigger.track_keys {
                    if let Some(key) = &address.1 {
                        changed |= trigger.received_keys.insert(key.clone());
                    }
                }
                if changed {
                    let targets = trigger.waiters.clone();
                    self.wake_dependency_targets(targets);
                }
            }
            if let Some(((block, entity), payload)) = self.signal_broker.deliver(address, payload) {
                self.finish_await(block, entity, Some(payload));
            }
        }
    }

    fn finish_await(&mut self, block: BlockId, id: EntityId, payload: Option<Payload>) {
        let Some(b) = self.blocks.get_mut(block.0 as usize) else {
            return;
        };
        let BlockBehavior::Control(control) = &mut b.behavior else {
            return;
        };
        let Some(AwaitingEntity {
            mut entity,
            address,
            timeout,
        }) = control.waiting.remove(&id)
        else {
            return;
        };
        if let Some(payload) = payload {
            if let Some(timeout) = timeout {
                self.fel.cancel(timeout);
            }
            if matches!(
                control.kind,
                BlockKind::Await {
                    merge_payload: true,
                    ..
                }
            ) {
                for (name, value) in payload {
                    entity.set_attr(name, value);
                }
            }
            self.queue_control_output(block, "out", entity);
        } else {
            self.signal_broker.remove_waiter(&address, (block, id));
            self.exception_events += 1;
            b.stats.record_exception();
            let hooks = b.hooks.on_exception.clone();
            let module = b.module;
            self.apply_effects(block, module, &hooks, Some(&mut entity));
            self.queue_control_output(block, "exception", entity);
        }
    }

    fn handle_queue_timeout(&mut self, block_id: BlockId, entity_id: EntityId) {
        let evicted = {
            let Some(b) = self.blocks.get_mut(block_id.0 as usize) else {
                return;
            };
            let BlockBehavior::Queue(q) = &mut b.behavior else {
                return;
            };
            q.timeout_events.remove(&entity_id);
            if let Some(pos) = q.items.iter().position(|e| e.id() == entity_id) {
                if let Some(ent) = q.items.remove(pos) {
                    b.stats.record_exception();
                    q.exception_pending.push_back(ent);
                    Some((b.path.clone(), b.module, b.hooks.on_exception.clone()))
                } else {
                    None
                }
            } else {
                None
            }
        };

        if let Some((path, module, exc_hooks)) = evicted {
            self.exception_events += 1;
            self.apply_effects(block_id, module, &exc_hooks, None);
            self.record_trace(
                TraceEventKind::Exception,
                &path,
                format!("queue timeout evicted entity {}", entity_id.0),
            );
            self.refresh_block_state(block_id);
            self.wake_queue.push_back(block_id);
            self.notify_upstream_of(block_id);
        }
    }

    pub(crate) fn takt_line_kpis(&self, at: Tick) -> BTreeMap<String, TaktLineKpi> {
        let mut out = BTreeMap::new();
        for b in self.blocks.iter() {
            if let BlockBehavior::TaktLine(tl) = &b.behavior {
                out.insert(b.path.clone(), tl.kpi_snapshot(&b.path, at));
            }
        }
        out
    }

    fn takt_accept_entry(&mut self, block_id: BlockId, module: ModuleId, mut entity: Entity) {
        let now = self.clock.now();
        entity.transition_phase(EntityPhase::ValueAdd, now);

        let (spec, station_index) = {
            let Some(b) = self.blocks.get(block_id.0 as usize) else {
                return;
            };
            let BlockBehavior::TaktLine(tl) = &b.behavior else {
                return;
            };
            (tl.spec.clone(), tl.station_index.clone())
        };

        let mut tasks = BTreeMap::new();
        if let Some(tg) = &spec.task_graph {
            for t in &tg.tasks {
                let assigned_idx = station_index.get(&t.assigned_station).copied().unwrap_or(0);
                let mut elig: BTreeSet<usize> = t
                    .eligible_stations
                    .iter()
                    .filter_map(|sid| station_index.get(sid).copied())
                    .collect();
                elig.insert(assigned_idx);
                let val = self.eval_for(block_id, module, &t.duration, Some(entity.attrs()));
                let dur = as_duration_ticks(&val).unwrap_or(0);
                tasks.insert(
                    t.id.clone(),
                    TaskProgress {
                        task_id: t.id.clone(),
                        assigned_station_idx: assigned_idx,
                        eligible_station_idxs: elig,
                        can_do_at_eol: t.can_do_at_eol,
                        status: TaskStatus::Pending,
                        remaining_ticks: dur,
                        teardown_penalty_ticks: 0,
                    },
                );
            }
        } else {
            for (idx, stn) in spec.stations.iter().enumerate() {
                let dur = match &stn.duration {
                    Some(expr) => {
                        let val = self.eval_for(block_id, module, expr, Some(entity.attrs()));
                        as_duration_ticks(&val).unwrap_or(0)
                    }
                    None => 0,
                };
                let tid = format!("__stn_{}", stn.id);
                let mut elig = BTreeSet::new();
                elig.insert(idx);
                tasks.insert(
                    tid.clone(),
                    TaskProgress {
                        task_id: tid,
                        assigned_station_idx: idx,
                        eligible_station_idxs: elig,
                        can_do_at_eol: true,
                        status: TaskStatus::Pending,
                        remaining_ticks: dur,
                        teardown_penalty_ticks: 0,
                    },
                );
            }
        }

        let takt_ent = TaktEntity {
            entity,
            tasks,
            had_traveled_work: false,
        };

        let schedule_first_pulse = {
            let Some(b) = self.blocks.get_mut(block_id.0 as usize) else {
                return;
            };
            let BlockBehavior::TaktLine(tl) = &mut b.behavior else {
                return;
            };
            if let Some(slot0) = tl.slots.first_mut() {
                slot0.occupant = Some(takt_ent);
            }
            if tl.pulse_event.is_none()
                && tl.andon_hold_since.is_none()
                && tl.blocked_hold_since.is_none()
            {
                Some(tl.spec.takt_time)
            } else {
                None
            }
        };

        if let Some(tt) = schedule_first_pulse {
            let seq = self
                .fel
                .schedule(Tick(now.0 + tt), 6, SimEvent::TaktPulse { block: block_id });
            if let Some(BlockBehavior::TaktLine(tl)) = self
                .blocks
                .get_mut(block_id.0 as usize)
                .map(|b| &mut b.behavior)
            {
                tl.pulse_event = Some(seq);
            }
        }

        self.takt_start_next_task(block_id, 0);
    }

    fn takt_start_next_task(&mut self, block_id: BlockId, station_idx: usize) {
        let now = self.clock.now();
        loop {
            enum NextAction {
                None,
                RouteException,
                ImmediateComplete(String),
                Schedule {
                    task_id: String,
                    remaining: u64,
                },
            }

            let action = {
                let Some(b) = self.blocks.get_mut(block_id.0 as usize) else {
                    return;
                };
                let BlockBehavior::TaktLine(tl) = &mut b.behavior else {
                    return;
                };
                if tl
                    .slots
                    .get(station_idx)
                    .is_none_or(|s| s.occupant.is_none() || s.active_task_id.is_some())
                {
                    NextAction::None
                } else {
                    match tl.pick_next_runnable_task(station_idx) {
                        Err(_) => NextAction::RouteException,
                        Ok(None) => NextAction::None,
                        Ok(Some(tid)) => {
                            let rem = tl
                                .slots
                                .get(station_idx)
                                .and_then(|s| s.occupant.as_ref())
                                .and_then(|o| o.tasks.get(&tid))
                                .map(|t| t.remaining_ticks)
                                .unwrap_or(0);
                            if rem == 0 {
                                NextAction::ImmediateComplete(tid)
                            } else {
                                NextAction::Schedule {
                                    task_id: tid,
                                    remaining: rem,
                                }
                            }
                        }
                    }
                }
            };

            match action {
                NextAction::None => return,
                NextAction::RouteException => {
                    if let Some(BlockBehavior::TaktLine(tl)) = self
                        .blocks
                        .get_mut(block_id.0 as usize)
                        .map(|b| &mut b.behavior)
                    {
                        tl.constraint_violations += 1;
                        if let Some(occ) =
                            tl.slots.get_mut(station_idx).and_then(|s| s.occupant.take())
                        {
                            tl.exception_pending.push_back(occ.entity);
                        }
                    }
                    self.wake_queue.push_back(block_id);
                    return;
                }
                NextAction::ImmediateComplete(tid) => {
                    let routed = self.takt_finish_task_and_check_locks(block_id, station_idx, &tid);
                    if routed {
                        return;
                    }
                }
                NextAction::Schedule { task_id, remaining } => {
                    let ends_at = Tick(now.0 + remaining);
                    let job_id = {
                        let Some(BlockBehavior::TaktLine(tl)) = self
                            .blocks
                            .get_mut(block_id.0 as usize)
                            .map(|b| &mut b.behavior)
                        else {
                            return;
                        };
                        let jid = tl.next_job_id;
                        tl.next_job_id += 1;
                        jid
                    };
                    let seq = self.fel.schedule(
                        ends_at,
                        4,
                        SimEvent::TaktTaskComplete {
                            block: block_id,
                            station_idx,
                            job_id,
                        },
                    );
                    if let Some(BlockBehavior::TaktLine(tl)) = self
                        .blocks
                        .get_mut(block_id.0 as usize)
                        .map(|b| &mut b.behavior)
                    {
                        if let Some(slot) = tl.slots.get_mut(station_idx) {
                            if let Some(occ) = &mut slot.occupant {
                                if let Some(tp) = occ.tasks.get_mut(&task_id) {
                                    tp.status = TaskStatus::InProgress;
                                }
                            }
                            slot.active_task_id = Some(task_id);
                            slot.active_task_ends_at = Some(ends_at);
                            slot.active_event = Some(seq);
                            slot.active_job_id = job_id;
                        }
                    }
                    return;
                }
            }
        }
    }

    fn takt_finish_task_and_check_locks(
        &mut self,
        block_id: BlockId,
        station_idx: usize,
        task_id: &str,
    ) -> bool {
        let (module, attrs, triggered_locks) = {
            let Some(b) = self.blocks.get_mut(block_id.0 as usize) else {
                return false;
            };
            let module = b.module;
            let BlockBehavior::TaktLine(tl) = &mut b.behavior else {
                return false;
            };
            let Some(slot) = tl.slots.get_mut(station_idx) else {
                return false;
            };
            slot.active_task_id = None;
            slot.active_task_ends_at = None;
            slot.active_event = None;
            let Some(occ) = &mut slot.occupant else {
                return false;
            };
            if let Some(tp) = occ.tasks.get_mut(task_id) {
                tp.status = TaskStatus::Completed;
                tp.remaining_ticks = 0;
            }
            let attrs = occ.entity.attrs().clone();
            let mut locks = Vec::new();
            if let Some(tg) = &tl.spec.task_graph {
                for lock in &tg.access_locks {
                    if lock.closing_task == task_id {
                        let target_open = occ
                            .tasks
                            .get(&lock.target_task)
                            .is_some_and(|t| t.status != TaskStatus::Completed);
                        if target_open {
                            locks.push((lock.target_task.clone(), lock.on_violation.clone()));
                        }
                    }
                }
            }
            (module, attrs, locks)
        };

        let mut routed_to_exc = false;
        for (target_task, policy) in triggered_locks {
            match policy {
                ViolationPolicy::ForceStopAndFix => {}
                ViolationPolicy::TeardownPenalty { penalty } => {
                    let val = self.eval_for(block_id, module, &penalty, Some(&attrs));
                    let pen_ticks = as_duration_ticks(&val).unwrap_or(0);
                    if let Some(BlockBehavior::TaktLine(tl)) = self
                        .blocks
                        .get_mut(block_id.0 as usize)
                        .map(|b| &mut b.behavior)
                    {
                        tl.constraint_violations += 1;
                        if let Some(tp) = tl
                            .slots
                            .get_mut(station_idx)
                            .and_then(|s| s.occupant.as_mut())
                            .and_then(|o| o.tasks.get_mut(&target_task))
                        {
                            tp.teardown_penalty_ticks =
                                tp.teardown_penalty_ticks.saturating_add(pen_ticks);
                        }
                    }
                }
                ViolationPolicy::RouteToException => {
                    if let Some(BlockBehavior::TaktLine(tl)) = self
                        .blocks
                        .get_mut(block_id.0 as usize)
                        .map(|b| &mut b.behavior)
                    {
                        tl.constraint_violations += 1;
                        if let Some(occ) = tl
                            .slots
                            .get_mut(station_idx)
                            .and_then(|s| s.occupant.take())
                        {
                            tl.exception_pending.push_back(occ.entity);
                        }
                    }
                    routed_to_exc = true;
                    break;
                }
            }
        }

        if routed_to_exc {
            self.wake_queue.push_back(block_id);
        }
        routed_to_exc
    }

    fn handle_takt_task_complete(&mut self, block_id: BlockId, station_idx: usize, job_id: u64) {
        let task_id = {
            let Some(BlockBehavior::TaktLine(tl)) = self
                .blocks
                .get(block_id.0 as usize)
                .map(|b| &b.behavior)
            else {
                return;
            };
            let Some(slot) = tl.slots.get(station_idx) else {
                return;
            };
            if slot.active_job_id != job_id {
                return;
            }
            slot.active_task_id.clone()
        };

        let Some(tid) = task_id else {
            return;
        };

        let routed = self.takt_finish_task_and_check_locks(block_id, station_idx, &tid);
        if !routed {
            self.takt_start_next_task(block_id, station_idx);
        }

        let release_andon = self
            .blocks
            .get(block_id.0 as usize)
            .is_some_and(|b| match &b.behavior {
                BlockBehavior::TaktLine(tl) => {
                    tl.andon_hold_since.is_some()
                        && !tl.must_hold_for_andon()
                        && !tl.must_hold_for_blocked_output()
                }
                _ => false,
            });
        if release_andon {
            self.takt_execute_shift(block_id);
        } else {
            self.refresh_block_state(block_id);
        }
    }

    fn handle_takt_pulse(&mut self, block_id: BlockId) {
        let now = self.clock.now();
        let action = {
            let Some(BlockBehavior::TaktLine(tl)) = self
                .blocks
                .get_mut(block_id.0 as usize)
                .map(|b| &mut b.behavior)
            else {
                return;
            };
            tl.pulse_event = None;
            if tl.must_hold_for_andon() {
                if tl.andon_hold_since.is_none() {
                    tl.andon_hold_since = Some(now);
                    tl.andon_stop_count += 1;
                }
                1
            } else if tl.must_hold_for_blocked_output() {
                if tl.blocked_hold_since.is_none() {
                    tl.blocked_hold_since = Some(now);
                }
                2
            } else {
                0
            }
        };

        if action == 0 {
            self.takt_execute_shift(block_id);
        } else {
            self.refresh_block_state(block_id);
        }
    }

    fn takt_execute_shift(&mut self, block_id: BlockId) {
        let now = self.clock.now();
        let mut cancel_events = Vec::new();
        let (station_count, has_occupants, takt_time) = {
            let Some(BlockBehavior::TaktLine(tl)) = self
                .blocks
                .get_mut(block_id.0 as usize)
                .map(|b| &mut b.behavior)
            else {
                return;
            };

            if let Some(t0) = tl.andon_hold_since.take() {
                tl.andon_stop_ticks = tl.andon_stop_ticks.saturating_add(now.0.saturating_sub(t0.0));
            }
            if let Some(t0) = tl.blocked_hold_since.take() {
                tl.blocked_takt_ticks =
                    tl.blocked_takt_ticks.saturating_add(now.0.saturating_sub(t0.0));
            }
            tl.takt_cycles += 1;

            for (idx, slot) in tl.slots.iter_mut().enumerate() {
                if let Some(seq) = slot.active_event.take() {
                    cancel_events.push(seq);
                }
                let active_tid = slot.active_task_id.take();
                let active_end = slot.active_task_ends_at.take();
                if let Some(occ) = &mut slot.occupant {
                    if let (Some(tid), Some(ends_at)) = (active_tid, active_end) {
                        let rem = ends_at.0.saturating_sub(now.0);
                        if let Some(tp) = occ.tasks.get_mut(&tid) {
                            tp.remaining_ticks = rem;
                            tp.status = if rem == 0 {
                                TaskStatus::Completed
                            } else {
                                TaskStatus::Pending
                            };
                        }
                    }
                    let pushed_ticks: u64 = occ
                        .tasks
                        .values()
                        .filter(|t| {
                            t.assigned_station_idx == idx && t.status != TaskStatus::Completed
                        })
                        .map(|t| t.remaining_ticks)
                        .sum();
                    if pushed_ticks > 0 {
                        tl.traveled_work_ticks =
                            tl.traveled_work_ticks.saturating_add(pushed_ticks);
                        if !occ.had_traveled_work {
                            occ.had_traveled_work = true;
                            tl.traveled_work_entities += 1;
                        }
                    }
                }
            }

            let n = tl.slots.len();
            if let Some(mut leaving) = tl.slots.get_mut(n - 1).and_then(|s| s.occupant.take()) {
                if leaving.has_impossible_eol_task() {
                    tl.constraint_violations += 1;
                    tl.exception_pending.push_back(leaving.entity);
                } else if leaving.has_open_tasks() && tl.spec.eol_rework.is_some() {
                    leaving.entity.transition_phase(EntityPhase::Wait, now);
                    tl.eol_waiting.push_back(leaving);
                } else {
                    tl.completed.push_back(leaving.entity);
                }
            }
            for i in (1..n).rev() {
                let prev = tl.slots.get_mut(i - 1).and_then(|s| s.occupant.take());
                if let Some(slot) = tl.slots.get_mut(i) {
                    slot.occupant = prev;
                }
            }

            (n, tl.has_any_station_occupant(), tl.spec.takt_time)
        };

        for seq in cancel_events {
            self.fel.cancel(seq);
        }

        for idx in 1..station_count {
            self.takt_start_next_task(block_id, idx);
        }

        self.takt_try_start_eol(block_id);

        if has_occupants {
            let seq = self.fel.schedule(
                Tick(now.0 + takt_time),
                6,
                SimEvent::TaktPulse { block: block_id },
            );
            if let Some(BlockBehavior::TaktLine(tl)) = self
                .blocks
                .get_mut(block_id.0 as usize)
                .map(|b| &mut b.behavior)
            {
                tl.pulse_event = Some(seq);
            }
        }

        self.refresh_block_state(block_id);
        self.wake_queue.push_back(block_id);
        self.notify_upstream_of(block_id);
    }

    fn takt_try_start_eol(&mut self, block_id: BlockId) {
        let now = self.clock.now();
        loop {
            let next_job = {
                let Some(BlockBehavior::TaktLine(tl)) = self
                    .blocks
                    .get_mut(block_id.0 as usize)
                    .map(|b| &mut b.behavior)
                else {
                    return;
                };
                let cap = tl.spec.eol_rework.as_ref().map(|e| e.capacity).unwrap_or(0) as usize;
                if tl.eol_in_flight.len() >= cap {
                    None
                } else if let Some(mut te) = tl.eol_waiting.pop_front() {
                    let rework_ticks = te.total_open_rework_ticks();
                    te.entity.transition_phase(EntityPhase::ValueAdd, now);
                    let jid = tl.next_job_id;
                    tl.next_job_id += 1;
                    Some((jid, te.entity, rework_ticks))
                } else {
                    None
                }
            };

            let Some((job_id, entity, rework_ticks)) = next_job else {
                return;
            };
            let ends_at = Tick(now.0 + rework_ticks);
            let seq = self.fel.schedule(
                ends_at,
                5,
                SimEvent::TaktEolComplete {
                    block: block_id,
                    job_id,
                },
            );
            if let Some(BlockBehavior::TaktLine(tl)) = self
                .blocks
                .get_mut(block_id.0 as usize)
                .map(|b| &mut b.behavior)
            {
                tl.eol_in_flight.push(EolJob {
                    job_id,
                    entity,
                    event_seq: seq,
                    rework_ticks,
                });
            }
        }
    }

    fn handle_takt_eol_complete(&mut self, block_id: BlockId, job_id: u64) {
        let completed_any = {
            let Some(BlockBehavior::TaktLine(tl)) = self
                .blocks
                .get_mut(block_id.0 as usize)
                .map(|b| &mut b.behavior)
            else {
                return;
            };
            if let Some(pos) = tl.eol_in_flight.iter().position(|j| j.job_id == job_id) {
                let job = tl.eol_in_flight.remove(pos);
                let _ = job.event_seq;
                tl.eol_rework_ticks = tl.eol_rework_ticks.saturating_add(job.rework_ticks);
                tl.completed.push_back(job.entity);
                true
            } else {
                false
            }
        };
        if completed_any {
            self.takt_try_start_eol(block_id);
            self.refresh_block_state(block_id);
            self.wake_queue.push_back(block_id);
        }
    }

    fn refresh_block_state(&mut self, block_id: BlockId) {
        let now = self.clock.now();
        let (path, prev_state, next_state, prev_occ, occ) = {
            let Some(b) = self.blocks.get_mut(block_id.0 as usize) else {
                return;
            };
            let prev = b.stats.current_state();
            let next = b.compute_state();
            let occ = b.occupancy();
            let prev_occ = b.stats.occupancy();
            b.stats.transition_state(next, now);
            b.stats.set_occupancy(occ, now);
            (b.path.clone(), prev, next, prev_occ, occ)
        };
        if prev_occ != occ {
            self.emit_signal(&Signal::BlockOccupancyChanged(block_id));
            if let Some(targets) = self.dependencies.conflict_waiters.get(&block_id).cloned() {
                self.wake_dependency_targets(targets);
            }
        }
        if prev_state != next_state {
            self.record_trace(
                TraceEventKind::StateChange,
                &path,
                format!("{prev_state:?} -> {next_state:?}"),
            );
            self.emit_signal(&Signal::BlockStateChanged(block_id));
        }
        if let Some(viz) = self.viz_recorder.as_mut() {
            let occ = self
                .blocks
                .get(block_id.0 as usize)
                .map(|b| b.occupancy())
                .unwrap_or(0);
            viz.record_event(
                now.0,
                VizEventDelta::StateChanged {
                    tick: now.0,
                    block: path,
                    state: next_state,
                    occupancy: occ,
                },
            );
        }
    }

    fn notify_upstream_of(&mut self, block_id: BlockId) {
        let inputs: Vec<PortId> = self
            .blocks
            .get(block_id.0 as usize)
            .map(|b| b.input_ports.values().copied().collect())
            .unwrap_or_default();
        for inp in inputs {
            for src_port in self.ports.active_sources(inp) {
                if let Some(owner) = self.ports.owner(src_port) {
                    self.wake_queue.push_back(owner);
                }
            }
        }
    }

    fn emit_signal(&mut self, signal: &Signal) {
        for pid in self.subs.subscribers_for(signal) {
            if let Some(owner) = self.ports.owner(pid) {
                self.wake_queue.push_back(owner);
                if matches!(signal, Signal::PoolChanged(_))
                    || self.dependencies.by_port.contains_key(&pid)
                {
                    self.notify_upstream_of(owner);
                }
            }
        }
    }

    fn apply_effects(
        &mut self,
        block_id: BlockId,
        module: ModuleId,
        effects: &[Effect],
        mut entity: Option<&mut Entity>,
    ) {
        for eff in effects {
            match eff {
                Effect::SetVar { scope, name, value } => {
                    let attrs = entity.as_ref().map(|e| e.attrs());
                    let v = self.eval_for(block_id, module, value, attrs);
                    if let Some(vid) = self.vars.resolve(module, *scope, name) {
                        if self.vars.set(vid, v) {
                            self.emit_signal(&Signal::VarChanged(vid));
                        }
                    }
                }
                Effect::IncVar { scope, name, delta } => {
                    let attrs = entity.as_ref().map(|e| e.attrs());
                    let dv = self.eval_for(block_id, module, delta, attrs);
                    if let Some(vid) = self.vars.resolve(module, *scope, name) {
                        let next = match (self.vars.get(vid), &dv) {
                            (Some(Value::Int(cur)), Value::Int(d)) => Value::Int(cur + d),
                            (Some(cur), d) => Value::Float(
                                as_f64(cur).unwrap_or(0.0) + as_f64(d).unwrap_or(0.0),
                            ),
                            (None, d) => d.clone(),
                        };
                        if self.vars.set(vid, next) {
                            self.emit_signal(&Signal::VarChanged(vid));
                        }
                    }
                }
                Effect::SetEntityAttr { name, value } => {
                    let attrs = entity.as_ref().map(|e| e.attrs().clone());
                    let v = self.eval_for(block_id, module, value, attrs.as_ref());
                    if let Some(e) = entity.as_deref_mut() {
                        e.set_attr(name, v);
                    }
                }
                Effect::RaiseException { code, message } => {
                    self.exception_events += 1;
                    if let Some(viz) = self.viz_recorder.as_mut() {
                        let now = self.clock.now().0;
                        let block_path = self
                            .blocks
                            .get(block_id.0 as usize)
                            .map(|b| b.path.clone())
                            .unwrap_or_default();
                        viz.record_event(
                            now,
                            VizEventDelta::ExceptionRaised {
                                tick: now,
                                block: block_path,
                                code: code.clone(),
                                message: message.clone(),
                            },
                        );
                    }
                    self.emit_signal(&Signal::ExceptionRaised {
                        block: block_id,
                        code: code.clone(),
                    });
                }
                Effect::Command { command } => {
                    self.commands.push(RuntimeCommand::from(command.clone()));
                }
                Effect::Conditional {
                    cond,
                    then_effects,
                    else_effects,
                } => {
                    let attrs = entity.as_ref().map(|e| e.attrs());
                    let take_then =
                        as_bool(&self.eval_for(block_id, module, cond, attrs)).unwrap_or(false);
                    if take_then {
                        self.apply_effects(block_id, module, then_effects, entity.as_deref_mut());
                    } else {
                        self.apply_effects(block_id, module, else_effects, entity.as_deref_mut());
                    }
                }
            }
        }
    }

    fn drain_commands(&mut self) {
        let now = self.clock.now();
        let cmds = self.commands.drain();
        for cmd in cmds {
            match cmd {
                RuntimeCommand::Connect(edge) => self.apply_connect(&edge),
                RuntimeCommand::Disconnect {
                    from_block,
                    from_port,
                    to_block,
                    to_port,
                    ..
                } => {
                    let probe = EdgeSpec {
                        boundary_contract: None,
                        from_block,
                        from_port,
                        to_block,
                        to_port,
                        active: false,
                    };
                    let resolved = crate::compiler::resolve_edges(&[probe], &self.ext_in, &self.ext_out);
                    let mut changed = false;
                    for edge in resolved {
                        if let (Some(&fb), Some(&tb)) = (
                            self.block_by_path.get(&edge.from_block),
                            self.block_by_path.get(&edge.to_block),
                        ) {
                            let fp = self
                                .blocks
                                .get(fb.0 as usize)
                                .and_then(|b| b.output_ports.get(&edge.from_port))
                                .copied();
                            let tp = self
                                .blocks
                                .get(tb.0 as usize)
                                .and_then(|b| b.input_ports.get(&edge.to_port))
                                .copied();
                            if let (Some(fp), Some(tp)) = (fp, tp) {
                                self.ports.disconnect(fp, tp);
                                if let Some(viz) = self.viz_recorder.as_mut() {
                                    viz.record_event(
                                        now.0,
                                        VizEventDelta::EdgeToggled {
                                            tick: now.0,
                                            from_block: edge.from_block.clone(),
                                            from_port: edge.from_port.clone(),
                                            to_block: edge.to_block.clone(),
                                            to_port: edge.to_port.clone(),
                                            active: false,
                                        },
                                    );
                                }
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        self.emit_signal(&Signal::TopologyChanged);
                    }
                }
                RuntimeCommand::SetEnabled { block, enabled, .. } => {
                    if let Some(&bid) = self.block_by_path.get(&block) {
                        if let Some(b) = self.blocks.get_mut(bid.0 as usize) {
                            b.enabled = enabled;
                        }
                        self.refresh_block_state(bid);
                        self.wake_queue.push_back(bid);
                        self.notify_upstream_of(bid);
                    }
                }
                RuntimeCommand::SetCapacity {
                    target,
                    is_pool: true,
                    capacity,
                    transition_policy,
                } => {
                    let pool_id = self
                        .pool_by_key
                        .get(&target)
                        .or_else(|| self.pool_by_key.get(&format!("global::{target}")))
                        .copied();
                    if let Some(pid) = pool_id {
                        self.base_pool_capacity.insert(pid, capacity);
                        let woken = if let Some(pool) = self.pools.get_mut(pid.0 as usize) {
                            let _ = pool.set_capacity(capacity, transition_policy, now);
                            if transition_policy == TransitionPolicy::Drain {
                                pool.grant_waiters_typed(now)
                            } else {
                                Vec::new()
                            }
                        } else {
                            Vec::new()
                        };
                        self.record_pool_delta(pid);
                        self.dispatch_woken_pool_targets(pid, woken);
                    }
                }
                RuntimeCommand::SetCapacity {
                    target,
                    is_pool: false,
                    capacity,
                    ..
                } => {
                    if let Some(&bid) = self.block_by_path.get(&target) {
                        let mut changed = false;
                        if let Some(b) = self.blocks.get_mut(bid.0 as usize) {
                            match &mut b.behavior {
                                BlockBehavior::Queue(q) => {
                                    q.capacity = Some(capacity);
                                    changed = true;
                                }
                                BlockBehavior::Processor(p) => {
                                    p.capacity = capacity;
                                    changed = true;
                                }
                                _ => {}
                            }
                        }
                        if changed {
                            if let Some(viz) = self.viz_recorder.as_mut() {
                                viz.record_event(
                                    now.0,
                                    VizEventDelta::CapacityChanged {
                                        tick: now.0,
                                        block: target.clone(),
                                        capacity: Some(capacity),
                                    },
                                );
                            }
                        }
                        self.notify_upstream_of(bid);
                    }
                }
                RuntimeCommand::SwapRouting {
                    block,
                    port,
                    routing,
                } => {
                    if let Some(&bid) = self.block_by_path.get(&block) {
                        if let Some(b) = self.blocks.get_mut(bid.0 as usize) {
                            if let Some(&pid) = b.output_ports.get(&port) {
                                b.routing.insert(pid, routing);
                                self.wake_queue.push_back(bid);
                            }
                        }
                    }
                }
                RuntimeCommand::SwapDiscipline { block, discipline } => {
                    if let Some(&bid) = self.block_by_path.get(&block) {
                        if let Some(b) = self.blocks.get_mut(bid.0 as usize) {
                            if let BlockBehavior::Queue(q) = &mut b.behavior {
                                q.discipline = discipline;
                            }
                        }
                    }
                }
                RuntimeCommand::SwapSchedule {
                    target,
                    is_pool,
                    schedule,
                } => self.apply_swap_schedule(&target, is_pool, schedule.as_deref(), now),
            }
        }
    }

    fn apply_swap_schedule(
        &mut self,
        target: &str,
        is_pool: bool,
        schedule_name: Option<&str>,
        now: Tick,
    ) {
        if is_pool {
            let pool_id = self
                .pool_by_key
                .get(target)
                .or_else(|| self.pool_by_key.get(&format!("global::{target}")))
                .copied();
            let Some(pid) = pool_id else {
                return;
            };
            if let Some((_, Some(old_ev))) = self.pool_schedules.remove(&pid) {
                self.fel.cancel(old_ev);
            }
            if let Some(sname) = schedule_name {
                if let Some(skey) = resolve_schedule_key(&self.schedule_name_map, ModuleId(0), sname)
                {
                    let ev = self.fel.schedule(
                        now,
                        2,
                        SimEvent::PoolScheduleTransition { pool: pid },
                    );
                    self.pool_schedules.insert(pid, (skey, Some(ev)));
                }
            }
        } else if let Some(&bid) = self.block_by_path.get(target) {
            let (module, old_ev) = match self.blocks.get_mut(bid.0 as usize) {
                Some(b) => match &mut b.behavior {
                    BlockBehavior::Processor(p) => (b.module, p.schedule_event.take()),
                    _ => return,
                },
                None => return,
            };
            if let Some(ev) = old_ev {
                self.fel.cancel(ev);
            }
            if let Some(sname) = schedule_name {
                if let Some(skey) = resolve_schedule_key(&self.schedule_name_map, module, sname) {
                    if let Some(BlockBehavior::Processor(p)) =
                        self.blocks.get_mut(bid.0 as usize).map(|b| &mut b.behavior)
                    {
                        p.schedule_key = Some(skey);
                        let ev = self.fel.schedule(
                            now,
                            2,
                            SimEvent::ProcessorScheduleTransition { block: bid },
                        );
                        p.schedule_event = Some(ev);
                    }
                }
            } else if let Some(BlockBehavior::Processor(p)) =
                self.blocks.get_mut(bid.0 as usize).map(|b| &mut b.behavior)
            {
                p.schedule_key = None;
                p.scheduled_available = true;
                p.deferred_off_shift = false;
                self.refresh_block_state(bid);
                self.notify_upstream_of(bid);
            }
        }
    }

    fn apply_connect(&mut self, edge: &EdgeSpec) {
        let resolved =
            crate::compiler::resolve_edges(std::slice::from_ref(edge), &self.ext_in, &self.ext_out);
        let topo = self.topology_view();
        for redge in &resolved {
            if let Err(diag) = validate_dynamic_connect(
                &topo,
                &redge.from_block,
                &redge.from_port,
                &redge.to_block,
                &redge.to_port,
            ) {
                self.rejected_commands.push(diag);
                return;
            }
        }
        let mut changed = false;
        for redge in &resolved {
            let (Some(&fb), Some(&tb)) = (
                self.block_by_path.get(&redge.from_block),
                self.block_by_path.get(&redge.to_block),
            ) else {
                continue;
            };
            let fp = self
                .blocks
                .get(fb.0 as usize)
                .and_then(|b| b.output_ports.get(&redge.from_port))
                .copied();
            let tp = self
                .blocks
                .get(tb.0 as usize)
                .and_then(|b| b.input_ports.get(&redge.to_port))
                .copied();
            let (Some(fp), Some(tp)) = (fp, tp) else {
                continue;
            };
            let id = self.ports.connect(fp, tp, true);
            if let Some(contract) = &edge.boundary_contract {
                self.ports.set_boundary_contract(id, contract);
            }
            if let Some(viz) = self.viz_recorder.as_mut() {
                let tick = self.clock.now().0;
                viz.record_event(
                    tick,
                    VizEventDelta::EdgeToggled {
                        tick,
                        from_block: redge.from_block.clone(),
                        from_port: redge.from_port.clone(),
                        to_block: redge.to_block.clone(),
                        to_port: redge.to_port.clone(),
                        active: true,
                    },
                );
            }
            self.wake_queue.push_back(fb);
            changed = true;
        }
        if changed {
            self.emit_signal(&Signal::TopologyChanged);
        }
    }

    fn topology_view(&self) -> TopologyView {
        let mut topo = TopologyView::new();
        for b in self.blocks.iter() {
            topo.add_block(&b.path, b.is_zero_time());
            for (name, pid) in &b.input_ports {
                topo.add_port(
                    &b.path,
                    name,
                    PortDirection::Input,
                    self.ports.entity_type(*pid).map(|s| s.to_string()),
                );
            }
            for (name, pid) in &b.output_ports {
                topo.add_port(
                    &b.path,
                    name,
                    PortDirection::Output,
                    self.ports.entity_type(*pid).map(|s| s.to_string()),
                );
            }
        }
        for b in self.blocks.iter() {
            for (fname, &fp) in &b.output_ports {
                for (_, tp) in self.ports.active_targets(fp) {
                    if let (Some(to_b), Some(tname)) = (
                        self.ports
                            .owner(tp)
                            .and_then(|id| self.blocks.get(id.0 as usize)),
                        self.ports.name(tp),
                    ) {
                        topo.add_edge(&b.path, fname, &to_b.path, tname);
                    }
                }
            }
        }
        topo
    }

    fn pool_stats_snapshot(&self, module: ModuleId) -> BTreeMap<String, (u32, u32, u32)> {
        let mut map = BTreeMap::new();
        for ((m, name), pid) in &self.pool_name_map {
            if *m == module || *m == ModuleId(0) {
                if let Some(pool) = self.pools.get(pid.0 as usize) {
                    map.entry(name.clone())
                        .or_insert((pool.available(), pool.in_use(), pool.capacity()));
                }
            }
        }
        map
    }

    fn eval_for(
        &mut self,
        block_id: BlockId,
        module: ModuleId,
        expr: &Expr,
        entity_attrs: Option<&BTreeMap<String, Value>>,
    ) -> Value {
        let pools = self.pool_stats_snapshot(module);
        let occ = self.occupancy_snapshot();
        let states = self.state_snapshot();
        let pr = self.port_ready_snapshot();
        let ctx = EvalCtx {
            now: self.clock.now(),
            module,
            vars: &self.vars,
            entity_attrs,
            pool_stats: &pools,
            port_ready: &pr,
            block_occupancy: &occ,
            block_states: &states,
        };
        let rng = self.rng.stream_for(block_id);
        eval_expr(expr, &ctx, rng).unwrap_or(Value::Bool(false))
    }

    fn occupancy_snapshot(&self) -> BTreeMap<String, u32> {
        self.blocks
            .iter()
            .map(|b| (b.path.clone(), b.occupancy()))
            .collect()
    }

    fn state_snapshot(&self) -> BTreeMap<String, BlockStateKind> {
        self.blocks
            .iter()
            .map(|b| (b.path.clone(), b.stats.current_state()))
            .collect()
    }

    fn port_ready_snapshot(&self) -> BTreeMap<(String, String), bool> {
        let mut map = BTreeMap::new();
        for b in self.blocks.iter() {
            for (name, pid) in b.input_ports.iter().chain(b.output_ports.iter()) {
                map.insert((b.path.clone(), name.clone()), self.ports.is_ready(*pid));
            }
        }
        map
    }
}

fn path_in_module(path: &str, module: &str) -> bool {
    path.strip_prefix(module)
        .is_some_and(|suffix| suffix.starts_with('/'))
}

fn correlation_value(value: &Value) -> String {
    match value {
        Value::Int(value) => format!("int:{value}"),
        Value::Float(value) => format!("float:{value}"),
        Value::Bool(value) => format!("bool:{value}"),
        Value::Str(value) => format!("str:{value}"),
        Value::Duration(value) => format!("duration:{value}"),
    }
}

fn resolve_schedule_key(
    map: &BTreeMap<(ModuleId, String), String>,
    module: ModuleId,
    name: &str,
) -> Option<String> {
    map.get(&(module, name.to_string()))
        .or_else(|| map.get(&(ModuleId(0), name.to_string())))
        .cloned()
}

fn peek_queue_front(q: &QueueState) -> Option<&Entity> {
    let idx = pick_queue_index(q)?;
    q.items.get(idx)
}

fn pop_queue_front(q: &mut QueueState) -> Option<Entity> {
    let idx = pick_queue_index(q)?;
    q.items.remove(idx)
}

fn pick_queue_index(q: &QueueState) -> Option<usize> {
    if q.items.is_empty() {
        return None;
    }
    match &q.discipline {
        QueueDiscipline::Fifo => Some(0),
        QueueDiscipline::Lifo => Some(q.items.len() - 1),
        QueueDiscipline::Priority { attr, ascending } => q
            .items
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let av = a
                    .attrs()
                    .get(attr)
                    .and_then(|v| as_f64(v).ok())
                    .unwrap_or(f64::MAX);
                let bv = b
                    .attrs()
                    .get(attr)
                    .and_then(|v| as_f64(v).ok())
                    .unwrap_or(f64::MAX);
                let ord = av.partial_cmp(&bv).unwrap_or(std::cmp::Ordering::Equal);
                if *ascending {
                    ord
                } else {
                    ord.reverse()
                }
            })
            .map(|(i, _)| i),
        QueueDiscipline::ShortestProcessingTime { attr } => q
            .items
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let av = a
                    .attrs()
                    .get(attr)
                    .and_then(|v| as_f64(v).ok())
                    .unwrap_or(f64::MAX);
                let bv = b
                    .attrs()
                    .get(attr)
                    .and_then(|v| as_f64(v).ok())
                    .unwrap_or(f64::MAX);
                av.partial_cmp(&bv).unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i),
    }
}
