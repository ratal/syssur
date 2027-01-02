#!/usr/bin/env python3
"""Generate an interactive PlantUML vs Syssur (and optional CATIA Magic CE) visual & structural comparison gallery.

Reads:
  - target/omg-compare/syssur_manifest.json (emitted by `omg_examples_compare.rs`)
  - SysML-v2-Release/sysml/src/examples/diagrams/**/*.puml and *.svg
  - Optional CATIA Magic CE captures from `--catia-dir` (Phase 3)

Writes:
  - target/omg-compare/compare_gallery.html
  - target/omg-compare/diff_report.json
  - target/omg-compare/diff_report.md
"""

from __future__ import annotations

import argparse
import base64
import html
import json
import os
import re
import sys
from collections import Counter
from pathlib import Path
from typing import Any
from urllib.parse import quote

from audit_identity import derive_identity
from plantuml_gallery_html import render_html_gallery, view_kind_group
from finalize_audit_reports import classify_diagnostics, exact_known_fingerprints

PACKAGE_RE = re.compile(
    r'^\s*package\s+"([^"]+)"(?:\s+as\s+([A-Za-z0-9_]+))?\s*(\{)?\s*$'
)
CLASS_RE = re.compile(
    r'^\s*(?:abstract\s+)?(?:class|object|enum|interface|component|state|rectangle)\s+"([^"]+)"'
    r'(?:\s+as\s+([A-Za-z0-9_]+))?'
    r'(?:\s*<<([^>]+)>>)?'
    r'\s*(\{)?\s*$'
)
EDGE_RE = re.compile(
    r'^\s*([A-Za-z0-9_]+)\s+'
    r'(\*--|o--|<\|--|<\|\.\.|\.\.\|>|--\|>|\.\.>|-->|<--|<\.\.|\.\.|--)'
    r'\s+([A-Za-z0-9_]+)'
    r'(?:\s*:\s*(.+?))?\s*$'
)
COMPARTMENT_HDR_RE = re.compile(r'^\s*--\s*.*\s*--\s*$')
MEMBER_NAME_RE = re.compile(
    r'^(?:(?:public|private|protected|ref|in|out|inout|return|end|derived|constant|'
    r'readonly|abstract|variation|variant|individual|attribute|part|port|item|'
    r'action|state|calc|constraint|requirement|connection|interface|allocation|'
    r'flow|enum|occurrence|metadata|view|viewpoint|rendering|subject|actor|'
    r'stakeholder|objective|event|snapshot|timeslice|perform|exhibit|include|'
    r'assert|assume|require|alias)\s+)*'
    r'([A-Za-z_][A-Za-z0-9_\']*)'
)
SYNTHETIC_NAMES = {
    "(decide)",
    "(merge)",
    "(fork)",
    "(join)",
    "(start)",
    "(done)",
    "decide",
    "merge",
    "fork",
    "join",
    "start",
    "done",
    "terminate",
    "send",
    "accept",
    "entry",
    "exit",
    "do",
    "else",
}
TRIVIAL_EDGE_LABELS = {"bind", "flow", "then", "allocate", "satisfy", "verify"}
CATIA_ELEMENT_LIMIT = 500
IGNORED_PUML_STEREOTYPES = {
    "fork",
    "join",
    "merge",
    "decide",
    "start",
    "done",
    "terminate",
}


def norm_name(raw: str) -> str:
    s = raw.strip()
    if not s:
        return ""
    if s.startswith("«") and s.endswith("»"):
        return ""
    # Strip leading SysML short-name prefix like `<'UR1.1'> ` or `<cloud> `
    if s.startswith("<") and ">" in s:
        after = s.split(">", 1)[1].strip()
        if after:
            s = after
    # Strip multiplicity suffix `[0 .. 2]` before dot-splitting (range uses `..`)
    if "[" in s:
        s = s.split("[", 1)[0].strip()
    # Drop trailing type annotation `name : Type` or redefinition `name :>> x`
    for sep in (" :>> ", ":>>", " :> ", ":>", " : ", ":=", " = "):
        if sep in s:
            s = s.split(sep, 1)[0].strip()
    # If single colon remains (not `::`), split type
    if ":" in s and "::" not in s:
        s = s.split(":", 1)[0].strip()
    if "::" in s:
        s = s.rsplit("::", 1)[-1].strip()
    if "." in s and not s.startswith("("):
        s = s.rsplit(".", 1)[-1].strip()
    s = s.strip("'\" ")
    # Remove leading `~` (conjugated port) or `^`
    s = s.lstrip("~^").strip()
    return s.lower()


