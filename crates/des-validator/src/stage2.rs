//! Stage 2 semantic validation: types, scopes, explicit global imports, calendars, and resource balance.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use chrono::{DateTime, NaiveDate};
use des_ir::{
    BinaryOp, BlockKind, BlockSpec, DependencyExpr, Effect, Expr, FailureTrigger, ModelIR,
    RoutingPolicy, ScheduleRule, UnaryOp, Value, ValueType, VarScope,
};

use crate::diagnostic::{Diagnostic, DiagnosticCode, ValidationReport};
use crate::stage1::{flatten_for_reachability, FlatBlock};

struct ScopeEnv<'a> {
    scope_name: &'a str,
    is_root: bool,
    local_vars: BTreeMap<&'a str, ValueType>,
    global_vars: BTreeMap<&'a str, ValueType>,
    global_imports: BTreeSet<&'a str>,
    pools: BTreeSet<&'a str>,
    schedules: BTreeSet<&'a str>,
}

/// Runs Stage 2 semantic checks across the model root, blueprints, and flattened paths.
pub(crate) fn run_stage2(model: &ModelIR, report: &mut ValidationReport) {
    let dependency_scopes = if model.dependencies.is_empty()
        || report
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::RecursiveBlueprint)
    {
        BTreeMap::new()
    } else {
        let mut scopes = BTreeMap::new();
        collect_dependency_scopes(model, &model.blocks, "", None, &mut scopes);
        scopes
    };
    // Validate calendar anchor timestamp.
    if let Some(anchor) = &model.calendar_anchor {
        if DateTime::parse_from_rfc3339(&anchor.start_utc).is_err() {
            report.push(Diagnostic::new(
                DiagnosticCode::InvalidCalendarTimestamp,
                "root.calendar_anchor.start_utc",
                format!("Invalid RFC 3339 UTC timestamp '{}'", anchor.start_utc),
            ));
        }
    }

    let root_vars: BTreeMap<&str, ValueType> = model
        .variables
        .iter()
        .map(|v| (v.name.as_str(), v.var_type))
        .collect();
    let root_pools: BTreeSet<&str> = model.pools.iter().map(|p| p.name.as_str()).collect();
    let root_schedules: BTreeSet<&str> = model.schedules.iter().map(|s| s.id.as_str()).collect();

    // Validate variable initializers and schedules at root.
    for v in &model.variables {
        if v.initial.value_type() != v.var_type {
            report.push(Diagnostic::new(
                DiagnosticCode::ExpressionTypeError,
                format!("root.var.{}", v.name),
                format!(
                    "Variable '{}' declared as {:?} but initialized with {:?}",
                    v.name,
                    v.var_type,
                    v.initial.value_type()
                ),
            ));
        }
    }
    validate_schedules("root", &model.schedules, report);

    let root_env = ScopeEnv {
        scope_name: "root",
        is_root: true,
        local_vars: root_vars.clone(),
        global_vars: root_vars.clone(),
        global_imports: root_vars.keys().copied().collect(),
        pools: root_pools.clone(),
        schedules: root_schedules.clone(),
    };

    for p in &model.pools {
        if let Some(sched) = &p.schedule {
            if !root_env.schedules.contains(sched.as_str()) {
                report.push(Diagnostic::new(
                    DiagnosticCode::UnknownSchedule,
                    format!("root.pool.{}.schedule", p.name),
                    format!("Resource pool '{}' references unknown schedule '{sched}'", p.name),
                ));
            }
        }
        for f in &p.failures {
            validate_failure(&root_env, &format!("root.pool.{}.{}", p.name, f.id), f, report);
        }
    }
    validate_blocks_and_edges("root", &model.blocks, &model.edges, &root_env, report);
    check_dependency_guards(model, &dependency_scopes, None, &root_env, report);

    // Validate each composite blueprint in its own isolated lexical scope.
    for (bp_name, bp) in &model.blueprints {
        let scope_path = format!("blueprint:{bp_name}");
        for v in &bp.variables {
            if v.initial.value_type() != v.var_type {
                report.push(Diagnostic::new(
                    DiagnosticCode::ExpressionTypeError,
                    format!("{scope_path}.var.{}", v.name),
                    format!(
                        "Variable '{}' declared as {:?} but initialized with {:?}",
                        v.name,
                        v.var_type,
                        v.initial.value_type()
                    ),
                ));
            }
        }
        validate_schedules(&scope_path, &bp.schedules, report);

        let local_vars: BTreeMap<&str, ValueType> = bp
            .variables
            .iter()
            .map(|v| (v.name.as_str(), v.var_type))
            .collect();
        let global_imports: BTreeSet<&str> =
            bp.global_imports.iter().map(|s| s.as_str()).collect();
        let mut pools: BTreeSet<&str> = bp.pools.iter().map(|p| p.name.as_str()).collect();
        for imported in &bp.pool_imports {
            if root_pools.contains(imported.as_str()) {
                pools.insert(imported.as_str());
            } else {
                report.push(Diagnostic::new(
                    DiagnosticCode::UnknownResourcePool,
                    format!("{scope_path}.pool_imports.{imported}"),
                    format!("Blueprint '{bp_name}' imports unknown global pool '{imported}'"),
                ));
            }
        }
        let mut schedules = root_schedules.clone();
        for s in &bp.schedules {
            schedules.insert(s.id.as_str());
        }

        let bp_env = ScopeEnv {
            scope_name: &scope_path,
            is_root: false,
            local_vars,
            global_vars: root_vars.clone(),
            global_imports,
            pools,
            schedules,
        };

        for p in &bp.pools {
            if let Some(sched) = &p.schedule {
                if !bp_env.schedules.contains(sched.as_str()) {
                    report.push(Diagnostic::new(
                        DiagnosticCode::UnknownSchedule,
                        format!("{scope_path}.pool.{}.schedule", p.name),
                        format!("Resource pool '{}' references unknown schedule '{sched}'", p.name),
                    ));
                }
            }
            for f in &p.failures {
                validate_failure(&bp_env, &format!("{scope_path}.pool.{}.{}", p.name, f.id), f, report);
            }
        }
        validate_blocks_and_edges(&scope_path, &bp.blocks, &bp.edges, &bp_env, report);
        check_dependency_guards(model, &dependency_scopes, Some(bp_name), &bp_env, report);
    }

    // Check Seize/Release balance on the flattened graph when blueprints are acyclic.
    let has_bp_cycle = report
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::RecursiveBlueprint);
    if !has_bp_cycle {
        let (flat_blocks, flat_edges) = flatten_for_reachability(model);
        check_seize_release_balance(model, &flat_blocks, &flat_edges, report);
        check_dependency_references(model, &dependency_scopes, &flat_blocks, report);
    }
}

