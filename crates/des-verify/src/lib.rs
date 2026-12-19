//! Formal requirements verification, multi-seed Monte Carlo evaluation, bottleneck attribution,
//! and side-by-side scenario comparison for `discrete-system-core`.

#![deny(missing_docs)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

mod conformance;
mod mermaid;
mod model_nodes;
pub use conformance::{check_codebase_conformance, conformance_viz_bundle};
pub use mermaid::{render_mermaid_diagram, render_mermaid_view, DiagramView};

use std::collections::BTreeMap;

use des_core::entity::EntitySnapshot;
use des_core::{Simulation, VizConfig};
use des_ir::{
    AllKpisSnapshot, BinaryOp, BlockKind, BottleneckFinding, BottleneckKind, ComparisonOp, Expr,
    LeadTimeSummary, ModelIR, ParameterSweepReport, ReplicationRule, Requirement,
    RequirementMetric, RequirementResult, RequirementSeverity, RequirementStatus,
    RequirementTarget, RequirementsSpec, ScenarioComparisonReport, ScenarioOutcome,
    SweepPointOutcome, SweepTarget, Tick, UnaryOp, Value, VerificationReport, VerificationStatus,
    VerificationSummary, VizBundle,
};
use des_validator::validate_model;

/// Execution parameters controlling a verification or scenario comparison run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerificationConfig {
    /// Simulation stop tick (horizon).
    pub stop_tick: u64,
    /// Optional warm-up tick at which `reset_stats` is called before measuring steady-state KPIs.
    pub warmup_tick: Option<u64>,
    /// Deterministic RNG seeds to run (defaults to `[0]` if empty).
    pub seeds: Vec<u64>,
    /// Maximum number of ranked bottlenecks returned in the report (defaults to `5`).
    pub max_bottlenecks: usize,
}

impl VerificationConfig {
    /// Creates a new configuration with a single seed (`0`) and default settings.
    pub fn single_seed(stop_tick: u64, seed: u64) -> Self {
        Self {
            stop_tick,
            warmup_tick: None,
            seeds: vec![seed],
            max_bottlenecks: 5,
        }
    }

    /// Creates a multi-seed configuration running seeds `0..num_seeds`.
    pub fn multi_seed(stop_tick: u64, num_seeds: u64) -> Self {
        let count = num_seeds.max(1);
        Self {
            stop_tick,
            warmup_tick: None,
            seeds: (0..count).collect(),
            max_bottlenecks: 5,
        }
    }

    fn effective_seeds(&self) -> Vec<u64> {
        if self.seeds.is_empty() {
            vec![0]
        } else {
            self.seeds.clone()
        }
    }

    fn effective_warmup(&self) -> Option<u64> {
        self.warmup_tick.filter(|&w| w > 0 && w < self.stop_tick)
    }
}

/// Named candidate model passed to [`compare_scenarios`].
#[derive(Clone, Debug)]
pub struct ScenarioCandidate {
    /// Human-readable scenario name (e.g. `"add_reviewer"`).
    pub name: String,
    /// Candidate `ModelIR` to evaluate against the same `RequirementsSpec`.
    pub model: ModelIR,
}

/// Standalone bottleneck and lead-time diagnosis result (when no `RequirementsSpec` is supplied).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DiagnosisReport {
    /// Name of the evaluated `ModelIR`.
    pub model_name: String,
    /// Whether static validation succeeded.
    pub static_valid: bool,
    /// Static validation diagnostics (empty if valid).
    pub static_diagnostics: Vec<serde_json::Value>,
    /// Simulation horizon in ticks.
    pub stop_tick: u64,
    /// Optional warm-up reset tick.
    pub warmup_tick: Option<u64>,
    /// Deterministic seeds executed.
    pub seeds: Vec<u64>,
    /// System-wide end-to-end lead-time breakdown averaged across seeds.
    pub lead_time_summary: Option<LeadTimeSummary>,
    /// Ranked process bottlenecks and improvement recommendations.
    pub bottlenecks: Vec<BottleneckFinding>,
}

/// Captured per-seed simulation data used for requirement evaluation and bottleneck ranking.
struct SeedSample {
    kpis: AllKpisSnapshot,
    sinks: BTreeMap<String, Vec<EntitySnapshot>>,
    all_exited: Vec<EntitySnapshot>,
    sink_invariants: BTreeMap<(String, String), Option<f64>>,
    elapsed_ticks: u64,
}

/// Validates, simulates (across all configured seeds), and formally verifies `model` against `spec`.
pub fn verify_requirements(
    model: &ModelIR,
    spec: &RequirementsSpec,
    config: &VerificationConfig,
) -> VerificationReport {
    verify_requirements_inner(model, spec, config, None).0
}

/// Validates, simulates, and verifies `model` against `spec`, also recording a Level 2
/// [`VizBundle`] on the first deterministic seed with the full [`VerificationReport`]
/// embedded in `bundle.verification`.
pub fn verify_requirements_with_viz(
    model: &ModelIR,
    spec: &RequirementsSpec,
    config: &VerificationConfig,
    keyframe_interval: u64,
) -> (VerificationReport, Option<VizBundle>) {
    let viz_cfg = VizConfig {
        keyframe_interval: keyframe_interval.max(1),
        start_tick: None,
        end_tick: None,
        module_prefix: None,
    };
    verify_requirements_inner(model, spec, config, Some(viz_cfg))
}