def extract_tokens_from_text(line: str) -> set[str]:
    tokens: set[str] = set()
    cleaned = line.strip()
    if not cleaned:
        return tokens
    norm_full = norm_name(cleaned)
    if norm_full:
        tokens.add(norm_full)
    m = MEMBER_NAME_RE.match(cleaned)
    if m:
        tok = m.group(1).strip("'").lower()
        if tok:
            tokens.add(tok)
    for raw_tok in re.findall(r"[A-Za-z_][A-Za-z0-9_]*", cleaned):
        if len(raw_tok) >= 2:
            tokens.add(raw_tok.lower())
    return tokens


def classify_puml_edge(arrow: str, label: str) -> str:
    lbl_low = label.lower()
    if arrow == "*--":
        return "composition"
    if arrow == "o--":
        return "aggregation"
    if arrow in ("--|>"):
        return "specialization"
    if arrow in ("..|>"):
        return "typing"
    if "<<bind>>" in lbl_low:
        return "binding"
    if "<<flow>>" in lbl_low:
        return "flow"
    if "<<then>>" in lbl_low:
        return "succession"
    if "<<allocate>>" in lbl_low:
        return "allocation"
    if "<<satisfy>>" in lbl_low:
        return "satisfy"
    if "<<verify>>" in lbl_low:
        return "verify"
    if "<<import>>" in lbl_low:
        return "import"
    if arrow == "-->":
        return "directed"
    if arrow == "..>":
        return "dependency"
    return "other"


def parse_puml(puml_path: Path) -> dict[str, Any]:
    text = puml_path.read_text(encoding="utf-8", errors="replace")
    packages: list[dict[str, str]] = []
    classes: list[dict[str, Any]] = []
    edges: list[dict[str, str]] = []
    id_to_name: dict[str, str] = {}
    member_lines: list[str] = []

    in_class_body = False
    current_class: dict[str, Any] | None = None
    in_skinparam = False
    skinparam_depth = 0

    for line in text.splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith("'"):
            continue
        if in_skinparam:
            skinparam_depth += stripped.count("{") - stripped.count("}")
            if skinparam_depth <= 0:
                in_skinparam = False
                skinparam_depth = 0
            continue
        if stripped.startswith("skinparam ") and "{" in stripped:
            in_skinparam = True
            skinparam_depth = stripped.count("{") - stripped.count("}")
            if skinparam_depth <= 0:
                in_skinparam = False
                skinparam_depth = 0
            continue
        if stripped.startswith(("@startuml", "@enduml", "hide ", "skinparam ", "title ")):
            continue

        if in_class_body:
            if stripped == "}":
                in_class_body = False
                current_class = None
                continue
            if COMPARTMENT_HDR_RE.match(stripped):
                continue
            member_lines.append(stripped)
            if current_class is not None:
                current_class["members"].append(stripped)
            continue

        mp = PACKAGE_RE.match(line)
        if mp:
            name, alias = mp.group(1), mp.group(2) or mp.group(1)
            packages.append({"name": name, "id": alias})
            id_to_name[alias] = name
            continue

        mc = CLASS_RE.match(line)
        if mc:
            name = mc.group(1)
            alias = mc.group(2) or name
            stereo = (mc.group(3) or "").strip()
            opened = bool(mc.group(4))
            cls_entry: dict[str, Any] = {
                "name": name,
                "id": alias,
                "stereotype": stereo,
                "members": [],
            }
            classes.append(cls_entry)
            id_to_name[alias] = name
            if opened:
                in_class_body = True
                current_class = cls_entry
            continue

        if stripped == "}":
            continue

        me = EDGE_RE.match(line)
        if me:
            src_id, arrow, dst_id = me.group(1), me.group(2), me.group(3)
            label = (me.group(4) or "").strip()
            edges.append(
                {
                    "source": id_to_name.get(src_id, src_id),
                    "target": id_to_name.get(dst_id, dst_id),
                    "arrow": arrow,
                    "label": label,
                    "category": classify_puml_edge(arrow, label),
                }
            )

    return {
        "packages": packages,
        "classes": classes,
        "edges": edges,
        "member_lines": member_lines,
        "raw_text": text,
    }