fn collect_dependency_scopes<'a>(
    model: &'a ModelIR,
    blocks: &'a [BlockSpec],
    prefix: &str,
    scope: Option<&'a str>,
    scopes: &mut BTreeMap<String, Option<&'a str>>,
) {
    for block in blocks {
        let path = if prefix.is_empty() {
            block.id.clone()
        } else {
            format!("{prefix}/{}", block.id)
        };
        if let BlockKind::Composite { blueprint } = &block.kind {
            scopes.insert(path.clone(), Some(blueprint));
            if let Some(bp) = model.blueprints.get(blueprint) {
                collect_dependency_scopes(model, &bp.blocks, &path, Some(blueprint), scopes);
            }
        } else {
            scopes.insert(path, scope);
        }
    }
}

fn check_dependency_guards(
    model: &ModelIR,
    scopes: &BTreeMap<String, Option<&str>>,
    scope: Option<&str>,
    env: &ScopeEnv<'_>,
    report: &mut ValidationReport,
) {
    for rule in model
        .dependencies
        .iter()
        .filter(|rule| scopes.get(&rule.target) == Some(&scope))
    {
        rule.requires.visit(&mut |expr| {
            if let DependencyExpr::ExprGuard { expr } = expr {
                check_bool_expr(
                    env,
                    &format!("dependencies.{}.requires", rule.id),
                    expr,
                    report,
                );
            }
        });
    }
}

fn check_dependency_references(
    model: &ModelIR,
    scopes: &BTreeMap<String, Option<&str>>,
    blocks: &[FlatBlock],
    report: &mut ValidationReport,
) {
    let channels: BTreeSet<_> = blocks
        .iter()
        .filter_map(|block| match &block.spec.kind {
            BlockKind::Signal { channel, .. } => Some(channel.as_str()),
            _ => None,
        })
        .collect();
    let mut ids = BTreeSet::new();
    for rule in &model.dependencies {
        let location = format!("dependencies.{}", rule.id);
        if !ids.insert(&rule.id) {
            report.push(Diagnostic::new(
                DiagnosticCode::DuplicateId,
                &location,
                "Duplicate dependency rule ID",
            ));
        }
        if !scopes.contains_key(&rule.target) {
            report.push(Diagnostic::new(
                DiagnosticCode::UnknownBlock,
                &location,
                format!("Unknown dependency target '{}'", rule.target),
            ));
        }
        rule.requires.visit(&mut |expr| {
            let (code, message) = match expr {
                DependencyExpr::StepCompleted { path } | DependencyExpr::ConflictsWith { path }
                    if !scopes.contains_key(path) =>
                {
                    (
                        DiagnosticCode::UnknownBlock,
                        format!("Unknown prerequisite path '{path}'"),
                    )
                }
                DependencyExpr::SignalReceived { channel }
                    if !channels.contains(channel.as_str()) =>
                {
                    (
                        DiagnosticCode::UnknownSignalChannel,
                        format!("No producer for signal channel '{channel}'"),
                    )
                }
                DependencyExpr::AtLeast { k, of } if *k == 0 || *k as usize > of.len() => (
                    DiagnosticCode::InvalidQuantity,
                    format!("Threshold {k} must be between 1 and {}", of.len()),
                ),
                _ => return,
            };
            report.push(Diagnostic::new(code, &location, message));
        });
    }
}

