#!/usr/bin/env python3
"""Generate independent, revision-pinned graphical notation oracles.

The expected structures come directly from OMG's KGBNF and checked-in SVGs.
They deliberately do not inspect Syssur scene or renderer code.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import xml.etree.ElementTree as ET
from pathlib import Path

from audit_identity import sha256
from generate_production_coverage import parse_source

SOURCE = {
    "id": "sysml-graphical",
    "file": "SysML-graphical-bnf.kgbnf",
    "start": re.compile(r"^([a-zA-Z0-9_-]+)\s*=\|?\s*(.*)$"),
    "clause": re.compile(r"^//\s*Clause\s+(.+)$"),
}
IMAGE_RE = re.compile(r'images/([^"\s]+\.svg)')
STEREOTYPE_RE = re.compile(r"«([^»]+)»")
LITERAL_RE = re.compile(r"'([^']*)'")
FIVE_STANDARD_VIEWS = (
    "GeneralView",
    "InterconnectionView",
    "ActionFlowView",
    "StateTransitionView",
    "SequenceView",
)


def _local_name(tag: str) -> str:
    return tag.rsplit("}", 1)[-1]


def svg_oracle(path: Path) -> dict:
    root = ET.parse(path).getroot()
    elements = []
    texts = []
    for element in root.iter():
        tag = _local_name(element.tag)
        attrs = {
            _local_name(name): value
            for name, value in element.attrib.items()
            if _local_name(name)
            in {
                "x",
                "y",
                "x1",
                "x2",
                "y1",
                "y2",
                "cx",
                "cy",
                "r",
                "rx",
                "ry",
                "width",
                "height",
                "d",
                "points",
                "fill",
                "stroke",
                "stroke-dasharray",
                "marker-start",
                "marker-end",
                "viewBox",
                "transform",
            }
        }
        elements.append({"tag": tag, "attributes": attrs})
        text = " ".join((element.text or "").split())
        if text:
            texts.append(text)
    digest = hashlib.sha256(
        json.dumps(elements, sort_keys=True, separators=(",", ":")).encode()
    ).hexdigest()
    return {
        "file": path.name,
        "sha256": sha256(path),
        "root_tag": _local_name(root.tag),
        "root_attributes": dict(root.attrib),
        "element_count": len(elements),
        "tag_counts": dict(
            sorted(
                {
                    tag: sum(item["tag"] == tag for item in elements)
                    for tag in {item["tag"] for item in elements}
                }.items()
            )
        ),
        "texts": texts,
        "structure_sha256": digest,
        "elements": elements,
    }


def build_oracles(release_dir: Path) -> dict:
    inventory = parse_source(SOURCE, release_dir)
    kgbnf_path = release_dir / SOURCE["file"]
    images_dir = release_dir / "bnf" / "images"
    standard_views_path = (
        release_dir
        / "sysml.library"
        / "Systems Library"
        / "StandardViewDefinitions.sysml"
    )

    all_glyph_names = sorted(
        {
            glyph
            for production in inventory["productions"]
            for alternative in production["alternatives"]
            for glyph in IMAGE_RE.findall(alternative["expression"])
        }
    )
    missing = [name for name in all_glyph_names if not (images_dir / name).is_file()]
    glyphs = {name: svg_oracle(images_dir / name) for name in all_glyph_names}

    productions = []
    for production in inventory["productions"]:
        alternatives = []
        for alternative in production["alternatives"]:
            expression = alternative["expression"]
            alternatives.append(
                {
                    "id": alternative["id"],
                    "index": alternative["index"],
                    "clause": alternative["clause"],
                    "line": alternative["line"],
                    "expression": expression,
                    "glyphs": IMAGE_RE.findall(expression),
                    "stereotypes": STEREOTYPE_RE.findall(expression),
                    "literal_labels": LITERAL_RE.findall(expression),
                }
            )
        productions.append(
            {
                "name": production["name"],
                "id": production["id"],
                "declarations": production["declarations"],
                "is_compartment": production["name"].endswith("-compartment"),
                "alternatives": alternatives,
            }
        )

    standard_text = standard_views_path.read_text(encoding="utf-8")
    standard_view_lines = {
        name: next(
            number
            for number, line in enumerate(standard_text.splitlines(), 1)
            if re.search(rf"\bview\s+def\b.*\b{name}\b", line)
        )
        for name in FIVE_STANDARD_VIEWS
    }
    return {
        "schema_version": 1,
        "scope_note": (
            "Independent structural oracle for OMG KGBNF production alternatives, "
            "compartments, reference glyphs, and the five normative graphical "
            "StandardViewDefinitions. It is not a renderer-conformance verdict."
        ),
        "sources": {
            "kgbnf": str(kgbnf_path.relative_to(release_dir)),
            "kgbnf_sha256": inventory["source_sha256"],
            "standard_views": str(standard_views_path.relative_to(release_dir)),
            "standard_views_sha256": sha256(standard_views_path),
        },
        "production_count": len(productions),
        "alternative_count": sum(len(p["alternatives"]) for p in productions),
        "compartment_count": sum(p["is_compartment"] for p in productions),
        "glyph_count": len(glyphs),
        "missing_glyphs": missing,
        "standard_views": [
            {"name": name, "line": standard_view_lines[name]}
            for name in FIVE_STANDARD_VIEWS
        ],
        "productions": productions,
        "glyphs": glyphs,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--release-dir", default="SysML-v2-Release")
    parser.add_argument(
        "--output",
        default="tools/omg-conformance/graphical_oracles.json",
    )
    args = parser.parse_args()
    release_dir = Path(args.release_dir)
    oracles = build_oracles(release_dir)
    output = Path(args.output)
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(oracles, indent=2) + "\n", encoding="utf-8")
    print(
        f"Graphical oracles: {oracles['production_count']} productions, "
        f"{oracles['alternative_count']} alternatives, "
        f"{oracles['compartment_count']} compartments, "
        f"{oracles['glyph_count']} glyphs -> {output}"
    )
    return 1 if oracles["missing_glyphs"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