def compute_structural_diff(puml: dict[str, Any], ws: dict[str, Any]) -> dict[str, Any]:
    syssur_node_names: set[str] = set()
    syssur_node_display: dict[str, str] = {}
    syssur_member_tokens: set[str] = set()
    syssur_edge_counts: Counter[str] = Counter()
    total_syssur_edges = 0
    syssur_node_total = 0

    for scene in ws["scenes"]:
        total_syssur_edges += scene["edge_count"]
        syssur_node_total += scene["node_count"]
        for edge in scene["edges"]:
            syssur_edge_counts[edge["kind"]] += 1
            elbl = edge.get("label", "").strip()
            if elbl:
                syssur_member_tokens.update(extract_tokens_from_text(elbl))
        for node in scene["nodes"]:
            label = node["label"]
            n_lbl = norm_name(label)
            if n_lbl and n_lbl not in SYNTHETIC_NAMES:
                syssur_node_names.add(n_lbl)
                syssur_node_display.setdefault(n_lbl, label)
            key = node["key"]
            leaf = key.rsplit("::", 1)[-1].split("#", 1)[0].split(".", 1)[-1]
            n_leaf = norm_name(leaf)
            if n_leaf and n_leaf not in SYNTHETIC_NAMES:
                syssur_node_names.add(n_leaf)
            for p in node.get("ports", []):
                n_port = norm_name(p)
                if n_port:
                    syssur_member_tokens.add(n_port)
                    syssur_node_names.add(n_port)
            for m in node.get("members", []):
                syssur_member_tokens.update(extract_tokens_from_text(m))

    puml_named_norms: dict[str, str] = {}
    puml_all_tokens: set[str] = set()
    puml_edge_counts: Counter[str] = Counter()

    for pkg in puml["packages"]:
        npkg = norm_name(pkg["name"])
        if npkg:
            puml_all_tokens.add(npkg)
    for mline in puml["member_lines"]:
        puml_all_tokens.update(extract_tokens_from_text(mline))
    for edge in puml["edges"]:
        puml_edge_counts[edge["category"]] += 1

    for cls in puml["classes"]:
        stereo_low = cls["stereotype"].lower()
        name = cls["name"].strip()
        if stereo_low in IGNORED_PUML_STEREOTYPES:
            continue
        n = norm_name(name)
        if not n or n in SYNTHETIC_NAMES:
            continue
        # Ignore pure anonymous placeholders like `(action)`
        if name.startswith("(") and name.endswith(")"):
            continue
        puml_named_norms.setdefault(n, name)
        puml_all_tokens.add(n)

    puml_only: list[str] = []
    matched_puml = 0
    for n, disp in sorted(puml_named_norms.items(), key=lambda kv: kv[1].lower()):
        if n in syssur_node_names or n in syssur_member_tokens:
            matched_puml += 1
        else:
            puml_only.append(disp)

    syssur_only: list[str] = []
    for n, disp in sorted(syssur_node_display.items(), key=lambda kv: kv[1].lower()):
        if n not in puml_all_tokens:
            syssur_only.append(disp)

    denom = len(puml_named_norms)
    coverage_pct = round(100.0 * matched_puml / denom, 1) if denom > 0 else 100.0

    has_err = bool(ws["parse_errors"]) or bool(ws["svg_errors"])
    if has_err:
        status = "error"
    elif puml_only:
        status = "delta"
    else:
        status = "match"

    return {
        "status": status,
        "puml_node_count": denom,
        "matched_puml_nodes": matched_puml,
        "coverage_pct": coverage_pct,
        "puml_only_nodes": puml_only,
        "syssur_only_nodes": syssur_only,
        "puml_edge_count": len(puml["edges"]),
        "syssur_edge_count": total_syssur_edges,
        "syssur_scene_node_total": syssur_node_total,
        "puml_edges_by_category": dict(sorted(puml_edge_counts.items())),
        "syssur_edges_by_kind": dict(sorted(syssur_edge_counts.items())),
    }


