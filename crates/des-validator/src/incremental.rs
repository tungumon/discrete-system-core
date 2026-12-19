//! Incremental runtime validator for dynamic `Connect` topology mutations.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use des_ir::PortDirection;

use crate::diagnostic::{Diagnostic, DiagnosticCode};

#[derive(Clone, Debug)]
struct PortMeta {
    direction: PortDirection,
    entity_type: Option<String>,
}

/// Lightweight snapshot of the active simulation graph used for incremental validation.
#[derive(Clone, Debug, Default)]
pub struct TopologyView {
    zero_time_blocks: BTreeMap<String, bool>,
    ports: BTreeMap<(String, String), PortMeta>,
    adj: BTreeMap<String, BTreeSet<String>>,
}

impl TopologyView {
    /// Creates an empty topology view.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a block and whether it advances simulation time zero ticks (e.g., non-`Processor`).
    pub fn add_block(&mut self, id: impl Into<String>, is_zero_time: bool) {
        self.zero_time_blocks.insert(id.into(), is_zero_time);
    }

    /// Registers a port with its direction and optional entity type constraint.
    pub fn add_port(
        &mut self,
        block: impl Into<String>,
        port: impl Into<String>,
        direction: PortDirection,
        entity_type: Option<String>,
    ) {
        self.ports.insert(
            (block.into(), port.into()),
            PortMeta {
                direction,
                entity_type,
            },
        );
    }

    /// Records an active directed edge between two blocks.
    pub fn add_edge(
        &mut self,
        from_block: impl Into<String>,
        _from_port: impl Into<String>,
        to_block: impl Into<String>,
        _to_port: impl Into<String>,
    ) {
        self.adj
            .entry(from_block.into())
            .or_default()
            .insert(to_block.into());
    }
}

/// Validates that dynamically connecting `(from_block, from_port) -> (to_block, to_port)`
/// preserves port existence, directionality, entity schema compatibility, and zero-time acyclicity.
pub fn validate_dynamic_connect(
    topo: &TopologyView,
    from_block: &str,
    from_port: &str,
    to_block: &str,
    to_port: &str,
) -> Result<(), Diagnostic> {
    let edge_path = format!("{from_block}.{from_port}->{to_block}.{to_port}");

    if !topo.zero_time_blocks.contains_key(from_block) {
        return Err(Diagnostic::new(
            DiagnosticCode::UnknownBlock,
            edge_path,
            format!("Source block '{from_block}' does not exist"),
        ));
    }
    if !topo.zero_time_blocks.contains_key(to_block) {
        return Err(Diagnostic::new(
            DiagnosticCode::UnknownBlock,
            edge_path,
            format!("Target block '{to_block}' does not exist"),
        ));
    }

    let fp = topo
        .ports
        .get(&(from_block.to_string(), from_port.to_string()))
        .ok_or_else(|| {
            Diagnostic::new(
                DiagnosticCode::UnknownPort,
                &edge_path,
                format!("Unknown source port '{from_port}' on block '{from_block}'"),
            )
        })?;
    let tp = topo
        .ports
        .get(&(to_block.to_string(), to_port.to_string()))
        .ok_or_else(|| {
            Diagnostic::new(
                DiagnosticCode::UnknownPort,
                &edge_path,
                format!("Unknown target port '{to_port}' on block '{to_block}'"),
            )
        })?;

    if fp.direction != PortDirection::Output || tp.direction != PortDirection::Input {
        return Err(Diagnostic::new(
            DiagnosticCode::InvalidPortDirection,
            edge_path,
            "Dynamic connect requires an output port wired to an input port",
        ));
    }

    if let (Some(ft), Some(tt)) = (&fp.entity_type, &tp.entity_type) {
        if ft != tt {
            return Err(Diagnostic::new(
                DiagnosticCode::EntitySchemaMismatch,
                edge_path,
                format!("Output port emits '{ft}' but input port expects '{tt}'"),
            ));
        }
    }

    // Check whether adding from_block -> to_block closes a zero-time cycle.
    let from_zero = topo.zero_time_blocks.get(from_block).copied().unwrap_or(false);
    let to_zero = topo.zero_time_blocks.get(to_block).copied().unwrap_or(false);
    if from_zero && to_zero {
        if from_block == to_block {
            return Err(Diagnostic::new(
                DiagnosticCode::ZeroTimeCycle,
                edge_path,
                format!("Self-loop on zero-time block '{from_block}' creates a zero-time cycle"),
            ));
        }
        let mut visited = BTreeSet::new();
        let mut q = VecDeque::new();
        q.push_back(to_block);
        visited.insert(to_block);

        while let Some(curr) = q.pop_front() {
            if curr == from_block {
                return Err(Diagnostic::new(
                    DiagnosticCode::ZeroTimeCycle,
                    edge_path,
                    format!(
                        "Connecting '{from_block}' to '{to_block}' closes a zero-time feedback cycle"
                    ),
                ));
            }
            if let Some(nexts) = topo.adj.get(curr) {
                for next in nexts {
                    if topo.zero_time_blocks.get(next).copied().unwrap_or(false)
                        && visited.insert(next.as_str())
                    {
                        q.push_back(next.as_str());
                    }
                }
            }
        }
    }

    Ok(())
}
