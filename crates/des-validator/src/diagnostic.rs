//! Structured, agent-actionable validation diagnostics with stable error codes.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Severity level of a validation diagnostic.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Fatal model defect that blocks compilation or dynamic mutation.
    Error,
    /// Non-fatal potential modeling issue reported for review.
    Warning,
}

/// Stable diagnostic code identifying each validation rule across Rust, Python, and MCP.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum DiagnosticCode {
    /// Duplicate block, variable, pool, or schedule ID in the same scope.
    DuplicateId,
    /// Edge references a block ID that does not exist in scope.
    UnknownBlock,
    /// Edge references a port name that does not exist on the target block.
    UnknownPort,
    /// Edge connects incompatible port directions (must be `output -> input`).
    InvalidPortDirection,
    /// Required port has no connected edge.
    DanglingRequiredPort,
    /// Composite block references a blueprint that does not exist.
    UnknownBlueprint,
    /// Composite blueprint references itself directly or indirectly.
    RecursiveBlueprint,
    /// Composite blueprint port mapping targets a missing or direction-mismatched port.
    InvalidPortMapping,
    /// Block cannot be reached from any `Source` block (warning).
    UnreachableBlock,
    /// Non-sink block has no reachable path to any `Sink` block (warning).
    DeadEndPath,
    /// Expression AST has incompatible operand or return types.
    ExpressionTypeError,
    /// Connected output and input ports declare incompatible entity types.
    EntitySchemaMismatch,
    /// Reference to an undeclared local variable.
    UndeclaredLocalVariable,
    /// Composite block reads or writes a global variable without declaring it in `global_imports`.
    UndeclaredGlobalImport,
    /// Reference to an undeclared or unimported `ResourcePool`.
    UnknownResourcePool,
    /// Reference to an undeclared `Schedule`.
    UnknownSchedule,
    /// Invalid capacity, unit count, batch size, or combiner recipe quantity.
    InvalidQuantity,
    /// Constant duration expression is negative or invalid.
    NegativeDuration,
    /// `CalendarAnchor.start_utc` or blackout date failed ISO/RFC3339 parsing.
    InvalidCalendarTimestamp,
    /// `Seize` block has no reachable matching `Release` for the same pool.
    UnbalancedSeizeRelease,
    /// `Seize` requests more units than the target `ResourcePool` capacity.
    StaticDeadlock,
    /// Feedback cycle contains only zero-time blocks and would loop infinitely at one tick.
    ZeroTimeCycle,
    /// Dynamic runtime command cannot be applied safely without violating invariants.
    UnsafeDynamicMutation,
    /// PERT `TaskGraphSpec` precedence edges contain a cycle.
    TaskGraphCycle,
    /// Step completion prerequisites form a cycle.
    DependencyCycle,
    /// A prerequisite references an unknown signal channel.
    UnknownSignalChannel,
}

