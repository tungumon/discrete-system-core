//! Integration tests for local stdio JSON-RPC 2.0 MCP server (TDD RED for task 10.1).

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

fn send_and_recv(
    stdin: &mut impl Write,
    reader: &mut impl BufRead,
    msg: &Value,
) -> Value {
    writeln!(stdin, "{}", serde_json::to_string(msg).unwrap()).unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(!line.trim().is_empty(), "expected JSON-RPC response line");
    serde_json::from_str(&line).expect("valid JSON-RPC response")
}

#[test]
fn stdio_mcp_exposes_all_tools_validates_and_runs_models() {
    let bin = env!("CARGO_BIN_EXE_des-mcp");
    let mut child = Command::new(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn des-mcp");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    let init = send_and_recv(
        &mut stdin,
        &mut stdout,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
    );
    assert_eq!(init["id"], 1);
    assert!(init["result"]["capabilities"]["tools"].is_object());

    let tools = send_and_recv(
        &mut stdin,
        &mut stdout,
        &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
    );
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in [
        "des_check_env",
        "des_get_schema",
        "des_list_blocks",
        "des_validate_model",
        "des_run_simulation",
        "des_check_conformance",
    ] {
        assert!(names.contains(&expected), "missing MCP tool {expected}");
    }

    let env_res = send_and_recv(
        &mut stdin,
        &mut stdout,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {"name": "des_check_env", "arguments": {}}
        }),
    );
    let env_text = env_res["result"]["content"][0]["text"].as_str().unwrap();
    let env_json: Value = serde_json::from_str(env_text).unwrap();
    assert!(env_json["rustc"].is_object());

    let schema_res = send_and_recv(
        &mut stdin,
        &mut stdout,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {"name": "des_get_schema", "arguments": {"kind": "viz_bundle"}}
        }),
    );
    let schema_text = schema_res["result"]["content"][0]["text"].as_str().unwrap();
    assert!(schema_text.contains("VizBundle"));

    let blocks_res = send_and_recv(
        &mut stdin,
        &mut stdout,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {"name": "des_list_blocks", "arguments": {}}
        }),
    );
    let blocks_text = blocks_res["result"]["content"][0]["text"].as_str().unwrap();
    assert!(blocks_text.contains("combiner"));
    assert!(blocks_text.contains("Workstation"));
    assert!(blocks_text.contains("software_library"));
    assert!(blocks_text.contains("ApiGateway"));
    assert!(blocks_text.contains("StreamProcessor"));
    assert!(blocks_text.contains("GpuCluster"));
    assert!(blocks_text.contains("LlmInferenceEngine"));

    // Invalid model with dangling required port -> DES-E105.
    let bad_model = json!({
        "schema_version": "1.0.0",
        "name": "bad",
        "blocks": [{"id": "s", "kind": {"kind": "sink"}, "ports": [{"name": "in", "direction": "input"}]}],
        "edges": []
    });
    let val_res = send_and_recv(
        &mut stdin,
        &mut stdout,
        &json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {"name": "des_validate_model", "arguments": {"model": bad_model}}
        }),
    );
    let val_text = val_res["result"]["content"][0]["text"].as_str().unwrap();
    assert!(val_text.contains("DES-E105"));

    // Valid model run + VizBundle export.
    let good_model = json!({
        "schema_version": "1.0.0",
        "name": "mcp_ok",
        "blocks": [
            {
                "id": "src",
                "kind": {
                    "kind": "source",
                    "entity_type": "Part",
                    "interarrival": {"op": "lit", "value": {"type": "duration", "value": 20}},
                    "max_entities": 4
                },
                "ports": [{"name": "out", "direction": "output"}]
            },
            {
                "id": "proc",
                "kind": {
                    "kind": "processor",
                    "capacity": 1,
                    "duration": {"op": "lit", "value": {"type": "duration", "value": 10}}
                },
                "ports": [
                    {"name": "in", "direction": "input"},
                    {"name": "out", "direction": "output"}
                ]
            },
            {
                "id": "sink",
                "kind": {"kind": "sink"},
                "ports": [{"name": "in", "direction": "input"}]
            }
        ],
        "edges": [
            {"from_block": "src", "from_port": "out", "to_block": "proc", "to_port": "in"},
            {"from_block": "proc", "from_port": "out", "to_block": "sink", "to_port": "in"}
        ]
    });
    let viz_path = std::env::temp_dir().join("des_mcp_test_bundle.desviz.json");
    let _ = std::fs::remove_file(&viz_path);
    let run_res = send_and_recv(
        &mut stdin,
        &mut stdout,
        &json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "des_run_simulation",
                "arguments": {
                    "model": good_model,
                    "stop_tick": 200,
                    "seed": 42,
                    "viz_output_path": viz_path.to_string_lossy(),
                    "keyframe_interval": 50
                }
            }
        }),
    );
    let run_text = run_res["result"]["content"][0]["text"].as_str().unwrap();
    let run_json: Value = serde_json::from_str(run_text).unwrap();
    assert_eq!(run_json["kpis"]["polling_events"], 0);
    assert_eq!(run_json["kpis"]["blocks"]["sink"]["entries"], 4);
    assert!(viz_path.exists());
    let _ = std::fs::remove_file(&viz_path);

    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
}

