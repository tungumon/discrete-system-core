//! Local stdio JSON-RPC 2.0 MCP server exposing `des-ir`, `des-validator`, and `des-core` tools.

#![deny(missing_docs)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::Command;

use des_core::viz_recorder::VizConfig;
use des_core::Simulation;
use des_ir::{ConformanceReport, ModelIR, RequirementsSpec, SweepTarget, Tick, VerificationReport};
use des_validator::validate_model;
use des_verify::{
    check_codebase_conformance, compare_scenarios, conformance_viz_bundle, diagnose_bottlenecks,
    parameter_sweep, render_mermaid_view, verify_requirements, verify_requirements_with_viz,
    DiagramView, ScenarioCandidate, VerificationConfig,
};
use serde_json::{json, Value};

/// Handles a single newline-delimited JSON-RPC 2.0 request and returns an optional response line.
pub fn handle_json_rpc_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let req: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(e) => {
            return Some(
                json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                })
                .to_string(),
            );
        }
    };

    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // Notifications carry no `id` and expect no reply.
    let resp_id = id?;

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "des-mcp",
                "version": env!("CARGO_PKG_VERSION")
            }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => handle_tool_call(&params),
        _ => Err((-32601, format!("Method not found: {method}"))),
    };

    let payload = match result {
        Ok(val) => json!({ "jsonrpc": "2.0", "id": resp_id, "result": val }),
        Err((code, message)) => {
            json!({ "jsonrpc": "2.0", "id": resp_id, "error": { "code": code, "message": message } })
        }
    };
    Some(payload.to_string())
}

