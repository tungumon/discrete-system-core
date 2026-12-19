"""Manufacturing and logistics domain library backed by canonical Rust `des-manufacturing`."""

from __future__ import annotations

from .assembly import AssemblyStation
from .buffer import Buffer
from .parallel import ParallelStation
from .quality import QualityGate
from .takt import CarryoverPolicy, EndOfLineReworkBay, TaktLine, TaskGraph, ViolationPolicy
from .workforce import ShiftWorkforce
from .workstation import Workstation

__version__ = "0.1.0"

__all__ = [
    "__version__",
    "AssemblyStation",
    "Buffer",
    "CarryoverPolicy",
    "EndOfLineReworkBay",
    "ParallelStation",
    "QualityGate",
    "ShiftWorkforce",
    "TaktLine",
    "TaskGraph",
    "ViolationPolicy",
    "Workstation",
]