fn verify_requirements_inner(
    model: &ModelIR,
    spec: &RequirementsSpec,
    config: &VerificationConfig,
    viz_config: Option<VizConfig>,
) -> (VerificationReport, Option<VizBundle>) {
    let seeds = config.effective_seeds();
    let warmup = config.effective_warmup();

    let static_report = validate_model(model);
    let mut static_diagnostics = static_report
        .diagnostics
        .iter()
        .filter_map(|d| serde_json::to_value(d).ok())
        .collect::<Vec<_>>();

    let mut invariants: Vec<(String, String, Expr)> = Vec::new();
    let mut invariant_errors = false;
    for req in &spec.requirements {
        if let RequirementMetric::SinkAttrInvariant { predicate } = &req.metric {
            match &req.target {
                RequirementTarget::Sink { path } => {
                    if let Err(msg) = validate_bool_predicate(predicate) {
                        invariant_errors = true;
                        static_diagnostics.push(serde_json::json!({
                            "code": "INVALID_INVARIANT_PREDICATE",
                            "severity": "error",
                            "location": format!("requirement:{}", req.id),
                            "message": msg,
                        }));
                    } else {
                        invariants.push((path.clone(), req.id.clone(), predicate.clone()));
                    }
                }
                _ => {
                    invariant_errors = true;
                    static_diagnostics.push(serde_json::json!({
                        "code": "INVALID_INVARIANT_TARGET",
                        "severity": "error",
                        "location": format!("requirement:{}", req.id),
                        "message": "SinkAttrInvariant requires target.kind == 'sink'.",
                    }));
                }
            }
        }
    }

    if !static_report.is_valid() || invariant_errors {
        return (
            VerificationReport {
                model_name: model.name.clone(),
                spec_name: spec.name.clone(),
                overall_status: VerificationStatus::StaticError,
                static_valid: false,
                static_diagnostics,
                stop_tick: config.stop_tick,
                warmup_tick: warmup,
                seeds,
                summary: VerificationSummary::default(),
                results: Vec::new(),
                lead_time_summary: None,
                bottlenecks: Vec::new(),
            },
            None,
        );
    }

    let (samples, mut bundle) =
        match run_samples(model, config.stop_tick, warmup, &seeds, &invariants, viz_config) {
            Ok(s) => s,
            Err(diags) => {
                return (
                    VerificationReport {
                        model_name: model.name.clone(),
                        spec_name: spec.name.clone(),
                        overall_status: VerificationStatus::StaticError,
                        static_valid: false,
                        static_diagnostics: diags,
                        stop_tick: config.stop_tick,
                        warmup_tick: warmup,
                        seeds,
                        summary: VerificationSummary::default(),
                        results: Vec::new(),
                        lead_time_summary: None,
                        bottlenecks: Vec::new(),
                    },
                    None,
                );
            }
        };

    let results: Vec<RequirementResult> = spec
        .requirements
        .iter()
        .map(|req| evaluate_requirement(req, &samples))
        .collect();

    let mut summary = VerificationSummary {
        total: results.len(),
        ..VerificationSummary::default()
    };
    for r in &results {
        match (r.severity, r.status) {
            (RequirementSeverity::Must, RequirementStatus::Pass) => summary.must_passed += 1,
            (RequirementSeverity::Must, _) => summary.must_failed += 1,
            (RequirementSeverity::Should, RequirementStatus::Pass) => summary.should_passed += 1,
            (RequirementSeverity::Should, _) => summary.should_failed += 1,
        }
    }

    let overall_status = if summary.must_failed == 0 {
        VerificationStatus::Pass
    } else {
        VerificationStatus::Fail
    };

    let lead_time_summary = Some(compute_lead_time_summary(&samples));
    let bottlenecks = rank_bottlenecks(&samples, config.max_bottlenecks.max(1));

    let report = VerificationReport {
        model_name: model.name.clone(),
        spec_name: spec.name.clone(),
        overall_status,
        static_valid: true,
        static_diagnostics,
        stop_tick: config.stop_tick,
        warmup_tick: warmup,
        seeds,
        summary,
        results,
        lead_time_summary,
        bottlenecks,
    };

    if let Some(b) = bundle.as_mut() {
        b.verification = Some(report.clone());
    }

    (report, bundle)
}

fn validate_bool_predicate(expr: &Expr) -> Result<(), String> {
    match expr {
        Expr::Lit {
            value: Value::Bool(_),
        } => Ok(()),
        Expr::Lit { value: other } => Err(format!(
            "SinkAttrInvariant predicate must evaluate to Bool, found literal {other:?}."
        )),
        Expr::Unary {
            unary_op: UnaryOp::Not,
            expr: inner,
        } => validate_bool_predicate(inner),
        Expr::Unary { unary_op, .. } => Err(format!(
            "SinkAttrInvariant predicate cannot have top-level non-boolean unary op {unary_op:?}."
        )),
        Expr::Binary {
            binary_op,
            left,
            right,
        } => match binary_op {
            BinaryOp::And | BinaryOp::Or => {
                validate_bool_predicate(left)?;
                validate_bool_predicate(right)
            }
            BinaryOp::Eq
            | BinaryOp::Ne
            | BinaryOp::Lt
            | BinaryOp::Le
            | BinaryOp::Gt
            | BinaryOp::Ge => Ok(()),
            _ => Err(format!(
                "SinkAttrInvariant predicate must evaluate to Bool, found arithmetic op {binary_op:?}."
            )),
        },
        Expr::If {
            cond,
            then_expr,
            else_expr,
        } => {
            validate_bool_predicate(cond)?;
            validate_bool_predicate(then_expr)?;
            validate_bool_predicate(else_expr)
        }
        Expr::EntityAttr { .. } | Expr::Var { .. } => Ok(()),
        other => Err(format!(
            "SinkAttrInvariant predicate must evaluate to Bool, found {other:?}."
        )),
    }
}

/// Runs a standalone bottleneck and lead-time diagnosis on `model` without a `RequirementsSpec`.
pub fn diagnose_bottlenecks(model: &ModelIR, config: &VerificationConfig) -> DiagnosisReport {
    let empty_spec = RequirementsSpec::default();
    let report = verify_requirements(model, &empty_spec, config);
    DiagnosisReport {
        model_name: report.model_name,
        static_valid: report.static_valid,
        static_diagnostics: report.static_diagnostics,
        stop_tick: report.stop_tick,
        warmup_tick: report.warmup_tick,
        seeds: report.seeds,
        lead_time_summary: report.lead_time_summary,
        bottlenecks: report.bottlenecks,
    }
}

/// Compares a `baseline` model against one or more `candidates` under the same `RequirementsSpec`
/// and identical seed set, returning per-requirement deltas and a recommended scenario.
pub fn compare_scenarios(
    baseline_name: impl Into<String>,
    baseline: &ModelIR,
    candidates: &[ScenarioCandidate],
    spec: &RequirementsSpec,
    config: &VerificationConfig,
) -> ScenarioComparisonReport {
    let base_name = baseline_name.into();
    let base_report = verify_requirements(baseline, spec, config);

    let baseline_means: BTreeMap<String, f64> = base_report
        .results
        .iter()
        .filter_map(|r| r.observed_mean.map(|m| (r.id.clone(), m)))
        .collect();

    let baseline_outcome = ScenarioOutcome {
        name: base_name.clone(),
        overall_status: base_report.overall_status,
        summary: base_report.summary,
        results: base_report.results,
        lead_time_summary: base_report.lead_time_summary,
        bottlenecks: base_report.bottlenecks,
        deltas_vs_baseline: BTreeMap::new(),
    };

    let mut candidate_outcomes = Vec::with_capacity(candidates.len());
    for cand in candidates {
        let rep = verify_requirements(&cand.model, spec, config);
        let mut deltas = BTreeMap::new();
        for r in &rep.results {
            if let (Some(cand_m), Some(base_m)) = (r.observed_mean, baseline_means.get(&r.id)) {
                deltas.insert(r.id.clone(), cand_m - base_m);
            }
        }
        candidate_outcomes.push(ScenarioOutcome {
            name: cand.name.clone(),
            overall_status: rep.overall_status,
            summary: rep.summary,
            results: rep.results,
            lead_time_summary: rep.lead_time_summary,
            bottlenecks: rep.bottlenecks,
            deltas_vs_baseline: deltas,
        });
    }

    let recommended_scenario = pick_recommended(&baseline_outcome, &candidate_outcomes);

    ScenarioComparisonReport {
        spec_name: spec.name.clone(),
        stop_tick: base_report.stop_tick,
        warmup_tick: base_report.warmup_tick,
        seeds: base_report.seeds,
        baseline: baseline_outcome,
        candidates: candidate_outcomes,
        recommended_scenario,
    }
}

