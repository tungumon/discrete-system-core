"""Manufacturing and logistics domain library built purely via CompositeBlueprint."""

from __future__ import annotations

from .assembly import AssemblyStation
from .buffer import Buffer
from .quality import QualityGate
from .workforce import ShiftWorkforce
from .workstation import Workstation

__version__ = "0.1.0"

__all__ = [
    "__version__",
    "AssemblyStation",
    "Buffer",
    "QualityGate",
    "ShiftWorkforce",
    "Workstation",
]
