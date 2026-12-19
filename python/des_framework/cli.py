"""Cross-agent onboarding CLI (`des init-agent`, `des check-env`)."""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Sequence

SKILL_NAMES = ("des-setup", "des-author")
TARGET_SKILL_DIRS: dict[str, str] = {
    "antigravity": ".agents/skills",
    "claude-code": ".claude/skills",
    "codex": ".agents/skills",
}


def _find_skills_root() -> Path:
    here = Path(__file__).resolve()
    for parent in here.parents:
        candidate = parent / "skills"
        if (candidate / "des-setup" / "SKILL.md").exists():
            return candidate
    raise FileNotFoundError("Could not locate bundled skills/ directory containing des-setup/SKILL.md")


def _probe(cmd: list[str]) -> dict[str, object]:
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if res.returncode == 0:
            ver = (res.stdout or res.stderr).strip()
            return {"available": True, "version": ver}
        return {"available": False, "version": None}
    except OSError:
        return {"available": False, "version": None}


def _install_skill(src: Path, dst: Path, *, use_link: bool) -> None:
    if dst.exists() or dst.is_symlink():
        if dst.is_symlink() or dst.is_file():
            dst.unlink()
        else:
            shutil.rmtree(dst)
    dst.parent.mkdir(parents=True, exist_ok=True)
    if use_link:
        dst.symlink_to(src, target_is_directory=True)
    else:
        shutil.copytree(src, dst)


def _format_mcp_snippets(targets: list[str]) -> str:
    config = {
        "mcpServers": {
            "discrete-event-core": {
                "command": "des-mcp",
                "args": [],
            }
        }
    }
    snippet = json.dumps(config, indent=2)
    lines = [snippet, ""]
    if "antigravity" in targets:
        lines.append("Antigravity: paste the mcpServers entry above into your Antigravity MCP config.")
    if "claude-code" in targets:
        lines.append("Claude Code: add via `claude mcp add discrete-event-core -- des-mcp` or `.mcp.json`.")
    if "codex" in targets:
        lines.append("Codex: register `[mcp_servers.discrete-event-core]` with `command = \"des-mcp\"` in `~/.codex/config.toml`.")
    return "\n".join(lines)


def _cmd_init_agent(args: argparse.Namespace) -> int:
    raw_targets = [t.strip().lower() for t in args.target.split(",") if t.strip()]
    if "all" in raw_targets:
        targets = ["antigravity", "claude-code", "codex"]
    else:
        unknown = [t for t in raw_targets if t not in TARGET_SKILL_DIRS]
        if unknown:
            print(f"Unknown target(s): {', '.join(unknown)}", file=sys.stderr)
            return 2
        targets = raw_targets

    skills_root = _find_skills_root()
    dest_root = Path(args.dest).resolve()
    installed_dirs: set[str] = set()
    for target in targets:
        rel_dir = TARGET_SKILL_DIRS[target]
        if rel_dir in installed_dirs:
            continue
        installed_dirs.add(rel_dir)
        for skill in SKILL_NAMES:
            _install_skill(skills_root / skill, dest_root / rel_dir / skill, use_link=args.link)

    print(_format_mcp_snippets(targets))
    return 0


def _cmd_check_env(_args: argparse.Namespace) -> int:
    report = {
        "python": {"available": True, "version": sys.version.split()[0]},
        "rustc": _probe(["rustc", "--version"]),
        "cargo": _probe(["cargo", "--version"]),
        "node": _probe(["node", "--version"]),
        "npm": _probe(["npm", "--version"]),
        "des-mcp": _probe(["des-mcp", "--help"]),
    }
    print(json.dumps(report, indent=2))
    return 0


def main(argv: Sequence[str] | None = None) -> int:
    """Entry point for the ``des`` console script."""
    parser = argparse.ArgumentParser(prog="des", description="discrete-event-core developer & agent CLI")
    sub = parser.add_subparsers(dest="command", required=True)

    p_init = sub.add_parser("init-agent", help="Install portable skills and print stdio MCP configs")
    p_init.add_argument(
        "--target",
        default="all",
        help="Comma-separated agent targets: antigravity,claude-code,codex,all",
    )
    p_init.add_argument("--dest", default=".", help="Destination project root directory")
    p_init.add_argument("--link", action="store_true", help="Symlink skills instead of copying")
    p_init.set_defaults(func=_cmd_init_agent)

    p_env = sub.add_parser("check-env", help="Check local Rust, Python, Node, and des-mcp toolchains")
    p_env.set_defaults(func=_cmd_check_env)

    ns = parser.parse_args(argv)
    return int(ns.func(ns))


if __name__ == "__main__":
    raise SystemExit(main())
