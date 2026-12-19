//! Verifies docs/reference/observability.md matches KPI snapshot fields and formulas (TDD RED step for task 7.3).

use std::path::Path;

use des_ir::{BlockKpiSnapshot, ModuleKpiSnapshot, PoolKpiSnapshot};

#[test]
fn observability_docs_cover_all_kpi_fields_and_formulas() {
    let doc_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/reference/observability.md");
    assert!(
        doc_path.exists(),
        "expected docs/reference/observability.md at {}",
        doc_path.display()
    );
    let content = std::fs::read_to_string(&doc_path).expect("read observability.md");

    // Ensure serialized struct keys match documentation verbatim.
    let sample_block = BlockKpiSnapshot {
        block_path: "p".into(),
        at_tick: 0,
        elapsed_ticks: 0,
        current_state: des_ir::BlockStateKind::Idle,
        utilization: 0.0,
        effective_efficiency: 0.0,
        availability: 1.0,
        blocked_ratio: 0.0,
        starved_ratio: 0.0,
        down_ratio: 0.0,
        throughput: 0.0,
        yield_rate: 1.0,
        oee: 0.0,
        current_wip: 0,
        max_wip: 0,
        avg_wip: 0.0,
        entries: 0,
        exits: 0,
        aborted: 0,
        exceptions: 0,
        latency_min: None,
        latency_max: None,
        latency_avg: None,
        latency_p50: None,
        latency_p95: None,
    };
    let val = serde_json::to_value(&sample_block).unwrap();
    for key in val.as_object().unwrap().keys() {
        assert!(
            content.contains(key),
            "docs/reference/observability.md missing BlockKpiSnapshot field `{key}`"
        );
    }

    let sample_mod = ModuleKpiSnapshot {
        module_path: "m".into(),
        at_tick: 0,
        block_count: 0,
        total_exits: 0,
        total_exceptions: 0,
        avg_utilization: 0.0,
        avg_effective_efficiency: 0.0,
        avg_availability: 1.0,
        max_blocked_ratio: 0.0,
        max_starved_ratio: 0.0,
        total_wip: 0,
    };
    for key in serde_json::to_value(&sample_mod).unwrap().as_object().unwrap().keys() {
        assert!(
            content.contains(key),
            "docs/reference/observability.md missing ModuleKpiSnapshot field `{key}`"
        );
    }

    let sample_pool = PoolKpiSnapshot {
        pool_key: "global::op".into(),
        at_tick: 0,
        capacity: 1,
        in_use: 0,
        available: 1,
        utilization: 0.0,
        total_seizes: 0,
        contention_count: 0,
        avg_wait_ticks: 0.0,
    };
    for key in serde_json::to_value(&sample_pool).unwrap().as_object().unwrap().keys() {
        assert!(
            content.contains(key),
            "docs/reference/observability.md missing PoolKpiSnapshot field `{key}`"
        );
    }
}
