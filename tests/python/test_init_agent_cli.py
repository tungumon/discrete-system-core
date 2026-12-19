"""Tests for des init-agent CLI command (TDD RED for task 10.3)."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path


def test_init_agent_installs_skills_and_prints_mcp_config(tmp_path: Path, capsys):
    from des_framework.cli import main

    rc = main(["init-agent", "--target", "antigravity,claude-code,codex", "--dest", str(tmp_path)])
    assert rc == 0

    for rel in [
        ".agents/skills/des-setup/SKILL.md",
        ".agents/skills/des-author/SKILL.md",
        ".claude/skills/des-setup/SKILL.md",
        ".claude/skills/des-author/SKILL.md",
    ]:
        installed = tmp_path / rel
        assert installed.exists(), f"Missing installed skill: {installed}"
        assert "name:" in installed.read_text(encoding="utf-8")

    out = capsys.readouterr().out
    assert "des-mcp" in out
    assert "Antigravity" in out
    assert "Claude Code" in out
    assert "Codex" in out
    # Confirm JSON snippet inside output parses cleanly.
    start = out.find("{")
    end = out.find("\n\n", start)
    snippet = out[start:end] if end != -1 else out[start:]
    parsed = json.loads(snippet)
    assert "mcpServers" in parsed
    assert "discrete-system-core" in parsed["mcpServers"]


def test_init_agent_link_mode_creates_symlinks(tmp_path: Path):
    from des_framework.cli import main

    rc = main(["init-agent", "--target", "antigravity", "--dest", str(tmp_path), "--link"])
    assert rc == 0
    skill_md = tmp_path / ".agents" / "skills" / "des-setup" / "SKILL.md"
    assert skill_md.is_symlink() or skill_md.parent.is_symlink()


def test_console_script_des_check_env():
    des_bin = Path(sys.executable).parent / "des"
    res = subprocess.run([str(des_bin), "check-env"], capture_output=True, text=True, check=False)
    assert res.returncode == 0
    data = json.loads(res.stdout)
    assert "python" in data
