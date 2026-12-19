"""Validates every Python and ModelIR JSON code block in agent-first docs (TDD RED for task 8.4)."""

from __future__ import annotations

import json
import re
from pathlib import Path

import jsonschema
import pytest

ROOT = Path(__file__).resolve().parents[2]
DOC_FILES = [
    ROOT / "docs" / "quickstart.md",
    ROOT / "docs" / "reference" / "primitives-and-dsl.md",
    ROOT / "docs" / "cookbook" / "manufacturing-and-logistics.md",
    ROOT / "docs" / "cookbook" / "software-and-llm-systems.md",
]
FENCE_RE = re.compile(r"```(?P<lang>python|json)\n(?P<code>.*?)```", re.DOTALL)


def test_agent_docs_exist():
    missing = [str(p.relative_to(ROOT)) for p in DOC_FILES if not p.exists()]
    assert not missing, f"Missing documentation files: {missing}"


@pytest.mark.parametrize("doc_path", DOC_FILES, ids=lambda p: p.name)
def test_doc_examples_execute_and_validate(doc_path: Path):
    if not doc_path.exists():
        pytest.fail(f"{doc_path} does not exist yet")

    schema = json.loads((ROOT / "docs" / "schema" / "model-ir.schema.json").read_text(encoding="utf-8"))
    text = doc_path.read_text(encoding="utf-8")
    matches = list(FENCE_RE.finditer(text))
    assert matches, f"No python or json code blocks found in {doc_path.name}"

    for idx, match in enumerate(matches):
        lang = match.group("lang")
        code = match.group("code")
        if lang == "python":
            ns: dict = {}
            exec(compile(code, f"{doc_path.name}#block-{idx}", "exec"), ns)
        elif lang == "json":
            payload = json.loads(code)
            if isinstance(payload, dict) and "schema_version" in payload and "blocks" in payload:
                jsonschema.validate(instance=payload, schema=schema)