/// Runs the blocking newline-delimited JSON-RPC 2.0 loop over `reader` and `writer`.
pub fn serve_stdio<R: BufRead, W: Write>(reader: R, mut writer: W) -> io::Result<()> {
    for line in reader.lines() {
        let line = line?;
        if let Some(reply) = handle_json_rpc_line(&line) {
            writeln!(writer, "{reply}")?;
            writer.flush()?;
        }
    }
    Ok(())
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "des_check_env",
            "description": "Inspect local toolchains (rustc, cargo, python3, node, npm) required to build, run, and visualize simulations.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "des_get_schema",
            "description": "Return the canonical JSON Schema for ModelIR, VizBundle, or RequirementsSpec.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["model_ir", "viz_bundle", "requirements_spec", "conformance_report"], "default": "model_ir" }
                }
            }
        },
        {
            "name": "des_list_blocks",
            "description": "List all core flow primitives, CompositeBlueprint rules, manufacturing blueprints, and general workflow composition patterns.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "des_validate_model",
            "description": "Run the 3-stage Rust static validator against a ModelIR JSON document.",
            "inputSchema": {
                "type": "object",
                "required": ["model"],
                "properties": { "model": { "type": "object" } }
            }
        },
        {
            "name": "des_run_simulation",
            "description": "Validate, compile, and run a ModelIR natively in Rust, returning precalculated KPIs and optionally writing a VizBundle file.",
            "inputSchema": {
                "type": "object",
                "required": ["model", "stop_tick"],
                "properties": {
                    "model": { "type": "object" },
                    "stop_tick": { "type": "integer", "minimum": 0 },
                    "seed": { "type": "integer", "default": 0 },
                    "viz_output_path": { "type": "string" },
                    "keyframe_interval": { "type": "integer", "minimum": 1, "default": 100 },
                    "start_tick": { "type": "integer", "minimum": 0 },
                    "end_tick": { "type": "integer", "minimum": 0 },
                    "module_prefix": { "type": "string" }
                }
            }
        },
        {
            "name": "des_verify_requirements",
            "description": "Validate, simulate (single or multi-seed with optional warm-up), and formally verify a ModelIR against a RequirementsSpec, returning a pass/fail scorecard, end-to-end lead-time breakdown, and ranked bottleneck findings.",
            "inputSchema": {
                "type": "object",
                "required": ["model", "requirements", "stop_tick"],
                "properties": {
                    "model": { "type": "object" },
                    "requirements": { "type": "object" },
                    "stop_tick": { "type": "integer", "minimum": 1 },
                    "warmup_tick": { "type": "integer", "minimum": 0 },
                    "seeds": { "type": "array", "items": { "type": "integer", "minimum": 0 } },
                    "num_seeds": { "type": "integer", "minimum": 1, "default": 1 },
                    "max_bottlenecks": { "type": "integer", "minimum": 1, "default": 5 },
                    "viz_bundle_path": { "type": "string", "description": "Optional file path to atomically write a combined VizBundle (with embedded verification report) for viz-viewer." },
                    "viz_bundle": { "type": "boolean", "default": false },
                    "keyframe_interval": { "type": "integer", "minimum": 1, "default": 100 }
                }
            }
        },
        {
            "name": "des_compare_scenarios",
            "description": "Compare a baseline ModelIR against one or more candidate redesigns under the same RequirementsSpec and seeds, returning per-requirement deltas and a recommended scenario.",
            "inputSchema": {
                "type": "object",
                "required": ["baseline", "candidates", "requirements", "stop_tick"],
                "properties": {
                    "baseline_name": { "type": "string", "default": "baseline" },
                    "baseline": { "type": "object" },
                    "candidates": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["name", "model"],
                            "properties": {
                                "name": { "type": "string" },
                                "model": { "type": "object" }
                            }
                        }
                    },
                    "requirements": { "type": "object" },
                    "stop_tick": { "type": "integer", "minimum": 1 },
                    "warmup_tick": { "type": "integer", "minimum": 0 },
                    "seeds": { "type": "array", "items": { "type": "integer", "minimum": 0 } },
                    "num_seeds": { "type": "integer", "minimum": 1, "default": 1 },
                    "max_bottlenecks": { "type": "integer", "minimum": 1, "default": 5 }
                }
            }
        },
        {
            "name": "des_diagnose_bottlenecks",
            "description": "Run a ModelIR (single or multi-seed) and return end-to-end lead-time breakdown (value-add vs wait vs blocked) plus ranked block and resource-pool bottlenecks with actionable recommendations.",
            "inputSchema": {
                "type": "object",
                "required": ["model", "stop_tick"],
                "properties": {
                    "model": { "type": "object" },
                    "stop_tick": { "type": "integer", "minimum": 1 },
                    "warmup_tick": { "type": "integer", "minimum": 0 },
                    "seeds": { "type": "array", "items": { "type": "integer", "minimum": 0 } },
                    "num_seeds": { "type": "integer", "minimum": 1, "default": 1 },
                    "max_bottlenecks": { "type": "integer", "minimum": 1, "default": 5 }
                }
            }
        },
        {
            "name": "des_parameter_sweep",
            "description": "Sweep a pool capacity, block capacity, processor duration, or source interarrival across candidate integer values to find the minimum value satisfying all requirements.",
            "inputSchema": {
                "type": "object",
                "required": ["model", "target", "values", "requirements", "stop_tick"],
                "properties": {
                    "model": { "type": "object" },
                    "target": { "type": "object" },
                    "values": { "type": "array", "items": { "type": "integer", "minimum": 1 } },
                    "requirements": { "type": "object" },
                    "stop_tick": { "type": "integer", "minimum": 1 },
                    "warmup_tick": { "type": "integer", "minimum": 0 },
                    "seeds": { "type": "array", "items": { "type": "integer", "minimum": 0 } },
                    "num_seeds": { "type": "integer", "minimum": 1, "default": 1 },
                    "max_bottlenecks": { "type": "integer", "minimum": 1, "default": 5 }
                }
            }
        },
        {
            "name": "des_check_conformance",
            "description": "Check model code anchors in a repository and combine them with semantic and domain review evidence.",
            "inputSchema": {
                "type": "object",
                "required": ["model", "repo_root"],
                "properties": {
                    "model": { "type": "object" },
                    "repo_root": { "type": "string" },
                    "agent_audits": { "type": "array", "items": { "type": "object" } },
                    "include_viz": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "des_render_diagram",
            "description": "Render a deterministic Mermaid system, module, part, or dependency view with optional evidence overlays.",
            "inputSchema": {
                "type": "object",
                "required": ["model"],
                "properties": {
                    "model": { "type": "object" },
                    "verification": { "type": "object", "description": "Optional VerificationReport to highlight bottlenecks and sink verdicts." },
                    "view": { "type": "string", "enum": ["system", "module", "part", "dependency"], "default": "module" },
                    "scope_module": { "type": "string", "description": "Optional canonical module path." },
                    "conformance": { "type": "object", "description": "Optional ConformanceReport with review evidence." },
                    "include_code_refs": { "type": "boolean", "default": true }
                }
            }
        }
    ])
}