/// Evaluates `model` across each value in `values` for `target` against `spec`,
/// returning per-point verification outcomes plus `min_passing_value` and `first_passing_value`.
///
/// Returns `Err(message)` if `target` does not match an existing pool or block in `model`.
pub fn parameter_sweep(
    model: &ModelIR,
    target: &SweepTarget,
    values: &[u64],
    spec: &RequirementsSpec,
    config: &VerificationConfig,
) -> Result<ParameterSweepReport, String> {
    let seeds = config.effective_seeds();
    let warmup = config.effective_warmup();
    let mut points = Vec::with_capacity(values.len());
    let mut min_passing_value: Option<u64> = None;
    let mut first_passing_value: Option<u64> = None;

    for &val in values {
        let mut variant = model.clone();
        apply_sweep_value(&mut variant, target, val)?;
        let rep = verify_requirements(&variant, spec, config);
        if rep.overall_status == VerificationStatus::Pass {
            if first_passing_value.is_none() {
                first_passing_value = Some(val);
            }
            min_passing_value = Some(min_passing_value.map_or(val, |cur| cur.min(val)));
        }
        points.push(SweepPointOutcome {
            value: val,
            overall_status: rep.overall_status,
            summary: rep.summary,
            results: rep.results,
            lead_time_summary: rep.lead_time_summary,
            bottlenecks: rep.bottlenecks,
        });
    }

    Ok(ParameterSweepReport {
        model_name: model.name.clone(),
        spec_name: spec.name.clone(),
        target: target.clone(),
        stop_tick: config.stop_tick,
        warmup_tick: warmup,
        seeds,
        points,
        min_passing_value,
        first_passing_value,
    })
}

fn apply_sweep_value(model: &mut ModelIR, target: &SweepTarget, value: u64) -> Result<(), String> {
    match target {
        SweepTarget::PoolCapacity { pool } => {
            let cap = u32::try_from(value)
                .map_err(|_| format!("Pool capacity {value} exceeds u32::MAX"))?;
            let found = model.pools.iter_mut().find(|p| p.name == *pool);
            match found {
                Some(p) => {
                    p.capacity = cap;
                    Ok(())
                }
                None => Err(format!("Pool '{pool}' not found in model.pools")),
            }
        }
        SweepTarget::BlockCapacity { block_id } => {
            let cap = u32::try_from(value)
                .map_err(|_| format!("Block capacity {value} exceeds u32::MAX"))?;
            let block = model
                .blocks
                .iter_mut()
                .find(|b| b.id == *block_id)
                .ok_or_else(|| format!("Block '{block_id}' not found in model.blocks"))?;
            match &mut block.kind {
                BlockKind::Processor { capacity, .. } => {
                    *capacity = cap;
                    Ok(())
                }
                BlockKind::Queue { capacity, .. } => {
                    *capacity = Some(cap);
                    Ok(())
                }
                _ => Err(format!(
                    "Block '{block_id}' does not support capacity sweeping (expected processor or queue)"
                )),
            }
        }
        SweepTarget::ProcessorDuration { block_id } => {
            let block = model
                .blocks
                .iter_mut()
                .find(|b| b.id == *block_id)
                .ok_or_else(|| format!("Block '{block_id}' not found in model.blocks"))?;
            match &mut block.kind {
                BlockKind::Processor { duration, .. } => {
                    *duration = Expr::Lit {
                        value: Value::Duration(value),
                    };
                    Ok(())
                }
                _ => Err(format!("Block '{block_id}' is not a processor block")),
            }
        }
        SweepTarget::SourceInterarrival { block_id } => {
            let block = model
                .blocks
                .iter_mut()
                .find(|b| b.id == *block_id)
                .ok_or_else(|| format!("Block '{block_id}' not found in model.blocks"))?;
            match &mut block.kind {
                BlockKind::Source { interarrival, .. } => {
                    *interarrival = Expr::Lit {
                        value: Value::Duration(value),
                    };
                    Ok(())
                }
                _ => Err(format!("Block '{block_id}' is not a source block")),
            }
        }
    }
}

fn pick_recommended(baseline: &ScenarioOutcome, candidates: &[ScenarioOutcome]) -> String {
    let mut best = baseline;
    for cand in candidates {
        if is_better_scenario(cand, best) {
            best = cand;
        }
    }
    best.name.clone()
}

fn is_better_scenario(a: &ScenarioOutcome, b: &ScenarioOutcome) -> bool {
    let rank = |s: VerificationStatus| match s {
        VerificationStatus::Pass => 2u8,
        VerificationStatus::Fail => 1u8,
        VerificationStatus::StaticError => 0u8,
    };
    let ra = rank(a.overall_status);
    let rb = rank(b.overall_status);
    if ra != rb {
        return ra > rb;
    }
    if a.summary.must_passed != b.summary.must_passed {
        return a.summary.must_passed > b.summary.must_passed;
    }
    if a.summary.should_passed != b.summary.should_passed {
        return a.summary.should_passed > b.summary.should_passed;
    }
    let lt_a = a
        .lead_time_summary
        .as_ref()
        .and_then(|s| s.lead_time_avg)
        .unwrap_or(f64::INFINITY);
    let lt_b = b
        .lead_time_summary
        .as_ref()
        .and_then(|s| s.lead_time_avg)
        .unwrap_or(f64::INFINITY);
    lt_a < lt_b
}

fn run_samples(
    model: &ModelIR,
    stop_tick: u64,
    warmup: Option<u64>,
    seeds: &[u64],
    invariants: &[(String, String, Expr)],
    viz_config: Option<VizConfig>,
) -> Result<(Vec<SeedSample>, Option<VizBundle>), Vec<serde_json::Value>> {
    let mut samples = Vec::with_capacity(seeds.len());
    let mut recorded_bundle: Option<VizBundle> = None;
    for (idx, &seed) in seeds.iter().enumerate() {
        let mut sim = Simulation::from_model(model, seed).map_err(|rep| {
            rep.diagnostics
                .iter()
                .filter_map(|d| serde_json::to_value(d).ok())
                .collect::<Vec<_>>()
        })?;

        for (sink_path, req_id, pred) in invariants {
            sim.register_sink_invariant(sink_path.clone(), req_id.clone(), pred.clone());
        }
        if idx == 0 {
            if let Some(vc) = viz_config.clone() {
                sim.enable_viz_recording(vc);
            }
        }

        if let Some(w) = warmup {
            sim.run_until(Tick(w));
            sim.reset_stats(Tick(w));
        }
        sim.run_until(Tick(stop_tick));

        if idx == 0 && viz_config.is_some() {
            recorded_bundle = sim.export_viz_bundle();
        }

        let kpis = sim.all_kpis();
        let min_exit_tick = warmup.unwrap_or(0);
        let mut sinks = BTreeMap::new();
        let mut all_exited = Vec::new();
        for path in sim.block_paths() {
            if let Some(entities) = sim.sink_entities(&path) {
                let filtered: Vec<EntitySnapshot> = entities
                    .into_iter()
                    .filter(|e| e.exited_at.0 >= min_exit_tick)
                    .collect();
                all_exited.extend(filtered.iter().cloned());
                sinks.insert(path, filtered);
            }
        }
        let mut sink_invariants = BTreeMap::new();
        for (sink_path, req_id, _) in invariants {
            let ratio = sim.sink_invariant_ratio(sink_path, req_id);
            sink_invariants.insert((sink_path.clone(), req_id.clone()), ratio);
        }
        let elapsed_ticks = stop_tick.saturating_sub(min_exit_tick);
        samples.push(SeedSample {
            kpis,
            sinks,
            all_exited,
            sink_invariants,
            elapsed_ticks,
        });
    }
    Ok((samples, recorded_bundle))
}

