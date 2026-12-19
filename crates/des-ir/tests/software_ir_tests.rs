//! Roundtrip and backwards-compatibility tests for Queue.timeout and scatter-gather attr preservation.

use des_ir::{
    BlockKind, CombinerMode, DisassembleOutput, Expr, SplitterMode, Value, model_ir_json_schema,
};

#[test]
fn queue_timeout_and_scatter_gather_roundtrip_and_backwards_compat() {
    // Legacy JSON without new fields deserializes cleanly via #[serde(default)].
    let legacy_q = r#"{"kind":"queue","capacity":4,"discipline":{"discipline":"fifo"}}"#;
    let decoded_q: BlockKind = serde_json::from_str(legacy_q).expect("decode legacy queue");
    assert!(matches!(
        decoded_q,
        BlockKind::Queue {
            capacity: Some(4),
            timeout: None,
            ..
        }
    ));

    let legacy_comb = r#"{"mode":"transform","output_entity_type":"Resp"}"#;
    let decoded_comb: CombinerMode =
        serde_json::from_str(legacy_comb).expect("decode legacy combiner");
    assert!(matches!(
        decoded_comb,
        CombinerMode::Transform {
            merge_attrs: false,
            ..
        }
    ));

    let legacy_split =
        r#"{"mode":"disassemble","outputs":[{"port":"a","entity_type":"Req","count":1}]}"#;
    let decoded_split: SplitterMode =
        serde_json::from_str(legacy_split).expect("decode legacy splitter");
    assert!(matches!(
        decoded_split,
        SplitterMode::Disassemble {
            preserve_attrs: false,
            ..
        }
    ));

    // New fields roundtrip cleanly.
    let q_with_timeout = BlockKind::Queue {
        capacity: Some(8),
        discipline: Default::default(),
        timeout: Some(Expr::Lit {
            value: Value::Duration(50),
        }),
    };
    let q_json = serde_json::to_string(&q_with_timeout).expect("serialize queue");
    let q_rt: BlockKind = serde_json::from_str(&q_json).expect("deserialize queue");
    assert_eq!(q_rt, q_with_timeout);

    let split_preserve = SplitterMode::Disassemble {
        outputs: vec![DisassembleOutput {
            port: "auth".to_string(),
            entity_type: "Rpc".to_string(),
            count: 1,
        }],
        preserve_attrs: true,
    };
    let sp_json = serde_json::to_string(&split_preserve).expect("serialize splitter");
    let sp_rt: SplitterMode = serde_json::from_str(&sp_json).expect("deserialize splitter");
    assert_eq!(sp_rt, split_preserve);

    let comb_merge = CombinerMode::Transform {
        output_entity_type: "Response".to_string(),
        merge_attrs: true,
    };
    let cb_json = serde_json::to_string(&comb_merge).expect("serialize combiner");
    let cb_rt: CombinerMode = serde_json::from_str(&cb_json).expect("deserialize combiner");
    assert_eq!(cb_rt, comb_merge);

    let schema = model_ir_json_schema();
    assert!(schema.contains("preserve_attrs"));
    assert!(schema.contains("merge_attrs"));
    assert!(schema.contains("\"timeout\""));
}
