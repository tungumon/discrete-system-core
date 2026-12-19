//! Opaque typed identifiers for simulation kernel entities and graph elements.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Discrete integer simulation timestamp in model tick units.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
pub struct Tick(pub u64);

/// Opaque handle identifying a compiled primitive block in the kernel arena.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
pub struct BlockId(pub u32);

/// Opaque handle identifying a compiled input or output port in the kernel arena.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
pub struct PortId(pub u32);

/// Opaque handle identifying a dynamic edge between two ports.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
pub struct EdgeId(pub u32);

/// Opaque handle identifying a lexically scoped variable slot.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
pub struct VarId(pub u32);

/// Opaque handle identifying a shared resource pool.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
pub struct PoolId(pub u32);

/// Opaque handle identifying an availability schedule controller.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
pub struct ScheduleId(pub u32);

/// Opaque handle identifying a composite module instance in the `ModuleTree`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
pub struct ModuleId(pub u32);

/// Opaque monotonically increasing identifier assigned to each entity.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
pub struct EntityId(pub u64);