fn validate_schedules(scope_path: &str, schedules: &[des_ir::ScheduleSpec], report: &mut ValidationReport) {
    for sched in schedules {
        for (idx, rule) in sched.rules.iter().enumerate() {
            match rule {
                ScheduleRule::BlackoutDate { date } => {
                    if NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err() {
                        report.push(Diagnostic::new(
                            DiagnosticCode::InvalidCalendarTimestamp,
                            format!("{scope_path}.schedule.{}.rule[{idx}]", sched.id),
                            format!("Invalid blackout date '{date}'; expected YYYY-MM-DD"),
                        ));
                    }
                }
                ScheduleRule::BlackoutRange { start_tick, end_tick } if end_tick <= start_tick => {
                    report.push(Diagnostic::new(
                        DiagnosticCode::InvalidQuantity,
                        format!("{scope_path}.schedule.{}.rule[{idx}]", sched.id),
                        "BlackoutRange end_tick must be greater than start_tick",
                    ));
                }
                ScheduleRule::WeeklyShift {
                    start_minute,
                    end_minute,
                    capacity,
                    ..
                } => {
                    if *start_minute > 1440 || *end_minute > 1440 || start_minute == end_minute {
                        report.push(Diagnostic::new(
                            DiagnosticCode::InvalidQuantity,
                            format!("{scope_path}.schedule.{}.rule[{idx}]", sched.id),
                            "WeeklyShift minutes must be in 0..=1440 and start_minute != end_minute",
                        ));
                    }
                    if *capacity == Some(0) {
                        report.push(Diagnostic::new(
                            DiagnosticCode::InvalidQuantity,
                            format!("{scope_path}.schedule.{}.rule[{idx}]", sched.id),
                            "WeeklyShift capacity override must be positive",
                        ));
                    }
                }
                ScheduleRule::WeeklyBreak {
                    start_minute,
                    end_minute,
                    ..
                } if *start_minute > 1440 || *end_minute > 1440 || start_minute == end_minute => {
                    report.push(Diagnostic::new(
                        DiagnosticCode::InvalidQuantity,
                        format!("{scope_path}.schedule.{}.rule[{idx}]", sched.id),
                        "WeeklyBreak minutes must be in 0..=1440 and start_minute != end_minute",
                    ));
                }
                ScheduleRule::PeriodicInterval {
                    active_ticks,
                    off_ticks,
                    ..
                } if *active_ticks == 0 || *off_ticks == 0 => {
                    report.push(Diagnostic::new(
                        DiagnosticCode::InvalidQuantity,
                        format!("{scope_path}.schedule.{}.rule[{idx}]", sched.id),
                        "PeriodicInterval active_ticks and off_ticks must both be positive",
                    ));
                }
                _ => {}
            }
        }
    }
}

fn validate_failure(
    env: &ScopeEnv<'_>,
    path: &str,
    failure: &des_ir::FailureModelSpec,
    report: &mut ValidationReport,
) {
    match &failure.trigger {
        FailureTrigger::CalendarTime { mtbf } | FailureTrigger::BusyTime { mtbf } => {
            check_duration_expr(env, &format!("{path}.mtbf"), mtbf, report);
        }
        FailureTrigger::CycleCount {
            cycles_between_failures,
        } => {
            if let Some(ty) = check_expr(env, &format!("{path}.cycles_between_failures"), cycles_between_failures, report) {
                if !is_numeric(ty) {
                    report.push(Diagnostic::new(
                        DiagnosticCode::ExpressionTypeError,
                        format!("{path}.cycles_between_failures"),
                        format!("Expected numeric expression for cycle count, found {ty:?}"),
                    ));
                }
            }
        }
    }
    check_duration_expr(env, &format!("{path}.mttr"), &failure.mttr, report);
    if let Some(pool) = &failure.maintenance_pool {
        if !env.pools.contains(pool.as_str()) {
            report.push(Diagnostic::new(
                DiagnosticCode::UnknownResourcePool,
                format!("{path}.maintenance_pool"),
                format!("Failure model '{}' references unknown maintenance pool '{pool}'", failure.id),
            ));
        }
        if failure.maintenance_units == 0 {
            report.push(Diagnostic::new(
                DiagnosticCode::InvalidQuantity,
                format!("{path}.maintenance_units"),
                "maintenance_units must be at least 1",
            ));
        }
    }
}

