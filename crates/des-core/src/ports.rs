//! Encapsulated port graph and offer/accept backpressure handshake.

use des_ir::{BlockId, EdgeId, PortDirection, PortId};

/// Result of an `OutputPort` offering an entity to an `InputPort`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum HandshakeResult {
    /// Downstream port accepted the transfer immediately.
    Accepted,
    /// Downstream port is connected but currently unready (full or guard false).
    Blocked,
    /// No active edge connects the two ports.
    Disconnected,
}

#[derive(Clone, Debug)]
struct PortEntry {
    block: BlockId,
    name: String,
    direction: PortDirection,
    entity_type: Option<String>,
    ready: bool,
    outgoing: Vec<EdgeId>,
    incoming: Vec<EdgeId>,
}

#[derive(Clone, Debug)]
struct EdgeEntry {
    from: PortId,
    to: PortId,
    active: bool,
    contract: Option<des_ir::BoundaryContract>,
}

/// Private dense graph owning all ports and dynamic directed edges.
#[derive(Clone, Debug, Default)]
pub struct PortGraph {
    ports: Vec<PortEntry>,
    edges: Vec<EdgeEntry>,
}

impl PortGraph {
    /// Creates an empty port graph.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a new port and returns its opaque [`PortId`].
    pub fn add_port(
        &mut self,
        block: BlockId,
        name: impl Into<String>,
        direction: PortDirection,
        entity_type: Option<String>,
    ) -> PortId {
        let id = PortId(self.ports.len() as u32);
        self.ports.push(PortEntry {
            block,
            name: name.into(),
            direction,
            entity_type,
            ready: true,
            outgoing: Vec::new(),
            incoming: Vec::new(),
        });
        id
    }

    /// Connects or reactivates a directed edge between `from` and `to`.
    pub fn connect(&mut self, from: PortId, to: PortId, active: bool) -> EdgeId {
        if let Some((idx, existing)) = self
            .edges
            .iter_mut()
            .enumerate()
            .find(|(_, e)| e.from == from && e.to == to)
        {
            existing.active = active;
            return EdgeId(idx as u32);
        }
        let id = EdgeId(self.edges.len() as u32);
        self.edges.push(EdgeEntry {
            from,
            to,
            active,
            contract: None,
        });
        if let Some(p) = self.ports.get_mut(from.0 as usize) {
            p.outgoing.push(id);
        }
        if let Some(p) = self.ports.get_mut(to.0 as usize) {
            p.incoming.push(id);
        }
        id
    }

    pub(crate) fn set_boundary_contract(
        &mut self,
        edge: EdgeId,
        contract: &des_ir::BoundaryContract,
    ) {
        if let Some(entry) = self.edges.get_mut(edge.0 as usize) {
            entry.contract = Some(contract.clone());
        }
    }

    pub(crate) fn boundary_contract(
        &self,
        from: PortId,
        to: PortId,
    ) -> Option<&des_ir::BoundaryContract> {
        self.ports
            .get(from.0 as usize)?
            .outgoing
            .iter()
            .find_map(|id| {
                let edge = self.edges.get(id.0 as usize)?;
                (edge.to == to).then_some(edge.contract.as_ref()).flatten()
            })
    }

    /// Deactivates an active edge between `from` and `to`.
    pub fn disconnect(&mut self, from: PortId, to: PortId) -> bool {
        if let Some(existing) = self
            .edges
            .iter_mut()
            .find(|e| e.from == from && e.to == to && e.active)
        {
            existing.active = false;
            return true;
        }
        false
    }

    /// Updates readiness of `port` and returns `true` if readiness changed.
    pub fn set_ready(&mut self, port: PortId, ready: bool) -> bool {
        if let Some(p) = self.ports.get_mut(port.0 as usize) {
            if p.ready != ready {
                p.ready = ready;
                return true;
            }
        }
        false
    }

    /// Returns whether `port` is currently ready.
    pub fn is_ready(&self, port: PortId) -> bool {
        self.ports.get(port.0 as usize).map(|p| p.ready).unwrap_or(false)
    }

    /// Returns the owning [`BlockId`] of `port`.
    pub fn owner(&self, port: PortId) -> Option<BlockId> {
        self.ports.get(port.0 as usize).map(|p| p.block)
    }

    /// Returns the port name.
    pub fn name(&self, port: PortId) -> Option<&str> {
        self.ports.get(port.0 as usize).map(|p| p.name.as_str())
    }

    /// Returns the port direction.
    pub fn direction(&self, port: PortId) -> Option<PortDirection> {
        self.ports.get(port.0 as usize).map(|p| p.direction)
    }

    /// Returns the optional entity type constraint of `port`.
    pub fn entity_type(&self, port: PortId) -> Option<&str> {
        self.ports
            .get(port.0 as usize)
            .and_then(|p| p.entity_type.as_deref())
    }

    /// Returns active outgoing target `(EdgeId, PortId)` pairs from `from`.
    pub fn active_targets(&self, from: PortId) -> Vec<(EdgeId, PortId)> {
        let Some(p) = self.ports.get(from.0 as usize) else {
            return Vec::new();
        };
        p.outgoing
            .iter()
            .filter_map(|eid| {
                let e = self.edges.get(eid.0 as usize)?;
                if e.active {
                    Some((*eid, e.to))
                } else {
                    None
                }
            })
            .collect()
    }

    /// Returns all outgoing `(active, PortId)` target pairs from `from`.
    pub fn all_targets(&self, from: PortId) -> Vec<(bool, PortId)> {
        let Some(p) = self.ports.get(from.0 as usize) else {
            return Vec::new();
        };
        p.outgoing
            .iter()
            .filter_map(|eid| {
                let e = self.edges.get(eid.0 as usize)?;
                Some((e.active, e.to))
            })
            .collect()
    }

    /// Returns active incoming source `PortId`s feeding `to`.
    pub fn active_sources(&self, to: PortId) -> Vec<PortId> {
        let Some(p) = self.ports.get(to.0 as usize) else {
            return Vec::new();
        };
        p.incoming
            .iter()
            .filter_map(|eid| {
                let e = self.edges.get(eid.0 as usize)?;
                if e.active {
                    Some(e.from)
                } else {
                    None
                }
            })
            .collect()
    }

    /// Executes an explicit `OutputPort` -> `InputPort` offer/accept check.
    pub fn offer(&self, from: PortId, to: PortId) -> HandshakeResult {
        let connected = self
            .edges
            .iter()
            .any(|e| e.from == from && e.to == to && e.active);
        if !connected {
            return HandshakeResult::Disconnected;
        }
        if self.is_ready(to) {
            HandshakeResult::Accepted
        } else {
            HandshakeResult::Blocked
        }
    }
}
