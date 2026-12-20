#!/usr/bin/env python3
"""
Check OMG SysML v2 (docs/ptc-25-02-15.xmi) Section 8.3 metaclass coverage against
crates/syssur-export/src/diagram/metaclass_spec.rs and report residual wildcard
match arms inside crates/syssur-lang/src/extract/.
"""

from __future__ import annotations

import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
XMI_PATH = REPO_ROOT / "docs" / "ptc-25-02-15.xmi"
SPEC_RS = REPO_ROOT / "crates" / "syssur-export" / "src" / "diagram" / "metaclass_spec.rs"
EXTRACT_DIR = REPO_ROOT / "crates" / "syssur-lang" / "src" / "extract"
XMI_TYPE = "{http://www.omg.org/spec/XMI/20161101}type"


def load_xmi_concrete_metaclasses(xmi_path: Path) -> list[str]:
    tree = ET.parse(xmi_path)
    root = tree.getroot()
    classes: set[str] = set()
    for el in root.iter("packagedElement"):
        if el.attrib.get(XMI_TYPE) == "uml:Class" and el.attrib.get("isAbstract", "false") != "true":
            name = el.attrib.get("name", "").strip()
            if name:
                classes.add(name)
    return sorted(classes)


def load_mapped_metaclasses(spec_path: Path) -> set[str]:
    text = spec_path.read_text(encoding="utf-8")
    return set(
        re.findall(
            r'(?:node|edge_or_node|membership|relationship|expression)_spec\(\s*"([A-Za-z0-9_]+)"',
            text,
        )
    )


def count_extract_wildcards(extract_dir: Path) -> dict[str, int]:
    counts: dict[str, int] = {}
    for p in sorted(extract_dir.glob("*.rs")):
        hits = 0
        for line in p.read_text(encoding="utf-8").splitlines():
            if re.search(r"^\s*_\s*=>\s*\{\s*\}\s*,?\s*$", line):
                hits += 1
        counts[p.name] = hits
    return counts


def main() -> int:
    if not XMI_PATH.is_file():
        print(f"ERROR: XMI file not found: {XMI_PATH}", file=sys.stderr)
        return 2
    if not SPEC_RS.is_file():
        print(f"ERROR: metaclass_spec.rs not found: {SPEC_RS}", file=sys.stderr)
        return 2

    concrete = load_xmi_concrete_metaclasses(XMI_PATH)
    mapped = load_mapped_metaclasses(SPEC_RS)
    missing = [m for m in concrete if m not in mapped]
    extras = sorted(mapped - set(concrete))

    print(f"OMG 8.3 XMI concrete metaclasses : {len(concrete)}")
    print(f"Mapped in metaclass_spec.rs      : {len(concrete) - len(missing)}/{len(concrete)}")
    if extras:
        print(f"Additional support entries       : {len(extras)} ({', '.join(extras)})")
    if missing:
        print(f"MISSING concrete metaclasses ({len(missing)}): {', '.join(missing)}")

    wc = count_extract_wildcards(EXTRACT_DIR)
    total_wc = sum(wc.values())
    print(f"\nSilent `_ => {{}}` arms in syssur-lang/src/extract/: {total_wc}")
    for name, cnt in wc.items():
        if cnt:
            print(f"  {name:24s}: {cnt}")

    return 0 if not missing else 1


if __name__ == "__main__":
    sys.exit(main())