fn validate_blocks_and_edges(
    scope_path: &str,
    blocks: &[BlockSpec],
    edges: &[des_ir::EdgeSpec],
    env: &ScopeEnv<'_>,
    report: &mut ValidationReport,
) {
    let mut port_types: BTreeMap<(&str, &str), Option<&str>> = BTreeMap::new();

    for block in blocks {
        let bpath = format!("{scope_path}.{}", block.id);
        match &block.kind {
            BlockKind::Source {
                interarrival,
                batch_size,
                initial_attrs,
                ..
            } => {
                check_duration_expr(env, &format!("{bpath}.interarrival"), interarrival, report);
                if *batch_size == 0 {
                    report.push(Diagnostic::new(
                        DiagnosticCode::InvalidQuantity,
                        format!("{bpath}.batch_size"),
                        "Source batch_size must be at least 1",
                    ));
                }
                for (attr, expr) in initial_attrs {
                    check_expr(env, &format!("{bpath}.attr.{attr}"), expr, report);
                }
            }
            BlockKind::Queue {
                capacity, timeout, ..
            } => {
                if *capacity == Some(0) {
                    report.push(Diagnostic::new(
                        DiagnosticCode::InvalidQuantity,
                        format!("{bpath}.capacity"),
                        "Queue capacity must be positive when bounded",
                    ));
                }
                if let Some(t_expr) = timeout {
                    check_duration_expr(env, &format!("{bpath}.timeout"), t_expr, report);
                    let has_exc = block
                        .ports
                        .iter()
                        .any(|p| p.direction == des_ir::PortDirection::Output && p.is_exception);
                    if !has_exc {
                        report.push(Diagnostic::new(
                            DiagnosticCode::UnknownPort,
                            format!("{bpath}.ports"),
                            "Queue with timeout must declare an exception output port (is_exception: true)",
                        ));
                    }
                }
            }
            BlockKind::Processor {
                capacity,
                duration,
                schedule,
                failures,
                ..
            } => {
                if *capacity == 0 {
                    report.push(Diagnostic::new(
                        DiagnosticCode::InvalidQuantity,
                        format!("{bpath}.capacity"),
                        "Processor capacity must be at least 1",
                    ));
                }
                check_duration_expr(env, &format!("{bpath}.duration"), duration, report);
                if let Some(sched) = schedule {
                    if !env.schedules.contains(sched.as_str()) {
                        report.push(Diagnostic::new(
                            DiagnosticCode::UnknownSchedule,
                            format!("{bpath}.schedule"),
                            format!("Processor '{}' references unknown schedule '{sched}'", block.id),
                        ));
                    }
                }
                for f in failures {
                    validate_failure(env, &format!("{bpath}.failure.{}", f.id), f, report);
                }
            }
            BlockKind::Combiner { recipe, .. } => {
                if recipe.is_empty() {
                    report.push(Diagnostic::new(
                        DiagnosticCode::InvalidQuantity,
                        format!("{bpath}.recipe"),
                        "Combiner recipe must specify at least one input port",
                    ));
                }
                for (port, count) in recipe {
                    if *count == 0 {
                        report.push(Diagnostic::new(
                            DiagnosticCode::InvalidQuantity,
                            format!("{bpath}.recipe.{port}"),
                            format!("Combiner recipe quantity for port '{port}' must be positive"),
                        ));
                    }
                    let is_input_port = block
                        .ports
                        .iter()
                        .any(|p| p.name == *port && p.direction == des_ir::PortDirection::Input);
                    if !is_input_port {
                        report.push(Diagnostic::new(
                            DiagnosticCode::UnknownPort,
                            format!("{bpath}.recipe.{port}"),
                            format!("Combiner recipe references missing input port '{port}'"),
                        ));
                    }
                }
            }
            BlockKind::Splitter { mode } => {
                if let des_ir::SplitterMode::Disassemble { outputs, .. } = mode {
                    for out in outputs {
                        if out.count == 0 {
                            report.push(Diagnostic::new(
                                DiagnosticCode::InvalidQuantity,
                                format!("{bpath}.outputs.{}", out.port),
                                "Disassemble output count must be at least 1",
                            ));
                        }
                    }
                }
            }
            BlockKind::Seize { pool, units, .. } => {
                if !env.pools.contains(pool.as_str()) {
                    report.push(Diagnostic::new(
                        DiagnosticCode::UnknownResourcePool,
                        format!("{bpath}.pool"),
                        format!("Seize block '{}' references unknown pool '{pool}'", block.id),
                    ));
                }
                if *units == 0 {
                    report.push(Diagnostic::new(
                        DiagnosticCode::InvalidQuantity,
                        format!("{bpath}.units"),
                        "Seize units must be at least 1",
                    ));
                }
            }
            BlockKind::Release { pool, units } => {
                if !env.pools.contains(pool.as_str()) {
                    report.push(Diagnostic::new(
                        DiagnosticCode::UnknownResourcePool,
                        format!("{bpath}.pool"),
                        format!("Release block '{}' references unknown pool '{pool}'", block.id),
                    ));
                }
                if *units == 0 {
                    report.push(Diagnostic::new(
                        DiagnosticCode::InvalidQuantity,
                        format!("{bpath}.units"),
                        "Release units must be at least 1",
                    ));
                }
            }
            BlockKind::TaktLine(spec) => {
                validate_takt_line(env, &bpath, block, spec, report);
            }
            BlockKind::Action { duration, effects } => {
                if let Some(duration) = duration {
                    check_duration_expr(env, &format!("{bpath}.duration"), duration, report);
                }
                for (i, effect) in effects.iter().enumerate() {
                    check_effect(env, &format!("{bpath}.effects[{i}]"), effect, report);
                }
            }
            BlockKind::Decision { branches, .. } => {
                for (i, branch) in branches.iter().enumerate() {
                    check_bool_expr(
                        env,
                        &format!("{bpath}.branches[{i}]"),
                        &branch.condition,
                        report,
                    );
                }
            }
            BlockKind::Signal {
                channel,
                correlation_key,
                payload,
                delivery_latency,
            } => {
                check_channel(env, &bpath, channel, correlation_key.as_ref(), report);
                for (name, value) in payload {
                    check_expr(env, &format!("{bpath}.payload.{name}"), value, report);
                }
                if let Some(latency) = delivery_latency {
                    check_duration_expr(env, &format!("{bpath}.delivery_latency"), latency, report);
                }
            }
            BlockKind::Await {
                channel,
                correlation_key,
                timeout,
                ..
            } => {
                check_channel(env, &bpath, channel, correlation_key.as_ref(), report);
                if let Some(timeout) = timeout {
                    check_duration_expr(env, &format!("{bpath}.timeout"), timeout, report);
                }
            }
            BlockKind::Sink | BlockKind::Composite { .. } => {}
        }

        for port in &block.ports {
            port_types.insert((block.id.as_str(), port.name.as_str()), port.entity_type.as_deref());
            if let Some(guard) = &port.guard {
                let ppath = format!("{bpath}.{}.guard", port.name);
                if let Some(ty) = check_expr(env, &ppath, guard, report) {
                    if ty != ValueType::Bool {
                        report.push(Diagnostic::new(
                            DiagnosticCode::ExpressionTypeError,
                            ppath,
                            format!("Guard expression must return Bool, found {ty:?}"),
                        ));
                    }
                }
            }
            if let Some(RoutingPolicy::Conditional { routes, .. }) = &port.routing {
                for (idx, r) in routes.iter().enumerate() {
                    let rpath = format!("{bpath}.{}.routing[{idx}]", port.name);
                    if let Some(ty) = check_expr(env, &rpath, &r.cond, report) {
                        if ty != ValueType::Bool {
                            report.push(Diagnostic::new(
                                DiagnosticCode::ExpressionTypeError,
                                rpath,
                                format!("Conditional route predicate must return Bool, found {ty:?}"),
                            ));
                        }
                    }
                }
            }
        }

        for (hook_name, effects) in [
            ("on_enter", &block.hooks.on_enter),
            ("on_exit", &block.hooks.on_exit),
            ("on_complete", &block.hooks.on_complete),
            ("on_exception", &block.hooks.on_exception),
        ] {
            for (idx, eff) in effects.iter().enumerate() {
                check_effect(env, &format!("{bpath}.{hook_name}[{idx}]"), eff, report);
            }
        }
    }

    // Check entity schema compatibility across connected edges.
    for edge in edges {
        let from_ty = port_types
            .get(&(edge.from_block.as_str(), edge.from_port.as_str()))
            .copied()
            .flatten();
        let to_ty = port_types
            .get(&(edge.to_block.as_str(), edge.to_port.as_str()))
            .copied()
            .flatten();
        if let (Some(ft), Some(tt)) = (from_ty, to_ty) {
            if ft != tt {
                report.push(Diagnostic::new(
                    DiagnosticCode::EntitySchemaMismatch,
                    format!(
                        "{scope_path}.{}.{}->{}.{}",
                        edge.from_block, edge.from_port, edge.to_block, edge.to_port
                    ),
                    format!(
                        "Output port emits entity type '{ft}' but input port expects '{tt}'"
                    ),
                ));
            }
        }
    }
}

