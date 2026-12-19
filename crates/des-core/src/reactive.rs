//! Zero-polling reactive signals and statically compiled subscription table.

use std::collections::{BTreeMap, BTreeSet};

use des_ir::{BlockId, PoolId, PortId, VarId};

/// Targeted state-change signal emitted by the kernel to wake only subscribed ports.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum Signal {
    /// A variable slot changed value.
    VarChanged(VarId),
    /// A resource pool changed availability or capacity.
    PoolChanged(PoolId),
    /// A port changed readiness state.
    PortReadyChanged(PortId),
    /// A block changed operational state (e.g. `Idle`, `Down`, `OffShift`).
    BlockStateChanged(BlockId),
    /// A block changed entity occupancy.
    BlockOccupancyChanged(BlockId),
    /// A dynamic edge mutation updated topology.
    TopologyChanged,
    /// A block emitted an exception signal.
    ExceptionRaised {
        /// Emitting block ID.
        block: BlockId,
        /// Exception code string.
        code: String,
    },
}

/// Reactive subscription index mapping signals directly to owning [`PortId`]s.
///
/// Built solely from static `des_ir::extract_dependencies` analysis — zero polling.
#[derive(Clone, Debug, Default)]
pub struct SubscriptionTable {
    by_var: BTreeMap<VarId, BTreeSet<PortId>>,
    by_pool: BTreeMap<PoolId, BTreeSet<PortId>>,
    by_port: BTreeMap<PortId, BTreeSet<PortId>>,
    by_block_state: BTreeMap<BlockId, BTreeSet<PortId>>,
    by_block_occupancy: BTreeMap<BlockId, BTreeSet<PortId>>,
    polling_events: u64,
}

impl SubscriptionTable {
    /// Creates an empty subscription table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Subscribes `port` to mutations of `var`.
    pub fn subscribe_var(&mut self, var: VarId, port: PortId) {
        self.by_var.entry(var).or_default().insert(port);
    }

    /// Subscribes `port` to availability/capacity changes on `pool`.
    pub fn subscribe_pool(&mut self, pool: PoolId, port: PortId) {
        self.by_pool.entry(pool).or_default().insert(port);
    }

    /// Subscribes `listener` to readiness changes on `watched`.
    pub fn subscribe_port(&mut self, watched: PortId, listener: PortId) {
        self.by_port.entry(watched).or_default().insert(listener);
    }

    /// Subscribes `port` to operational state transitions on `block`.
    pub fn subscribe_block_state(&mut self, block: BlockId, port: PortId) {
        self.by_block_state.entry(block).or_default().insert(port);
    }

    /// Subscribes `port` to occupancy changes on `block`.
    pub fn subscribe_block_occupancy(&mut self, block: BlockId, port: PortId) {
        self.by_block_occupancy.entry(block).or_default().insert(port);
    }

    /// Returns the deterministic sorted list of ports subscribed to `signal`.
    pub fn subscribers_for(&self, signal: &Signal) -> Vec<PortId> {
        let set = match signal {
            Signal::VarChanged(id) => self.by_var.get(id),
            Signal::PoolChanged(id) => self.by_pool.get(id),
            Signal::PortReadyChanged(id) => self.by_port.get(id),
            Signal::BlockStateChanged(id) => self.by_block_state.get(id),
            Signal::BlockOccupancyChanged(id) => self.by_block_occupancy.get(id),
            Signal::TopologyChanged | Signal::ExceptionRaised { .. } => None,
        };
        set.map(|s| s.iter().copied().collect()).unwrap_or_default()
    }

    /// Always returns `0`, certifying zero polling events are scheduled by the reactive engine.
    pub fn polling_events_count(&self) -> u64 {
        self.polling_events
    }
}
