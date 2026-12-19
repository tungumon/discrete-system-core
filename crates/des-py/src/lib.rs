//! PyO3 bindings exposing `discrete-event-core` validation, simulation, observability, and schemas to Python.

#![deny(missing_docs)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

use des_core::command::RuntimeCommand;
use des_core::observability::TraceFilter;
use des_core::{Simulation, VizConfig};
use des_ir::{ModelIR, RuntimeCommandSpec, Tick};
use des_validator::validate_model;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

/// Returns the canonical JSON Schema for `ModelIR`.
#[pyfunction]
pub fn model_ir_schema_json() -> String {
    des_ir::model_ir_json_schema()
}

/// Returns the canonical JSON Schema for `VizBundle`.
#[pyfunction]
pub fn viz_bundle_schema_json() -> String {
    des_ir::viz_bundle_json_schema()
}

/// Validates a `ModelIR` JSON string and returns the JSON-encoded `ValidationReport`.
#[pyfunction]
pub fn validate_ir_json(ir_json: &str) -> PyResult<String> {
    let model: ModelIR =
        serde_json::from_str(ir_json).map_err(|e| PyValueError::new_err(format!("invalid ModelIR JSON: {e}")))?;
    let report = validate_model(&model);
    serde_json::to_string(&report)
        .map_err(|e| PyValueError::new_err(format!("failed to serialize ValidationReport: {e}")))
}

/// Encapsulated Python handle wrapping a compiled Rust [`Simulation`].
#[pyclass]
pub struct PySimulation {
    inner: Simulation,
}

#[pymethods]
impl PySimulation {
    /// Validates and compiles a `ModelIR` JSON string with the given deterministic seed.
    #[staticmethod]
    pub fn from_ir_json(ir_json: &str, seed: u64) -> PyResult<Self> {
        let model: ModelIR = serde_json::from_str(ir_json)
            .map_err(|e| PyValueError::new_err(format!("invalid ModelIR JSON: {e}")))?;
        let sim = Simulation::from_model(&model, seed).map_err(|report| {
            let json = serde_json::to_string(&report).unwrap_or_else(|_| "validation failed".into());
            PyValueError::new_err(json)
        })?;
        Ok(Self { inner: sim })
    }

    /// Runs the simulation until `stop_tick` (releasing the Python GIL during execution).
    pub fn run_until(&mut self, py: Python<'_>, stop_tick: u64) {
        let sim = &mut self.inner;
        py.allow_threads(|| {
            sim.run_until(Tick(stop_tick));
        });
    }

    /// Returns the current integer simulation clock tick.
    pub fn now(&self) -> u64 {
        self.inner.now().0
    }

    /// Returns the total count of polling events executed (always `0`).
    pub fn polling_events_count(&self) -> u64 {
        self.inner.polling_events_count()
    }

    /// Returns the total count of raised exception events.
    pub fn exception_events_count(&self) -> u64 {
        self.inner.exception_events_count()
    }

    /// Enables or disables structured event trace capture.
    pub fn enable_tracing(&mut self, enabled: bool) {
        self.inner.enable_tracing(enabled);
    }

    /// Resets all block and pool statistics at warm-up tick `at_tick`.
    pub fn reset_stats(&mut self, at_tick: u64) {
        self.inner.reset_stats(Tick(at_tick));
    }

    /// Enqueues a JSON-encoded `RuntimeCommandSpec` for atomic application between ticks.
    pub fn enqueue_command_json(&mut self, command_json: &str) -> PyResult<()> {
        let spec: RuntimeCommandSpec = serde_json::from_str(command_json)
            .map_err(|e| PyValueError::new_err(format!("invalid RuntimeCommand JSON: {e}")))?;
        self.inner.enqueue_command(RuntimeCommand::from(spec));
        Ok(())
    }