fn check_bool_expr(env: &ScopeEnv<'_>, path: &str, expr: &Expr, report: &mut ValidationReport) {
    if let Some(ty) = check_expr(env, path, expr, report) {
        if ty != ValueType::Bool {
            report.push(Diagnostic::new(
                DiagnosticCode::ExpressionTypeError,
                path,
                format!("Expected a Boolean expression, found {ty:?}"),
            ));
        }
    }
}

fn check_channel(
    env: &ScopeEnv<'_>,
    path: &str,
    channel: &str,
    correlation_key: Option<&Expr>,
    report: &mut ValidationReport,
) {
    if channel.trim().is_empty() {
        report.push(Diagnostic::new(
            DiagnosticCode::InvalidQuantity,
            format!("{path}.channel"),
            "Signal channel must be non-empty",
        ));
    }
    if let Some(key) = correlation_key {
        check_expr(env, &format!("{path}.correlation_key"), key, report);
    }
}

fn check_duration_expr(env: &ScopeEnv<'_>, path: &str, expr: &Expr, report: &mut ValidationReport) {
    match expr {
        Expr::Lit {
            value: Value::Int(v),
        } if *v < 0 => {
            report.push(Diagnostic::new(
                DiagnosticCode::NegativeDuration,
                path,
                format!("Constant duration {v} is negative"),
            ));
            return;
        }
        Expr::Lit {
            value: Value::Float(v),
        } if *v < 0.0 => {
            report.push(Diagnostic::new(
                DiagnosticCode::NegativeDuration,
                path,
                format!("Constant duration {v} is negative"),
            ));
            return;
        }
        _ => {}
    }

    if let Some(ty) = check_expr(env, path, expr, report) {
        if !matches!(ty, ValueType::Duration | ValueType::Int | ValueType::Float) {
            report.push(Diagnostic::new(
                DiagnosticCode::ExpressionTypeError,
                path,
                format!("Duration expression must be Duration, Int, or Float, found {ty:?}"),
            ));
        }
    }
}

fn check_effect(env: &ScopeEnv<'_>, path: &str, eff: &Effect, report: &mut ValidationReport) {
    match eff {
        Effect::SetVar { scope, name, value } => {
            let expected = lookup_var_type(env, path, *scope, name, report);
            let actual = check_expr(env, &format!("{path}.value"), value, report);
            if let (Some(e), Some(a)) = (expected, actual) {
                if !types_compatible(e, a) {
                    report.push(Diagnostic::new(
                        DiagnosticCode::ExpressionTypeError,
                        path,
                        format!("Cannot assign {a:?} to variable '{name}' of type {e:?}"),
                    ));
                }
            }
        }
        Effect::IncVar { scope, name, delta } => {
            let expected = lookup_var_type(env, path, *scope, name, report);
            let actual = check_expr(env, &format!("{path}.delta"), delta, report);
            if let Some(e) = expected {
                if !is_numeric(e) {
                    report.push(Diagnostic::new(
                        DiagnosticCode::ExpressionTypeError,
                        path,
                        format!("Cannot increment non-numeric variable '{name}' of type {e:?}"),
                    ));
                }
            }
            if let Some(a) = actual {
                if !is_numeric(a) {
                    report.push(Diagnostic::new(
                        DiagnosticCode::ExpressionTypeError,
                        path,
                        format!("Increment delta must be numeric, found {a:?}"),
                    ));
                }
            }
        }
        Effect::SetEntityAttr { value, .. } => {
            check_expr(env, &format!("{path}.value"), value, report);
        }
        Effect::RaiseException { .. } | Effect::Command { .. } => {}
        Effect::Conditional {
            cond,
            then_effects,
            else_effects,
        } => {
            if let Some(ty) = check_expr(env, &format!("{path}.cond"), cond, report) {
                if ty != ValueType::Bool {
                    report.push(Diagnostic::new(
                        DiagnosticCode::ExpressionTypeError,
                        format!("{path}.cond"),
                        format!("Conditional effect guard must return Bool, found {ty:?}"),
                    ));
                }
            }
            for (i, e) in then_effects.iter().enumerate() {
                check_effect(env, &format!("{path}.then[{i}]"), e, report);
            }
            for (i, e) in else_effects.iter().enumerate() {
                check_effect(env, &format!("{path}.else[{i}]"), e, report);
            }
        }
    }
}