def make_img_src(
    target_path: Path,
    html_dir: Path,
    embed: bool,
) -> str:
    if embed:
        raw = target_path.read_bytes()
        ext = target_path.suffix.lower()
        mime = "image/svg+xml" if ext == ".svg" else "image/png"
        b64 = base64.b64encode(raw).decode("ascii")
        return f"data:{mime};base64,{b64}"
    rel = os.path.relpath(target_path.resolve(), html_dir.resolve()).replace("\\", "/")
    return quote(rel, safe="/:._-")


def find_catia_captures(catia_dir: Path | None, slug: str) -> list[Path]:
    if catia_dir is None or not catia_dir.is_dir():
        return []
    found: list[Path] = []
    for ext in (".svg", ".png", ".jpg", ".jpeg"):
        exact = catia_dir / f"{slug}{ext}"
        if exact.is_file():
            found.append(exact)
        found.extend(sorted(catia_dir.glob(f"{slug}__*{ext}")))
    # Deduplicate preserving order
    unique: list[Path] = []
    seen: set[Path] = set()
    for p in found:
        if p not in seen:
            seen.add(p)
            unique.append(p)
    return unique


def load_sysml_bundle(src_root: Path, rel_files: list[str]) -> str:
    if len(rel_files) == 1:
        p = src_root / rel_files[0]
        return p.read_text(encoding="utf-8", errors="replace") if p.is_file() else ""
    parts: list[str] = []
    for rel in rel_files:
        p = src_root / rel
        if p.is_file():
            content = p.read_text(encoding="utf-8", errors="replace")
            parts.append(f"// === {rel} ===\n{content.rstrip()}\n")
    return "\n".join(parts)