    /// Returns JSON-encoded diagnostics for any rejected dynamic runtime commands.
    pub fn rejected_commands_json(&self) -> PyResult<String> {
        serde_json::to_string(self.inner.rejected_commands())
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Returns JSON-encoded `BlockKpiSnapshot` for `block_path` (or `None` if unknown).
    pub fn block_kpis_json(&self, block_path: &str) -> PyResult<Option<String>> {
        match self.inner.observability().block_kpis(&self.inner, block_path) {
            Some(kpi) => Ok(Some(
                serde_json::to_string(&kpi).map_err(|e| PyValueError::new_err(e.to_string()))?,
            )),
            None => Ok(None),
        }
    }

    /// Returns JSON-encoded `ModuleKpiSnapshot` for `module_path` (or `None` if unknown).
    pub fn module_kpis_json(&self, module_path: &str) -> PyResult<Option<String>> {
        match self.inner.observability().module_kpis(&self.inner, module_path) {
            Some(kpi) => Ok(Some(
                serde_json::to_string(&kpi).map_err(|e| PyValueError::new_err(e.to_string()))?,
            )),
            None => Ok(None),
        }
    }

    /// Returns JSON-encoded `PoolKpiSnapshot` for `pool_key` (or `None` if unknown).
    pub fn pool_kpis_json(&self, pool_key: &str) -> PyResult<Option<String>> {
        match self.inner.observability().pool_kpis(&self.inner, pool_key) {
            Some(kpi) => Ok(Some(
                serde_json::to_string(&kpi).map_err(|e| PyValueError::new_err(e.to_string()))?,
            )),
            None => Ok(None),
        }
    }

    /// Returns JSON-encoded `AllKpisSnapshot` across all blocks, modules, and pools.
    pub fn all_kpis_json(&self) -> PyResult<String> {
        let all = self.inner.all_kpis();
        serde_json::to_string(&all).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Returns JSON-encoded filtered `TraceEvent` list.
    #[pyo3(signature = (block_prefix=None, from_tick=None, to_tick=None))]
    pub fn trace_json(
        &self,
        block_prefix: Option<String>,
        from_tick: Option<u64>,
        to_tick: Option<u64>,
    ) -> PyResult<String> {
        let events = self.inner.trace_events(&TraceFilter {
            block_prefix,
            from_tick,
            to_tick,
        });
        serde_json::to_string(&events).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Returns the number of exited entities at `sink_path`.
    pub fn sink_count(&self, sink_path: &str) -> Option<u64> {
        self.inner.sink_count(sink_path)
    }

    /// Returns the current value of variable `name` in `module_path` as JSON.
    pub fn variable_value_json(&self, module_path: &str, name: &str) -> PyResult<Option<String>> {
        match self.inner.variable_value(module_path, name) {
            Some(val) => Ok(Some(
                serde_json::to_string(&val).map_err(|e| PyValueError::new_err(e.to_string()))?,
            )),
            None => Ok(None),
        }
    }

    /// Enables keyframe-indexed post-run `VizBundle` recording.
    #[pyo3(signature = (keyframe_interval=100, start_tick=None, end_tick=None, module_prefix=None))]
    pub fn enable_viz_recording(
        &mut self,
        keyframe_interval: u64,
        start_tick: Option<u64>,
        end_tick: Option<u64>,
        module_prefix: Option<String>,
    ) {
        self.inner.enable_viz_recording(VizConfig {
            keyframe_interval,
            start_tick,
            end_tick,
            module_prefix,
        });
    }

    /// Exports the recorded `VizBundle` as JSON, or `None` if recording was not enabled.
    pub fn export_viz_bundle_json(&self) -> PyResult<Option<String>> {
        match self.inner.export_viz_bundle() {
            Some(bundle) => Ok(Some(
                serde_json::to_string(&bundle).map_err(|e| PyValueError::new_err(e.to_string()))?,
            )),
            None => Ok(None),
        }
    }
}

/// Python native extension module `des_framework._native`.
#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(model_ir_schema_json, m)?)?;
    m.add_function(wrap_pyfunction!(viz_bundle_schema_json, m)?)?;
    m.add_function(wrap_pyfunction!(validate_ir_json, m)?)?;
    m.add_class::<PySimulation>()?;
    Ok(())
}