fn lookup_var_type(
    env: &ScopeEnv<'_>,
    path: &str,
    scope: VarScope,
    name: &str,
    report: &mut ValidationReport,
) -> Option<ValueType> {
    match scope {
        VarScope::Local => match env.local_vars.get(name) {
            Some(ty) => Some(*ty),
            None => {
                report.push(Diagnostic::new(
                    DiagnosticCode::UndeclaredLocalVariable,
                    path,
                    format!("Undeclared local variable '{name}' in {}", env.scope_name),
                ));
                None
            }
        },
        VarScope::Global => {
            if !env.is_root && !env.global_imports.contains(name) {
                report.push(Diagnostic::new(
                    DiagnosticCode::UndeclaredGlobalImport,
                    path,
                    format!(
                        "Module '{}' accesses global variable '{name}' without declaring it in global_imports",
                        env.scope_name
                    ),
                ));
                return None;
            }
            match env.global_vars.get(name) {
                Some(ty) => Some(*ty),
                None => {
                    report.push(Diagnostic::new(
                        DiagnosticCode::UndeclaredGlobalImport,
                        path,
                        format!("Global variable '{name}' is not declared at model root"),
                    ));
                    None
                }
            }
        }
    }
}

/// Returns the inferred type of `expr`, or `None` when dynamic (e.g., `EntityAttr`) or already errored.
fn check_expr(
    env: &ScopeEnv<'_>,
    path: &str,
    expr: &Expr,
    report: &mut ValidationReport,
) -> Option<ValueType> {
    match expr {
        Expr::Lit { value } => Some(value.value_type()),
        Expr::Var { scope, name } => lookup_var_type(env, path, *scope, name, report),
        Expr::EntityAttr { .. } => None, // dynamically typed unless schema-bound
        Expr::PoolAvailable { pool }
        | Expr::PoolInUse { pool }
        | Expr::PoolCapacity { pool } => {
            if !env.pools.contains(pool.as_str()) {
                report.push(Diagnostic::new(
                    DiagnosticCode::UnknownResourcePool,
                    path,
                    format!("Expression references unknown resource pool '{pool}'"),
                ));
            }
            Some(ValueType::Int)
        }
        Expr::PortReady { .. } | Expr::BlockStateIs { .. } => Some(ValueType::Bool),
        Expr::BlockOccupancy { .. } => Some(ValueType::Int),
        Expr::Now => Some(ValueType::Duration),
        Expr::Unary { unary_op, expr } => {
            let inner = check_expr(env, path, expr, report)?;
            match unary_op {
                UnaryOp::Not => {
                    if inner != ValueType::Bool {
                        report.push(Diagnostic::new(
                            DiagnosticCode::ExpressionTypeError,
                            path,
                            format!("Logical `not` requires Bool, found {inner:?}"),
                        ));
                    }
                    Some(ValueType::Bool)
                }
                UnaryOp::Neg | UnaryOp::Abs | UnaryOp::Floor | UnaryOp::Ceil | UnaryOp::Round => {
                    if !is_numeric(inner) {
                        report.push(Diagnostic::new(
                            DiagnosticCode::ExpressionTypeError,
                            path,
                            format!("Unary numeric op {unary_op:?} requires numeric operand, found {inner:?}"),
                        ));
                    }
                    Some(inner)
                }
            }
        }
        Expr::Binary {
            binary_op,
            left,
            right,
        } => {
            let lt = check_expr(env, path, left, report);
            let rt = check_expr(env, path, right, report);
            match binary_op {
                BinaryOp::And | BinaryOp::Or => {
                    if let Some(t) = lt {
                        if t != ValueType::Bool {
                            report.push(Diagnostic::new(
                                DiagnosticCode::ExpressionTypeError,
                                path,
                                format!("Logical {binary_op:?} requires Bool operands, found {t:?}"),
                            ));
                        }
                    }
                    if let Some(t) = rt {
                        if t != ValueType::Bool {
                            report.push(Diagnostic::new(
                                DiagnosticCode::ExpressionTypeError,
                                path,
                                format!("Logical {binary_op:?} requires Bool operands, found {t:?}"),
                            ));
                        }
                    }
                    Some(ValueType::Bool)
                }
                BinaryOp::Eq | BinaryOp::Ne => {
                    if let (Some(l), Some(r)) = (lt, rt) {
                        if !types_compatible(l, r) {
                            report.push(Diagnostic::new(
                                DiagnosticCode::ExpressionTypeError,
                                path,
                                format!("Cannot compare incompatible types {l:?} and {r:?}"),
                            ));
                        }
                    }
                    Some(ValueType::Bool)
                }
                BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                    if let (Some(l), Some(r)) = (lt, rt) {
                        if !(is_numeric(l) && is_numeric(r)) && l != r {
                            report.push(Diagnostic::new(
                                DiagnosticCode::ExpressionTypeError,
                                path,
                                format!("Cannot order-compare {l:?} and {r:?}"),
                            ));
                        }
                    }
                    Some(ValueType::Bool)
                }
                BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
                    if let (Some(l), Some(r)) = (lt, rt) {
                        if !is_numeric(l) || !is_numeric(r) {
                            report.push(Diagnostic::new(
                                DiagnosticCode::ExpressionTypeError,
                                path,
                                format!("Arithmetic {binary_op:?} requires numeric operands, found {l:?} and {r:?}"),
                            ));
                            return None;
                        }
                        if matches!(l, ValueType::Float) || matches!(r, ValueType::Float) {
                            Some(ValueType::Float)
                        } else if matches!(l, ValueType::Duration) && matches!(r, ValueType::Duration) {
                            Some(ValueType::Duration)
                        } else {
                            Some(ValueType::Int)
                        }
                    } else {
                        Some(ValueType::Float)
                    }
                }
            }
        }
        Expr::If {
            cond,
            then_expr,
            else_expr,
        } => {
            if let Some(ct) = check_expr(env, path, cond, report) {
                if ct != ValueType::Bool {
                    report.push(Diagnostic::new(
                        DiagnosticCode::ExpressionTypeError,
                        path,
                        format!("If condition must be Bool, found {ct:?}"),
                    ));
                }
            }
            let tt = check_expr(env, path, then_expr, report);
            let et = check_expr(env, path, else_expr, report);
            tt.or(et)
        }
        Expr::Min { left, right } | Expr::Max { left, right } => {
            check_expr(env, path, left, report);
            check_expr(env, path, right, report);
            Some(ValueType::Float)
        }
        Expr::Clamp { value, min, max } => {
            check_expr(env, path, value, report);
            check_expr(env, path, min, report);
            check_expr(env, path, max, report);
            Some(ValueType::Float)
        }
        Expr::Uniform { min, max } => {
            check_expr(env, path, min, report);
            check_expr(env, path, max, report);
            Some(ValueType::Float)
        }
        Expr::Normal { mean, std_dev } => {
            check_expr(env, path, mean, report);
            check_expr(env, path, std_dev, report);
            Some(ValueType::Float)
        }
        Expr::Exponential { mean } => {
            check_expr(env, path, mean, report);
            Some(ValueType::Float)
        }
        Expr::Triangular { min, mode, max } => {
            check_expr(env, path, min, report);
            check_expr(env, path, mode, report);
            check_expr(env, path, max, report);
            Some(ValueType::Float)
        }
        Expr::Bernoulli { p } => {
            check_expr(env, path, p, report);
            Some(ValueType::Bool)
        }
    }
}