fn evaluate_requirement(req: &Requirement, samples: &[SeedSample]) -> RequirementResult {
    let mut values = Vec::with_capacity(samples.len());
    for s in samples {
        if let Some(v) = extract_metric(s, &req.id, &req.target, &req.metric) {
            values.push(v);
        }
    }

    if values.is_empty() {
        return RequirementResult {
            id: req.id.clone(),
            description: req.description.clone(),
            severity: req.severity,
            status: RequirementStatus::MissingData,
            target_value: req.target_value,
            observed_mean: None,
            observed_min: None,
            observed_max: None,
            observed_p95: None,
            seed_pass_rate: 0.0,
            margin: None,
            explanation: format!(
                "No data available for {:?} / {:?} (check path/key or ensure entities complete within stop_tick).",
                req.target, req.metric
            ),
        };
    }

    let mut sorted = values.clone();
    sorted.sort_by(f64::total_cmp);

    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let min_v = sorted.first().copied().unwrap_or(mean);
    let max_v = sorted.last().copied().unwrap_or(mean);
    let p95_v = percentile_f64(&sorted, 0.95);

    let tol = req.tolerance.unwrap_or(1e-6);
    let passed_seeds = values
        .iter()
        .filter(|&&v| compare_value(v, req.op, req.target_value, tol))
        .count();
    let seed_pass_rate = passed_seeds as f64 / values.len() as f64;

    let (passed, evaluated_value) = match &req.replication {
        ReplicationRule::Mean => (compare_value(mean, req.op, req.target_value, tol), mean),
        ReplicationRule::AllSeeds => (passed_seeds == values.len(), worst_case_value(req.op, min_v, max_v)),
        ReplicationRule::PassRate { min_rate } => (seed_pass_rate + 1e-12 >= *min_rate, mean),
        ReplicationRule::P95 => (compare_value(p95_v, req.op, req.target_value, tol), p95_v),
        ReplicationRule::WorstCase => {
            let wc = worst_case_value(req.op, min_v, max_v);
            (compare_value(wc, req.op, req.target_value, tol), wc)
        }
    };

    let margin = compute_margin(evaluated_value, req.op, req.target_value);
    let status = if passed {
        RequirementStatus::Pass
    } else {
        RequirementStatus::Fail
    };

    let explanation = if passed {
        format!(
            "PASS: observed {:.4} {} target {:.4} (mean={:.4}, min={:.4}, max={:.4}, seed_pass_rate={:.0}%).",
            evaluated_value,
            op_symbol(req.op),
            req.target_value,
            mean,
            min_v,
            max_v,
            seed_pass_rate * 100.0
        )
    } else {
        format!(
            "FAIL: observed {:.4} violated {} target {:.4} by {:.4} (mean={:.4}, min={:.4}, max={:.4}, seed_pass_rate={:.0}%).",
            evaluated_value,
            op_symbol(req.op),
            req.target_value,
            margin.abs(),
            mean,
            min_v,
            max_v,
            seed_pass_rate * 100.0
        )
    };

    RequirementResult {
        id: req.id.clone(),
        description: req.description.clone(),
        severity: req.severity,
        status,
        target_value: req.target_value,
        observed_mean: Some(mean),
        observed_min: Some(min_v),
        observed_max: Some(max_v),
        observed_p95: Some(p95_v),
        seed_pass_rate,
        margin: Some(margin),
        explanation,
    }
}

fn compare_value(observed: f64, op: ComparisonOp, target: f64, tol: f64) -> bool {
    match op {
        ComparisonOp::Lt => observed < target,
        ComparisonOp::Lte => observed <= target,
        ComparisonOp::Gt => observed > target,
        ComparisonOp::Gte => observed >= target,
        ComparisonOp::Eq => (observed - target).abs() <= tol,
    }
}

fn worst_case_value(op: ComparisonOp, min_v: f64, max_v: f64) -> f64 {
    match op {
        ComparisonOp::Lt | ComparisonOp::Lte => max_v,
        ComparisonOp::Gt | ComparisonOp::Gte => min_v,
        ComparisonOp::Eq => max_v,
    }
}

fn compute_margin(observed: f64, op: ComparisonOp, target: f64) -> f64 {
    match op {
        ComparisonOp::Lt | ComparisonOp::Lte => target - observed,
        ComparisonOp::Gt | ComparisonOp::Gte => observed - target,
        ComparisonOp::Eq => -(observed - target).abs(),
    }
}

fn op_symbol(op: ComparisonOp) -> &'static str {
    match op {
        ComparisonOp::Lt => "<",
        ComparisonOp::Lte => "<=",
        ComparisonOp::Gt => ">",
        ComparisonOp::Gte => ">=",
        ComparisonOp::Eq => "==",
    }
}