#[test]
fn conformance_tool_embeds_evidence_and_passes_it_to_each_diagram_view() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = json!({
        "name": "review",
        "blocks": [{"id": "handler", "domain": "software", "kind": {"kind": "action"},
            "ports": [{"name": "out", "direction": "output", "required": false}],
            "reality_binding": {"kind": "code", "file": "crates/des-mcp/src/lib.rs", "symbol": "handle_json_rpc_line"}}],
        "edges": [],
        "dependencies": [{"id": "ready", "target": "handler",
            "requires": {"kind": "expr_guard", "expr": {"op": "lit", "value": {"type": "bool", "value": true}}}}]
    });
    let call = |tool, arguments| {
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": tool, "arguments": arguments}});
        let response = des_mcp::handle_json_rpc_line(&line.to_string()).expect("JSON-RPC response");
        let response: Value = serde_json::from_str(&response).expect("parse JSON-RPC response");
        assert_eq!(response["result"]["isError"], false, "{response}");
        serde_json::from_str::<Value>(
            response["result"]["content"][0]["text"]
                .as_str()
                .expect("tool result"),
        )
        .expect("parse tool result")
    };
    let result = call(
        "des_check_conformance",
        json!({
            "model": model, "repo_root": root, "include_viz": true,
            "agent_audits": [{"target": "handler", "claim": "RPC routing reviewed", "tier": "agent_semantic",
                "status": "verified", "files_checked": ["crates/des-mcp/src/lib.rs"], "rationale": "Reviewed tool routing"}]
        }),
    );
    assert_eq!(result["report"]["overall_status"], "verified");
    assert_eq!(result["viz_bundle"]["conformance"], result["report"]);
    for view in ["system", "module", "part", "dependency"] {
        let args = json!({"model": model, "view": view, "conformance": result["report"]});
        let diagram = call("des_render_diagram", args.clone());
        assert_eq!(diagram, call("des_render_diagram", args));
        assert!(diagram["mermaid"]
            .as_str()
            .expect("diagram")
            .contains("Agent Verified"));
    }
}

