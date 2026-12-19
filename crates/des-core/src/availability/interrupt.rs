//! Unified interrupt policy resolution for shifts, breaks, breakdowns, and capacity preemption.

use des_ir::InterruptPolicy;

/// Action executed on each active job when a block loses availability.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum InterruptAction {
    /// Let in-flight jobs finish before applying unavailability.
    DeferUntilIdle,
    /// Cancel completion event, save remaining ticks, and resume on recovery.
    PauseInPlace,
    /// Cancel completion event, increment `aborted`, and requeue for fresh restart.
    AbortAndRequeue,
    /// Cancel completion event, increment `aborted` & `exceptions`, and route to `exception` port.
    AbortToException,
}

/// Maps an [`InterruptPolicy`] to the concrete kernel action.
pub fn resolve_interrupt(policy: InterruptPolicy) -> InterruptAction {
    match policy {
        InterruptPolicy::FinishCurrent => InterruptAction::DeferUntilIdle,
        InterruptPolicy::PauseAndResume => InterruptAction::PauseInPlace,
        InterruptPolicy::AbortAndRequeue => InterruptAction::AbortAndRequeue,
        InterruptPolicy::AbortToException => InterruptAction::AbortToException,
    }
}
