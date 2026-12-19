//! Top-level `ModelIR` schema, blocks, ports, edges, variables, pools, blueprints, and commands.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::availability::{FailureModelSpec, InterruptPolicy, ScheduleSpec, TransitionPolicy};
use crate::expr::{Effect, Expr};
use crate::types::{CalendarAnchor, EntitySchema, LayoutHint, Value, ValueType};

/// Current semantic version of the `ModelIR` JSON interchange schema.
pub const SCHEMA_VERSION: &str = "1.0.0";

/// Direction of a block port.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PortDirection {
    /// Accepts incoming entities from an upstream edge.
    Input,
    /// Offers outgoing entities to downstream edges.
    Output,
}

/// Typed port specification owned by a block or composite blueprint boundary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PortSpec {
    /// Port name unique within its owning block.
    pub name: String,
    /// Port flow direction.
    pub direction: PortDirection,
    /// Optional declared entity type name for static compatibility checks.
    #[serde(default)]
    pub entity_type: Option<String>,
    /// Whether this port must have at least one edge connected at build time.
    #[serde(default = "default_true")]
    pub required: bool,
    /// Marks an output port as the target for `AbortToException` or explicit exception routing.
    #[serde(default)]
    pub is_exception: bool,
    /// Optional compiled guard expression controlling when entities may enter or leave.
    #[serde(default)]
    pub guard: Option<Expr>,
    /// Optional routing policy selecting among multiple outgoing edges on an output port.
    #[serde(default)]
    pub routing: Option<RoutingPolicy>,
}

impl PortSpec {
    /// Creates a required input port with no guard.
    pub fn input(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            direction: PortDirection::Input,
            entity_type: None,
            required: true,
            is_exception: false,
            guard: None,
            routing: None,
        }
    }

    /// Creates a required output port with no guard or routing override.
    pub fn output(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            direction: PortDirection::Output,
            entity_type: None,
            required: true,
            is_exception: false,
            guard: None,
            routing: None,
        }
    }

    /// Creates an optional exception output port.
    pub fn exception(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            direction: PortDirection::Output,
            entity_type: None,
            required: false,
            is_exception: true,
            guard: None,
            routing: None,
        }
    }

    /// Attaches a static entity type constraint to the port.
    pub fn with_entity_type(mut self, entity_type: impl Into<String>) -> Self {
        self.entity_type = Some(entity_type.into());
        self
    }

    /// Sets whether the port is required to be wired before tick `0`.
    pub fn with_required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// Attaches a compiled guard expression to the port.
    pub fn with_guard(mut self, guard: Expr) -> Self {
        self.guard = Some(guard);
        self
    }

    /// Attaches a routing policy to an output port.
    pub fn with_routing(mut self, routing: RoutingPolicy) -> Self {
        self.routing = Some(routing);
        self
    }
}

/// Conditional routing branch mapping an expression predicate to a target outgoing edge index.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConditionalRoute {
    /// Predicate expression evaluated for the offered entity.
    pub cond: Expr,
    /// Zero-based index into the port's active outgoing edge list.
    pub target_edge_index: usize,
}

/// Policy determining which outgoing edge an output port selects when multiple edges exist.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "policy", rename_all = "snake_case")]
pub enum RoutingPolicy {
    /// Offer to the first ready downstream edge in declaration order.
    #[default]
    FirstAvailable,
    /// Cycle fairly across downstream edges starting after the previous success.
    RoundRobin,
    /// Prefer the ready downstream block with the smallest current occupancy.
    ShortestQueue,
    /// Deterministic weighted selection across outgoing edges.
    Weighted {
        /// Non-negative weights aligned with the outgoing edge list.
        weights: Vec<f64>,
    },
    /// First matching conditional predicate selects the target edge index.
    Conditional {
        /// Ordered list of condition-to-edge rules.
        routes: Vec<ConditionalRoute>,
        /// Optional fallback edge index when no predicate matches.
        #[serde(default)]
        fallback: Option<usize>,
    },
    /// Dispatch based on the stringified value of an entity attribute.
    ByEntityAttr {
        /// Entity attribute name.
        attr: String,
        /// Map from attribute value string to target edge index.
        mapping: BTreeMap<String, usize>,
        /// Optional fallback edge index when no key matches.
        #[serde(default)]
        fallback: Option<usize>,
    },
}

