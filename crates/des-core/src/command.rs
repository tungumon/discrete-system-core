//! Atomic runtime mutation command queue applied cleanly between simulation ticks.

use std::collections::VecDeque;

use des_ir::{EdgeSpec, QueueDiscipline, RoutingPolicy, RuntimeCommandSpec, TransitionPolicy};

/// Typed runtime mutation processed atomically between discrete events.
#[derive(Clone, Debug, PartialEq)]
pub enum RuntimeCommand {
    /// Connect or reactivate an edge (incrementally validated before applying).
    Connect(EdgeSpec),
    /// Disconnect an active edge.
    Disconnect {
        /// Upstream block path or ID.
        from_block: String,
        /// Upstream output port name.
        from_port: String,
        /// Downstream block path or ID.
        to_block: String,
        /// Downstream input port name.
        to_port: String,
        /// Policy applied to waiting/in-flight work.
        transition_policy: TransitionPolicy,
    },
    /// Enable or disable a block.
    SetEnabled {
        /// Target block path or ID.
        block: String,
        /// Target enabled state.
        enabled: bool,
        /// Policy applied when disabling.
        transition_policy: TransitionPolicy,
    },
    /// Resize capacity on a block or resource pool.
    SetCapacity {
        /// Target block path/ID or pool name.
        target: String,
        /// `true` if `target` refers to a `ResourcePool`.
        is_pool: bool,
        /// New unit capacity.
        capacity: u32,
        /// Policy applied when shrinking below active usage.
        transition_policy: TransitionPolicy,
    },
    /// Swap the availability schedule attached to a processor or pool.
    SwapSchedule {
        /// Target block path/ID or pool name.
        target: String,
        /// `true` if `target` refers to a `ResourcePool`.
        is_pool: bool,
        /// Replacement schedule identifier or `None`.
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
        /// Target queue path or ID.
        block: String,
        /// Replacement queue discipline.
        discipline: QueueDiscipline,
    },
}

impl From<RuntimeCommandSpec> for RuntimeCommand {
    fn from(spec: RuntimeCommandSpec) -> Self {
        match spec {
            RuntimeCommandSpec::Connect { edge } => RuntimeCommand::Connect(edge),
            RuntimeCommandSpec::Disconnect {
                from_block,
                from_port,
                to_block,
                to_port,
                transition_policy,
            } => RuntimeCommand::Disconnect {
                from_block,
                from_port,
                to_block,
                to_port,
                transition_policy,
            },
            RuntimeCommandSpec::SetEnabled {
                block,
                enabled,
                transition_policy,
            } => RuntimeCommand::SetEnabled {
                block,
                enabled,
                transition_policy,
            },
            RuntimeCommandSpec::SetCapacity {
                target,
                is_pool,
                capacity,
                transition_policy,
            } => RuntimeCommand::SetCapacity {
                target,
                is_pool,
                capacity,
                transition_policy,
            },
            RuntimeCommandSpec::SwapSchedule {
                target,
                is_pool,
                schedule,
            } => RuntimeCommand::SwapSchedule {
                target,
                is_pool,
                schedule,
            },
            RuntimeCommandSpec::SwapRouting {
                block,
                port,
                routing,
            } => RuntimeCommand::SwapRouting {
                block,
                port,
                routing,
            },
            RuntimeCommandSpec::SwapDiscipline { block, discipline } => {
                RuntimeCommand::SwapDiscipline { block, discipline }
            }
        }
    }
}

/// FIFO queue holding pending runtime mutation commands until the kernel boundary.
#[derive(Clone, Debug, Default)]
pub struct CommandQueue {
    queue: VecDeque<RuntimeCommand>,
}

impl CommandQueue {
    /// Creates an empty command queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enqueues a mutation command to be validated and applied between ticks.
    pub fn push(&mut self, command: RuntimeCommand) {
        self.queue.push_back(command);
    }

    /// Drains all queued commands in FIFO order.
    pub fn drain(&mut self) -> Vec<RuntimeCommand> {
        self.queue.drain(..).collect()
    }

    /// Returns `true` if no commands are waiting.
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}
