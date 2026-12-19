//! Round-trip and JSON Schema verification tests for `VizBundle` (TDD RED for task 9.1).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use des_ir::{
    viz_bundle_json_schema, BlockStateKind, EdgeSpec, KpiTimePoint, LayoutHint, ModuleNode,
    VizBlockSnapshot, VizBundle, VizEntitySummary, VizEventDelta, VizKeyframe, VizPoolSnapshot,
    VizScopeMeta, VizTopology, VizTopologyBlock, VIZ_SCHEMA_VERSION,
};

#[test]
fn viz_bundle_round_trip_and_schema_sync() {
    let mut kpis = BTreeMap::new();
    kpis.insert("proc".to_string(), 0.75);

    let bundle = VizBundle {
        schema_version: VIZ_SCHEMA_VERSION.to_string(),
        model_name: "demo".to_string(),
        end_tick: 100,
        calendar_anchor: None,
        scope: VizScopeMeta {
            start_tick: 0,
            end_tick: 100,
            module_prefix: None,
            keyframe_interval: 50,
        },
        topology: VizTopology {
            blocks: vec![VizTopologyBlock {
                path: "proc".to_string(),
                kind: "processor".to_string(),
                module: "root".to_string(),
                capacity: Some(1),
                layout: Some(LayoutHint { x: 100.0, y: 200.0 }),
                ports: vec!["in".to_string(), "out".to_string()],
            }],
            edges: vec![EdgeSpec {
                from_block: "src".to_string(),
                from_port: "out".to_string(),
                to_block: "proc".to_string(),
                to_port: "in".to_string(),
                active: true,
            }],
            pools: vec!["global::ops".to_string()],
        },
        module_tree: vec![ModuleNode {
            path: "root".to_string(),
            blueprint: "root".to_string(),
            parent: None,
            child_modules: vec![],
            direct_blocks: vec!["proc".to_string()],
        }],
        keyframes: vec![VizKeyframe {
            tick: 0,
            blocks: vec![VizBlockSnapshot {
                path: "proc".to_string(),
                state: BlockStateKind::Idle,
                occupancy: 0,
                capacity: Some(1),
                entries: 0,
                exits: 0,
                utilization: 0.0,
                effective_efficiency: 0.0,
                availability: 1.0,
                oee: 0.0,
                blocked_ratio: 0.0,
                starved_ratio: 0.0,
                down_ratio: 0.0,
                latency_avg: None,
            }],
            pools: vec![VizPoolSnapshot {
                key: "global::ops".to_string(),
                capacity: 2,
                in_use: 0,
                waiting: 0,
            }],
            active_edges: vec![("src".to_string(), "out".to_string(), "proc".to_string(), "in".to_string())],
            entities: vec![VizEntitySummary {
                entity_id: 1,
                entity_type: "Part".to_string(),
                block: "proc".to_string(),
            }],
        }],
        events: vec![VizEventDelta::StateChanged {
            tick: 10,
            block: "proc".to_string(),
            state: BlockStateKind::Busy,
            occupancy: 1,
        }],
        kpi_series: vec![KpiTimePoint {
            tick: 50,
            throughput_per_tick: 0.05,
            total_wip: 1,
            avg_effective_efficiency: 0.75,
            avg_oee: 0.75,
            avg_latency: Some(20.0),
            block_utilization: kpis,
        }],
    };

    let json_a = serde_json::to_string_pretty(&bundle).expect("serialize");
    let decoded: VizBundle = serde_json::from_str(&json_a).expect("deserialize");
    assert_eq!(bundle, decoded);

    let schema = viz_bundle_json_schema();
    assert!(schema.contains("VizBundle"));
    assert!(schema.contains("keyframes"));
    let schema_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/schema/viz-bundle.schema.json");
    let file_schema = fs::read_to_string(&schema_path).expect("read viz-bundle.schema.json");
    assert_eq!(schema, file_schema, "docs/schema/viz-bundle.schema.json is out of sync");
}