/// Ordering policy applied when dequeuing waiting entities from a `Queue`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "discipline", rename_all = "snake_case")]
pub enum QueueDiscipline {
    /// First-in, first-out.
    #[default]
    Fifo,
    /// Last-in, first-out.
    Lifo,
    /// Order by a numeric or boolean entity attribute.
    Priority {
        /// Attribute name used as priority key.
        attr: String,
        /// When `true`, lower values dequeue first.
        #[serde(default = "default_true")]
        ascending: bool,
    },
    /// Order by ascending estimated processing time attribute.
    ShortestProcessingTime {
        /// Attribute holding the estimated processing duration.
        attr: String,
    },
}

/// Mode controlling how a `Combiner` merges required input entities.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum CombinerMode {
    /// Preserves all input entities inside a container entity for lossless unpacking by `Splitter`.
    Container,
    /// Consumes input entities and produces a single new assembled entity of the given type.
    Transform {
        /// Entity type name of the assembled output entity.
        output_entity_type: String,
        /// When `true`, merges attributes from all consumed inputs in deterministic port order.
        #[serde(default)]
        merge_attrs: bool,
    },
}

/// Output specification for a `Splitter` in disassemble mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DisassembleOutput {
    /// Target output port name.
    pub port: String,
    /// Entity type created on this output port.
    pub entity_type: String,
    /// Number of entities produced per input entity.
    pub count: u32,
}

/// Mode controlling how a `Splitter` emits entities.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SplitterMode {
    /// Restores the original child entities stored inside a container entity with attributes intact.
    Unpack,
    /// Consumes the incoming entity and emits new entities per output specification.
    Disassemble {
        /// Output entity specifications emitted on each split.
        outputs: Vec<DisassembleOutput>,
        /// When `true`, clones all attributes of the incoming entity onto every emitted child.
        #[serde(default)]
        preserve_attrs: bool,
    },
}

/// Deterministic lifecycle hooks attached to any block.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BlockHooks {
    /// Effects executed when an entity enters the block.
    #[serde(default)]
    pub on_enter: Vec<Effect>,
    /// Effects executed when an entity leaves the block.
    #[serde(default)]
    pub on_exit: Vec<Effect>,
    /// Effects executed when a `Processor` completes processing an entity.
    #[serde(default)]
    pub on_complete: Vec<Effect>,
    /// Effects executed when an exception occurs on the block.
    #[serde(default)]
    pub on_exception: Vec<Effect>,
}

/// Model domain used to group subsystems and identify their boundaries.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SystemDomain {
    /// Business process or control workflow.
    Workflow,
    /// Software service or component.
    Software,
    /// Physical equipment or process.
    Physical,
    /// Human operation or decision.
    Human,
    /// System outside the modeled boundary.
    External,
}

/// Describes the agreement at a flow or signal boundary.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BoundaryContract {
    /// Protocol used at the boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    /// Expected service level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sla: Option<String>,
    /// Expected failure behavior.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_semantics: Option<String>,
}

/// An ordered branch of a decision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DecisionBranch {
    /// Output port selected if the condition is true.
    pub port: String,
    /// Boolean expression evaluated against the arriving entity.
    pub condition: Expr,
}

