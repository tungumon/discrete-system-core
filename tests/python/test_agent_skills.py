"""Tests for portable cross-agent skills, AGENTS.md, and README.md (TDD RED for task 10.2)."""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FRONTMATTER_RE = re.compile(r"^---\n(.*?)\n---\n", re.DOTALL)
BASH_BLOCK_RE = re.compile(r"```(?:bash|sh)\n(?P<code>.*?)```", re.DOTALL)


def _check_skill(path: Path, expected_name: str, keywords: list[str]) -> str:
    assert path.exists(), f"Missing skill file: {path}"
    text = path.read_text(encoding="utf-8")
    m = FRONTMATTER_RE.match(text)
    assert m, f"Missing YAML frontmatter in {path}"
    fm = m.group(1)
    assert f"name: {expected_name}" in fm
    assert "description:" in fm
    for kw in keywords:
        assert kw in text, f"Expected '{kw}' in {path}"
    return text


def test_portable_skills_and_smoke_test():
    setup_text = _check_skill(
        ROOT / "skills" / "des-setup" / "SKILL.md",
        "des-setup",
        ["Antigravity", "Claude Code", "Codex", "des-mcp", "smoke"],
    )
    _check_skill(
        ROOT / "skills" / "des-author" / "SKILL.md",
        "des-author",
        ["CompositeBlueprint", "Expression DSL", "VizBundle", "ModelIR"],
    )

    # Execute the fenced smoke-test python snippet/command from des-setup/SKILL.md.
    smoke_blocks = [b.group("code").strip() for b in BASH_BLOCK_RE.finditer(setup_text) if "des_framework" in b.group("code")]
    assert smoke_blocks, "des-setup/SKILL.md must include a fenced bash smoke-test command importing des_framework"
    cmd = smoke_blocks[0].replace("python3", sys.executable).replace("python ", f"{sys.executable} ")
    res = subprocess.run(cmd, shell=True, cwd=ROOT, capture_output=True, text=True, check=False)
    assert res.returncode == 0, f"Smoke test failed:\nSTDOUT:\n{res.stdout}\nSTDERR:\n{res.stderr}"


def test_agents_md_and_readme_cover_required_topics():
    agents = (ROOT / "AGENTS.md").read_text(encoding="utf-8")
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    for text in (agents, readme):
        for kw in ["des-setup", "des-author", "des-mcp", "des init-agent"]:
            assert kw in text
    assert "MIT" in readme
    assert "Antigravity" in readme and "Claude Code" in readme and "Codex" in readme
    assert "viz-viewer" in readme
