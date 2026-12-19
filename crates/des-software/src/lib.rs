//! Canonical composition-only Rust blueprints for distributed software, streaming, GPU clusters, and LLM inference.

#![deny(missing_docs)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod gateway;
pub mod llm;
pub mod messaging;
pub mod service;
pub mod storage;
pub mod streaming;

pub use gateway::{ApiGatewayBuilder, CircuitBreakerBuilder, LoadBalancerBuilder, RateLimiterBuilder};
pub use llm::{GpuClusterBuilder, LlmInferenceEngineBuilder};
pub use messaging::MessageBrokerBuilder;
pub use service::AppServiceBuilder;
pub use storage::{CacheLayerBuilder, DatabaseBuilder, ReplicatedDatabaseBuilder};
pub use streaming::StreamProcessorBuilder;

pub(crate) fn edge(
    from_block: &str,
    from_port: &str,
    to_block: &str,
    to_port: &str,
) -> des_ir::EdgeSpec {
    des_ir::EdgeSpec {
        boundary_contract: None,
        from_block: from_block.to_string(),
        from_port: from_port.to_string(),
        to_block: to_block.to_string(),
        to_port: to_port.to_string(),
        active: true,
    }
}