/// Discriminated union defining the behavior of primitive and composite blocks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BlockKind {
    /// Entity generator creating entities according to an interarrival expression.
    Source {
        /// Entity type name emitted by this source.
        entity_type: String,
        /// Expression yielding ticks between arrivals.
        interarrival: Expr,
        /// Optional maximum total entities emitted before stopping.
        #[serde(default)]
        max_entities: Option<u64>,
        /// Attribute initializers evaluated for each created entity.
        #[serde(default)]
        initial_attrs: BTreeMap<String, Expr>,
        /// Number of entities produced per arrival event.
        #[serde(default = "default_one")]
        batch_size: u32,
    },
    /// Bounded or unbounded waiting buffer with pluggable dequeue discipline and optional request timeout.
    Queue {
        /// Maximum occupancy, or `None` for unbounded capacity.
        #[serde(default)]
        capacity: Option<u32>,
        /// Dequeue ordering discipline.
        #[serde(default)]
        discipline: QueueDiscipline,
        /// Optional zero-polling request timeout expression; waiting entities exceeding it are evicted to `exception`.
        #[serde(default)]
        timeout: Option<Expr>,
    },
    /// Time-advancing work block with concurrency, schedule, failure models, and interrupt policy.
    Processor {
        /// Maximum concurrent entities processed simultaneously.
        #[serde(default = "default_one")]
        capacity: u32,
        /// Expression yielding processing duration in ticks.
        duration: Expr,
        /// Optional availability schedule name in scope.
        #[serde(default)]
        schedule: Option<String>,
        /// Composable breakdown/repair controllers attached to this processor.
        #[serde(default)]
        failures: Vec<FailureModelSpec>,
        /// Policy applied on shift end, break, breakdown, or capacity preemption.
        #[serde(default)]
        interrupt_policy: InterruptPolicy,
    },
    /// Terminal block recording exiting entities and lifecycle latency metrics.
    Sink,
    /// Zero-time multi-input block combining entities by recipe.
    Combiner {
        /// Container kitting or recipe transform mode.
        mode: CombinerMode,
        /// Map from input port name to required entity count per output.
        recipe: BTreeMap<String, u32>,
    },
    /// Zero-time block unpacking container entities or disassembling into outputs.
    Splitter {
        /// Unpack or disassemble mode.
        mode: SplitterMode,
    },
    /// Zero-time block acquiring units from a named `ResourcePool`.
    Seize {
        /// Target `ResourcePool` name in scope.
        pool: String,
        /// Units requested per passing entity.
        #[serde(default = "default_one")]
        units: u32,
        /// Waitlist priority (lower numeric value receives priority first).
        #[serde(default = "default_priority")]
        priority: u32,
    },
    /// Zero-time block returning units to a named `ResourcePool`.
    Release {
        /// Target `ResourcePool` name in scope.
        pool: String,
        /// Units released per passing entity.
        #[serde(default = "default_one")]
        units: u32,
    },
    /// Applies effects atomically, optionally after a duration.
    Action {
        /// Ticks before completing the action.
        #[serde(default)]
        duration: Option<Expr>,
        /// Effects applied in order at completion.
        #[serde(default)]
        effects: Vec<Effect>,
    },
    /// Routes an arriving entity to the first matching output.
    Decision {
        /// Branches in evaluation order.
        branches: Vec<DecisionBranch>,
        /// Output used when no branch matches.
        default_port: String,
    },
    /// Publishes an event independently of the entity flow.
    Signal {
        /// Named signal channel.
        channel: String,
        /// Optional correlation key computed on entry.
        #[serde(default)]
        correlation_key: Option<Expr>,
        /// Attributes carried by the delivered event.
        #[serde(default)]
        payload: BTreeMap<String, Expr>,
        /// Delivery delay in ticks.
        #[serde(default)]
        delivery_latency: Option<Expr>,
    },
    /// Waits reactively for a matching signal.
    Await {
        /// Named signal channel.
        channel: String,
        /// Optional correlation key computed on entry. If omitted, wait on the channel alone.
        #[serde(default)]
        correlation_key: Option<Expr>,
        /// Ticks before forwarding to the exception output.
        #[serde(default)]
        timeout: Option<Expr>,
        /// Whether delivered attributes replace matching entity attributes.
        #[serde(default)]
        merge_payload: bool,
    },
    /// Instance of a reusable [`CompositeBlueprint`].
    Composite {
        /// Blueprint key inside [`ModelIR::blueprints`].
        blueprint: String,
    },
    /// Pulsed (takt) multi-station assembly line with Stop-and-Fix or Push-Through and optional PERT constraints.
    TaktLine(crate::takt::TaktLineSpec),
}

impl BlockKind {
    /// Returns whether work on an admitted entity can advance the simulation clock.
    pub fn has_timed_processing(&self) -> bool {
        match self {
            Self::Processor { .. } | Self::TaktLine(_) => true,
            Self::Action { duration: Some(Expr::Lit { value }), .. } => match value {
                Value::Duration(ticks) => *ticks > 0,
                Value::Int(ticks) => *ticks > 0,
                Value::Float(ticks) => ticks.round() > 0.0,
                _ => false,
            },
            Self::Action { duration: Some(_), .. } => true,
            _ => false,
        }
    }
}

