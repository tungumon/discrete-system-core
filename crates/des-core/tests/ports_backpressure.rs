//! Port handshake, automatic backpressure, and RoutingPolicy tests (TDD RED step for task 5.1).

use std::collections::BTreeMap;

use des_core::ports::{HandshakeResult, PortGraph};
use des_core::routing::{select_route, RouteCandidate, RoutingState};
use des_ir::{BlockId, ConditionalRoute, Expr, PortDirection, PortId, RoutingPolicy, Value};
use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;

#[test]
fn port_handshake_blocks_when_downstream_unready_and_resumes_on_signal() {
    let mut graph = PortGraph::new();
    let p_out = graph.add_port(BlockId(0), "out", PortDirection::Output, None);
    let p_in = graph.add_port(BlockId(1), "in", PortDirection::Input, None);
    let _edge = graph.connect(p_out, p_in, true);

    graph.set_ready(p_in, false);
    assert_eq!(graph.offer(p_out, p_in), HandshakeResult::Blocked);

    graph.set_ready(p_in, true);
    assert_eq!(graph.offer(p_out, p_in), HandshakeResult::Accepted);

    // Deactivating the edge blocks offers cleanly without panicking.
    graph.disconnect(p_out, p_in);
    assert_eq!(graph.offer(p_out, p_in), HandshakeResult::Disconnected);
    let _ = PortId(0);
}

#[test]
fn routing_policies_select_expected_downstream_candidates() {
    let mut rng = ChaCha8Rng::seed_from_u64(7);
    let mut state = RoutingState::default();
    let candidates = vec![
        RouteCandidate {
            edge_idx: 0,
            ready: false,
            occupancy: 5,
        },
        RouteCandidate {
            edge_idx: 1,
            ready: true,
            occupancy: 4,
        },
        RouteCandidate {
            edge_idx: 2,
            ready: true,
            occupancy: 1,
        },
    ];

    assert_eq!(
        select_route(&RoutingPolicy::FirstAvailable, &candidates, &mut state, None, &mut rng),
        Some(1)
    );
    assert_eq!(
        select_route(&RoutingPolicy::ShortestQueue, &candidates, &mut state, None, &mut rng),
        Some(2)
    );

    let all_ready = vec![
        RouteCandidate {
            edge_idx: 0,
            ready: true,
            occupancy: 0,
        },
        RouteCandidate {
            edge_idx: 1,
            ready: true,
            occupancy: 0,
        },
    ];
    let r1 = select_route(&RoutingPolicy::RoundRobin, &all_ready, &mut state, None, &mut rng);
    let r2 = select_route(&RoutingPolicy::RoundRobin, &all_ready, &mut state, None, &mut rng);
    assert_eq!((r1, r2), (Some(0), Some(1)));

    let mut mapping = BTreeMap::new();
    mapping.insert("scrap".to_string(), 1);
    mapping.insert("good".to_string(), 0);
    let mut attrs = BTreeMap::new();
    attrs.insert("grade".to_string(), Value::Str("scrap".into()));
    let by_attr = RoutingPolicy::ByEntityAttr {
        attr: "grade".into(),
        mapping,
        fallback: Some(0),
    };
    assert_eq!(
        select_route(&by_attr, &all_ready, &mut state, Some(&attrs), &mut rng),
        Some(1)
    );

    let weighted = RoutingPolicy::Weighted {
        weights: vec![0.0, 10.0],
    };
    assert_eq!(
        select_route(&weighted, &all_ready, &mut state, None, &mut rng),
        Some(1)
    );

    let cond = RoutingPolicy::Conditional {
        routes: vec![ConditionalRoute {
            cond: Expr::lit_bool(true),
            target_edge_index: 1,
        }],
        fallback: Some(0),
    };
    assert_eq!(
        select_route(&cond, &all_ready, &mut state, None, &mut rng),
        Some(1)
    );
}
