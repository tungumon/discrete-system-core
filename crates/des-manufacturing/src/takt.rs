//! Fluent builders for pulsed `TaktLine`, `EndOfLineReworkBay`, and PERT `TaskGraph` constraints.

use des_ir::{
    AccessLockConstraint, BlockHooks, BlockKind, BlockSpec, CarryoverPolicy, CompositeBlueprint,
    EndOfLineReworkSpec, Expr, FailureModelSpec, PortMapping, PortSpec, PrecedenceEdge,
    TaktLineSpec, TaktMode, TaktStationSpec, TaskGraphSpec, TaskSpec, ViolationPolicy,
};

/// Fluent builder for a developer-defined PERT precedence and geometric-lock [`TaskGraphSpec`].
#[derive(Clone, Debug, Default)]
pub struct TaskGraphBuilder {
    spec: TaskGraphSpec,
}

impl TaskGraphBuilder {
    /// Creates an empty `TaskGraphBuilder`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a work package / task assigned to `assigned_station`.
    pub fn task(
        mut self,
        id: impl Into<String>,
        assigned_station: impl Into<String>,
        duration: Expr,
        eligible_stations: Vec<String>,
        can_do_at_eol: bool,
    ) -> Self {
        self.spec.tasks.push(TaskSpec {
            id: id.into(),
            assigned_station: assigned_station.into(),
            duration,
            eligible_stations,
            can_do_at_eol,
        });
        self
    }

    /// Adds a `HardPrecedence` edge (`prerequisite -> dependent`).
    pub fn hard_precedence(
        mut self,
        prerequisite: impl Into<String>,
        dependent: impl Into<String>,
        on_violation: Option<ViolationPolicy>,
    ) -> Self {
        self.spec.precedences.push(PrecedenceEdge {
            prerequisite: prerequisite.into(),
            dependent: dependent.into(),
            on_violation,
        });
        self
    }

    /// Adds a `BlocksAccess` geometric/process lock (`closing_task` locks `target_task`).
    pub fn blocks_access(
        mut self,
        closing_task: impl Into<String>,
        target_task: impl Into<String>,
        on_violation: ViolationPolicy,
    ) -> Self {
        self.spec.access_locks.push(AccessLockConstraint {
            closing_task: closing_task.into(),
            target_task: target_task.into(),
            on_violation,
        });
        self
    }

    /// Finalizes and returns the [`TaskGraphSpec`].
    pub fn build(self) -> TaskGraphSpec {
        self.spec
    }
}

/// Configuration builder for an End-of-Line rework / hospital bay attached to a [`TaktLineBuilder`].
#[derive(Clone, Debug)]
pub struct EndOfLineReworkBay {
    capacity: u32,
    schedule: Option<String>,
}

impl EndOfLineReworkBay {
    /// Creates an End-of-Line rework bay with concurrency `capacity`.
    pub fn new(capacity: u32) -> Self {
        Self {
            capacity,
            schedule: None,
        }
    }

    /// Attaches an availability schedule ID to the rework bay.
    pub fn schedule(mut self, schedule: Option<String>) -> Self {
        self.schedule = schedule;
        self
    }

    /// Finalizes and returns the [`EndOfLineReworkSpec`].
    pub fn build(self) -> EndOfLineReworkSpec {
        EndOfLineReworkSpec {
            capacity: self.capacity,
            schedule: self.schedule,
        }
    }
}

/// Fluent builder for a pulsed `TaktLine` [`CompositeBlueprint`] (and [`TaktLineSpec`]).
#[derive(Clone, Debug)]
pub struct TaktLineBuilder {
    name: String,
    takt_time: u64,
    mode: TaktMode,
    stations: Vec<TaktStationSpec>,
    task_graph: Option<TaskGraphSpec>,
    eol_rework: Option<EndOfLineReworkSpec>,
    exception_port: bool,
    entity_type: Option<String>,
}

impl TaktLineBuilder {
    /// Creates a new `TaktLineBuilder` defaulting to [`TaktMode::StopAndFix`].
    pub fn new(name: impl Into<String>, takt_time: u64) -> Self {
        Self {
            name: name.into(),
            takt_time,
            mode: TaktMode::StopAndFix,
            stations: Vec::new(),
            task_graph: None,
            eol_rework: None,
            exception_port: false,
            entity_type: None,
        }
    }