/// Optional source-code traceability reference linking a workflow block to application code.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CodeRef {
    /// Repository-relative file path (e.g. `"src/auth/login.ts"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Function, class, or handler symbol name (e.g. `"verifyPassword"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// HTTP route, RPC method, or event/topic name (e.g. `"POST /api/login"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route_or_event: Option<String>,
    /// Optional design notes or implementation guidance for agents/engineers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Concrete block instance inside a model root or composite blueprint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BlockSpec {
    /// Optional domain, inherited from an enclosing module if unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<SystemDomain>,
    /// Block identifier unique within its owning scope.
    pub id: String,
    /// Primitive or composite kind configuration.
    pub kind: BlockKind,
    /// Declared input and output ports on this block.
    pub ports: Vec<PortSpec>,
    /// Lifecycle hooks attached to this block.
    #[serde(default)]
    pub hooks: BlockHooks,
    /// Initial enabled state at tick `0`.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Optional 2D layout coordinates for schematic viewers.
    #[serde(default)]
    pub layout: Option<LayoutHint>,
    /// Optional human-readable description of this workflow step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional source-code traceability link for software/engineering workflows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_ref: Option<CodeRef>,
    /// Explicit binding. A legacy code reference is used when this is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reality_binding: Option<crate::RealityBinding>,
}

impl BlockSpec {
    /// Returns the declared binding, including a legacy code reference when applicable.
    pub fn effective_binding(&self) -> Option<crate::RealityBinding> {
        self.reality_binding
            .clone()
            .or_else(|| self.code_ref.clone().map(crate::RealityBinding::Code))
    }
}

/// Directed edge connecting an output port to an input port.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EdgeSpec {
    /// Optional contract for this flow boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary_contract: Option<BoundaryContract>,
    /// Upstream block ID within the owning scope.
    pub from_block: String,
    /// Upstream output port name.
    pub from_port: String,
    /// Downstream block ID within the owning scope.
    pub to_block: String,
    /// Downstream input port name.
    pub to_port: String,
    /// Initial active flag; inactive edges can be activated later via `Connect`.
    #[serde(default = "default_true")]
    pub active: bool,
}

/// Lexically scoped typed variable declaration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VariableSpec {
    /// Variable identifier unique within its owning scope.
    pub name: String,
    /// Static type tag.
    pub var_type: ValueType,
    /// Initial value at tick `0`.
    pub initial: Value,
}

/// Capacity-bounded reusable resource pool specification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ResourcePoolSpec {
    /// Pool identifier unique within its owning scope.
    pub name: String,
    /// Initial unit capacity at tick `0`.
    pub capacity: u32,
    /// Optional availability schedule name governing shifts and staffing curves.
    #[serde(default)]
    pub schedule: Option<String>,
    /// Optional failure models taking units or the pool offline.
    #[serde(default)]
    pub failures: Vec<FailureModelSpec>,
    /// Transition policy when capacity shrinks while units are in use.
    #[serde(default)]
    pub transition_policy: TransitionPolicy,
}

/// Mapping linking an external composite boundary port to an internal child port.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PortMapping {
    /// External port name on the blueprint boundary.
    pub external_port: String,
    /// Internal child block ID inside the blueprint.
    pub internal_block: String,
    /// Internal port name on the child block.
    pub internal_port: String,
}

/// Reusable composition-only blueprint defining a domain module or subsystem.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CompositeBlueprint {
    /// Default domain for instances of this blueprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<SystemDomain>,
    /// Blueprint identifier referenced by [`BlockKind::Composite`].
    pub name: String,
    /// Global variables explicitly imported from model root scope.
    #[serde(default)]
    pub global_imports: Vec<String>,
    /// Global resource pools explicitly imported from model root scope.
    #[serde(default)]
    pub pool_imports: Vec<String>,
    /// Private module-local variables encapsulated per instance.
    #[serde(default)]
    pub variables: Vec<VariableSpec>,
    /// Private module-local resource pools encapsulated per instance.
    #[serde(default)]
    pub pools: Vec<ResourcePoolSpec>,
    /// Private module-local schedules encapsulated per instance.
    #[serde(default)]
    pub schedules: Vec<ScheduleSpec>,
    /// Internal child blocks composing this blueprint.
    pub blocks: Vec<BlockSpec>,
    /// Internal directed edges connecting child blocks.
    pub edges: Vec<EdgeSpec>,
    /// External ports exposed by instances of this blueprint.
    pub external_ports: Vec<PortSpec>,
    /// Bindings from external input ports to internal child input ports.
    #[serde(default)]
    pub input_mappings: Vec<PortMapping>,
    /// Bindings from internal child output ports to external output ports.
    #[serde(default)]
    pub output_mappings: Vec<PortMapping>,
}

