//! Encapsulated entity model with lossless container contents and phase lead-time tracking.

use std::collections::BTreeMap;

use des_ir::{EntityId, PoolId, Tick, Value};

/// Operational phase used to decompose entity lead time into value-add, wait, and blocked time.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum EntityPhase {
    /// Actively undergoing processing in a `Processor`.
    ValueAdd,
    /// Waiting in a `Queue`, `Combiner`, or `Seize` waitlist.
    Wait,
    /// Completed at a block but held back waiting for downstream acceptance.
    Blocked,
}

/// Read-only snapshot of an exited entity emitted by a `Sink` block.
#[derive(Clone, Debug, PartialEq)]
pub struct EntitySnapshot {
    /// Unique entity identifier.
    pub id: EntityId,
    /// Logical entity type name.
    pub entity_type: String,
    /// Entity attributes at exit.
    pub attrs: BTreeMap<String, Value>,
    /// Tick when the entity was created.
    pub created_at: Tick,
    /// Tick when the entity exited at the `Sink`.
    pub exited_at: Tick,
    /// Total time spent in value-add processing ticks.
    pub value_add_ticks: u64,
    /// Total time spent waiting in queues/combiners/seize waitlists.
    pub wait_ticks: u64,
    /// Total time spent blocked waiting for downstream acceptance.
    pub blocked_ticks: u64,
}

impl EntitySnapshot {
    /// Returns total end-to-end lead time (`exited_at - created_at`).
    pub fn total_lead_time(&self) -> u64 {
        self.exited_at.0.saturating_sub(self.created_at.0)
    }
}

/// Mutable runtime entity owned exclusively inside the simulation engine.
#[derive(Clone, Debug)]
pub(crate) struct Entity {
    id: EntityId,
    entity_type: String,
    attrs: BTreeMap<String, Value>,
    contents: Vec<Entity>,
    held_resources: Vec<(PoolId, u32)>,
    created_at: Tick,
    phase: EntityPhase,
    phase_started_at: Tick,
    value_add_ticks: u64,
    wait_ticks: u64,
    blocked_ticks: u64,
    entered_block_at: Tick,
}

impl Entity {
    pub(crate) fn new(
        id: EntityId,
        entity_type: impl Into<String>,
        attrs: BTreeMap<String, Value>,
        now: Tick,
    ) -> Self {
        Self {
            id,
            entity_type: entity_type.into(),
            attrs,
            contents: Vec::new(),
            held_resources: Vec::new(),
            created_at: now,
            phase: EntityPhase::Wait,
            phase_started_at: now,
            value_add_ticks: 0,
            wait_ticks: 0,
            blocked_ticks: 0,
            entered_block_at: now,
        }
    }

    pub(crate) fn id(&self) -> EntityId {
        self.id
    }

    pub(crate) fn entity_type(&self) -> &str {
        &self.entity_type
    }

    pub(crate) fn attrs(&self) -> &BTreeMap<String, Value> {
        &self.attrs
    }

    pub(crate) fn set_attr(&mut self, name: impl Into<String>, value: Value) {
        self.attrs.insert(name.into(), value);
    }

    pub(crate) fn set_contents(&mut self, children: Vec<Entity>) {
        self.contents = children;
    }

    pub(crate) fn take_contents(&mut self) -> Vec<Entity> {
        std::mem::take(&mut self.contents)
    }

    #[allow(dead_code)]
    pub(crate) fn record_seize(&mut self, pool: PoolId, units: u32) {
        self.held_resources.push((pool, units));
    }

    #[allow(dead_code)]
    pub(crate) fn record_release(&mut self, pool: PoolId, units: u32) {
        let mut remaining = units;
        self.held_resources.retain_mut(|(p, u)| {
            if *p != pool || remaining == 0 {
                return true;
            }
            if *u <= remaining {
                remaining -= *u;
                false
            } else {
                *u -= remaining;
                remaining = 0;
                true
            }
        });
    }

    pub(crate) fn mark_block_entry(&mut self, now: Tick) {
        self.entered_block_at = now;
    }

    pub(crate) fn entered_block_at(&self) -> Tick {
        self.entered_block_at
    }

    pub(crate) fn transition_phase(&mut self, next: EntityPhase, now: Tick) {
        let dt = now.0.saturating_sub(self.phase_started_at.0);
        match self.phase {
            EntityPhase::ValueAdd => self.value_add_ticks += dt,
            EntityPhase::Wait => self.wait_ticks += dt,
            EntityPhase::Blocked => self.blocked_ticks += dt,
        }
        self.phase = next;
        self.phase_started_at = now;
    }

    pub(crate) fn snapshot_at_exit(mut self, now: Tick) -> EntitySnapshot {
        self.transition_phase(EntityPhase::Wait, now);
        EntitySnapshot {
            id: self.id,
            entity_type: self.entity_type,
            attrs: self.attrs,
            created_at: self.created_at,
            exited_at: now,
            value_add_ticks: self.value_add_ticks,
            wait_ticks: self.wait_ticks,
            blocked_ticks: self.blocked_ticks,
        }
    }
}