#[test]
fn handle_json_rpc_line_covers_all_error_and_edge_paths() {
    // Empty lines and notifications (no id) emit no response.
    assert!(des_mcp::handle_json_rpc_line("   ").is_none());
    assert!(des_mcp::handle_json_rpc_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());

    // Malformed JSON -> -32700.
    let parse_err: Value =
        serde_json::from_str(&des_mcp::handle_json_rpc_line("{bad json").unwrap()).unwrap();
    assert_eq!(parse_err["error"]["code"], -32700);

    // Ping -> empty object result.
    let ping: Value =
        serde_json::from_str(&des_mcp::handle_json_rpc_line(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#).unwrap()).unwrap();
    assert_eq!(ping["result"], json!({}));

    // Unknown method -> -32601.
    let no_method: Value =
        serde_json::from_str(&des_mcp::handle_json_rpc_line(r#"{"jsonrpc":"2.0","id":2,"method":"bogus"}"#).unwrap()).unwrap();
    assert_eq!(no_method["error"]["code"], -32601);

    // Unknown tool -> -32601.
    let no_tool: Value = serde_json::from_str(
        &des_mcp::handle_json_rpc_line(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(no_tool["error"]["code"], -32601);

    // Missing required params -> -32602.
    let missing_arg: Value = serde_json::from_str(
        &des_mcp::handle_json_rpc_line(
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"des_validate_model","arguments":{}}}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(missing_arg["error"]["code"], -32602);

    // Unknown schema kind -> isError: true.
    let bad_schema: Value = serde_json::from_str(
        &des_mcp::handle_json_rpc_line(
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"des_get_schema","arguments":{"kind":"other"}}}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(bad_schema["result"]["isError"], true);

    // Default model_ir schema succeeds.
    let ir_schema: Value = serde_json::from_str(
        &des_mcp::handle_json_rpc_line(
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"des_get_schema","arguments":{}}}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(ir_schema["result"]["isError"], false);

    // Invalid ModelIR JSON on des_validate_model and des_run_simulation -> isError: true.
    let bad_ir: Value = serde_json::from_str(
        &des_mcp::handle_json_rpc_line(
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"des_validate_model","arguments":{"model":{"not":"valid"}}}}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(bad_ir["result"]["isError"], true);

    let bad_run: Value = serde_json::from_str(
        &des_mcp::handle_json_rpc_line(
            r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"des_run_simulation","arguments":{"model":{"schema_version":"1.0.0","name":"bad","blocks":[{"id":"s","kind":{"kind":"sink"},"ports":[{"name":"in","direction":"input"}]}],"edges":[]},"stop_tick":10}}}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(bad_run["result"]["isError"], true);
    assert!(bad_run["result"]["content"][0]["text"].as_str().unwrap().contains("DES-E105"));
}

#[test]
fn mcp_verification_and_scenario_comparison_tools() {
    // 1. requirements_spec schema is exposed.
    let schema_resp: Value = serde_json::from_str(
        &des_mcp::handle_json_rpc_line(
            r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"des_get_schema","arguments":{"kind":"requirements_spec"}}}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(schema_resp["result"]["isError"], false);
    assert!(schema_resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("RequirementsSpec"));

    // 2. Build slow baseline (capacity 1, duration 16) and faster candidate (capacity 2, duration 16).
    let make_model = |cap: u32| {
        json!({
            "schema_version": "1.0.0",
            "name": format!("proc_cap_{cap}"),
            "blocks": [
                {
                    "id": "src",
                    "kind": {
                        "kind": "source",
                        "entity_type": "Order",
                        "interarrival": {"op": "lit", "value": {"type": "duration", "value": 10}}
                    },
                    "ports": [{"name": "out", "direction": "output"}]
                },
                {
                    "id": "q",
                    "kind": {"kind": "queue"},
                    "ports": [
                        {"name": "in", "direction": "input"},
                        {"name": "out", "direction": "output"}
                    ]
                },
                {
                    "id": "step",
                    "kind": {
                        "kind": "processor",
                        "capacity": cap,
                        "duration": {"op": "lit", "value": {"type": "duration", "value": 16}}
                    },
                    "ports": [
                        {"name": "in", "direction": "input"},
                        {"name": "out", "direction": "output"}
                    ]
                },
                {
                    "id": "done",
                    "kind": {"kind": "sink"},
                    "ports": [{"name": "in", "direction": "input"}]
                }
            ],
            "edges": [
                {"from_block": "src", "from_port": "out", "to_block": "q", "to_port": "in"},
                {"from_block": "q", "from_port": "out", "to_block": "step", "to_port": "in"},
                {"from_block": "step", "from_port": "out", "to_block": "done", "to_port": "in"}
            ]
        })
    };

    let requirements = json!({
        "name": "order_sla",
        "requirements": [
            {
                "id": "REQ-LT",
                "description": "p95 lead time <= 25 ticks",
                "target": {"kind": "sink", "path": "done"},
                "metric": "lead_time_p95",
                "op": "lte",
                "target_value": 25.0
            },
            {
                "id": "REQ-EXITS",
                "description": "At least 45 orders completed",
                "target": {"kind": "system"},
                "metric": "exits",
                "op": "gte",
                "target_value": 45.0
            }
        ]
    });

    // 3. des_verify_requirements fails on baseline and flags bottleneck.
    let verify_req = json!({
        "jsonrpc": "2.0",
        "id": 11,
        "method": "tools/call",
        "params": {
            "name": "des_verify_requirements",
            "arguments": {
                "model": make_model(1),
                "requirements": requirements,
                "stop_tick": 500,
                "num_seeds": 2
            }
        }
    });
    let verify_resp: Value =
        serde_json::from_str(&des_mcp::handle_json_rpc_line(&verify_req.to_string()).unwrap())
            .unwrap();
    let verify_body: Value =
        serde_json::from_str(verify_resp["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap();
    assert_eq!(verify_body["overall_status"], "fail");
    assert_eq!(verify_body["summary"]["must_failed"], 2);
    assert!(!verify_body["bottlenecks"].as_array().unwrap().is_empty());

    // 4. des_compare_scenarios recommends capacity-2 redesign.
    let cmp_req = json!({
        "jsonrpc": "2.0",
        "id": 12,
        "method": "tools/call",
        "params": {
            "name": "des_compare_scenarios",
            "arguments": {
                "baseline_name": "cap_1",
                "baseline": make_model(1),
                "candidates": [
                    {"name": "cap_2", "model": make_model(2)}
                ],
                "requirements": requirements,
                "stop_tick": 500,
                "seeds": [0, 1]
            }
        }
    });
    let cmp_resp: Value =
        serde_json::from_str(&des_mcp::handle_json_rpc_line(&cmp_req.to_string()).unwrap())
            .unwrap();
    let cmp_body: Value =
        serde_json::from_str(cmp_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(cmp_body["baseline"]["overall_status"], "fail");
    assert_eq!(cmp_body["candidates"][0]["overall_status"], "pass");
    assert_eq!(cmp_body["recommended_scenario"], "cap_2");

    // 5. des_diagnose_bottlenecks works standalone.
    let diag_req = json!({
        "jsonrpc": "2.0",
        "id": 13,
        "method": "tools/call",
        "params": {
            "name": "des_diagnose_bottlenecks",
            "arguments": {
                "model": make_model(1),
                "stop_tick": 500
            }
        }
    });
    let diag_resp: Value =
        serde_json::from_str(&des_mcp::handle_json_rpc_line(&diag_req.to_string()).unwrap())
            .unwrap();
    let diag_body: Value =
        serde_json::from_str(diag_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(diag_body["static_valid"], true);
    assert!(diag_body["lead_time_summary"]["lead_time_avg"].as_f64().unwrap() > 25.0);

    // 6. des_parameter_sweep finds minimum capacity 2 across [1, 2, 3].
    let sweep_req = json!({
        "jsonrpc": "2.0",
        "id": 14,
        "method": "tools/call",
        "params": {
            "name": "des_parameter_sweep",
            "arguments": {
                "model": make_model(1),
                "target": {"kind": "block_capacity", "block_id": "step"},
                "values": [1, 2, 3],
                "requirements": requirements,
                "stop_tick": 500
            }
        }
    });
    let sweep_resp: Value =
        serde_json::from_str(&des_mcp::handle_json_rpc_line(&sweep_req.to_string()).unwrap())
            .unwrap();
    let sweep_body: Value =
        serde_json::from_str(sweep_resp["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap();
    assert_eq!(sweep_body["min_passing_value"], 2);
    assert_eq!(sweep_body["first_passing_value"], 2);

    // 7. des_verify_requirements atomically exports a VizBundle with embedded verification.
    let tmp_bundle = std::env::temp_dir().join("des_mcp_verify_with_viz_test.json");
    let _ = std::fs::remove_file(&tmp_bundle);
    let verify_viz_req = json!({
        "jsonrpc": "2.0",
        "id": 15,
        "method": "tools/call",
        "params": {
            "name": "des_verify_requirements",
            "arguments": {
                "model": make_model(2),
                "requirements": requirements,
                "stop_tick": 500,
                "viz_bundle_path": tmp_bundle.to_string_lossy(),
                "keyframe_interval": 100
            }
        }
    });
    let vv_resp: Value =
        serde_json::from_str(&des_mcp::handle_json_rpc_line(&verify_viz_req.to_string()).unwrap())
            .unwrap();
    let vv_body: Value =
        serde_json::from_str(vv_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(vv_body["overall_status"], "pass");
    assert_eq!(
        vv_body["viz_bundle_path"].as_str(),
        Some(tmp_bundle.to_string_lossy().as_ref())
    );
    let bundle_json: Value =
        serde_json::from_str(&std::fs::read_to_string(&tmp_bundle).unwrap()).unwrap();
    assert_eq!(bundle_json["verification"]["overall_status"], "pass");
    let _ = std::fs::remove_file(&tmp_bundle);

    // 8. des_render_diagram produces deterministic Mermaid flowchart LR output.
    let diagram_req = json!({
        "jsonrpc": "2.0",
        "id": 16,
        "method": "tools/call",
        "params": {
            "name": "des_render_diagram",
            "arguments": {
                "model": make_model(2),
                "verification": vv_body,
                "include_code_refs": true
            }
        }
    });
    let d1_resp: Value =
        serde_json::from_str(&des_mcp::handle_json_rpc_line(&diagram_req.to_string()).unwrap())
            .unwrap();
    let d2_resp: Value =
        serde_json::from_str(&des_mcp::handle_json_rpc_line(&diagram_req.to_string()).unwrap())
            .unwrap();
    let d1_body: Value =
        serde_json::from_str(d1_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let d2_body: Value =
        serde_json::from_str(d2_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let mermaid = d1_body["mermaid"].as_str().unwrap();
    assert!(mermaid.starts_with("flowchart LR"));
    assert_eq!(mermaid, d2_body["mermaid"].as_str().unwrap());
}

