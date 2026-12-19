//! Static validation tests for Queue.timeout duration expressions and exception output ports.

use std::collections::BTreeMap;

use des_ir::{BlockKind, BlockSpec, EdgeSpec, Expr, ModelIR, PortSpec, Value};
use des_validator::{DiagnosticCode, validate_model};

fn queue_timeout_model(timeout: Option<Expr>, with_exception_port: bool) -> ModelIR {
    let mut q_ports = vec![PortSpec::input("in"), PortSpec::output("out")];
    if with_exception_port {
        q_ports.push(PortSpec::exception("timeout"));
    }
    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "q_timeout_val".to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints: BTreeMap::new(),
        blocks: vec![
            BlockSpec {
                id: "src".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Req".to_string(),
                    interarrival: Expr::Lit {
                        value: Value::Duration(10),
                    },
                    max_entities: Some(5),
                    initial_attrs: BTreeMap::new(),
                    batch_size: 1,
                },
                ports: vec![PortSpec::output("out")],
                hooks: Default::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "q".to_string(),
                kind: BlockKind::Queue {
                    capacity: Some(10),
                    discipline: Default::default(),
                    timeout,
                },
                ports: q_ports,
                hooks: Default::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "sink".to_string(),
                kind: BlockKind::Sink,
                ports: vec![PortSpec::input("in")],
                hooks: Default::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
        ],
        edges: vec![
            EdgeSpec {
                boundary_contract: None,
                from_block: "src".to_string(),
                from_port: "out".to_string(),
                to_block: "q".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "q".to_string(),
                from_port: "out".to_string(),
                to_block: "sink".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn rejects_queue_timeout_without_exception_port_or_bad_expr() {
    let m_no_port = queue_timeout_model(
        Some(Expr::Lit {
            value: Value::Duration(50),
        }),
        false,
    );
    let r1 = validate_model(&m_no_port);
    assert!(
        r1.diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::UnknownPort),
        "expected UnknownPort, got {:?}",
        r1.diagnostics
    );

    let m_bad_type = queue_timeout_model(
        Some(Expr::Lit {
            value: Value::Bool(true),
        }),
        true,
    );
    let r2 = validate_model(&m_bad_type);
    assert!(
        r2.diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::ExpressionTypeError)
    );

    let m_neg = queue_timeout_model(
        Some(Expr::Lit {
            value: Value::Int(-5),
        }),
        true,
    );
    let r3 = validate_model(&m_neg);
    assert!(
        r3.diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::NegativeDuration)
    );

    let m_ok = queue_timeout_model(
        Some(Expr::Lit {
            value: Value::Duration(50),
        }),
        true,
    );
    assert!(validate_model(&m_ok).is_valid());
}
