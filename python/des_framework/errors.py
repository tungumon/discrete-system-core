"""Structured validation errors raised by the Python SDK."""

from __future__ import annotations

from typing import Any

from .sealed import SealedMeta


class ValidationError(Exception, metaclass=SealedMeta):
    """Raised when ``des-validator`` reports one or more error-severity diagnostics.

    Attributes:
        diagnostics: List of diagnostic dicts containing ``code_str``, ``severity``,
            ``path``, ``message``, and ``hint``.
        report: Full serialized ``ValidationReport`` dictionary.
    """

    def __init__(self, report: dict[str, Any]) -> None:
        self.report = report
        self.diagnostics: list[dict[str, Any]] = list(report.get("diagnostics", []))
        lines = [
            f"{d.get('code_str', 'DES-E???')} [{d.get('severity', 'error')}] "
            f"{d.get('path', '')}: {d.get('message', '')} (hint: {d.get('hint', '')})"
            for d in self.diagnostics
        ]
        summary = "\n".join(lines) if lines else "Model validation failed."
        super().__init__(summary)
