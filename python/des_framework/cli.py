"""Cross-agent onboarding CLI (`des init-agent`, `des check-env`)."""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path
from typing import Sequence

SKILL_NAMES = ("des-setup", "des-author", "des-process-designer", "des-software-workflow")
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
            "discrete-system-core": {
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
        lines.append("Claude Code: add via `claude mcp add discrete-system-core -- des-mcp` or `.mcp.json`.")
    if "codex" in targets:
        lines.append("Codex: register `[mcp_servers.discrete-system-core]` with `command = \"des-mcp\"` in `~/.codex/config.toml`.")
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


def _load_diagram_source(spec_str: str) -> tuple[object, str]:
    """Load a Model/CompiledModel/ModelIR from a JSON file or Python ``script.py[:attr]``."""
    import importlib.util

    from .model import CompiledModel, Model

    attr_name: str | None = None
    file_part = spec_str
    if ":" in spec_str and not Path(spec_str).exists():
        maybe_file, maybe_attr = spec_str.rsplit(":", 1)
        if maybe_file.endswith(".py"):
            file_part = maybe_file
            attr_name = maybe_attr

    path = Path(file_part)
    if not path.exists():
        raise FileNotFoundError(f"Input file not found: {path}")

    if path.suffix.lower() == ".json":
        return json.loads(path.read_text(encoding="utf-8")), path.stem

    if path.suffix.lower() == ".py":
        mod_spec = importlib.util.spec_from_file_location("_des_diagram_target", path)
        if mod_spec is None or mod_spec.loader is None:
            raise RuntimeError(f"Could not load Python script: {path}")
        mod = importlib.util.module_from_spec(mod_spec)
        mod_spec.loader.exec_module(mod)
        if attr_name is not None:
            if not hasattr(mod, attr_name):
                raise AttributeError(f"Attribute '{attr_name}' not found in {path}")
            target = getattr(mod, attr_name)
            if callable(target):
                target = target()
            return target, path.stem
        for val in vars(mod).values():
            if isinstance(val, (Model, CompiledModel)):
                return val, path.stem
        raise ValueError(
            f"No Model or CompiledModel instance found in {path}; specify '{path}:<attr_or_factory>'."
        )

    raise ValueError(f"Unsupported input file type '{path.suffix}' (expected .json or .py)")


def _cmd_diagram(args: argparse.Namespace) -> int:
    from .diagram import export_diagram

    try:
        source, stem = _load_diagram_source(args.input)
        out_path = Path(args.output) if args.output else Path(f"{stem}.diagram.html")
        written = export_diagram(
            source,
            out_path,
            include_validation=not args.no_validate,
            title=args.title,
            view=args.view,
            max_revisits=args.max_revisits,
        )
    except Exception as exc:
        print(f"Error generating diagram: {exc}", file=sys.stderr)
        return 2
    print(str(written))
    return 0


def main(argv: Sequence[str] | None = None) -> int:
    """Entry point for the ``des`` console script."""
    parser = argparse.ArgumentParser(prog="des", description="discrete-system-core developer & agent CLI")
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

    p_diag = sub.add_parser(
        "diagram",
        help="Generate a self-contained static HTML architecture diagram from a ModelIR JSON or Python script",
    )
    p_diag.add_argument(
        "input",
        help="Path to a ModelIR .json file or Python script (script.py or script.py:attr_or_factory)",
    )
    p_diag.add_argument(
        "-o",
        "--output",
        default=None,
        help="Output HTML file path (default: <input_stem>.diagram.html)",
    )
    p_diag.add_argument(
        "--no-validate",
        action="store_true",
        help="Skip running des-validator diagnostics on the model",
    )
    p_diag.add_argument("--title", default=None, help="Optional custom HTML page title")
    p_diag.add_argument(
        "--view",
        choices=("block", "process"),
        default="block",
        help="Initial view mode: 'block' (one node per block) or 'process' (left-to-right value stream map)",
    )
    p_diag.add_argument(
        "--max-revisits",
        type=int,
        default=2,
        help="Maximum times a reused block is unrolled in process view (default: 2)",
    )
    p_diag.set_defaults(func=_cmd_diagram)

    p_wf = sub.add_parser(
        "workflow",
        help="Verify and continuously visualize ModelIR workflows against RequirementsSpec",
    )
    wf_sub = p_wf.add_subparsers(dest="workflow_command", required=True)
    conformance = wf_sub.add_parser("conformance", help="Check model bindings against a repository")
    conformance.add_argument("model", help="Path to ModelIR JSON file")
    conformance.add_argument("--repo-root", required=True, help="Repository containing the code anchors")
    conformance.add_argument("--audits", help="Optional JSON array of semantic and visual review evidence")
    conformance.add_argument("--viz-out", help="Optional path for the VizBundle with conformance evidence")
    conformance.set_defaults(func=_cmd_workflow_conformance)
    for wf_name, wf_help, wf_func in (
        ("check", "Validate, verify, and emit deterministic VizBundle/Mermaid outputs once", _cmd_workflow_check),
        ("watch", "Watch model/requirements files and continuously re-verify + refresh VizBundle/Mermaid", _cmd_workflow_watch),
    ):
        pw = wf_sub.add_parser(wf_name, help=wf_help)
        pw.add_argument("model", help="Path to ModelIR JSON file")
        pw.add_argument("-r", "--requirements", required=True, help="Path to RequirementsSpec JSON file")
        pw.add_argument("--stop-tick", type=int, default=2000, help="Simulation horizon in ticks (default: 2000)")
        pw.add_argument("--seeds", type=int, default=1, help="Number of deterministic seeds (default: 1)")
        pw.add_argument("--warmup-tick", type=int, default=None, help="Optional warm-up tick")
        pw.add_argument("--viz-out", default=None, help="Optional path to atomically write combined VizBundle JSON")
        pw.add_argument("--mermaid-out", default=None, help="Optional path to atomically write Mermaid .mmd diagram")
        pw.add_argument("--keyframe-interval", type=int, default=100, help="VizBundle keyframe interval (default: 100)")
        pw.add_argument("--no-code-refs", action="store_true", help="Omit code_ref labels from Mermaid output")
        pw.add_argument("--view", choices=("system", "module", "part", "dependency"), default="module")
        pw.add_argument("--scope-module", help="Canonical module path for drill-down")
        pw.add_argument("--conformance", help="ConformanceReport JSON to include in output")
        if wf_name == "watch":
            pw.add_argument("--interval-ms", type=int, default=500, help="Polling interval in ms (default: 500)")
        pw.set_defaults(func=wf_func)

    ns = parser.parse_args(argv)
    return int(ns.func(ns))


def _atomic_write_text(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f"{path.name}.tmp")
    tmp.write_text(content, encoding="utf-8")
    os.replace(tmp, path)


def _call_mcp_tool(tool_name: str, arguments: dict[str, object]) -> dict[str, object]:
    req = json.dumps({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": tool_name, "arguments": arguments},
    })
    res = subprocess.run(
        ["des-mcp"],
        input=req + "\n",
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    if res.returncode != 0 or not res.stdout.strip():
        raise RuntimeError(f"des-mcp invocation failed: {res.stderr.strip()}")
    resp = json.loads(res.stdout.strip().splitlines()[-1])
    if "error" in resp:
        raise RuntimeError(f"des-mcp error: {resp['error']}")
    result = resp["result"]
    text = result["content"][0]["text"]
    if result.get("isError"):
        raise RuntimeError(f"{tool_name}: {text}")
    return json.loads(text)


def _cmd_workflow_conformance(args: argparse.Namespace) -> int:
    model = Path(args.model).read_text(encoding="utf-8")
    audits = Path(args.audits).read_text(encoding="utf-8") if args.audits else "[]"
    repo_root = str(Path(args.repo_root).resolve())
    try:
        from des_framework import _native  # type: ignore[attr-defined]
        native_check = _native.check_codebase_conformance_json
    except (ImportError, AttributeError):
        result = _call_mcp_tool("des_check_conformance", {
            "model": json.loads(model),
            "repo_root": repo_root,
            "agent_audits": json.loads(audits),
            "include_viz": bool(args.viz_out),
        })
    else:
        result = json.loads(native_check(model, repo_root, audits, bool(args.viz_out)))
    report = result["report"] if args.viz_out else result
    if args.viz_out:
        _atomic_write_text(Path(args.viz_out), json.dumps(result["viz_bundle"], indent=2))
    print(json.dumps(report, indent=2))
    return int(report["overall_status"] == "drift_detected")


def _run_workflow_once(args: argparse.Namespace) -> int:
    model_path = Path(args.model)
    req_path = Path(args.requirements)
    model_str = model_path.read_text(encoding="utf-8")
    req_str = req_path.read_text(encoding="utf-8")

    report: dict[str, object]
    viz_bundle: object | None = None
    mermaid_str: str | None = None
    include_code_refs = not getattr(args, "no_code_refs", False)
    view = getattr(args, "view", "module")
    scope_module = getattr(args, "scope_module", None)
    conformance_path = getattr(args, "conformance", None)
    conformance_json = Path(conformance_path).read_text(encoding="utf-8") if conformance_path else None
    conformance = json.loads(conformance_json) if conformance_json else None

    try:
        from des_framework import _native  # type: ignore[attr-defined]

        raw = _native.verify_requirements_with_viz_json(
            model_str,
            req_str,
            args.stop_tick,
            args.seeds,
            args.warmup_tick,
            bool(args.viz_out),
            args.keyframe_interval,
        )
        parsed = json.loads(raw)
        report = parsed["report"]
        viz_bundle = parsed.get("viz_bundle")
        if args.mermaid_out:
            mermaid_str = _native.render_mermaid_diagram_json(
                model_str, json.dumps(report), include_code_refs, view, scope_module, conformance_json
            )
    except Exception:
        mcp_args: dict[str, object] = {
            "model": json.loads(model_str),
            "requirements": json.loads(req_str),
            "stop_tick": args.stop_tick,
            "num_seeds": args.seeds,
            "keyframe_interval": args.keyframe_interval,
        }
        if args.warmup_tick is not None:
            mcp_args["warmup_tick"] = args.warmup_tick
        if args.viz_out and conformance is None:
            mcp_args["viz_bundle_path"] = str(Path(args.viz_out).resolve())
        elif args.viz_out:
            mcp_args["viz_bundle"] = True
        report = _call_mcp_tool("des_verify_requirements", mcp_args)
        if args.viz_out and conformance is not None:
            viz_bundle = report.pop("viz_bundle", None)
        if args.mermaid_out:
            m_res = _call_mcp_tool(
                "des_render_diagram",
                {
                    "model": json.loads(model_str),
                    "verification": report,
                    "include_code_refs": include_code_refs,
                    "view": view,
                    "scope_module": scope_module,
                    "conformance": conformance,
                },
            )
            mermaid_str = str(m_res.get("mermaid", ""))

    if args.viz_out and viz_bundle is not None:
        if conformance is not None:
            viz_bundle["conformance"] = conformance
        _atomic_write_text(Path(args.viz_out), json.dumps(viz_bundle, indent=2))
    if args.mermaid_out and mermaid_str is not None:
        _atomic_write_text(Path(args.mermaid_out), mermaid_str)

    status = str(report.get("overall_status", "unknown")).upper()
    summary = report.get("summary") or {}
    must_p = summary.get("must_passed", 0) if isinstance(summary, dict) else 0
    must_f = summary.get("must_failed", 0) if isinstance(summary, dict) else 0
    print(f"[{status}] {report.get('model_name')} vs {report.get('spec_name')} (must: {must_p}/{must_p + must_f})")
    for r in report.get("results") or []:
        if isinstance(r, dict):
            print(f"  - [{r.get('id')}] {str(r.get('status', '')).upper()}: {r.get('explanation')}")
    for b in (report.get("bottlenecks") or [])[:3]:
        if isinstance(b, dict):
            sev = float(b.get("severity_score", 0.0)) * 100.0
            print(f"  * Bottleneck {b.get('path')} ({sev:.0f}%): {b.get('recommendation')}")
    if args.viz_out:
        print(f"  -> VizBundle updated: {args.viz_out}")
    if args.mermaid_out:
        print(f"  -> Mermaid updated:   {args.mermaid_out}")

    return 0 if status == "PASS" else 1


def _cmd_workflow_check(args: argparse.Namespace) -> int:
    return _run_workflow_once(args)


def _cmd_workflow_watch(args: argparse.Namespace) -> int:
    model_path = Path(args.model)
    req_path = Path(args.requirements)
    interval_s = max(args.interval_ms, 100) / 1000.0
    watched = [model_path, req_path]
    if args.conformance:
        watched.append(Path(args.conformance))
    last_sig: tuple[int, ...] | None = None
    print(f"Watching {model_path} and {req_path} (Ctrl+C to stop)...")
    try:
        while True:
            try:
                sig = tuple(path.stat().st_mtime_ns for path in watched)
            except OSError:
                sig = None
            if sig is not None and sig != last_sig:
                last_sig = sig
                try:
                    _run_workflow_once(args)
                except Exception as exc:
                    print(f"[ERROR] {exc}", file=sys.stderr)
            time.sleep(interval_s)
    except KeyboardInterrupt:
        print("\nStopped watching.")
        return 0


if __name__ == "__main__":
    raise SystemExit(main())