def render_markdown_report(summary: dict[str, Any], entries: list[dict[str, Any]]) -> str:
    lines = [
        "# PlantUML ↔ Syssur — Rapport de comparaison structurelle (OMG Examples)",
        "",
        f"- **Workspaces comparés** : {summary['total_workspaces']}",
        f"- **Vues Syssur générées** : {summary['total_scenes']}",
        f"- **Recouvrement moyen des nœuds PUML** : {summary['avg_coverage_pct']:.1f}%",
        f"- **Match (0 nœud PUML manquant)** : {summary['match_workspaces']}",
        f"- **Delta (≥ 1 nœud PUML non retrouvé)** : {summary['delta_workspaces']}",
        f"- **Erreurs (parse / SVG)** : {summary['error_workspaces']}",
        f"- **Captures CATIA Magic CE** : {summary['catia_workspaces']}",
        "",
        "## Classement par écarts décroissants",
        "",
        "| Workspace | Catégorie | Statut | Recouvrement | PUML seuls | Syssur seuls | Arêtes PUML | Arêtes Syssur | Éléments (vs 500) |",
        "| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    ranked = sorted(
        entries,
        key=lambda e: (-len(e["diff"]["puml_only_nodes"]), e["diff"]["coverage_pct"], e["id"]),
    )
    for e in ranked:
        d = e["diff"]
        cap = f"{e['semantic_element_count']}" + (
            " ⚠️" if e["semantic_element_count"] > CATIA_ELEMENT_LIMIT else ""
        )
        lines.append(
            f"| `{e['id']}` | {e['category']} | `{d['status']}` | {d['coverage_pct']:.1f}% "
            f"| {len(d['puml_only_nodes'])} | {len(d['syssur_only_nodes'])} "
            f"| {d['puml_edge_count']} | {d['syssur_edge_count']} | {cap} |"
        )

    deltas = [e for e in ranked if e["diff"]["puml_only_nodes"]]
    if deltas:
        lines.extend(["", "## Détail des nœuds `PUML uniquement`", ""])
        for e in deltas:
            d = e["diff"]
            lines.append(
                f"### `{e['id']}` ({len(d['puml_only_nodes'])} nœuds, {d['coverage_pct']:.1f}%)"
            )
            lines.append("")
            preview = ", ".join(f"`{n}`" for n in d["puml_only_nodes"][:40])
            if len(d["puml_only_nodes"]) > 40:
                preview += f", … (+{len(d['puml_only_nodes']) - 40})"
            lines.append(f"- **PUML uniquement** : {preview}")
            if e["parse_errors"]:
                lines.append(f"- **Erreurs parse Syssur** : {len(e['parse_errors'])}")
            lines.append("")

    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", default="target/omg-compare/syssur_manifest.json")
    parser.add_argument(
        "--release-dir",
        default=os.environ.get("SYSSUR_OMG_RELEASE_DIR", "SysML-v2-Release"),
    )
    parser.add_argument("--output-html", default="target/omg-compare/compare_gallery.html")
    parser.add_argument("--output-json", default="target/omg-compare/diff_report.json")
    parser.add_argument("--output-md", default="target/omg-compare/diff_report.md")
    parser.add_argument("--catia-dir", default="target/omg-compare/catia_magic")
    parser.add_argument("--catia-notes", default="target/omg-compare/catia_notes.json")
    parser.add_argument("--embed", action="store_true")
    args = parser.parse_args()

    manifest_path = Path(args.manifest).resolve()
    if not manifest_path.is_file():
        print(f"error: manifest not found: {manifest_path}", file=sys.stderr)
        return 1
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    out_root = manifest_path.parent
    release_dir = Path(args.release_dir).resolve()
    src_root = release_dir / "sysml" / "src"
    identity = derive_identity(release_dir)
    known_path = Path(__file__).resolve().with_name("upstream_known_gaps.json")
    known = json.loads(known_path.read_text(encoding="utf-8"))
    known_fingerprints = exact_known_fingerprints(known, identity)
    for workspace in manifest["workspaces"]:
        local, upstream = classify_diagnostics(
            list(workspace.get("parse_errors", []))
            + list(workspace.get("upstream_parse_errors", [])),
            known_fingerprints,
        )
        workspace["parse_errors"] = local
        workspace["upstream_parse_errors"] = upstream

    html_path = Path(args.output_html).resolve()
    json_path = Path(args.output_json).resolve()
    md_path = Path(args.output_md).resolve()
    html_dir = html_path.parent
    for p in (html_path, json_path, md_path):
        p.parent.mkdir(parents=True, exist_ok=True)

    catia_dir = Path(args.catia_dir).resolve() if args.catia_dir else None
    catia_notes: dict[str, str] = {}
    notes_path = Path(args.catia_notes).resolve() if args.catia_notes else None
    if notes_path and notes_path.is_file():
        catia_notes = json.loads(notes_path.read_text(encoding="utf-8"))

    entries: list[dict[str, Any]] = []
    sources_by_slug: dict[str, dict[str, str]] = {}
    total_scenes = 0
    catia_workspaces = 0
    match_ws = 0
    delta_ws = 0
    error_ws = 0
    cov_sum = 0.0

    for ws in manifest["workspaces"]:
        ref_svg = src_root / ws["reference_svg"]
        ref_puml = src_root / ws["reference_puml"]
        if not ref_svg.is_file() or not ref_puml.is_file():
            print(f"warning: missing ref files for {ws['id']}", file=sys.stderr)
            continue

        puml = parse_puml(ref_puml)
        diff = compute_structural_diff(puml, ws)
        cov_sum += diff["coverage_pct"]
        if diff["status"] == "match":
            match_ws += 1
        elif diff["status"] == "delta":
            delta_ws += 1
        else:
            error_ws += 1

        scenes_out = []
        for sc in ws["scenes"]:
            svg_file = out_root / sc["svg_rel_path"]
            scenes_out.append(
                {
                    "title": sc["title"],
                    "view_kind": sc["view_kind"],
                    "node_count": sc["node_count"],
                    "edge_count": sc["edge_count"],
                    "svg_src": make_img_src(svg_file, html_dir, args.embed),
                }
            )
        total_scenes += len(scenes_out)

        catia_paths = find_catia_captures(catia_dir, ws["slug"])
        catia_captures = []
        for cp in catia_paths:
            lbl = cp.stem
            if "__" in lbl:
                lbl = lbl.split("__", 1)[1]
            catia_captures.append(
                {
                    "label": lbl,
                    "src": make_img_src(cp, html_dir, args.embed),
                }
            )
        if catia_captures:
            catia_workspaces += 1

        entries.append(
            {
                "id": ws["id"],
                "slug": ws["slug"],
                "category": ws["category"],
                "sysml_files": ws["sysml_files"],
                "semantic_element_count": ws["semantic_element_count"],
                "parse_errors": ws["parse_errors"],
                "upstream_parse_errors": ws["upstream_parse_errors"],
                "svg_errors": ws["svg_errors"],
                "ref_svg_src": make_img_src(ref_svg, html_dir, args.embed),
                "scenes": scenes_out,
                "catia_captures": catia_captures,
                "catia_note": catia_notes.get(ws["slug"], ""),
                "diff": diff,
            }
        )
        sources_by_slug[ws["slug"]] = {
            "sysml": load_sysml_bundle(src_root, ws["sysml_files"]),
            "puml": puml["raw_text"],
        }

    total_ws = len(entries)
    workspace_views = sum(
        1 for e in entries if any(sc["view_kind"] == "workspace" for sc in e["scenes"])
    )
    action_workspaces = sum(
        1
        for e in entries
        if any(view_kind_group(sc["view_kind"]) == "action" for sc in e["scenes"])
    )
    state_workspaces = sum(
        1
        for e in entries
        if any(view_kind_group(sc["view_kind"]) == "state" for sc in e["scenes"])
    )
    sequence_workspaces = sum(
        1
        for e in entries
        if any(view_kind_group(sc["view_kind"]) == "sequence" for sc in e["scenes"])
    )
    summary = {
        "total_workspaces": total_ws,
        "total_scenes": total_scenes,
        "workspace_views": workspace_views,
        "action_workspaces": action_workspaces,
        "state_workspaces": state_workspaces,
        "sequence_workspaces": sequence_workspaces,
        "avg_coverage_pct": round(cov_sum / total_ws, 1) if total_ws else 0.0,
        "match_workspaces": match_ws,
        "delta_workspaces": delta_ws,
        "error_workspaces": error_ws,
        "catia_workspaces": catia_workspaces,
    }

    report_payload = {
        "audit_type": "optional structural PlantUML comparison (not a conformance oracle)",
        "identity": identity,
        "summary": summary,
        "workspaces": [
            {
                "id": e["id"],
                "slug": e["slug"],
                "category": e["category"],
                "sysml_files": e["sysml_files"],
                "semantic_element_count": e["semantic_element_count"],
                "parse_errors": e["parse_errors"],
                "upstream_parse_errors": e["upstream_parse_errors"],
                "svg_errors": e["svg_errors"],
                "scene_count": len(e["scenes"]),
                "diff": e["diff"],
            }
            for e in entries
        ],
    }

    json_path.write_text(json.dumps(report_payload, indent=2, ensure_ascii=False), encoding="utf-8")
    md_path.write_text(render_markdown_report(summary, entries), encoding="utf-8")
    html_path.write_text(render_html_gallery(summary, entries, sources_by_slug), encoding="utf-8")

    print(
        f"Compared {total_ws} workspaces ({total_scenes} Syssur views): "
        f"{match_ws} match, {delta_ws} delta, {error_ws} error, "
        f"avg coverage {summary['avg_coverage_pct']:.1f}%, "
        f"{catia_workspaces} with CATIA captures"
    )
    print(f"HTML gallery: {html_path}")
    print(f"Diff report:  {md_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