/// Atomic runtime mutation command applied cleanly between simulation events.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum RuntimeCommandSpec {
    /// Connect or reactivate a directed edge between existing ports.
    Connect {
        /// Edge definition to validate and connect.
        edge: EdgeSpec,
    },
    /// Disconnect an active directed edge.
    Disconnect {
        /// Upstream block path or ID.
        from_block: String,
        /// Upstream output port name.
        from_port: String,
        /// Downstream block path or ID.
        to_block: String,
        /// Downstream input port name.
        to_port: String,
        /// Policy governing in-flight or waiting transfers.
        #[serde(default)]
        transition_policy: TransitionPolicy,
    },
    /// Enable or disable a block.
    SetEnabled {
        /// Target block path or ID.
        block: String,
        /// Target enabled state.
        enabled: bool,
        /// Policy applied when disabling an active block.
        #[serde(default)]
        transition_policy: TransitionPolicy,
    },
    /// Resize the capacity of a `Queue`, `Processor`, or `ResourcePool`.
    SetCapacity {
        /// Target block path/ID or pool name.
        target: String,
        /// `true` when resizing a `ResourcePool`, `false` for a block.
        #[serde(default)]
        is_pool: bool,
        /// New unit capacity.
        capacity: u32,
        /// Policy applied when shrinking below current occupancy/usage.
        #[serde(default)]
        transition_policy: TransitionPolicy,
    },
    /// Swap the availability schedule attached to a `Processor` or `ResourcePool`.
    SwapSchedule {
        /// Target block path/ID or pool name.
        target: String,
        /// `true` when targeting a `ResourcePool`, `false` for a `Processor`.
        #[serde(default)]
        is_pool: bool,
        /// New schedule identifier, or `None` to remove the schedule.
        #[serde(default)]
        schedule: Option<String>,
    },
    /// Swap the routing policy on an output port.
    SwapRouting {
        /// Target block path or ID.
        block: String,
        /// Target output port name.
        port: String,
        /// Replacement routing policy.
        routing: RoutingPolicy,
    },
    /// Swap the dequeue discipline on a `Queue`.
    SwapDiscipline {
        /// Target `Queue` block path or ID.
        block: String,
        /// Replacement queue discipline.
        discipline: QueueDiscipline,
    },
}

/// Runtime command scheduled to fire at a specific integer simulation tick.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScheduledCommandSpec {
    /// Tick at which the command is enqueued atomically.
    pub at_tick: u64,
    /// Runtime mutation command payload.
    pub command: RuntimeCommandSpec,
}

/// Language-agnostic, serializable specification of a complete discrete-event simulation model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ModelIR {
    /// Executable prerequisite rules for blocks and modules.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<crate::DependencyRule>,
    /// Optional contracts indexed by signal channel name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub signal_contracts: BTreeMap<String, BoundaryContract>,
    /// Schema version string matching [`SCHEMA_VERSION`].
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    /// Human-readable model identifier.
    pub name: String,
    /// Optional wall-clock anchor for calendar-based schedules.
    #[serde(default)]
    pub calendar_anchor: Option<CalendarAnchor>,
    /// Declared entity schemas referenced by sources, ports, and combiners.
    #[serde(default)]
    pub entity_schemas: BTreeMap<String, EntitySchema>,
    /// Global variables accessible at model root or via explicit blueprint `global_imports`.
    #[serde(default)]
    pub variables: Vec<VariableSpec>,
    /// Global resource pools accessible at model root or via explicit blueprint `pool_imports`.
    #[serde(default)]
    pub pools: Vec<ResourcePoolSpec>,
    /// Global availability schedules accessible to root blocks and blueprints.
    #[serde(default)]
    pub schedules: Vec<ScheduleSpec>,
    /// Named reusable composite blueprints.
    #[serde(default)]
    pub blueprints: BTreeMap<String, CompositeBlueprint>,
    /// Top-level blocks composing the model root.
    pub blocks: Vec<BlockSpec>,
    /// Top-level edges connecting root blocks.
    pub edges: Vec<EdgeSpec>,
    /// Optional pre-scheduled dynamic runtime commands fired on the event timeline.
    #[serde(default)]
    pub scheduled_commands: Vec<ScheduledCommandSpec>,
}

fn default_true() -> bool {
    true
}

fn default_one() -> u32 {
    1
}

fn default_priority() -> u32 {
    100
}

fn default_schema_version() -> String {
    SCHEMA_VERSION.to_string()
}