fn extract_metric(
    sample: &SeedSample,
    req_id: &str,
    target: &RequirementTarget,
    metric: &RequirementMetric,
) -> Option<f64> {
    match target {
        RequirementTarget::System => extract_system_metric(sample, metric),
        RequirementTarget::Sink { path } => {
            if matches!(metric, RequirementMetric::SinkAttrInvariant { .. }) {
                return sample
                    .sink_invariants
                    .get(&(path.clone(), req_id.to_string()))
                    .copied()
                    .flatten();
            }
            let entities = sample.sinks.get(path)?;
            extract_entity_slice_metric(entities, sample.elapsed_ticks, metric)
        }
        RequirementTarget::Block { path } => {
            let b = sample.kpis.blocks.get(path)?;
            match metric {
                RequirementMetric::Utilization => Some(b.utilization),
                RequirementMetric::EffectiveEfficiency => Some(b.effective_efficiency),
                RequirementMetric::Availability => Some(b.availability),
                RequirementMetric::BlockedRatio => Some(b.blocked_ratio),
                RequirementMetric::StarvedRatio => Some(b.starved_ratio),
                RequirementMetric::DownRatio => Some(b.down_ratio),
                RequirementMetric::Throughput => Some(b.throughput),
                RequirementMetric::YieldRate => Some(b.yield_rate),
                RequirementMetric::Oee => Some(b.oee),
                RequirementMetric::CurrentWip => Some(b.current_wip as f64),
                RequirementMetric::MaxWip => Some(b.max_wip as f64),
                RequirementMetric::AvgWip => Some(b.avg_wip),
                RequirementMetric::Exits => Some(b.exits as f64),
                RequirementMetric::Exceptions => Some(b.exceptions as f64),
                RequirementMetric::LatencyAvg => b.latency_avg,
                RequirementMetric::LatencyP50 => b.latency_p50.map(|v| v as f64),
                RequirementMetric::LatencyP95 => b.latency_p95.map(|v| v as f64),
                RequirementMetric::LatencyMax => b.latency_max.map(|v| v as f64),
                _ => None,
            }
        }
        RequirementTarget::Module { path } => {
            let m = sample.kpis.modules.get(path)?;
            match metric {
                RequirementMetric::Exits => Some(m.total_exits as f64),
                RequirementMetric::Exceptions => Some(m.total_exceptions as f64),
                RequirementMetric::Utilization => Some(m.avg_utilization),
                RequirementMetric::EffectiveEfficiency => Some(m.avg_effective_efficiency),
                RequirementMetric::Availability => Some(m.avg_availability),
                RequirementMetric::BlockedRatio => Some(m.max_blocked_ratio),
                RequirementMetric::StarvedRatio => Some(m.max_starved_ratio),
                RequirementMetric::CurrentWip => Some(m.total_wip as f64),
                RequirementMetric::Throughput => {
                    if sample.elapsed_ticks == 0 {
                        Some(0.0)
                    } else {
                        Some(m.total_exits as f64 / sample.elapsed_ticks as f64)
                    }
                }
                RequirementMetric::YieldRate => {
                    let denom = m.total_exits + m.total_exceptions;
                    if denom == 0 {
                        Some(1.0)
                    } else {
                        Some(m.total_exits as f64 / denom as f64)
                    }
                }
                _ => None,
            }
        }
        RequirementTarget::Pool { key } => {
            let p = sample
                .kpis
                .pools
                .get(key)
                .or_else(|| sample.kpis.pools.get(&format!("global::{key}")))?;
            match metric {
                RequirementMetric::Utilization => Some(p.utilization),
                RequirementMetric::TotalSeizes => Some(p.total_seizes as f64),
                RequirementMetric::ContentionCount => Some(p.contention_count as f64),
                RequirementMetric::AvgWaitTicks => Some(p.avg_wait_ticks),
                _ => None,
            }
        }
    }
}

fn extract_system_metric(sample: &SeedSample, metric: &RequirementMetric) -> Option<f64> {
    match metric {
        RequirementMetric::LeadTimeAvg
        | RequirementMetric::LeadTimeP50
        | RequirementMetric::LeadTimeP95
        | RequirementMetric::LeadTimeMax
        | RequirementMetric::ValueAddRatio
        | RequirementMetric::WaitRatio
        | RequirementMetric::BlockedTimeRatio
        | RequirementMetric::Makespan
        | RequirementMetric::Exits
        | RequirementMetric::Throughput => {
            extract_entity_slice_metric(&sample.all_exited, sample.elapsed_ticks, metric)
        }
        RequirementMetric::Exceptions => {
            let total: u64 = sample.kpis.blocks.values().map(|b| b.exceptions).sum();
            Some(total as f64)
        }
        RequirementMetric::YieldRate => {
            let exits = sample.all_exited.len() as u64;
            let exceptions: u64 = sample.kpis.blocks.values().map(|b| b.exceptions).sum();
            let denom = exits + exceptions;
            if denom == 0 {
                Some(1.0)
            } else {
                Some(exits as f64 / denom as f64)
            }
        }
        RequirementMetric::CurrentWip => {
            let wip: u32 = sample.kpis.blocks.values().map(|b| b.current_wip).sum();
            Some(wip as f64)
        }
        RequirementMetric::MaxWip => {
            let wip: u32 = sample.kpis.blocks.values().map(|b| b.max_wip).sum();
            Some(wip as f64)
        }
        RequirementMetric::AvgWip => {
            let wip: f64 = sample.kpis.blocks.values().map(|b| b.avg_wip).sum();
            Some(wip)
        }
        _ => None,
    }
}

fn extract_entity_slice_metric(
    entities: &[EntitySnapshot],
    elapsed_ticks: u64,
    metric: &RequirementMetric,
) -> Option<f64> {
    match metric {
        RequirementMetric::Exits => return Some(entities.len() as f64),
        RequirementMetric::Throughput => {
            return if elapsed_ticks == 0 {
                Some(0.0)
            } else {
                Some(entities.len() as f64 / elapsed_ticks as f64)
            };
        }
        RequirementMetric::Makespan => {
            return Some(entities.iter().map(|e| e.exited_at.0).max().unwrap_or(0) as f64);
        }
        _ => {}
    }

    if entities.is_empty() {
        return None;
    }

    let mut lead_times: Vec<u64> = entities.iter().map(EntitySnapshot::total_lead_time).collect();
    lead_times.sort_unstable();

    match metric {
        RequirementMetric::LeadTimeAvg => {
            let sum: u128 = lead_times.iter().map(|&v| v as u128).sum();
            Some(sum as f64 / lead_times.len() as f64)
        }
        RequirementMetric::LeadTimeP50 => Some(percentile_u64(&lead_times, 0.50) as f64),
        RequirementMetric::LeadTimeP95 => Some(percentile_u64(&lead_times, 0.95) as f64),
        RequirementMetric::LeadTimeMax => lead_times.last().map(|&v| v as f64),
        RequirementMetric::ValueAddRatio => {
            let va: u128 = entities.iter().map(|e| e.value_add_ticks as u128).sum();
            let tot: u128 = lead_times.iter().map(|&v| v as u128).sum();
            Some(if tot == 0 { 0.0 } else { va as f64 / tot as f64 })
        }
        RequirementMetric::WaitRatio => {
            let w: u128 = entities.iter().map(|e| e.wait_ticks as u128).sum();
            let tot: u128 = lead_times.iter().map(|&v| v as u128).sum();
            Some(if tot == 0 { 0.0 } else { w as f64 / tot as f64 })
        }
        RequirementMetric::BlockedTimeRatio => {
            let b: u128 = entities.iter().map(|e| e.blocked_ticks as u128).sum();
            let tot: u128 = lead_times.iter().map(|&v| v as u128).sum();
            Some(if tot == 0 { 0.0 } else { b as f64 / tot as f64 })
        }
        _ => None,
    }
}