    /// Configures the line in Stop-and-Fix (reactive Andon) mode.
    pub fn stop_and_fix(mut self) -> Self {
        self.mode = TaktMode::StopAndFix;
        self
    }

    /// Configures the line in Push-Through mode with the given [`CarryoverPolicy`].
    pub fn push_through(mut self, carryover: CarryoverPolicy) -> Self {
        self.mode = TaktMode::PushThrough { carryover };
        self
    }

    /// Appends an ordered station slot to the takt line.
    pub fn station(
        mut self,
        id: impl Into<String>,
        duration: Option<Expr>,
        schedule: Option<String>,
        failures: Vec<FailureModelSpec>,
    ) -> Self {
        self.stations.push(TaktStationSpec {
            id: id.into(),
            duration,
            schedule,
            failures,
        });
        self
    }

    /// Attaches a developer-defined PERT / geometric-constraint [`TaskGraphSpec`].
    pub fn task_graph(mut self, graph: TaskGraphSpec) -> Self {
        self.task_graph = Some(graph);
        self
    }

    /// Attaches an [`EndOfLineReworkBay`] to complete outstanding traveled work.
    pub fn eol_rework(mut self, bay: EndOfLineReworkBay) -> Self {
        self.eol_rework = Some(bay.build());
        self
    }

    /// Exposes an optional `exception` output port for constraint violations / impossible EOL tasks.
    pub fn exception_port(mut self, enabled: bool) -> Self {
        self.exception_port = enabled;
        self
    }

    /// Constrains all boundary ports to `entity_type`.
    pub fn entity_type(mut self, entity_type: Option<String>) -> Self {
        self.entity_type = entity_type;
        self
    }

    /// Returns the underlying [`TaktLineSpec`].
    pub fn build_spec(&self) -> TaktLineSpec {
        TaktLineSpec {
            takt_time: self.takt_time,
            mode: self.mode,
            stations: self.stations.clone(),
            task_graph: self.task_graph.clone(),
            eol_rework: self.eol_rework.clone(),
        }
    }

    /// Compiles this builder into a reusable [`CompositeBlueprint`] exposing `in`, `out`, and optional `exception`.
    pub fn build(self) -> CompositeBlueprint {
        let make_in = |name: &str| {
            let mut p = PortSpec::input(name);
            if let Some(et) = &self.entity_type {
                p = p.with_entity_type(et.clone());
            }
            p
        };
        let make_out = |name: &str| {
            let mut p = PortSpec::output(name);
            if let Some(et) = &self.entity_type {
                p = p.with_entity_type(et.clone());
            }
            p
        };

        let spec = self.build_spec();
        let mut inner_ports = vec![make_in("in"), make_out("out")];
        let mut external_ports = vec![make_in("in"), make_out("out")];
        let mut output_mappings = vec![PortMapping {
            external_port: "out".to_string(),
            internal_block: "takt".to_string(),
            internal_port: "out".to_string(),
        }];

        if self.exception_port {
            let mut ep_in = PortSpec::exception("exception");
            let mut ep_ext = PortSpec::exception("exception");
            if let Some(et) = &self.entity_type {
                ep_in = ep_in.with_entity_type(et.clone());
                ep_ext = ep_ext.with_entity_type(et.clone());
            }
            inner_ports.push(ep_in);
            external_ports.push(ep_ext);
            output_mappings.push(PortMapping {
                external_port: "exception".to_string(),
                internal_block: "takt".to_string(),
                internal_port: "exception".to_string(),
            });
        }

        CompositeBlueprint {
            name: self.name,
            domain: None,
            global_imports: Vec::new(),
            pool_imports: Vec::new(),
            variables: Vec::new(),
            pools: Vec::new(),
            schedules: Vec::new(),
            blocks: vec![BlockSpec {
                id: "takt".to_string(),
                kind: BlockKind::TaktLine(spec),
                ports: inner_ports,
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            }],
            edges: Vec::new(),
            external_ports,
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "takt".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings,
        }
    }
}