impl DiagnosticCode {
    /// Returns all defined diagnostic codes in canonical order.
    pub const fn all() -> &'static [DiagnosticCode] {
        &[
            DiagnosticCode::DuplicateId,
            DiagnosticCode::UnknownBlock,
            DiagnosticCode::UnknownPort,
            DiagnosticCode::InvalidPortDirection,
            DiagnosticCode::DanglingRequiredPort,
            DiagnosticCode::UnknownBlueprint,
            DiagnosticCode::RecursiveBlueprint,
            DiagnosticCode::InvalidPortMapping,
            DiagnosticCode::UnreachableBlock,
            DiagnosticCode::DeadEndPath,
            DiagnosticCode::ExpressionTypeError,
            DiagnosticCode::EntitySchemaMismatch,
            DiagnosticCode::UndeclaredLocalVariable,
            DiagnosticCode::UndeclaredGlobalImport,
            DiagnosticCode::UnknownResourcePool,
            DiagnosticCode::UnknownSchedule,
            DiagnosticCode::InvalidQuantity,
            DiagnosticCode::NegativeDuration,
            DiagnosticCode::InvalidCalendarTimestamp,
            DiagnosticCode::UnbalancedSeizeRelease,
            DiagnosticCode::TaskGraphCycle,
            DiagnosticCode::DependencyCycle,
            DiagnosticCode::UnknownSignalChannel,
            DiagnosticCode::StaticDeadlock,
            DiagnosticCode::ZeroTimeCycle,
            DiagnosticCode::UnsafeDynamicMutation,
        ]
    }

    /// Returns the stable machine-readable code string (e.g., `"DES-E101"`).
    pub const fn code_str(self) -> &'static str {
        match self {
            DiagnosticCode::DependencyCycle => "DEPENDENCY_CYCLE",
            DiagnosticCode::UnknownSignalChannel => "UNKNOWN_SIGNAL_CHANNEL",
            DiagnosticCode::DuplicateId => "DES-E101",
            DiagnosticCode::UnknownBlock => "DES-E102",
            DiagnosticCode::UnknownPort => "DES-E103",
            DiagnosticCode::InvalidPortDirection => "DES-E104",
            DiagnosticCode::DanglingRequiredPort => "DES-E105",
            DiagnosticCode::UnknownBlueprint => "DES-E106",
            DiagnosticCode::RecursiveBlueprint => "DES-E107",
            DiagnosticCode::InvalidPortMapping => "DES-E108",
            DiagnosticCode::UnreachableBlock => "DES-W109",
            DiagnosticCode::DeadEndPath => "DES-W110",
            DiagnosticCode::ExpressionTypeError => "DES-E201",
            DiagnosticCode::EntitySchemaMismatch => "DES-E202",
            DiagnosticCode::UndeclaredLocalVariable => "DES-E203",
            DiagnosticCode::UndeclaredGlobalImport => "DES-E204",
            DiagnosticCode::UnknownResourcePool => "DES-E205",
            DiagnosticCode::UnknownSchedule => "DES-E206",
            DiagnosticCode::InvalidQuantity => "DES-E207",
            DiagnosticCode::NegativeDuration => "DES-E208",
            DiagnosticCode::InvalidCalendarTimestamp => "DES-E209",
            DiagnosticCode::UnbalancedSeizeRelease => "DES-W210",
            DiagnosticCode::TaskGraphCycle => "DES-E211",
            DiagnosticCode::StaticDeadlock => "DES-E301",
            DiagnosticCode::ZeroTimeCycle => "DES-E302",
            DiagnosticCode::UnsafeDynamicMutation => "DES-E303",
        }
    }

    /// Returns the default severity associated with this diagnostic code.
    pub const fn default_severity(self) -> Severity {
        match self {
            DiagnosticCode::UnreachableBlock
            | DiagnosticCode::DeadEndPath
            | DiagnosticCode::UnbalancedSeizeRelease => Severity::Warning,
            _ => Severity::Error,
        }
    }

    /// Returns a concise one-line description for documentation and tooling.
    pub const fn summary(self) -> &'static str {
        match self {
            DiagnosticCode::DependencyCycle => "Step completion prerequisites must be acyclic.",
            DiagnosticCode::UnknownSignalChannel => "Signal prerequisite has no producer.",
            DiagnosticCode::DuplicateId => "Duplicate identifier within the same scope.",
            DiagnosticCode::UnknownBlock => "Edge or mapping references a missing block ID.",
            DiagnosticCode::UnknownPort => "Edge or mapping references a missing port name.",
            DiagnosticCode::InvalidPortDirection => "Edge must connect an output port to an input port.",
            DiagnosticCode::DanglingRequiredPort => "A required port has no connected edge.",
            DiagnosticCode::UnknownBlueprint => "Composite block references an undefined blueprint.",
            DiagnosticCode::RecursiveBlueprint => "Composite blueprint expands recursively into itself.",
            DiagnosticCode::InvalidPortMapping => "Blueprint port mapping is invalid or direction-mismatched.",
            DiagnosticCode::UnreachableBlock => "Block cannot be reached from any Source.",
            DiagnosticCode::DeadEndPath => "Non-sink block has no reachable path to any Sink.",
            DiagnosticCode::ExpressionTypeError => "Expression AST contains a type mismatch.",
            DiagnosticCode::EntitySchemaMismatch => "Connected ports declare incompatible entity types.",
            DiagnosticCode::UndeclaredLocalVariable => "Expression or effect references an undeclared local variable.",
            DiagnosticCode::UndeclaredGlobalImport => "Composite accesses a global variable without importing it.",
            DiagnosticCode::UnknownResourcePool => "Reference to an undeclared or unimported resource pool.",
            DiagnosticCode::UnknownSchedule => "Reference to an undeclared availability schedule.",
            DiagnosticCode::InvalidQuantity => "Quantity, capacity, or recipe count must be positive/valid.",
            DiagnosticCode::NegativeDuration => "Constant duration expression evaluates below zero.",
            DiagnosticCode::InvalidCalendarTimestamp => "Calendar anchor or blackout date is invalid.",
            DiagnosticCode::UnbalancedSeizeRelease => "Seize block has no reachable Release for the same pool.",
            DiagnosticCode::TaskGraphCycle => "PERT task graph precedence edges contain a cycle.",
            DiagnosticCode::StaticDeadlock => "Seize requests more units than the pool capacity.",
            DiagnosticCode::ZeroTimeCycle => "Feedback cycle contains no time-advancing block.",
            DiagnosticCode::UnsafeDynamicMutation => "Runtime command violates topology or liveness invariants.",
        }
    }

    /// Returns a concrete default remediation hint for agents.
    pub const fn default_hint(self) -> &'static str {
        match self {
            DiagnosticCode::DependencyCycle => "Break the circular step completion requirement.",
            DiagnosticCode::UnknownSignalChannel => "Reference a channel emitted by a Signal block.",
            DiagnosticCode::DuplicateId => "Rename one of the conflicting identifiers so every ID in scope is unique.",
            DiagnosticCode::UnknownBlock => "Check the block ID spelling or add the missing block before wiring edges.",
            DiagnosticCode::UnknownPort => "Check the block's declared ports and match the exact port name.",
            DiagnosticCode::InvalidPortDirection => "Ensure `from_port` is an `output` port and `to_port` is an `input` port.",
            DiagnosticCode::DanglingRequiredPort => "Connect an edge to the required port or mark it `required: false`.",
            DiagnosticCode::UnknownBlueprint => "Register the blueprint in `model.blueprints` before instantiating it.",
            DiagnosticCode::RecursiveBlueprint => "Break the blueprint cycle so composite expansion forms a DAG.",
            DiagnosticCode::InvalidPortMapping => "Map each external port to an existing internal port with matching direction.",
            DiagnosticCode::UnreachableBlock => "Wire an upstream path from a `Source` or remove the unused block.",
            DiagnosticCode::DeadEndPath => "Connect the block's output path to a downstream `Sink`.",
            DiagnosticCode::ExpressionTypeError => "Fix operand types (for example, use `bool` in guards and numeric/duration in math).",
            DiagnosticCode::EntitySchemaMismatch => "Align `entity_type` declarations on both connected ports or insert a transform `Combiner`/`Splitter`.",
            DiagnosticCode::UndeclaredLocalVariable => "Declare the variable in the owning module's `variables` list before referencing it.",
            DiagnosticCode::UndeclaredGlobalImport => "Add the variable name to the composite blueprint's `global_imports` list.",
            DiagnosticCode::UnknownResourcePool => "Declare the pool in scope or add it to the blueprint's `pool_imports` list.",
            DiagnosticCode::UnknownSchedule => "Declare the schedule in scope or at the model root before binding it.",
            DiagnosticCode::InvalidQuantity => "Use positive integers for capacities, batch sizes, seize/release units, and recipe counts.",
            DiagnosticCode::NegativeDuration => "Ensure duration literals and constants are non-negative integer ticks.",
            DiagnosticCode::InvalidCalendarTimestamp => "Use RFC 3339 UTC timestamps (e.g. `2026-01-05T08:00:00Z`) and `YYYY-MM-DD` blackout dates.",
            DiagnosticCode::UnbalancedSeizeRelease => "Add a reachable `Release` block for the same pool on every normal exit path.",
            DiagnosticCode::TaskGraphCycle => "Break the precedence cycle so `TaskGraphSpec.precedences` forms a DAG.",
            DiagnosticCode::StaticDeadlock => "Increase the `ResourcePool` capacity or reduce `Seize.units`.",
            DiagnosticCode::ZeroTimeCycle => "Insert a `Processor` (or positive delay) inside the feedback cycle.",
            DiagnosticCode::UnsafeDynamicMutation => "Modify the command so port types match and no zero-time cycle is created.",
        }
    }
}

