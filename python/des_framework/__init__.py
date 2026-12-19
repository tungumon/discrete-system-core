"""Opinionated, composition-only Python SDK for discrete-system-core."""

from __future__ import annotations

from . import _native
from .availability import (
    WEEKDAYS_WORK,
    CalendarAnchor,
    FailureModel,
    InterruptPolicy,
    QueueDiscipline,
    RoutingPolicy,
    RuntimeCommand,
    Schedule,
    TransitionPolicy,
)
from .blocks import Combiner, CompositeInstance, Processor, Queue, Release, Seize, Sink, Source, Splitter
from .blueprint import CompositeBlueprint
from .diagram import build_process_view, export_diagram, render_diagram_html
from .errors import ValidationError
from .expr import (
    Duration,
    Effect,
    Expr,
    bernoulli,
    block,
    clamp,
    entity,
    exponential,
    global_,
    if_,
    lit,
    local,
    max_,
    min_,
    normal,
    now,
    pool,
    port,
    triangular,
    uniform,
)
from .model import SCHEMA_VERSION, CompiledModel, Model
from .simulation import Simulation

__version__ = "0.1.0"


def model_ir_schema_json() -> str:
    """Return the canonical JSON Schema for ``ModelIR`` exported from Rust."""
    return _native.model_ir_schema_json()


def viz_bundle_schema_json() -> str:
    """Return the canonical JSON Schema for ``VizBundle`` exported from Rust."""
    return _native.viz_bundle_schema_json()


def validate_ir_json(ir_json: str) -> str:
    """Validate a ``ModelIR`` JSON string and return the JSON ``ValidationReport``."""
    return _native.validate_ir_json(ir_json)


__all__ = [
    "__version__",
    "SCHEMA_VERSION",
    "WEEKDAYS_WORK",
    "CalendarAnchor",
    "Combiner",
    "CompiledModel",
    "CompositeBlueprint",
    "CompositeInstance",
    "Duration",
    "Effect",
    "Expr",
    "FailureModel",
    "InterruptPolicy",
    "Model",
    "Processor",
    "Queue",
    "QueueDiscipline",
    "Release",
    "RoutingPolicy",
    "RuntimeCommand",
    "Schedule",
    "Seize",
    "Simulation",
    "Sink",
    "Source",
    "Splitter",
    "TransitionPolicy",
    "ValidationError",
    "bernoulli",
    "block",
    "build_process_view",
    "clamp",
    "entity",
    "exponential",
    "export_diagram",
    "global_",
    "if_",
    "lit",
    "local",
    "max_",
    "min_",
    "model_ir_schema_json",
    "normal",
    "now",
    "pool",
    "port",
    "render_diagram_html",
    "triangular",
    "uniform",
    "validate_ir_json",
    "viz_bundle_schema_json",
]