fn is_numeric(ty: ValueType) -> bool {
    matches!(ty, ValueType::Int | ValueType::Float | ValueType::Duration)
}

fn types_compatible(a: ValueType, b: ValueType) -> bool {
    a == b || (is_numeric(a) && is_numeric(b))
}

fn check_seize_release_balance(
    model: &ModelIR,
    flat_blocks: &[FlatBlock],
    edges: &[(String, String, String, String)],
    report: &mut ValidationReport,
) {
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (fb, _, tb, _) in edges {
        adj.entry(fb.as_str()).or_default().push(tb.as_str());
    }
    let block_map: BTreeMap<&str, &FlatBlock> =
        flat_blocks.iter().map(|b| (b.path.as_str(), b)).collect();

    for b in flat_blocks {
        if let BlockKind::Seize { pool, .. } = &b.spec.kind {
            let seize_key = crate::stage3::resolve_pool_key(model, b, pool);
            let mut visited = BTreeSet::new();
            let mut q = VecDeque::new();
            q.push_back(b.path.as_str());
            visited.insert(b.path.as_str());
            let mut found_release = false;

            while let Some(curr) = q.pop_front() {
                if let Some(nexts) = adj.get(curr) {
                    for n in nexts {
                        if let Some(nb) = block_map.get(*n) {
                            if let BlockKind::Release { pool: rpool, .. } = &nb.spec.kind {
                                if crate::stage3::resolve_pool_key(model, nb, rpool) == seize_key {
                                    found_release = true;
                                    break;
                                }
                            }
                        }
                        if visited.insert(*n) {
                            q.push_back(*n);
                        }
                    }
                }
                if found_release {
                    break;
                }
            }

            if !found_release {
                report.push(Diagnostic::new(
                    DiagnosticCode::UnbalancedSeizeRelease,
                    &b.path,
                    format!(
                        "Seize block '{}' acquires pool '{pool}' with no reachable matching Release",
                        b.path
                    ),
                ));
            }
        }
    }
}