/// A single structured validation finding emitted by `des-validator`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Error)]
#[error("{code_str} [{severity:?}] {path}: {message} (hint: {hint})")]
pub struct Diagnostic {
    /// Typed diagnostic identifier.
    pub code: DiagnosticCode,
    /// Stable string error code (for example, `"DES-E105"`).
    pub code_str: String,
    /// Severity level (`error` or `warning`).
    pub severity: Severity,
    /// Hierarchical module/block/port/expression path where the finding occurred.
    pub path: String,
    /// Human-readable description of the problem.
    pub message: String,
    /// Concrete remediation hint enabling agents to self-correct on the first retry.
    pub hint: String,
}

impl Diagnostic {
    /// Creates a new diagnostic using the code's default severity and hint.
    pub fn new(code: DiagnosticCode, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code,
            code_str: code.code_str().to_string(),
            severity: code.default_severity(),
            path: path.into(),
            message: message.into(),
            hint: code.default_hint().to_string(),
        }
    }

    /// Overrides the remediation hint with context-specific guidance.
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
}

/// Aggregated result returned by static and incremental validation passes.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ValidationReport {
    /// All collected errors and warnings in deterministic discovery order.
    pub diagnostics: Vec<Diagnostic>,
}

impl ValidationReport {
    /// Creates an empty report.
    pub fn new() -> Self {
        Self {
            diagnostics: Vec::new(),
        }
    }

    /// Appends a diagnostic to the report.
    pub fn push(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    /// Returns `true` when zero `Error`-severity diagnostics are present.
    pub fn is_valid(&self) -> bool {
        self.error_count() == 0
    }

    /// Returns the count of `Error`-severity diagnostics.
    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    /// Returns the count of `Warning`-severity diagnostics.
    pub fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count()
    }
}
