#!/usr/bin/env python3
"""Enforce the workspace's crate dependency layers.

The rule is deliberately simple: a crate in a lower layer owns no presentation or
composition policy, and a crate may depend only on a lower layer. See ARCHITECTURE.md.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CRATES = ROOT / "crates"

LAYERS = {
    "syssur-model": 0,
    "syssur-cmd": 0,
    "syssur-collab": 0,
    "syssur-auth": 1,
    "syssur-lang": 1,
    "syssur-layout": 1,
    "syssur-store": 1,
    "syssur-alm": 2,
    "syssur-analysis": 2,
    "syssur-autosar": 2,
    "syssur-export": 2,
    "syssur-migrate": 2,
    "syssur-sim": 2,
    "syssur-docgen": 3,
    "syssur-app": 4,
    "syssur-cli": 4,
    "syssur-server": 4,
}

DEPENDENCY_RE = re.compile(
    r"^\s*(syssur-[a-z0-9-]+)\s*=\s*(?:\{[^}]*workspace\s*=\s*true|\"|')",
    re.MULTILINE,
)


def crate_dependencies(manifest: str) -> set[str]:
    """Return workspace-crate dependencies declared anywhere in a manifest."""
    return set(DEPENDENCY_RE.findall(manifest))


def architecture_errors(manifests: dict[str, str]) -> list[str]:
    """Return actionable dependency-direction errors."""
    errors: list[str] = []
    for crate, manifest in manifests.items():
        if crate not in LAYERS:
            errors.append(f"{crate}: missing architecture layer")
            continue
        source_layer = LAYERS[crate]
        for dependency in sorted(crate_dependencies(manifest)):
            if dependency not in LAYERS:
                errors.append(f"{crate}: dependency {dependency} has no architecture layer")
            elif LAYERS[dependency] >= source_layer:
                errors.append(
                    f"{crate} (layer {source_layer}) depends on same/higher layer "
                    f"{dependency} (layer {LAYERS[dependency]})"
                )
    return errors


def main() -> int:
    manifests = {
        crate_dir.name: manifest.read_text(encoding="utf-8")
        for crate_dir in CRATES.iterdir()
        if crate_dir.is_dir() and (manifest := crate_dir / "Cargo.toml").is_file()
    }
    errors = architecture_errors(manifests)
    if errors:
        for error in errors:
            print(f"error: {error}", file=sys.stderr)
        print(
            "Architecture check failed. Move shared policy down a layer or update "
            "ARCHITECTURE.md and LAYERS deliberately.",
            file=sys.stderr,
        )
        return 1
    print(
        f"Architecture check passed: {len(manifests)} crates obey the "
        f"{max(LAYERS.values()) + 1}-layer dependency policy."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