fn validate_takt_line(
    env: &ScopeEnv<'_>,
    bpath: &str,
    block: &BlockSpec,
    spec: &des_ir::TaktLineSpec,
    report: &mut ValidationReport,
) {
    if spec.takt_time == 0 {
        report.push(Diagnostic::new(
            DiagnosticCode::InvalidQuantity,
            format!("{bpath}.takt_time"),
            "TaktLine takt_time must be at least 1 tick",
        ));
    }
    if spec.stations.is_empty() {
        report.push(Diagnostic::new(
            DiagnosticCode::InvalidQuantity,
            format!("{bpath}.stations"),
            "TaktLine must define at least one station",
        ));
    }

    let mut station_ids: BTreeSet<&str> = BTreeSet::new();
    for stn in &spec.stations {
        if !station_ids.insert(stn.id.as_str()) {
            report.push(Diagnostic::new(
                DiagnosticCode::DuplicateId,
                format!("{bpath}.stations.{}", stn.id),
                format!("Duplicate TaktLine station ID '{}'", stn.id),
            ));
        }
        if let Some(dur) = &stn.duration {
            check_duration_expr(env, &format!("{bpath}.stations.{}.duration", stn.id), dur, report);
        }
        if let Some(sched) = &stn.schedule {
            if !env.schedules.contains(sched.as_str()) {
                report.push(Diagnostic::new(
                    DiagnosticCode::UnknownSchedule,
                    format!("{bpath}.stations.{}.schedule", stn.id),
                    format!("TaktLine station '{}' references unknown schedule '{sched}'", stn.id),
                ));
            }
        }
        for f in &stn.failures {
            validate_failure(
                env,
                &format!("{bpath}.stations.{}.failure.{}", stn.id, f.id),
                f,
                report,
            );
        }
    }

    if let Some(eol) = &spec.eol_rework {
        if eol.capacity == 0 {
            report.push(Diagnostic::new(
                DiagnosticCode::InvalidQuantity,
                format!("{bpath}.eol_rework.capacity"),
                "EndOfLineReworkSpec capacity must be at least 1",
            ));
        }
        if let Some(sched) = &eol.schedule {
            if !env.schedules.contains(sched.as_str()) {
                report.push(Diagnostic::new(
                    DiagnosticCode::UnknownSchedule,
                    format!("{bpath}.eol_rework.schedule"),
                    format!("EndOfLineReworkBay references unknown schedule '{sched}'"),
                ));
            }
        }
    }

    let Some(tg) = &spec.task_graph else {
        return;
    };

    let mut task_ids: BTreeSet<&str> = BTreeSet::new();
    let mut needs_exception_port = false;

    for task in &tg.tasks {
        if !task_ids.insert(task.id.as_str()) {
            report.push(Diagnostic::new(
                DiagnosticCode::DuplicateId,
                format!("{bpath}.task_graph.tasks.{}", task.id),
                format!("Duplicate task ID '{}' in TaktLine task graph", task.id),
            ));
        }
        if !station_ids.contains(task.assigned_station.as_str()) {
            report.push(Diagnostic::new(
                DiagnosticCode::UnknownBlock,
                format!("{bpath}.task_graph.tasks.{}.assigned_station", task.id),
                format!(
                    "Task '{}' references unknown assigned station '{}'",
                    task.id, task.assigned_station
                ),
            ));
        }
        for elig in &task.eligible_stations {
            if !station_ids.contains(elig.as_str()) {
                report.push(Diagnostic::new(
                    DiagnosticCode::UnknownBlock,
                    format!("{bpath}.task_graph.tasks.{}.eligible_stations", task.id),
                    format!(
                        "Task '{}' references unknown eligible station '{elig}'",
                        task.id
                    ),
                ));
            }
        }
        check_duration_expr(
            env,
            &format!("{bpath}.task_graph.tasks.{}.duration", task.id),
            &task.duration,
            report,
        );
        if !task.can_do_at_eol {
            needs_exception_port = true;
        }
    }

    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut in_deg: BTreeMap<&str, usize> = task_ids.iter().map(|t| (*t, 0)).collect();

    for (idx, edge) in tg.precedences.iter().enumerate() {
        let epath = format!("{bpath}.task_graph.precedences[{idx}]");
        let pre_ok = task_ids.contains(edge.prerequisite.as_str());
        let dep_ok = task_ids.contains(edge.dependent.as_str());
        if !pre_ok {
            report.push(Diagnostic::new(
                DiagnosticCode::UnknownBlock,
                format!("{epath}.prerequisite"),
                format!("Precedence edge references unknown task '{}'", edge.prerequisite),
            ));
        }
        if !dep_ok {
            report.push(Diagnostic::new(
                DiagnosticCode::UnknownBlock,
                format!("{epath}.dependent"),
                format!("Precedence edge references unknown task '{}'", edge.dependent),
            ));
        }
        if pre_ok && dep_ok {
            adj.entry(edge.prerequisite.as_str())
                .or_default()
                .push(edge.dependent.as_str());
            if let Some(d) = in_deg.get_mut(edge.dependent.as_str()) {
                *d += 1;
            }
        }
        if let Some(pol) = &edge.on_violation {
            if check_violation_policy(env, &format!("{epath}.on_violation"), pol, report) {
                needs_exception_port = true;
            }
        }
    }

    for (idx, lock) in tg.access_locks.iter().enumerate() {
        let lpath = format!("{bpath}.task_graph.access_locks[{idx}]");
        if !task_ids.contains(lock.closing_task.as_str()) {
            report.push(Diagnostic::new(
                DiagnosticCode::UnknownBlock,
                format!("{lpath}.closing_task"),
                format!("Access lock references unknown closing_task '{}'", lock.closing_task),
            ));
        }
        if !task_ids.contains(lock.target_task.as_str()) {
            report.push(Diagnostic::new(
                DiagnosticCode::UnknownBlock,
                format!("{lpath}.target_task"),
                format!("Access lock references unknown target_task '{}'", lock.target_task),
            ));
        }
        if check_violation_policy(env, &format!("{lpath}.on_violation"), &lock.on_violation, report)
        {
            needs_exception_port = true;
        }
    }

    // Kahn's topological sort to detect cycles in PERT precedence edges.
    let mut q: VecDeque<&str> = in_deg
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(k, _)| *k)
        .collect();
    let mut visited = 0usize;
    while let Some(u) = q.pop_front() {
        visited += 1;
        if let Some(nexts) = adj.get(u) {
            for v in nexts {
                if let Some(d) = in_deg.get_mut(*v) {
                    *d = d.saturating_sub(1);
                    if *d == 0 {
                        q.push_back(*v);
                    }
                }
            }
        }
    }
    if visited < task_ids.len() {
        let cyclic: Vec<&str> = in_deg
            .iter()
            .filter(|(_, d)| **d > 0)
            .map(|(k, _)| *k)
            .collect();
        report.push(Diagnostic::new(
            DiagnosticCode::TaskGraphCycle,
            format!("{bpath}.task_graph.precedences"),
            format!("PERT task graph contains a precedence cycle involving: {}", cyclic.join(", ")),
        ));
    }

    let has_exception_port = block
        .ports
        .iter()
        .any(|p| p.direction == des_ir::PortDirection::Output && p.is_exception);
    if needs_exception_port && !has_exception_port {
        report.push(Diagnostic::new(
            DiagnosticCode::UnknownPort,
            format!("{bpath}.ports"),
            "TaktLine uses RouteToException or can_do_at_eol=false without declaring an exception output port",
        ));
    }
}

fn check_violation_policy(
    env: &ScopeEnv<'_>,
    path: &str,
    policy: &des_ir::ViolationPolicy,
    report: &mut ValidationReport,
) -> bool {
    match policy {
        des_ir::ViolationPolicy::ForceStopAndFix => false,
        des_ir::ViolationPolicy::TeardownPenalty { penalty } => {
            check_duration_expr(env, &format!("{path}.penalty"), penalty, report);
            false
        }
        des_ir::ViolationPolicy::RouteToException => true,
    }
}

