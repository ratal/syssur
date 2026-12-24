#!/usr/bin/env python3
"""Parse the checked-out OMG SysML graphical BNF into structured JSON rules."""

import argparse
import json
import os
import re
from pathlib import Path

from audit_identity import derive_toolkit, git, sha256

CLAUSE_RE = re.compile(r"^//\s*Clause\s+(8\.2\.3\.\d+)\s+(.*)$")
PROD_RE = re.compile(r"^([a-zA-Z0-9_-]+)\s*=\|?\s*(.*)$")
IMG_RE = re.compile(r'images/([^"\s]+\.svg)')
STEREO_RE = re.compile(r"«([^»]+)»")


def parse_kgbnf(release_dir: Path) -> dict:
    kgbnf_path = release_dir / "bnf" / "SysML-graphical-bnf.kgbnf"
    images_dir = release_dir / "bnf" / "images"
    if not kgbnf_path.is_file():
        raise FileNotFoundError(f"Missing graphical BNF: {kgbnf_path}")

    clauses: dict[str, dict] = {}
    productions: dict[str, dict] = {}
    compartments: set[str] = set()
    all_glyphs: set[str] = set()

    cur_clause = "8.2.3.1"
    clauses[cur_clause] = {
        "title": "Graphical Notation Overview",
        "productions": [],
        "compartments": [],
        "glyphs": [],
    }
    cur_prod: str | None = None

    for raw_line in kgbnf_path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line:
            continue
        cm = CLAUSE_RE.match(line)
        if cm:
            cur_clause = cm.group(1)
            title = cm.group(2).strip()
            clauses.setdefault(
                cur_clause,
                {"title": title, "productions": [], "compartments": [], "glyphs": []},
            )
            clauses[cur_clause]["title"] = title
            cur_prod = None
            continue
        if line.startswith("//"):
            continue

        pm = PROD_RE.match(line)
        if pm:
            cur_prod = pm.group(1)
            rest = pm.group(2)
            entry = productions.setdefault(
                cur_prod,
                {"clause": cur_clause, "glyphs": [], "stereotypes": []},
            )
            if cur_prod not in clauses[cur_clause]["productions"]:
                clauses[cur_clause]["productions"].append(cur_prod)
            if cur_prod.endswith("-compartment"):
                compartments.add(cur_prod)
                if cur_prod not in clauses[cur_clause]["compartments"]:
                    clauses[cur_clause]["compartments"].append(cur_prod)
            for img in IMG_RE.findall(rest):
                all_glyphs.add(img)
                if img not in entry["glyphs"]:
                    entry["glyphs"].append(img)
                if img not in clauses[cur_clause]["glyphs"]:
                    clauses[cur_clause]["glyphs"].append(img)
            for st in STEREO_RE.findall(rest):
                if st not in entry["stereotypes"]:
                    entry["stereotypes"].append(st)
            continue

        if cur_prod is not None:
            entry = productions[cur_prod]
            for img in IMG_RE.findall(line):
                all_glyphs.add(img)
                if img not in entry["glyphs"]:
                    entry["glyphs"].append(img)
                if img not in clauses[cur_clause]["glyphs"]:
                    clauses[cur_clause]["glyphs"].append(img)
            for st in STEREO_RE.findall(line):
                if st not in entry["stereotypes"]:
                    entry["stereotypes"].append(st)

    missing_glyphs = sorted(
        g for g in all_glyphs if images_dir.is_dir() and not (images_dir / g).is_file()
    )

    # Sort clauses numerically by last component (8.2.3.1 .. 8.2.3.27).
    sorted_clauses = dict(
        sorted(clauses.items(), key=lambda kv: int(kv[0].rsplit(".", 1)[1]))
    )
    return {
        "schema_version": 1,
        "source": str(kgbnf_path),
        "release_revision": git(release_dir.resolve(), "rev-parse", "HEAD"),
        "toolkit_revision": derive_toolkit()["revision"],
        "source_sha256": sha256(kgbnf_path),
        "scope_note": "Graphical BNF inventory; not a conformance verdict",
        "clause_count": len(sorted_clauses),
        "production_count": len(productions),
        "compartment_count": len(compartments),
        "glyph_count": len(all_glyphs),
        "missing_glyphs": missing_glyphs,
        "clauses": sorted_clauses,
        "compartments": sorted(compartments),
        "glyphs": sorted(all_glyphs),
        "productions": dict(sorted(productions.items())),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--release-dir",
        default=os.environ.get("SYSSUR_OMG_RELEASE_DIR", "SysML-v2-Release"),
        help="Path to Systems-Modeling/SysML-v2-Release clone",
    )
    parser.add_argument(
        "--output",
        default="target/omg-conformance/kgbnf_rules.json",
        help="Output JSON rules path",
    )
    args = parser.parse_args()

    rules = parse_kgbnf(Path(args.release_dir))
    out_path = Path(args.output)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(rules, indent=2) + "\n", encoding="utf-8")

    print(
        f"Parsed kgbnf: {rules['clause_count']} clauses, "
        f"{rules['production_count']} productions, "
        f"{rules['compartment_count']} compartments, "
        f"{rules['glyph_count']} unique SVG glyphs -> {out_path}"
    )
    if rules["missing_glyphs"]:
        print(f"ERROR: missing SVG glyphs: {rules['missing_glyphs']}")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
