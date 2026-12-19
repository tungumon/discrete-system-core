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