fn text_content(text: String, is_error: bool) -> Value {
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    })
}

fn handle_tool_call(params: &Value) -> Result<Value, (i32, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "Missing tool name".to_string()))?;
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));

    match name {
        "des_check_env" => {
            let report = json!({
                "rustc": probe_cmd("rustc", &["--version"]),
                "cargo": probe_cmd("cargo", &["--version"]),
                "python3": probe_cmd("python3", &["--version"]),
                "node": probe_cmd("node", &["--version"]),
                "npm": probe_cmd("npm", &["--version"])
            });
            Ok(text_content(serialize_pretty(&report)?, false))
        }
        "des_get_schema" => {
            let kind = args
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("model_ir");
            let schema = match kind {
                "model_ir" => des_ir::model_ir_json_schema(),
                "viz_bundle" => des_ir::viz_bundle_json_schema(),
                "requirements_spec" => des_ir::requirements_spec_json_schema(),
                "conformance_report" => des_ir::conformance_report_json_schema(),
                other => return Ok(text_content(format!("Unknown schema kind: {other}"), true)),
            };
            Ok(text_content(schema, false))
        }
        "des_list_blocks" => {
            let catalog = json!({
                "primitives": [
                    { "kind": "source", "ports": ["out"], "time_advancing": true, "summary": "Generates entities from interarrival expression." },
                    { "kind": "queue", "ports": ["in", "out"], "time_advancing": false, "summary": "Bounded or unbounded buffer with pluggable discipline." },
                    { "kind": "processor", "ports": ["in", "out", "exception?"], "time_advancing": true, "summary": "Concurrency-bounded work block with schedule, failures, interrupt policy." },
                    { "kind": "sink", "ports": ["in"], "time_advancing": false, "summary": "Terminal collector tracking lead-time breakdowns." },
                    { "kind": "combiner", "ports": ["<recipe>", "out"], "time_advancing": false, "summary": "Zero-time container kitting or recipe transform assembly." },
                    { "kind": "splitter", "ports": ["in", "out|<outputs>"], "time_advancing": false, "summary": "Zero-time lossless unpack or disassembly." },
                    { "kind": "seize", "ports": ["in", "out"], "time_advancing": false, "summary": "Zero-time ResourcePool acquisition." },
                    { "kind": "release", "ports": ["in", "out"], "time_advancing": false, "summary": "Zero-time ResourcePool release." },
                    { "kind": "action", "ports": ["in", "out"], "time_advancing": true, "summary": "Applies compiled effects immediately or after an optional duration." },
                    { "kind": "decision", "ports": ["in", "<branches>", "<default>"], "time_advancing": false, "summary": "Selects the first true branch or the default output." },
                    { "kind": "signal", "ports": ["in", "out"], "time_advancing": false, "summary": "Publishes a signal with an optional correlation key, payload, and delivery delay." },
                    { "kind": "await", "ports": ["in", "out", "exception?"], "time_advancing": false, "summary": "Waits for a matching signal or an optional timeout." },
                    { "kind": "takt_line", "ports": ["in", "out", "exception?"], "time_advancing": true, "summary": "Zero-polling pulsed takt assembly line with Stop-and-Fix or Push-Through carryover and optional PERT TaskGraph constraints." },
                    { "kind": "composite", "ports": ["<external_ports>"], "time_advancing": false, "summary": "Instantiates a reusable CompositeBlueprint." }
                ],
                "manufacturing_library": [
                    { "name": "Workstation", "package": "des_manufacturing", "ports": ["in", "out", "exception?"] },
                    { "name": "AssemblyStation", "package": "des_manufacturing", "ports": ["<recipe>", "out"] },
                    { "name": "Buffer", "package": "des_manufacturing", "ports": ["in", "out"] },
                    { "name": "QualityGate", "package": "des_manufacturing", "ports": ["in", "pass", "rework?"] },
                    { "name": "ShiftWorkforce", "package": "des_manufacturing", "summary": "Pairs recurring shift/break/vacation Schedule with ResourcePool." },
                    { "name": "ParallelStation", "package": "des_manufacturing", "ports": ["in", "out", "exception?"], "summary": "Pattern A: shared input queue routing across N parallel workstation lanes merged to a single output." },
                    { "name": "TaktLine", "package": "des_manufacturing", "ports": ["in", "out", "exception?"], "summary": "Pulsed assembly line supporting StopAndFix and PushThrough (EndOfLineOnly | DownstreamIfEligible) with PERT TaskGraph constraints." },
                    { "name": "EndOfLineReworkBay", "package": "des_manufacturing", "summary": "Optional end-of-line hospital bay attached to TaktLine to complete outstanding traveled work and teardown penalties." }
                ],
                "workflow_patterns": [
                    { "name": "HumanTask", "composition": "Queue -> Seize(role_pool) -> Processor(duration) -> Release(role_pool)", "summary": "Models a person/team step constrained by shared staff capacity and optional shift schedules." },
                    { "name": "ApprovalGate", "composition": "Processor + conditional/probabilistic RoutingPolicy (pass / rework / escalate)", "summary": "Models review, QA, or compliance gates with pass, rework loop, or escalation branches." },
                    { "name": "ParallelForkJoin", "composition": "Splitter -> parallel branches -> Combiner(recipe)", "summary": "Splits a request into concurrent sub-tasks and synchronizes completion before proceeding." },
                    { "name": "PriorityTriage", "composition": "Queue(priority) -> conditional RoutingPolicy -> tiered Processor lanes", "summary": "Routes urgent/SLA-sensitive work items ahead of standard items." },
                    { "name": "BatchProcessing", "composition": "Combiner(batch_size) -> Processor -> Splitter", "summary": "Accumulates N items into a batch before processing and unpacking." }
                ],
                "software_library": [
                    { "name": "AppService", "package": "des_software", "ports": ["in", "out", "timeout?", "exception?"], "summary": "Stateless microservice with concurrency, latency, optional thread pool, and request timeout." },
                    { "name": "LoadBalancer", "package": "des_software", "ports": ["in", "out", "timeout?"], "summary": "L4/L7 load balancer routing across N backend instances." },
                    { "name": "ApiGateway", "package": "des_software", "ports": ["in", "out", "call_<branch>*", "resp_<branch>*", "timeout?"], "summary": "Ingress gateway with optional queue timeout and attribute-preserving scatter-gather RPC fan-out/join." },
                    { "name": "RateLimiter", "package": "des_software", "ports": ["in", "accepted", "rejected?"], "summary": "Admission control shedding excess load to HTTP 429 rejected port." },
                    { "name": "CircuitBreaker", "package": "des_software", "ports": ["in", "out", "open_fallback?"], "summary": "Fast-fails requests to open_fallback once consecutive failures reach threshold." },
                    { "name": "CacheLayer", "package": "des_software", "ports": ["in", "hit", "miss?"], "summary": "Cache-aside (Redis/CDN) routing hits vs misses." },
                    { "name": "Database", "package": "des_software", "ports": ["in", "out", "timeout?"], "summary": "Database server with encapsulated connection pool and query concurrency." },
                    { "name": "ReplicatedDatabase", "package": "des_software", "ports": ["in", "out"], "summary": "Primary + R read-replica database splitting writes from reads." },
                    { "name": "MessageBroker", "package": "des_software", "ports": ["in", "out", "dlq?", "timeout?"], "summary": "Async broker with consumer group, bounded retries, and Dead-Letter Queue." },
                    { "name": "StreamProcessor", "package": "des_software", "ports": ["in", "out", "timeout?"], "summary": "Micro-batching stream pipeline preserving event attributes losslessly." },
                    { "name": "GpuCluster", "package": "des_software", "ports": ["in", "out", "timeout?"], "summary": "Multi-GPU serving cluster with encapsulated KV-cache pool and GPU replicas." },
                    { "name": "LlmInferenceEngine", "package": "des_software", "ports": ["in", "out", "timeout?"], "summary": "Two-phase LLM inference engine (Prefill/TTFT -> KV-Cache -> Decode/TPOT) with optional prefix cache." }
                ],
                "path_separator": "/"
            });
            Ok(text_content(serialize_pretty(&catalog)?, false))
        }
        "des_validate_model" => {
            let model_val = args
                .get("model")
                .ok_or((-32602, "Missing required argument 'model'".to_string()))?;
            let model: ModelIR = match serde_json::from_value(model_val.clone()) {
                Ok(m) => m,
                Err(e) => return Ok(text_content(format!("Invalid ModelIR JSON: {e}"), true)),
            };
            let report = validate_model(&model);
            let out = json!({
                "valid": report.is_valid(),
                "error_count": report.error_count(),
                "warning_count": report.warning_count(),
                "diagnostics": report.diagnostics
            });
            Ok(text_content(serialize_pretty(&out)?, false))
        }
        "des_run_simulation" => {
            let model_val = args
                .get("model")
                .ok_or((-32602, "Missing required argument 'model'".to_string()))?;
            let stop_tick = args
                .get("stop_tick")
                .and_then(Value::as_u64)
                .ok_or((-32602, "Missing required argument 'stop_tick'".to_string()))?;
            let seed = args.get("seed").and_then(Value::as_u64).unwrap_or(0);
            let model: ModelIR = match serde_json::from_value(model_val.clone()) {
                Ok(m) => m,
                Err(e) => return Ok(text_content(format!("Invalid ModelIR JSON: {e}"), true)),
            };
            let mut sim = match Simulation::from_model(&model, seed) {
                Ok(s) => s,
                Err(report) => {
                    return Ok(text_content(serialize_pretty(&report)?, true));
                }
            };
            let viz_output_path = args.get("viz_output_path").and_then(Value::as_str);
            if viz_output_path.is_some() {
                sim.enable_viz_recording(VizConfig {
                    keyframe_interval: args
                        .get("keyframe_interval")
                        .and_then(Value::as_u64)
                        .unwrap_or(100)
                        .max(1),
                    start_tick: args.get("start_tick").and_then(Value::as_u64),
                    end_tick: args.get("end_tick").and_then(Value::as_u64),
                    module_prefix: args
                        .get("module_prefix")
                        .and_then(Value::as_str)
                        .map(String::from),
                });
            }
            sim.run_until(Tick(stop_tick));

            let mut written_viz: Option<String> = None;
            if let Some(path_str) = viz_output_path {
                if let Some(bundle) = sim.export_viz_bundle() {
                    let path = Path::new(path_str);
                    if let Some(parent) = path.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let encoded = serialize_pretty(&bundle)?;
                    fs::write(path, encoded)
                        .map_err(|e| (-32603, format!("Failed to write VizBundle to {path_str}: {e}")))?;
                    written_viz = Some(path_str.to_string());
                }
            }

            let out = json!({
                "end_tick": sim.now().0,
                "kpis": sim.all_kpis(),
                "rejected_commands": sim.rejected_commands(),
                "viz_output_path": written_viz
            });
            Ok(text_content(serialize_pretty(&out)?, false))
        }
        "des_verify_requirements" => {
            let model_val = args
                .get("model")
                .ok_or((-32602, "Missing required argument 'model'".to_string()))?;
            let req_val = args
                .get("requirements")
                .ok_or((-32602, "Missing required argument 'requirements'".to_string()))?;
            let config = parse_verification_config(&args)?;

            let model: ModelIR = match serde_json::from_value(model_val.clone()) {
                Ok(m) => m,
                Err(e) => return Ok(text_content(format!("Invalid ModelIR JSON: {e}"), true)),
            };
            let spec: RequirementsSpec = match serde_json::from_value(req_val.clone()) {
                Ok(s) => s,
                Err(e) => {
                    return Ok(text_content(
                        format!("Invalid RequirementsSpec JSON: {e}"),
                        true,
                    ))
                }
            };
            let viz_bundle_path = args.get("viz_bundle_path").and_then(Value::as_str);
            let keyframe_interval = args
                .get("keyframe_interval")
                .and_then(Value::as_u64)
                .unwrap_or(100);

            if let Some(path_str) = viz_bundle_path {
                let (report, bundle_opt) =
                    verify_requirements_with_viz(&model, &spec, &config, keyframe_interval);
                let mut written_viz: Option<String> = None;
                if let Some(bundle) = bundle_opt {
                    let target = Path::new(path_str);
                    if let Some(parent) = target.parent() {
                        if !parent.as_os_str().is_empty() {
                            fs::create_dir_all(parent).map_err(|e| {
                                (-32603, format!("Failed to create directory for {path_str}: {e}"))
                            })?;
                        }
                    }
                    let json_str = serialize_pretty(&bundle)?;
                    let tmp_path = format!("{path_str}.tmp");
                    fs::write(&tmp_path, json_str)
                        .and_then(|()| fs::rename(&tmp_path, target))
                        .map_err(|e| {
                            (-32603, format!("Failed to atomically write VizBundle to {path_str}: {e}"))
                        })?;
                    written_viz = Some(path_str.to_string());
                }
                let mut out_val = serde_json::to_value(&report)
                    .map_err(|e| (-32603, format!("Serialization failed: {e}")))?;
                if let (Some(obj), Some(vp)) = (out_val.as_object_mut(), written_viz) {
                    obj.insert("viz_bundle_path".to_string(), Value::String(vp));
                }
                Ok(text_content(serialize_pretty(&out_val)?, false))
            } else if args
                .get("viz_bundle")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                let (report, bundle) =
                    verify_requirements_with_viz(&model, &spec, &config, keyframe_interval);
                let mut out = serde_json::to_value(report)
                    .map_err(|e| (-32603, format!("Serialization failed: {e}")))?;
                out["viz_bundle"] = serde_json::to_value(bundle)
                    .map_err(|e| (-32603, format!("Serialization failed: {e}")))?;
                Ok(text_content(serialize_pretty(&out)?, false))
            } else {
                let report = verify_requirements(&model, &spec, &config);
                Ok(text_content(serialize_pretty(&report)?, false))
            }
        }
        "des_check_conformance" => {
            let model = args.get("model").ok_or((-32602, "Missing model".into()))?;
            let model: ModelIR = match serde_json::from_value(model.clone()) {
                Ok(model) => model,
                Err(error) => {
                    return Ok(text_content(format!("Invalid ModelIR JSON: {error}"), true))
                }
            };
            let root = args
                .get("repo_root")
                .and_then(Value::as_str)
                .ok_or((-32602, "Missing repository root".into()))?;
            let audits: Vec<des_ir::AgentAuditItem> = match args.get("agent_audits") {
                Some(value) => match serde_json::from_value(value.clone()) {
                    Ok(audits) => audits,
                    Err(error) => {
                        return Ok(text_content(
                            format!("Invalid audit evidence: {error}"),
                            true,
                        ))
                    }
                },
                None => Vec::new(),
            };
            let report = match check_codebase_conformance(&model, root, &audits) {
                Ok(report) => report,
                Err(error) => {
                    return Ok(text_content(
                        format!("Conformance check failed: {error}"),
                        true,
                    ))
                }
            };
            if args
                .get("include_viz")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                let viz = match conformance_viz_bundle(&model, &report) {
                    Ok(viz) => viz,
                    Err(error) => {
                        return Ok(text_content(format!("Visualization failed: {error}"), true))
                    }
                };
                Ok(text_content(
                    serialize_pretty(&json!({"report": report, "viz_bundle": viz}))?,
                    false,
                ))
            } else {
                Ok(text_content(serialize_pretty(&report)?, false))
            }
        }
        "des_render_diagram" => {
            let model_val = args
                .get("model")
                .ok_or((-32602, "Missing required argument 'model'".to_string()))?;
            let model: ModelIR = match serde_json::from_value(model_val.clone()) {
                Ok(m) => m,
                Err(e) => return Ok(text_content(format!("Invalid ModelIR JSON: {e}"), true)),
            };
            let verification: Option<VerificationReport> = match args.get("verification") {
                Some(v) if !v.is_null() => match serde_json::from_value(v.clone()) {
                    Ok(rep) => Some(rep),
                    Err(e) => {
                        return Ok(text_content(
                            format!("Invalid VerificationReport JSON: {e}"),
                            true,
                        ))
                    }
                },
                _ => None,
            };
            let include_code_refs = args
                .get("include_code_refs")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let view: DiagramView = match args
                .get("view")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
            {
                Ok(view) => view.unwrap_or_default(),
                Err(error) => {
                    return Ok(text_content(format!("Invalid diagram view: {error}"), true))
                }
            };
            let conformance: Option<ConformanceReport> = match args
                .get("conformance")
                .filter(|value| !value.is_null())
                .cloned()
                .map(serde_json::from_value)
                .transpose()
            {
                Ok(report) => report,
                Err(error) => {
                    return Ok(text_content(
                        format!("Invalid ConformanceReport JSON: {error}"),
                        true,
                    ))
                }
            };
            let scope = args.get("scope_module").and_then(Value::as_str);
            let mermaid = render_mermaid_view(
                &model,
                view,
                scope,
                verification.as_ref(),
                conformance.as_ref(),
                include_code_refs,
            );
            let out = json!({
                "model_name": model.name,
                "mermaid": mermaid
            });
            Ok(text_content(serialize_pretty(&out)?, false))
        }
        "des_compare_scenarios" => {
            let base_val = args
                .get("baseline")
                .ok_or((-32602, "Missing required argument 'baseline'".to_string()))?;
            let cands_val = args
                .get("candidates")
                .and_then(Value::as_array)
                .ok_or((-32602, "Missing required array argument 'candidates'".to_string()))?;
            let req_val = args
                .get("requirements")
                .ok_or((-32602, "Missing required argument 'requirements'".to_string()))?;
            let baseline_name = args
                .get("baseline_name")
                .and_then(Value::as_str)
                .unwrap_or("baseline");
            let config = parse_verification_config(&args)?;

            let baseline: ModelIR = match serde_json::from_value(base_val.clone()) {
                Ok(m) => m,
                Err(e) => {
                    return Ok(text_content(
                        format!("Invalid baseline ModelIR JSON: {e}"),
                        true,
                    ))
                }
            };
            let spec: RequirementsSpec = match serde_json::from_value(req_val.clone()) {
                Ok(s) => s,
                Err(e) => {
                    return Ok(text_content(
                        format!("Invalid RequirementsSpec JSON: {e}"),
                        true,
                    ))
                }
            };
            let mut candidates = Vec::with_capacity(cands_val.len());
            for (idx, item) in cands_val.iter().enumerate() {
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or((-32602, format!("Candidate #{idx} missing string 'name'")))?
                    .to_string();
                let model_val = item
                    .get("model")
                    .ok_or((-32602, format!("Candidate '{name}' missing 'model'")))?;
                let model: ModelIR = match serde_json::from_value(model_val.clone()) {
                    Ok(m) => m,
                    Err(e) => {
                        return Ok(text_content(
                            format!("Invalid candidate '{name}' ModelIR JSON: {e}"),
                            true,
                        ))
                    }
                };
                candidates.push(ScenarioCandidate { name, model });
            }
            let report = compare_scenarios(baseline_name, &baseline, &candidates, &spec, &config);
            Ok(text_content(serialize_pretty(&report)?, false))
        }
        "des_diagnose_bottlenecks" => {
            let model_val = args
                .get("model")
                .ok_or((-32602, "Missing required argument 'model'".to_string()))?;
            let config = parse_verification_config(&args)?;

            let model: ModelIR = match serde_json::from_value(model_val.clone()) {
                Ok(m) => m,
                Err(e) => return Ok(text_content(format!("Invalid ModelIR JSON: {e}"), true)),
            };
            let report = diagnose_bottlenecks(&model, &config);
            Ok(text_content(serialize_pretty(&report)?, false))
        }
        "des_parameter_sweep" => {
            let model_val = args
                .get("model")
                .ok_or((-32602, "Missing required argument 'model'".to_string()))?;
            let target_val = args
                .get("target")
                .ok_or((-32602, "Missing required argument 'target'".to_string()))?;
            let values_arr = args
                .get("values")
                .and_then(Value::as_array)
                .ok_or((-32602, "Missing required array argument 'values'".to_string()))?;
            let req_val = args
                .get("requirements")
                .ok_or((-32602, "Missing required argument 'requirements'".to_string()))?;
            let config = parse_verification_config(&args)?;

            let model: ModelIR = match serde_json::from_value(model_val.clone()) {
                Ok(m) => m,
                Err(e) => return Ok(text_content(format!("Invalid ModelIR JSON: {e}"), true)),
            };
            let target: SweepTarget = match serde_json::from_value(target_val.clone()) {
                Ok(t) => t,
                Err(e) => return Ok(text_content(format!("Invalid SweepTarget JSON: {e}"), true)),
            };
            let spec: RequirementsSpec = match serde_json::from_value(req_val.clone()) {
                Ok(s) => s,
                Err(e) => {
                    return Ok(text_content(
                        format!("Invalid RequirementsSpec JSON: {e}"),
                        true,
                    ))
                }
            };
            let mut values = Vec::with_capacity(values_arr.len());
            for v in values_arr {
                let n = v.as_u64().ok_or((
                    -32602,
                    "All entries in 'values' must be non-negative integers".to_string(),
                ))?;
                values.push(n);
            }
            match parameter_sweep(&model, &target, &values, &spec, &config) {
                Ok(report) => Ok(text_content(serialize_pretty(&report)?, false)),
                Err(msg) => Ok(text_content(msg, true)),
            }
        }
        other => Err((-32601, format!("Unknown tool: {other}"))),
    }
}

