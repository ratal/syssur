#!/usr/bin/env python3
"""Check Syssur mappings against live inventories from the checked-out release."""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import xml.etree.ElementTree as ET
from collections import Counter
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SPEC_RS = REPO_ROOT / "crates" / "syssur-export" / "src" / "diagram" / "metaclass_spec.rs"
EXTRACT_DIR = REPO_ROOT / "crates" / "syssur-lang" / "src" / "extract"
KGBNF_JSON = REPO_ROOT / "target" / "omg-conformance" / "kgbnf_rules.json"
XSI_TYPE_END = "}type"


def load_explicit_concrete_metaclasses(xmi_path: Path) -> list[str]:
    tree = ET.parse(xmi_path)
    classes: set[str] = set()
    for element in tree.iter():
        local_attributes = {name.rsplit("}", 1)[-1]: value for name, value in element.attrib.items()}
        if (
            element.tag.rsplit("}", 1)[-1] == "packagedElement"
            and local_attributes.get("type") == "uml:Class"
            and local_attributes.get("isAbstract", "false") != "true"
            and local_attributes.get("name")
        ):
            classes.add(local_attributes["name"])
    return sorted(classes)


def load_release_metaclass_inventory(release_dir: Path) -> tuple[Counter[str], list[str]]:
    root = release_dir / "sysml.library.xmi.implied"
    files = sorted(
        path
        for path in root.rglob("*")
        if path.is_file() and path.suffix in {".sysmlx", ".kermlx"}
    )
    metaclasses: Counter[str] = Counter()
    errors: list[str] = []
    for path in files:
        try:
            tree = ET.parse(path)
        except ET.ParseError as exc:
            errors.append(f"{path.relative_to(release_dir)}: {exc}")
            continue
        for element in tree.iter():
            for name, value in element.attrib.items():
                if name.endswith(XSI_TYPE_END):
                    metaclasses[value.rsplit(":", 1)[-1]] += 1
                    break
    return metaclasses, errors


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
    for path in sorted(extract_dir.glob("*.rs")):
        counts[path.name] = sum(
            bool(re.search(r"^\s*_\s*=>\s*\{\s*\}\s*,?\s*$", line))
            for line in path.read_text(encoding="utf-8").splitlines()
        )
    return counts


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--release-dir",
        default=os.environ.get("SYSSUR_OMG_RELEASE_DIR", "SysML-v2-Release"),
    )
    parser.add_argument(
        "--metamodel-xmi",
        default=os.environ.get("SYSSUR_OMG_XMI_PATH"),
        help="optional normative metamodel XMI; no repository-embedded fallback is used",
    )
    parser.add_argument(
        "--require-metamodel",
        action="store_true",
        help="fail when a normative metamodel XMI inventory is not supplied",
    )
    args = parser.parse_args()

    if not SPEC_RS.is_file():
        print(f"ERROR: metaclass_spec.rs not found: {SPEC_RS}", file=sys.stderr)
        return 2
    mapped = load_mapped_metaclasses(SPEC_RS)
    release_dir = Path(args.release_dir)
    if not (release_dir / "sysml.library.xmi.implied").is_dir():
        print(
            "ERROR: live XMI inventory not found at "
            f"{release_dir / 'sysml.library.xmi.implied'}",
            file=sys.stderr,
        )
        return 2
    inventory, inventory_errors = load_release_metaclass_inventory(release_dir)
    missing_live = sorted(set(inventory) - mapped)

    print(
        "Live release XMI inventory          : "
        f"{sum(inventory.values())} occurrences / {len(inventory)} metaclasses"
    )
    print(
        "Mapped among live metaclasses       : "
        f"{len(inventory) - len(missing_live)}/{len(inventory)}"
    )
    if missing_live:
        print(
            "Unmapped live-inventory metaclasses : "
            f"{len(missing_live)} ({', '.join(missing_live)})"
        )
        print(
            "Note: the library inventory includes KerML/support metaclasses outside "
            "the SysML 8.3 graphical registry, so this is not treated as a "
            "completeness failure."
        )
    if inventory_errors:
        print(f"XMI inventory parse errors         : {len(inventory_errors)}")

    errors = len(inventory_errors)
    if args.metamodel_xmi:
        metamodel_path = Path(args.metamodel_xmi)
        if not metamodel_path.is_file():
            print(f"ERROR: metamodel XMI not found: {metamodel_path}", file=sys.stderr)
            return 2
        concrete = load_explicit_concrete_metaclasses(metamodel_path)
        missing = sorted(set(concrete) - mapped)
        print(
            "Explicit concrete metamodel classes : "
            f"{len(concrete)} ({len(concrete) - len(missing)} mapped)"
        )
        if missing:
            print(f"MISSING concrete metaclasses       : {', '.join(missing)}")
            errors += len(missing)
    else:
        message = (
            "Note: no normative metamodel XMI was supplied; the live library XMI "
            "inventory is structural evidence only and cannot prove 8.3 completeness."
        )
        print(message)
        if args.require_metamodel:
            errors += 1

    wildcards = count_extract_wildcards(EXTRACT_DIR)
    print(f"\nSilent `_ => {{}}` arms in extract/: {sum(wildcards.values())}")
    for name, count in wildcards.items():
        if count:
            print(f"  {name:24s}: {count}")

    if KGBNF_JSON.is_file():
        rules = json.loads(KGBNF_JSON.read_text(encoding="utf-8"))
        valid_clauses = set(rules.get("clauses", {}))
        referenced = set(
            re.findall(r'"(8\.2\.3\.\d+)"', SPEC_RS.read_text(encoding="utf-8"))
        )
        invalid = sorted(referenced - valid_clauses)
        print(
            f"\n8.2.3 clauses referenced           : {len(referenced)} "
            f"(valid={len(referenced) - len(invalid)})"
        )
        if invalid:
            print(f"INVALID clauses                     : {', '.join(invalid)}")
            errors += len(invalid)

    return 0 if errors == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
