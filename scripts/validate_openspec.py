#!/usr/bin/env python3
"""Zero-dependency structural validator for OpenSpec specs and active changes."""

from __future__ import annotations

import re
import sys
from pathlib import Path

DELTA_HEADERS = (
    "## ADDED Requirements",
    "## MODIFIED Requirements",
    "## REMOVED Requirements",
    "## RENAMED Requirements",
)


def validate_main_spec(path: Path, errors: list[str]) -> None:
    text = path.read_text(encoding="utf-8")
    rel = path.as_posix()

    if not re.search(r"^#\s+\S+", text, re.MULTILINE):
        errors.append(f"{rel}: missing top-level '# <capability> Specification' heading")
    if "## Purpose" not in text:
        errors.append(f"{rel}: missing '## Purpose' section")
    if "## Requirements" not in text:
        errors.append(f"{rel}: missing '## Requirements' section")

    for hdr in DELTA_HEADERS:
        if hdr in text:
            errors.append(f"{rel}: main spec must not contain delta header '{hdr}'")

    req_matches = list(re.finditer(r"^### Requirement:\s+.+$", text, re.MULTILINE))
    if not req_matches:
        errors.append(f"{rel}: must contain at least one '### Requirement:' block")
        return

    for idx, match in enumerate(req_matches):
        start = match.end()
        end = req_matches[idx + 1].start() if idx + 1 < len(req_matches) else len(text)
        body = text[start:end]
        if not re.search(r"^#### Scenario:\s+.+$", body, re.MULTILINE):
            errors.append(
                f"{rel}: requirement '{match.group(0).strip()}' has no '#### Scenario:' block"
            )


def validate_delta_spec(path: Path, errors: list[str]) -> None:
    text = path.read_text(encoding="utf-8")
    rel = path.as_posix()

    if not any(hdr in text for hdr in DELTA_HEADERS):
        errors.append(
            f"{rel}: delta spec must contain at least one of {', '.join(DELTA_HEADERS)}"
        )

    req_matches = list(re.finditer(r"^### Requirement:\s+.+$", text, re.MULTILINE))
    if not req_matches and "## REMOVED Requirements" not in text and "## RENAMED Requirements" not in text:
        errors.append(f"{rel}: delta spec has no '### Requirement:' blocks")


def main() -> int:
    root = Path("openspec")
    if not root.is_dir():
        print("No openspec/ directory found; nothing to validate.")
        return 0

    errors: list[str] = []

    config_path = root / "config.yaml"
    if not config_path.is_file():
        errors.append("openspec/config.yaml: missing OpenSpec configuration file")
    else:
        cfg_text = config_path.read_text(encoding="utf-8")
        if not re.search(r"^schema:\s*\S+", cfg_text, re.MULTILINE):
            errors.append("openspec/config.yaml: missing 'schema:' declaration")

    specs_dir = root / "specs"
    main_spec_count = 0
    if specs_dir.is_dir():
        for spec_file in sorted(specs_dir.rglob("spec.md")):
            main_spec_count += 1
            validate_main_spec(spec_file, errors)

    changes_dir = root / "changes"
    active_change_count = 0
    if changes_dir.is_dir():
        for child in sorted(changes_dir.iterdir()):
            if not child.is_dir() or child.name == "archive":
                continue
            active_change_count += 1
            meta = child / ".openspec.yaml"
            if not meta.is_file():
                errors.append(f"{child.as_posix()}: missing .openspec.yaml")
            if not (child / "proposal.md").is_file():
                errors.append(f"{child.as_posix()}: missing proposal.md")
            change_specs = child / "specs"
            if change_specs.is_dir():
                for delta_file in sorted(change_specs.rglob("spec.md")):
                    validate_delta_spec(delta_file, errors)

    if errors:
        print("OpenSpec validation FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print(
        f"OpenSpec validation passed ({main_spec_count} main specs, {active_change_count} active changes)."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