fn parse_verification_config(args: &Value) -> Result<VerificationConfig, (i32, String)> {
    let stop_tick = args
        .get("stop_tick")
        .and_then(Value::as_u64)
        .ok_or((-32602, "Missing required argument 'stop_tick'".to_string()))?;
    let warmup_tick = args.get("warmup_tick").and_then(Value::as_u64);
    let max_bottlenecks = args
        .get("max_bottlenecks")
        .and_then(Value::as_u64)
        .unwrap_or(5)
        .max(1) as usize;

    let seeds = if let Some(arr) = args.get("seeds").and_then(Value::as_array) {
        let mut parsed = Vec::with_capacity(arr.len());
        for v in arr {
            let s = v
                .as_u64()
                .ok_or((-32602, "All entries in 'seeds' must be non-negative integers".to_string()))?;
            parsed.push(s);
        }
        if parsed.is_empty() {
            vec![0]
        } else {
            parsed
        }
    } else {
        let num_seeds = args
            .get("num_seeds")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .max(1);
        (0..num_seeds).collect()
    };

    Ok(VerificationConfig {
        stop_tick,
        warmup_tick,
        seeds,
        max_bottlenecks,
    })
}

fn serialize_pretty<T: serde::Serialize>(value: &T) -> Result<String, (i32, String)> {
    serde_json::to_string_pretty(value)
        .map_err(|e| (-32603, format!("Serialization failed: {e}")))
}

fn probe_cmd(bin: &str, args: &[&str]) -> Value {
    match Command::new(bin).args(args).output() {
        Ok(out) if out.status.success() => {
            let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let ver = if ver.is_empty() {
                String::from_utf8_lossy(&out.stderr).trim().to_string()
            } else {
                ver
            };
            json!({ "available": true, "version": ver })
        }
        Ok(_) => json!({ "available": false, "version": Value::Null }),
        Err(_) => json!({ "available": false, "version": Value::Null }),
    }
}