fn compute_lead_time_summary(samples: &[SeedSample]) -> LeadTimeSummary {
    let n = samples.len().max(1) as f64;
    let avg_exits_per_seed = samples.iter().map(|s| s.all_exited.len() as f64).sum::<f64>() / n;

    let mut avgs = Vec::new();
    let mut p50s = Vec::new();
    let mut p95s = Vec::new();
    let mut max_lt: Option<u64> = None;
    let mut va_ratios = Vec::new();
    let mut wait_ratios = Vec::new();
    let mut blk_ratios = Vec::new();
    let mut makespans = Vec::new();

    for s in samples {
        if let Some(v) = extract_entity_slice_metric(&s.all_exited, s.elapsed_ticks, &RequirementMetric::LeadTimeAvg) {
            avgs.push(v);
        }
        if let Some(v) = extract_entity_slice_metric(&s.all_exited, s.elapsed_ticks, &RequirementMetric::LeadTimeP50) {
            p50s.push(v);
        }
        if let Some(v) = extract_entity_slice_metric(&s.all_exited, s.elapsed_ticks, &RequirementMetric::LeadTimeP95) {
            p95s.push(v);
        }
        if let Some(m) = s.all_exited.iter().map(EntitySnapshot::total_lead_time).max() {
            max_lt = Some(max_lt.map_or(m, |cur| cur.max(m)));
        }
        if let Some(v) = extract_entity_slice_metric(&s.all_exited, s.elapsed_ticks, &RequirementMetric::ValueAddRatio) {
            va_ratios.push(v);
        }
        if let Some(v) = extract_entity_slice_metric(&s.all_exited, s.elapsed_ticks, &RequirementMetric::WaitRatio) {
            wait_ratios.push(v);
        }
        if let Some(v) = extract_entity_slice_metric(&s.all_exited, s.elapsed_ticks, &RequirementMetric::BlockedTimeRatio) {
            blk_ratios.push(v);
        }
        if !s.all_exited.is_empty() {
            let ms = s.all_exited.iter().map(|e| e.exited_at.0).max().unwrap_or(0) as f64;
            makespans.push(ms);
        }
    }

    LeadTimeSummary {
        avg_exits_per_seed,
        lead_time_avg: mean_opt(&avgs),
        lead_time_p50: mean_opt(&p50s),
        lead_time_p95: mean_opt(&p95s),
        lead_time_max: max_lt,
        value_add_ratio: mean_opt(&va_ratios),
        wait_ratio: mean_opt(&wait_ratios),
        blocked_ratio: mean_opt(&blk_ratios),
        makespan_avg: mean_opt(&makespans),
    }
}

