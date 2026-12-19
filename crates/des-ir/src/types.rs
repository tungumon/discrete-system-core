//! Core scalar value, schema, clock anchor, layout hint, and block state types.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Scalar value stored in variables, entity attributes, and expression literals.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Value {
    /// Signed 64-bit integer value.
    Int(i64),
    /// 64-bit floating-point value.
    Float(f64),
    /// Boolean value.
    Bool(bool),
    /// UTF-8 string value.
    Str(String),
    /// Non-negative duration expressed in integer simulation ticks.
    Duration(u64),
}

/// Static type tag corresponding to [`Value`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    /// Signed 64-bit integer.
    Int,
    /// 64-bit floating-point number.
    Float,
    /// Boolean.
    Bool,
    /// UTF-8 string.
    Str,
    /// Non-negative integer tick duration.
    Duration,
}

impl Value {
    /// Returns the static [`ValueType`] of this value.
    pub fn value_type(&self) -> ValueType {
        match self {
            Value::Int(_) => ValueType::Int,
            Value::Float(_) => ValueType::Float,
            Value::Bool(_) => ValueType::Bool,
            Value::Str(_) => ValueType::Str,
            Value::Duration(_) => ValueType::Duration,
        }
    }
}

/// Physical duration represented by a single integer simulation tick.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TickUnit {
    /// One microsecond per tick.
    Microsecond,
    /// One millisecond per tick.
    #[default]
    Millisecond,
    /// One second per tick.
    Second,
    /// One minute per tick.
    Minute,
    /// One hour per tick.
    Hour,
}

impl TickUnit {
    /// Returns the exact number of milliseconds represented by one tick, or `None` for microseconds.
    pub fn millis_per_tick(self) -> Option<u64> {
        match self {
            TickUnit::Microsecond => None,
            TickUnit::Millisecond => Some(1),
            TickUnit::Second => Some(1_000),
            TickUnit::Minute => Some(60_000),
            TickUnit::Hour => Some(3_600_000),
        }
    }

    /// Returns the exact number of microseconds represented by one tick.
    pub fn micros_per_tick(self) -> u64 {
        match self {
            TickUnit::Microsecond => 1,
            TickUnit::Millisecond => 1_000,
            TickUnit::Second => 1_000_000,
            TickUnit::Minute => 60_000_000,
            TickUnit::Hour => 3_600_000_000,
        }
    }
}

/// Optional wall-clock anchor mapping integer ticks to UTC calendar dates and times.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CalendarAnchor {
    /// RFC 3339 UTC timestamp corresponding to tick `0` (for example, `2026-01-05T08:00:00Z`).
    pub start_utc: String,
    /// Physical time unit represented by each integer tick.
    pub tick_unit: TickUnit,
}

/// Declared attribute schema for an entity type used in static type validation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EntitySchema {
    /// Logical entity type name (for example, `Part`, `Pallet`, or `Frame`).
    pub name: String,
    /// Map of attribute names to their declared static types.
    #[serde(default)]
    pub attributes: BTreeMap<String, ValueType>,
}

/// Optional 2D layout coordinates consumed by Level 2 schematic visualization viewers.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LayoutHint {
    /// Horizontal schematic coordinate.
    pub x: f64,
    /// Vertical schematic coordinate.
    pub y: f64,
}

/// Canonical operational state tracked by blocks for guards, stats, and visualization.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlockStateKind {
    /// Available and ready with no active work.
    Idle,
    /// Actively processing or holding entities.
    Busy,
    /// Holding a completed entity waiting for downstream acceptance.
    Blocked,
    /// Waiting for an upstream entity or required resource unit.
    Starved,
    /// Unavailable due to a breakdown/failure awaiting or undergoing repair.
    Down,
    /// Unavailable due to a scheduled shift end, break, or vacation blackout.
    OffShift,
    /// Explicitly disabled via model configuration or runtime command.
    Disabled,
}
