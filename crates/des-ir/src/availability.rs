//! Schedule, breakdown/failure, transition, and interruption policy IR types.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::expr::Expr;

/// Policy controlling in-flight entities or resource holders during capacity shrink or disconnect.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransitionPolicy {
    /// Reject new arrivals while allowing in-flight work to finish naturally.
    #[default]
    Drain,
    /// Immediately interrupt in-flight work using the block's [`InterruptPolicy`].
    Preempt,
}

/// Policy applied when an active block loses availability due to a breakdown, break, or preemption.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InterruptPolicy {
    /// Complete the current entity before transitioning to `off_shift` or `down`.
    FinishCurrent,
    /// Freeze remaining processing time and resume cleanly once availability returns.
    #[default]
    PauseAndResume,
    /// Abort current work and push the entity back to the block's input waiting buffer.
    AbortAndRequeue,
    /// Abort current work and emit the entity out through the block's `exception` output port.
    AbortToException,
}

/// Day of week used by recurring shift and break schedule rules.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Weekday {
    /// Monday.
    Mon,
    /// Tuesday.
    Tue,
    /// Wednesday.
    Wed,
    /// Thursday.
    Thu,
    /// Friday.
    Fri,
    /// Saturday.
    Sat,
    /// Sunday.
    Sun,
}

/// Single rule inside a [`ScheduleSpec`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduleRule {
    /// Recurring weekly active shift with optional staffing/capacity override.
    WeeklyShift {
        /// Days of the week on which the shift applies.
        days: Vec<Weekday>,
        /// Shift start time in minutes after midnight UTC (`0..=1440`).
        start_minute: u16,
        /// Shift end time in minutes after midnight UTC (`0..=1440`).
        end_minute: u16,
        /// Optional capacity override while this shift is active.
        #[serde(default)]
        capacity: Option<u32>,
    },
    /// Recurring weekly intra-shift break forcing unavailability.
    WeeklyBreak {
        /// Days of the week on which the break applies.
        days: Vec<Weekday>,
        /// Break start time in minutes after midnight UTC (`0..=1440`).
        start_minute: u16,
        /// Break end time in minutes after midnight UTC (`0..=1440`).
        end_minute: u16,
    },
    /// Full-day holiday or vacation blackout date in `YYYY-MM-DD` format (UTC).
    BlackoutDate {
        /// ISO calendar date (`YYYY-MM-DD`).
        date: String,
    },
    /// Explicit tick interval `[start_tick, end_tick)` during which availability is off.
    BlackoutRange {
        /// Inclusive start tick.
        start_tick: u64,
        /// Exclusive end tick.
        end_tick: u64,
    },
    /// Tick-relative repeating active/off cycle usable without a [`crate::CalendarAnchor`].
    PeriodicInterval {
        /// Duration of the active portion in ticks.
        active_ticks: u64,
        /// Duration of the off-shift portion in ticks.
        off_ticks: u64,
        /// Phase offset applied from tick `0`.
        #[serde(default)]
        offset_ticks: u64,
    },
}

/// Composable event-driven availability schedule for processors and resource pools.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScheduleSpec {
    /// Unique identifier within the declaring scope.
    pub id: String,
    /// Layered shift, break, blackout, and interval rules.
    pub rules: Vec<ScheduleRule>,
    /// Availability when no shift or periodic rule covers a tick.
    #[serde(default)]
    pub default_available: bool,
}

/// Mechanism that triggers a breakdown event in a [`FailureModelSpec`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FailureTrigger {
    /// Time between failures measured on the simulation wall clock.
    CalendarTime {
        /// Expression yielding ticks until the next failure.
        mtbf: Expr,
    },
    /// Time between failures accumulated only while the block is actively busy.
    BusyTime {
        /// Expression yielding busy ticks until the next failure.
        mtbf: Expr,
    },
    /// Number of completed cycles between failures.
    CycleCount {
        /// Expression yielding integer completed cycles until the next failure.
        cycles_between_failures: Expr,
    },
}

/// Composable breakdown and repair controller attached to a `Processor` or `ResourcePool`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FailureModelSpec {
    /// Unique failure model identifier on its owner block or pool.
    pub id: String,
    /// Trigger governing when breakdowns occur.
    pub trigger: FailureTrigger,
    /// Dynamic expression yielding repair duration in ticks once repair begins.
    pub mttr: Expr,
    /// Optional maintenance `ResourcePool` name that must be seized before repair starts.
    #[serde(default)]
    pub maintenance_pool: Option<String>,
    /// Units required from `maintenance_pool` when specified.
    #[serde(default = "default_one")]
    pub maintenance_units: u32,
}

fn default_one() -> u32 {
    1
}