fn rank_bottlenecks(samples: &[SeedSample], max_findings: usize) -> Vec<BottleneckFinding> {
    if samples.is_empty() {
        return Vec::new();
    }
    let n = samples.len() as f64;

    // Aggregate block metrics across seeds using deterministic BTreeMap.
    let mut block_agg: BTreeMap<String, (f64, f64, f64, f64, f64, f64)> = BTreeMap::new();
    for s in samples {
        for (path, b) in &s.kpis.blocks {
            // Skip pure sinks (they never saturate or hold WIP).
            if s.sinks.contains_key(path) {
                continue;
            }
            let entry = block_agg.entry(path.clone()).or_insert((0.0, 0.0, 0.0, 0.0, 0.0, 0.0));
            entry.0 += b.utilization / n;
            entry.1 += b.blocked_ratio / n;
            entry.2 += b.down_ratio / n;
            entry.3 += b.avg_wip / n;
            entry.4 += b.max_wip as f64 / n;
            entry.5 += b.latency_p95.unwrap_or(0) as f64 / n;
        }
    }

    let mut findings = Vec::new();
    for (path, (util, blocked, down, avg_wip, max_wip, lat_p95)) in block_agg {
        // Queue-like blocks have utilization == 0 but high avg_wip/max_wip.
        let wip_pressure = if util < 0.01 && avg_wip > 0.0 {
            (avg_wip / (avg_wip + 5.0)).clamp(0.0, 0.95)
        } else {
            0.0
        };
        let score = util
            .max(blocked)
            .max(down * 1.2)
            .max(wip_pressure)
            .clamp(0.0, 1.0);
        if score < 0.15 {
            continue;
        }

        let (symptom, rec) = if down >= 0.15 && down * 1.2 >= util && down >= blocked {
            (
                "downtime",
                format!(
                    "Block '{path}' is down {:.1}% of the time; reduce MTTR, improve reliability (MTBF), or add a redundant parallel unit.",
                    down * 100.0
                ),
            )
        } else if blocked >= 0.25 && blocked >= util {
            (
                "downstream_blocking",
                format!(
                    "Block '{path}' is blocked {:.1}% of the time; increase downstream capacity or expand the intermediate buffer.",
                    blocked * 100.0
                ),
            )
        } else if util >= wip_pressure {
            (
                "high_utilization",
                format!(
                    "Block '{path}' is running at {:.1}% utilization (p95 sojourn {:.1} ticks); add parallel capacity, speed up processing, or offload work.",
                    util * 100.0,
                    lat_p95
                ),
            )
        } else {
            (
                "queue_buildup",
                format!(
                    "Buffer/queue '{path}' averages {:.1} WIP (peak {:.1}); add capacity to the immediately downstream step.",
                    avg_wip, max_wip
                ),
            )
        };

        let mut metrics = BTreeMap::new();
        metrics.insert("utilization".to_string(), util);
        metrics.insert("blocked_ratio".to_string(), blocked);
        metrics.insert("down_ratio".to_string(), down);
        metrics.insert("avg_wip".to_string(), avg_wip);
        metrics.insert("max_wip".to_string(), max_wip);
        metrics.insert("latency_p95".to_string(), lat_p95);

        findings.push(BottleneckFinding {
            kind: BottleneckKind::Block,
            path,
            severity_score: score,
            primary_symptom: symptom.to_string(),
            metrics,
            recommendation: rec,
        });
    }

    // Aggregate ResourcePool contention across seeds.
    let mut pool_agg: BTreeMap<String, (f64, f64, f64, f64)> = BTreeMap::new();
    for s in samples {
        for (key, p) in &s.kpis.pools {
            let entry = pool_agg.entry(key.clone()).or_insert((0.0, 0.0, 0.0, 0.0));
            entry.0 += p.utilization / n;
            entry.1 += p.contention_count as f64 / n;
            entry.2 += p.avg_wait_ticks / n;
            entry.3 += p.total_seizes as f64 / n;
        }
    }

    for (key, (util, contention, avg_wait, seizes)) in pool_agg {
        let contention_rate = if seizes > 0.0 {
            (contention / seizes).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let score = util.max(contention_rate).clamp(0.0, 1.0);
        if score < 0.20 && contention < 1.0 {
            continue;
        }

        let mut metrics = BTreeMap::new();
        metrics.insert("utilization".to_string(), util);
        metrics.insert("contention_count".to_string(), contention);
        metrics.insert("avg_wait_ticks".to_string(), avg_wait);
        metrics.insert("total_seizes".to_string(), seizes);

        let rec = format!(
            "Resource pool '{key}' has {:.1}% utilization with {:.1} contended seizes (avg wait {:.1} ticks); increase pool capacity or shorten resource hold duration.",
            util * 100.0,
            contention,
            avg_wait
        );

        findings.push(BottleneckFinding {
            kind: BottleneckKind::Pool,
            path: key,
            severity_score: score,
            primary_symptom: "resource_contention".to_string(),
            metrics,
            recommendation: rec,
        });
    }

    findings.sort_by(|a, b| {
        b.severity_score
            .total_cmp(&a.severity_score)
            .then_with(|| a.path.cmp(&b.path))
    });
    findings.truncate(max_findings);
    findings
}

fn mean_opt(vals: &[f64]) -> Option<f64> {
    if vals.is_empty() {
        None
    } else {
        Some(vals.iter().sum::<f64>() / vals.len() as f64)
    }
}

fn percentile_u64(sorted: &[u64], q: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn percentile_f64(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Helper: builds a general business workflow (Intake -> Inbox -> Seize Reviewer -> Review -> Release -> Done).
    fn build_approval_workflow(reviewer_capacity: u32, review_ticks: i64) -> ModelIR {
        let val = json!({
            "schema_version": "1.0.0",
            "name": "approval_workflow",
            "pools": [
                { "name": "reviewers", "capacity": reviewer_capacity }
            ],
            "blocks": [
                {
                    "id": "intake",
                    "kind": {
                        "kind": "source",
                        "entity_type": "Ticket",
                        "interarrival": { "op": "lit", "value": { "type": "duration", "value": 10 } }
                    },
                    "ports": [{ "name": "out", "direction": "output" }]
                },
                {
                    "id": "inbox",
                    "kind": { "kind": "queue" },
                    "ports": [
                        { "name": "in", "direction": "input" },
                        { "name": "out", "direction": "output" }
                    ]
                },
                {
                    "id": "seize_rev",
                    "kind": { "kind": "seize", "pool": "reviewers", "units": 1 },
                    "ports": [
                        { "name": "in", "direction": "input" },
                        { "name": "out", "direction": "output" }
                    ]
                },
                {
                    "id": "review",
                    "kind": {
                        "kind": "processor",
                        "capacity": reviewer_capacity.max(1),
                        "duration": { "op": "lit", "value": { "type": "duration", "value": review_ticks } }
                    },
                    "ports": [
                        { "name": "in", "direction": "input" },
                        { "name": "out", "direction": "output" }
                    ]
                },
                {
                    "id": "release_rev",
                    "kind": { "kind": "release", "pool": "reviewers", "units": 1 },
                    "ports": [
                        { "name": "in", "direction": "input" },
                        { "name": "out", "direction": "output" }
                    ]
                },
                {
                    "id": "done",
                    "kind": { "kind": "sink" },
                    "ports": [{ "name": "in", "direction": "input" }]
                }
            ],
            "edges": [
                { "from_block": "intake", "from_port": "out", "to_block": "inbox", "to_port": "in" },
                { "from_block": "inbox", "from_port": "out", "to_block": "seize_rev", "to_port": "in" },
                { "from_block": "seize_rev", "from_port": "out", "to_block": "review", "to_port": "in" },
                { "from_block": "review", "from_port": "out", "to_block": "release_rev", "to_port": "in" },
                { "from_block": "release_rev", "from_port": "out", "to_block": "done", "to_port": "in" }
            ]
        });
        serde_json::from_value(val).expect("valid approval workflow ModelIR")
    }

    /// Helper: builds a 2-stage manufacturing line (Source -> Buf1 -> Mach1 -> Buf2 -> Mach2 -> Sink).
    fn build_manufacturing_line(mach2_ticks: i64, mach2_cap: u32) -> ModelIR {
        let val = json!({
            "schema_version": "1.0.0",
            "name": "mfg_line",
            "blocks": [
                {
                    "id": "src",
                    "kind": {
                        "kind": "source",
                        "entity_type": "Part",
                        "interarrival": { "op": "lit", "value": { "type": "duration", "value": 10 } }
                    },
                    "ports": [{ "name": "out", "direction": "output" }]
                },
                {
                    "id": "buf1",
                    "kind": { "kind": "queue", "capacity": 10 },
                    "ports": [
                        { "name": "in", "direction": "input" },
                        { "name": "out", "direction": "output" }
                    ]
                },
                {
                    "id": "mach1",
                    "kind": {
                        "kind": "processor",
                        "capacity": 1,
                        "duration": { "op": "lit", "value": { "type": "duration", "value": 8 } }
                    },
                    "ports": [
                        { "name": "in", "direction": "input" },
                        { "name": "out", "direction": "output" }
                    ]
                },
                {
                    "id": "buf2",
                    "kind": { "kind": "queue", "capacity": 5 },
                    "ports": [
                        { "name": "in", "direction": "input" },
                        { "name": "out", "direction": "output" }
                    ]
                },
                {
                    "id": "mach2",
                    "kind": {
                        "kind": "processor",
                        "capacity": mach2_cap,
                        "duration": { "op": "lit", "value": { "type": "duration", "value": mach2_ticks } }
                    },
                    "ports": [
                        { "name": "in", "direction": "input" },
                        { "name": "out", "direction": "output" }
                    ]
                },
                {
                    "id": "sink",
                    "kind": { "kind": "sink" },
                    "ports": [{ "name": "in", "direction": "input" }]
                }
            ],
            "edges": [
                { "from_block": "src", "from_port": "out", "to_block": "buf1", "to_port": "in" },
                { "from_block": "buf1", "from_port": "out", "to_block": "mach1", "to_port": "in" },
                { "from_block": "mach1", "from_port": "out", "to_block": "buf2", "to_port": "in" },
                { "from_block": "buf2", "from_port": "out", "to_block": "mach2", "to_port": "in" },
                { "from_block": "mach2", "from_port": "out", "to_block": "sink", "to_port": "in" }
            ]
        });
        serde_json::from_value(val).expect("valid manufacturing line ModelIR")
    }

    #[test]
    fn workflow_detects_sla_failure_and_identifies_pool_bottleneck() {
        // Interarrival = 10, review = 15 with 1 reviewer -> overloaded!
        let overloaded = build_approval_workflow(1, 15);
        let spec = RequirementsSpec {
            name: "support_sla".to_string(),
            description: Some(
                "Tickets must finish within 30 ticks with <=85% reviewer utilization".to_string(),
            ),
            requirements: vec![
                Requirement {
                    id: "REQ-LT".to_string(),
                    description: "p95 lead time <= 30 ticks".to_string(),
                    target: RequirementTarget::Sink {
                        path: "done".to_string(),
                    },
                    metric: RequirementMetric::LeadTimeP95,
                    op: ComparisonOp::Lte,
                    target_value: 30.0,
                    tolerance: None,
                    replication: ReplicationRule::AllSeeds,
                    severity: RequirementSeverity::Must,
                },
                Requirement {
                    id: "REQ-POOL".to_string(),
                    description: "Reviewer utilization <= 0.85".to_string(),
                    target: RequirementTarget::Pool {
                        key: "reviewers".to_string(),
                    },
                    metric: RequirementMetric::Utilization,
                    op: ComparisonOp::Lte,
                    target_value: 0.85,
                    tolerance: None,
                    replication: ReplicationRule::Mean,
                    severity: RequirementSeverity::Must,
                },
            ],
        };

        let cfg = VerificationConfig::multi_seed(500, 3);
        let report = verify_requirements(&overloaded, &spec, &cfg);
        assert_eq!(report.overall_status, VerificationStatus::Fail);
        assert_eq!(report.summary.must_failed, 2);
        assert!(
            report
                .bottlenecks
                .iter()
                .any(|b| b.kind == BottleneckKind::Pool && b.path.contains("reviewers")),
            "expected reviewers pool in bottlenecks: {:?}",
            report.bottlenecks
        );

        // Now compare against a 2-reviewer redesign!
        let redesign = ScenarioCandidate {
            name: "two_reviewers".to_string(),
            model: build_approval_workflow(2, 15),
        };
        let cmp = compare_scenarios("baseline_1_reviewer", &overloaded, &[redesign], &spec, &cfg);
        assert_eq!(cmp.baseline.overall_status, VerificationStatus::Fail);
        assert_eq!(cmp.candidates[0].overall_status, VerificationStatus::Pass);
        assert_eq!(cmp.recommended_scenario, "two_reviewers");
        assert!(cmp.candidates[0].deltas_vs_baseline["REQ-LT"] < 0.0);
    }

    #[test]
    fn manufacturing_line_verifies_throughput_and_diagnoses_slow_station() {
        // Mach2 takes 16 ticks with cap 1 while arrivals are every 10 ticks -> bottleneck at mach2.
        let slow_line = build_manufacturing_line(16, 1);
        let fast_line = build_manufacturing_line(16, 2);
        let spec = RequirementsSpec {
            name: "line_targets".to_string(),
            description: None,
            requirements: vec![
                Requirement {
                    id: "REQ-THRU".to_string(),
                    description: "At least 45 parts produced in 500 ticks".to_string(),
                    target: RequirementTarget::System,
                    metric: RequirementMetric::Exits,
                    op: ComparisonOp::Gte,
                    target_value: 45.0,
                    tolerance: None,
                    replication: ReplicationRule::Mean,
                    severity: RequirementSeverity::Must,
                },
                Requirement {
                    id: "REQ-LT".to_string(),
                    description: "Mean lead time <= 30 ticks".to_string(),
                    target: RequirementTarget::System,
                    metric: RequirementMetric::LeadTimeAvg,
                    op: ComparisonOp::Lte,
                    target_value: 30.0,
                    tolerance: None,
                    replication: ReplicationRule::Mean,
                    severity: RequirementSeverity::Must,
                },
            ],
        };

        let cfg = VerificationConfig::single_seed(500, 7);
        let rep_slow = verify_requirements(&slow_line, &spec, &cfg);
        assert_eq!(rep_slow.overall_status, VerificationStatus::Fail);
        assert!(
            rep_slow.bottlenecks.iter().any(|b| b.path == "mach2"),
            "expected mach2 in bottlenecks: {:?}",
            rep_slow.bottlenecks
        );

        let rep_fast = verify_requirements(&fast_line, &spec, &cfg);
        assert_eq!(rep_fast.overall_status, VerificationStatus::Pass);
        assert_eq!(rep_fast.summary.must_passed, 2);
    }

    #[test]
    fn invalid_model_returns_static_error_status() {
        let bad: ModelIR = serde_json::from_value(json!({
            "schema_version": "1.0.0",
            "name": "broken",
            "blocks": [],
            "edges": [
                { "from_block": "missing_a", "from_port": "out", "to_block": "missing_b", "to_port": "in" }
            ]
        }))
        .expect("valid JSON");
        let spec = RequirementsSpec::default();
        let rep = verify_requirements(&bad, &spec, &VerificationConfig::single_seed(100, 0));
        assert_eq!(rep.overall_status, VerificationStatus::StaticError);
        assert!(!rep.static_valid);
        assert!(!rep.static_diagnostics.is_empty());
    }

    #[test]
    fn parameter_sweep_finds_minimum_capacity_satisfying_requirements() {
        let model = build_manufacturing_line(16, 1);
        let spec = RequirementsSpec {
            name: "line_sla".to_string(),
            description: None,
            requirements: vec![Requirement {
                id: "REQ-LT".to_string(),
                description: "Mean lead time <= 30 ticks".to_string(),
                target: RequirementTarget::System,
                metric: RequirementMetric::LeadTimeAvg,
                op: ComparisonOp::Lte,
                target_value: 30.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            }],
        };

        let sweep = parameter_sweep(
            &model,
            &SweepTarget::BlockCapacity {
                block_id: "mach2".to_string(),
            },
            &[1, 2, 3],
            &spec,
            &VerificationConfig::single_seed(500, 0),
        )
        .expect("valid sweep");

        assert_eq!(sweep.points.len(), 3);
        assert_eq!(sweep.points[0].overall_status, VerificationStatus::Fail);
        assert_eq!(sweep.points[1].overall_status, VerificationStatus::Pass);
        assert_eq!(sweep.min_passing_value, Some(2));
        assert_eq!(sweep.first_passing_value, Some(2));
    }

    #[test]
    fn sink_attr_invariant_verifies_pass_fail_and_rejects_non_bool_predicate() {
        let mut model = build_manufacturing_line(10, 2);
        for b in &mut model.blocks {
            if let BlockKind::Source { initial_attrs, .. } = &mut b.kind {
                initial_attrs.insert("verified".to_string(), Expr::lit_bool(true));
            }
            if b.id == "mach1" {
                b.code_ref = Some(des_ir::CodeRef {
                    file: Some("src/pipeline.rs".to_string()),
                    symbol: Some("step_one".to_string()),
                    route_or_event: None,
                    notes: None,
                });
            }
        }

        let pass_spec = RequirementsSpec {
            name: "inv_pass".to_string(),
            description: None,
            requirements: vec![Requirement {
                id: "REQ-INV-OK".to_string(),
                description: "All entities at sink must be verified".to_string(),
                target: RequirementTarget::Sink {
                    path: "sink".to_string(),
                },
                metric: RequirementMetric::SinkAttrInvariant {
                    predicate: Expr::binary(
                        BinaryOp::Eq,
                        Expr::entity_attr("verified"),
                        Expr::lit_bool(true),
                    ),
                },
                op: ComparisonOp::Gte,
                target_value: 1.0,
                tolerance: None,
                replication: ReplicationRule::AllSeeds,
                severity: RequirementSeverity::Must,
            }],
        };

        let cfg = VerificationConfig::multi_seed(200, 2);
        let (rep, bundle_opt) = verify_requirements_with_viz(&model, &pass_spec, &cfg, 50);
        assert_eq!(rep.overall_status, VerificationStatus::Pass);
        assert_eq!(rep.results[0].observed_mean, Some(1.0));
        let bundle = bundle_opt.expect("viz bundle recorded");
        assert_eq!(bundle.verification, Some(rep.clone()));

        let m1 = render_mermaid_diagram(&model, Some(&rep), true);
        let m2 = render_mermaid_diagram(&model, Some(&rep), true);
        assert_eq!(m1, m2, "Mermaid output must be byte-for-byte deterministic");
        assert!(m1.contains("flowchart LR"));
        assert!(m1.contains("src/pipeline.rs::step_one"));

        // Non-boolean predicate must fail statically with a diagnostic.
        let bad_spec = RequirementsSpec {
            name: "inv_bad_type".to_string(),
            description: None,
            requirements: vec![Requirement {
                id: "REQ-INV-BAD".to_string(),
                description: "Non-boolean predicate".to_string(),
                target: RequirementTarget::Sink {
                    path: "sink".to_string(),
                },
                metric: RequirementMetric::SinkAttrInvariant {
                    predicate: Expr::lit_int(42),
                },
                op: ComparisonOp::Gte,
                target_value: 1.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            }],
        };
        let bad_rep = verify_requirements(&model, &bad_spec, &cfg);
        assert_eq!(bad_rep.overall_status, VerificationStatus::StaticError);
        assert!(!bad_rep.static_valid);
    }
}
