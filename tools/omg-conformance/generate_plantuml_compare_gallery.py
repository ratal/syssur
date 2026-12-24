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


def view_kind_group(vk: str) -> str:
    if vk == "workspace":
        return "workspace"
    if vk in ("workspace_actions", "action_flow"):
        return "action"
    if vk in ("workspace_states", "state_transition"):
        return "state"
    if vk in ("workspace_sequences", "sequence"):
        return "sequence"
    if vk == "interconnection":
        return "interconnection"
    return "general"


def render_html_gallery(
    summary: dict[str, Any],
    entries: list[dict[str, Any]],
    sources_by_slug: dict[str, dict[str, str]],
) -> str:
    has_any_catia = summary["catia_workspaces"] > 0
    cards_html: list[str] = []

    ranked = sorted(
        entries,
        key=lambda e: (-len(e["diff"]["puml_only_nodes"]), e["diff"]["coverage_pct"], e["id"]),
    )

    for e in ranked:
        d = e["diff"]
        slug = e["slug"]
        status = d["status"]
        status_label = {
            "match": "Match",
            "delta": f"{len(d['puml_only_nodes'])} écart(s)",
            "error": "Erreur",
        }[status]
        over_cap = e["semantic_element_count"] > CATIA_ELEMENT_LIMIT
        cap_cls = "cap-warn" if over_cap else "cap-ok"
        cap_txt = (
            f"{e['semantic_element_count']} élém. (> {CATIA_ELEMENT_LIMIT} : découpage requis)"
            if over_cap
            else f"{e['semantic_element_count']} élém. (≤ {CATIA_ELEMENT_LIMIT} OK)"
        )

        # Right panel tabs for Syssur scenes
        tabs_html = []
        views_html = []
        vk_groups: set[str] = set()
        for idx, sc in enumerate(e["scenes"]):
            active = " active" if idx == 0 else ""
            vk_raw = sc["view_kind"]
            vkg = view_kind_group(vk_raw)
            vk_groups.add(vkg)
            vlabel = html.escape(vk_raw.replace("_", " "))
            tname = html.escape(sc["title"])
            tab_title = f"{vlabel} · {tname} ({sc['node_count']}n/{sc['edge_count']}e)"
            tabs_html.append(
                f'<button type="button" class="tab-btn vk-{vkg}{active}" data-tab="{idx}" '
                f'data-vk="{vkg}" title="{tab_title}">'
                f'{vlabel} <span class="tab-sub">{tname}</span> '
                f'<span class="tab-cnt">{sc["node_count"]}/{sc["edge_count"]}</span></button>'
            )
            src_esc = html.escape(sc["svg_src"], quote=True)
            views_html.append(
                f'<div class="scene-pane{active}" data-pane="{idx}">'
                f'<img loading="lazy" src="{src_esc}" alt="Syssur {tname} ({vlabel})" />'
                f'<button type="button" class="zoom-btn" data-src="{src_esc}" '
                f'data-title="{html.escape(e["id"])} — Syssur: {tname} ({vlabel})">Plein écran</button>'
                f"</div>"
            )
        if not views_html:
            views_html.append(
                '<div class="scene-pane active empty-pane">Aucune vue Syssur non vide générée.</div>'
            )

        ref_src_esc = html.escape(e["ref_svg_src"], quote=True)
        catia_panel_html = ""
        grid_cls = "compare-grid"
        if e["catia_captures"]:
            grid_cls = "compare-grid three-cols"
            c0 = e["catia_captures"][0]
            c_src_esc = html.escape(c0["src"], quote=True)
            c_tabs = ""
            c_panes = []
            for ci, cap in enumerate(e["catia_captures"]):
                act = " active" if ci == 0 else ""
                clbl = html.escape(cap["label"])
                csrc = html.escape(cap["src"], quote=True)
                if len(e["catia_captures"]) > 1:
                    c_tabs += (
                        f'<button type="button" class="tab-btn{act}" data-ctab="{ci}">{clbl}</button>'
                    )
                c_panes.append(
                    f'<div class="scene-pane{act}" data-cpane="{ci}">'
                    f'<img loading="lazy" src="{csrc}" alt="CATIA Magic {clbl}" />'
                    f'<button type="button" class="zoom-btn" data-src="{csrc}" '
                    f'data-title="{html.escape(e["id"])} — CATIA Magic CE: {clbl}">Plein écran</button>'
                    f"</div>"
                )
            note_html = (
                f'<p class="catia-note">{html.escape(e["catia_note"])}</p>'
                if e.get("catia_note")
                else ""
            )
            catia_panel_html = (
                f'<div class="panel catia-panel">'
                f'<div class="panel-hdr"><span class="panel-title">CATIA Magic CE</span>'
                f'<div class="tabs">{c_tabs}</div></div>'
                f'<div class="img-stage">{"".join(c_panes)}</div>'
                f"{note_html}</div>"
            )
            _ = c_src_esc

        puml_only_html = (
            "".join(f'<span class="chip chip-miss">{html.escape(n)}</span>' for n in d["puml_only_nodes"])
            or '<span class="muted">Aucun</span>'
        )
        syssur_only_html = (
            "".join(f'<span class="chip chip-extra">{html.escape(n)}</span>' for n in d["syssur_only_nodes"][:60])
            + (
                f'<span class="muted">… +{len(d["syssur_only_nodes"]) - 60}</span>'
                if len(d["syssur_only_nodes"]) > 60
                else ""
            )
            if d["syssur_only_nodes"]
            else '<span class="muted">Aucun</span>'
        )
        err_html = ""
        if e["parse_errors"] or e["upstream_parse_errors"] or e["svg_errors"]:
            err_parts = []
            for lbl, lst in (
                ("Parse Syssur", e["parse_errors"]),
                ("Parse upstream connu", e["upstream_parse_errors"]),
                ("SVG", e["svg_errors"]),
            ):
                if lst:
                    items = "".join(f"<li><code>{html.escape(x)}</code></li>" for x in lst[:10])
                    err_parts.append(f"<div><strong>{lbl} ({len(lst)})</strong><ul>{items}</ul></div>")
            err_html = f'<div class="err-box">{"".join(err_parts)}</div>'

        search_blob = " ".join(
            [
                e["id"],
                e["category"],
                " ".join(e["sysml_files"]),
                " ".join(d["puml_only_nodes"]),
                " ".join(d["syssur_only_nodes"][:40]),
            ]
        ).lower()

        files_label = ", ".join(Path(f).name for f in e["sysml_files"])
        cards_html.append(
            f"""
<article class="card"
  data-slug="{html.escape(slug)}"
  data-id="{html.escape(e['id'])}"
  data-category="{html.escape(e['category'])}"
  data-status="{status}"
  data-gaps="{len(d['puml_only_nodes'])}"
  data-elements="{e['semantic_element_count']}"
  data-catia="{'1' if e['catia_captures'] else '0'}"
  data-view-kinds="{html.escape(','.join(sorted(vk_groups)))}"
  data-search="{html.escape(search_blob)}">
  <header class="card-hdr">
    <div class="card-title-row">
      <h2>{html.escape(e['id'])}</h2>
      <span class="badge cat-badge">{html.escape(e['category'])}</span>
      <span class="badge status-{status}">{html.escape(status_label)}</span>
      <span class="badge cov-badge">{d['coverage_pct']:.1f}% nœuds ({d['matched_puml_nodes']}/{d['puml_node_count']})</span>
      <span class="badge {cap_cls}">{html.escape(cap_txt)}</span>
    </div>
    <div class="card-actions">
      <span class="files-lbl" title="{html.escape(', '.join(e['sysml_files']))}">{html.escape(files_label)}</span>
      <button type="button" class="act-btn copy-sysml-btn" data-slug="{html.escape(slug)}">Copier .sysml</button>
      <button type="button" class="act-btn toggle-src-btn" data-slug="{html.escape(slug)}">Sources</button>
    </div>
  </header>
  <div class="{grid_cls}">
    <div class="panel">
      <div class="panel-hdr">
        <span class="panel-title">Référence PlantUML</span>
        <span class="panel-meta">{d['puml_node_count']} nœuds · {d['puml_edge_count']} arêtes</span>
      </div>
      <div class="img-stage">
        <div class="scene-pane active">
          <img loading="lazy" src="{ref_src_esc}" alt="PlantUML {html.escape(e['id'])}" />
          <button type="button" class="zoom-btn" data-src="{ref_src_esc}" data-title="{html.escape(e['id'])} — Référence PlantUML">Plein écran</button>
        </div>
      </div>
    </div>
    <div class="panel syssur-panel">
      <div class="panel-hdr">
        <span class="panel-title">Syssur ({len(e['scenes'])} vue(s))</span>
        <div class="tabs">{"".join(tabs_html)}</div>
      </div>
      <div class="img-stage">{"".join(views_html)}</div>
    </div>
    {catia_panel_html}
  </div>
  <details class="diff-drawer">
    <summary>
      Diff structurel — <strong>{len(d['puml_only_nodes'])}</strong> PUML uniquement ·
      <strong>{len(d['syssur_only_nodes'])}</strong> Syssur uniquement ·
      Arêtes: PUML <strong>{d['puml_edge_count']}</strong> / Syssur <strong>{d['syssur_edge_count']}</strong>
    </summary>
    <div class="diff-body">
      {err_html}
      <div class="diff-col"><h4>PUML uniquement ({len(d['puml_only_nodes'])})</h4><div class="chip-wrap">{puml_only_html}</div></div>
      <div class="diff-col"><h4>Syssur uniquement ({len(d['syssur_only_nodes'])})</h4><div class="chip-wrap">{syssur_only_html}</div></div>
      <div class="diff-col edges-meta">
        <h4>Arêtes par type</h4>
        <div class="mono">PUML: {html.escape(json.dumps(d['puml_edges_by_category'], ensure_ascii=False))}</div>
        <div class="mono">Syssur: {html.escape(json.dumps(d['syssur_edges_by_kind'], ensure_ascii=False))}</div>
      </div>
    </div>
  </details>
  <div class="src-drawer" hidden>
    <div class="src-tabs">
      <button type="button" class="src-tab active" data-kind="sysml">.sysml</button>
      <button type="button" class="src-tab" data-kind="puml">.puml</button>
    </div>
    <pre class="src-code"></pre>
  </div>
</article>
"""
        )

    sources_json = json.dumps(sources_by_slug, ensure_ascii=False).replace("</", "<\\/")
    catia_filter_html = (
        '<label class="chk"><input type="checkbox" id="flt-catia" /> Avec capture CATIA</label>'
        if has_any_catia
        else ""
    )
    catia_stat_card = (
        f'<div class="stat"><div class="stat-val">{summary["catia_workspaces"]}</div>'
        f'<div class="stat-lbl">Captures CATIA</div></div>'
        if has_any_catia
        else ""
    )

    return f"""<!DOCTYPE html>
<html lang="fr">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>Syssur vs PlantUML — Galerie de comparaison OMG Examples</title>
<style>
  :root {{
    --bg: #f3f5f8;
    --surface: #ffffff;
    --border: #d8dee8;
    --text: #1c2530;
    --muted: #5d6b7c;
    --accent: #2563eb;
    --ok-bg: #e7f6ec;
    --ok-fg: #1b6b3a;
    --warn-bg: #fff4e5;
    --warn-fg: #9a5400;
    --err-bg: #fdecec;
    --err-fg: #a11a1a;
    --mono: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  }}
  * {{ box-sizing: border-box; }}
  body {{
    margin: 0;
    font-family: system-ui, -apple-system, Segoe UI, Roboto, sans-serif;
    background: var(--bg);
    color: var(--text);
    line-height: 1.4;
  }}
  .topbar {{
    position: sticky;
    top: 0;
    z-index: 20;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
    padding: 12px 20px;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.04);
  }}
  .topbar-head {{
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 10px;
  }}
  .topbar h1 {{ margin: 0; font-size: 1.15rem; font-weight: 700; }}
  .stats {{ display: flex; flex-wrap: wrap; gap: 10px; }}
  .stat {{
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 4px 10px;
    display: flex;
    align-items: baseline;
    gap: 6px;
  }}
  .stat-val {{ font-weight: 700; font-size: 0.98rem; }}
  .stat-lbl {{ font-size: 0.78rem; color: var(--muted); }}
  .controls {{
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
  }}
  .seg {{ display: inline-flex; border: 1px solid var(--border); border-radius: 8px; overflow: hidden; }}
  .seg button {{
    border: 0;
    background: var(--surface);
    color: var(--text);
    padding: 6px 11px;
    font-size: 0.84rem;
    cursor: pointer;
  }}
  .seg button + button {{ border-left: 1px solid var(--border); }}
  .seg button.active {{ background: var(--accent); color: #fff; font-weight: 600; }}
  input[type="search"], select {{
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 6px 10px;
    font-size: 0.85rem;
    background: var(--surface);
    color: var(--text);
  }}
  input[type="search"] {{ min-width: 240px; flex: 1; max-width: 380px; }}
  .chk {{ font-size: 0.84rem; display: inline-flex; align-items: center; gap: 5px; cursor: pointer; }}
  .shown-cnt {{ margin-left: auto; font-size: 0.82rem; color: var(--muted); }}
  main {{ padding: 16px 20px 60px; display: flex; flex-direction: column; gap: 16px; }}
  .card {{
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 10px;
    overflow: hidden;
  }}
  .card-hdr {{
    padding: 10px 14px;
    border-bottom: 1px solid var(--border);
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    background: #fafbfd;
  }}
  .card-title-row {{ display: flex; flex-wrap: wrap; align-items: center; gap: 7px; }}
  .card-title-row h2 {{ margin: 0; font-size: 0.98rem; font-weight: 650; }}
  .badge {{
    font-size: 0.74rem;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    border: 1px solid transparent;
  }}
  .cat-badge {{ background: #edf2f7; color: #3d4f63; }}
  .cov-badge {{ background: #eff6ff; color: #1d4ed8; border-color: #bfdbfe; }}
  .status-match, .cap-ok {{ background: var(--ok-bg); color: var(--ok-fg); }}
  .status-delta, .cap-warn {{ background: var(--warn-bg); color: var(--warn-fg); }}
  .status-error {{ background: var(--err-bg); color: var(--err-fg); }}
  .card-actions {{ display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }}
  .files-lbl {{ font-size: 0.76rem; color: var(--muted); max-width: 260px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }}
  .act-btn {{
    font-size: 0.78rem;
    padding: 4px 9px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text);
    cursor: pointer;
  }}
  .act-btn:hover {{ background: #f0f4f8; }}
  .compare-grid {{ display: grid; grid-template-columns: 1fr 1fr; gap: 1px; background: var(--border); }}
  .compare-grid.three-cols {{ grid-template-columns: 1fr 1fr 1fr; }}
  @media (max-width: 1000px) {{
    .compare-grid, .compare-grid.three-cols {{ grid-template-columns: 1fr; }}
  }}
  .panel {{ background: var(--surface); display: flex; flex-direction: column; min-width: 0; }}
  .panel-hdr {{
    padding: 7px 10px;
    border-bottom: 1px solid #eef1f6;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
    background: #fcfdff;
  }}
  .panel-title {{ font-size: 0.8rem; font-weight: 700; color: #334155; }}
  .panel-meta {{ font-size: 0.75rem; color: var(--muted); }}
  .tabs {{ display: flex; gap: 4px; flex-wrap: wrap; max-width: 100%; max-height: 84px; overflow-y: auto; padding-bottom: 2px; }}
  .tab-btn {{
    font-size: 0.72rem;
    padding: 2px 7px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: #f8fafc;
    color: #334155;
    cursor: pointer;
    max-width: 210px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }}
  .tab-btn.vk-workspace {{ background: #eef2ff; border-color: #c7d2fe; color: #3730a3; }}
  .tab-btn.vk-action {{ background: #ecfdf5; border-color: #a7f3d0; color: #065f46; }}
  .tab-btn.vk-state {{ background: #f5f3ff; border-color: #ddd6fe; color: #5b21b6; }}
  .tab-btn.vk-sequence {{ background: #fff7ed; border-color: #fed7aa; color: #9a3412; }}
  .tab-btn.vk-interconnection {{ background: #f0f9ff; border-color: #bae6fd; color: #075985; }}
  .tab-btn.active {{ background: var(--accent); color: #fff; border-color: var(--accent); }}
  .tab-sub {{ opacity: 0.85; font-weight: 600; }}
  .tab-cnt {{ opacity: 0.72; font-family: var(--mono); font-size: 0.68rem; }}
  .img-stage {{
    position: relative;
    height: 360px;
    background: #ffffff;
    background-image: radial-gradient(#e5e9f0 1px, transparent 1px);
    background-size: 16px 16px;
    overflow: hidden;
  }}
  .scene-pane {{
    display: none;
    width: 100%;
    height: 100%;
    align-items: center;
    justify-content: center;
    padding: 10px;
    position: relative;
  }}
  .scene-pane.active {{ display: flex; }}
  .scene-pane img {{
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    background: #ffffff;
  }}
  .empty-pane {{ color: var(--muted); font-size: 0.85rem; }}
  .zoom-btn {{
    position: absolute;
    right: 8px;
    bottom: 8px;
    font-size: 0.73rem;
    padding: 3px 8px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: rgba(255, 255, 255, 0.92);
    color: var(--text);
    cursor: pointer;
    opacity: 0.85;
  }}
  .zoom-btn:hover {{ opacity: 1; border-color: var(--accent); color: var(--accent); }}
  .catia-note {{ margin: 0; padding: 6px 10px; font-size: 0.78rem; color: var(--muted); border-top: 1px solid #eef1f6; }}
  .diff-drawer {{ border-top: 1px solid var(--border); background: #fafbfd; }}
  .diff-drawer summary {{ padding: 7px 14px; font-size: 0.8rem; cursor: pointer; color: #334155; }}
  .diff-body {{ padding: 8px 14px 12px; display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }}
  .diff-body .edges-meta {{ grid-column: 1 / -1; }}
  .diff-col h4 {{ margin: 0 0 6px; font-size: 0.78rem; color: var(--muted); }}
  .chip-wrap {{ display: flex; flex-wrap: wrap; gap: 5px; }}
  .chip {{ font-family: var(--mono); font-size: 0.73rem; padding: 2px 6px; border-radius: 5px; }}
  .chip-miss {{ background: var(--warn-bg); color: var(--warn-fg); border: 1px solid #f6d5a3; }}
  .chip-extra {{ background: #eef2ff; color: #3730a3; border: 1px solid #c7d2fe; }}
  .mono {{ font-family: var(--mono); font-size: 0.74rem; color: #334155; word-break: break-word; }}
  .muted {{ color: var(--muted); font-size: 0.78rem; }}
  .err-box {{
    grid-column: 1 / -1;
    background: var(--err-bg);
    color: var(--err-fg);
    border: 1px solid #f5c2c2;
    border-radius: 6px;
    padding: 6px 10px;
    font-size: 0.76rem;
  }}
  .err-box ul {{ margin: 4px 0 0 18px; padding: 0; }}
  .src-drawer {{ border-top: 1px solid var(--border); background: #0f172a; color: #e2e8f0; }}
  .src-tabs {{ display: flex; gap: 4px; padding: 6px 12px; border-bottom: 1px solid #1e293b; }}
  .src-tab {{
    font-size: 0.75rem;
    padding: 3px 9px;
    border-radius: 5px;
    border: 1px solid #334155;
    background: #1e293b;
    color: #cbd5e1;
    cursor: pointer;
  }}
  .src-tab.active {{ background: var(--accent); color: #fff; border-color: var(--accent); }}
  .src-code {{
    margin: 0;
    padding: 12px 14px;
    max-height: 360px;
    overflow: auto;
    font-family: var(--mono);
    font-size: 0.76rem;
    line-height: 1.45;
  }}
  .lightbox {{
    position: fixed;
    inset: 0;
    z-index: 100;
    background: rgba(15, 23, 42, 0.86);
    display: flex;
    flex-direction: column;
  }}
  .lightbox[hidden] {{ display: none; }}
  .lb-bar {{
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 16px;
    background: #0f172a;
    color: #f8fafc;
    gap: 10px;
  }}
  .lb-title {{ font-size: 0.9rem; font-weight: 600; }}
  .lb-btns {{ display: flex; gap: 6px; }}
  .lb-btns button {{
    background: #1e293b;
    color: #f8fafc;
    border: 1px solid #475569;
    border-radius: 6px;
    padding: 4px 10px;
    font-size: 0.82rem;
    cursor: pointer;
  }}
  .lb-stage {{
    flex: 1;
    overflow: auto;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding: 20px;
  }}
  .lb-stage img {{
    background: #ffffff;
    border-radius: 4px;
    transform-origin: top center;
    max-width: none;
  }}
</style>
</head>
<body>
<header class="topbar">
  <div class="topbar-head">
    <h1>PlantUML ↔ Syssur — Comparaison visuelle &amp; structurelle (OMG Examples)</h1>
    <div class="stats">
      <div class="stat"><div class="stat-val">{summary['total_workspaces']}</div><div class="stat-lbl">Workspaces</div></div>
      <div class="stat"><div class="stat-val">{summary['total_scenes']}</div><div class="stat-lbl">Vues Syssur</div></div>
      <div class="stat"><div class="stat-val">{summary['workspace_views']}/{summary['total_workspaces']}</div><div class="stat-lbl">Workspace</div></div>
      <div class="stat"><div class="stat-val">{summary['action_workspaces']}</div><div class="stat-lbl">Actions</div></div>
      <div class="stat"><div class="stat-val">{summary['state_workspaces']}</div><div class="stat-lbl">States</div></div>
      <div class="stat"><div class="stat-val">{summary['sequence_workspaces']}</div><div class="stat-lbl">Sequences</div></div>
      <div class="stat"><div class="stat-val">{summary['avg_coverage_pct']:.1f}%</div><div class="stat-lbl">Recouvrement moyen</div></div>
      <div class="stat"><div class="stat-val">{summary['match_workspaces']}</div><div class="stat-lbl">Match</div></div>
      <div class="stat"><div class="stat-val">{summary['delta_workspaces']}</div><div class="stat-lbl">Écarts</div></div>
      <div class="stat"><div class="stat-val">{summary['error_workspaces']}</div><div class="stat-lbl">Erreurs</div></div>
      {catia_stat_card}
    </div>
  </div>
  <div class="controls">
    <div class="seg" id="cat-seg">
      <button type="button" class="active" data-cat="all">Tous</button>
      <button type="button" data-cat="Simple Tests">Simple Tests</button>
      <button type="button" data-cat="Example Workspaces">Example Workspaces</button>
    </div>
    <div class="seg" id="vk-seg">
      <button type="button" class="active" data-vk-filter="all">Toutes vues</button>
      <button type="button" data-vk-filter="workspace">Workspace</button>
      <button type="button" data-vk-filter="general">General</button>
      <button type="button" data-vk-filter="interconnection">Interconnection</button>
      <button type="button" data-vk-filter="action">Actions</button>
      <button type="button" data-vk-filter="state">States</button>
      <button type="button" data-vk-filter="sequence">Sequences</button>
    </div>
    <label class="chk"><input type="checkbox" id="flt-delta" /> Écarts uniquement</label>
    {catia_filter_html}
    <input type="search" id="search-box" placeholder="Rechercher workspace, .sysml, élément…" />
    <select id="sort-sel">
      <option value="gaps">Tri : Plus d'écarts d'abord</option>
      <option value="name">Tri : Nom A → Z</option>
      <option value="elements">Tri : Éléments décroissants</option>
    </select>
    <span class="shown-cnt" id="shown-cnt"></span>
  </div>
</header>
<main id="cards">
{''.join(cards_html)}
</main>
<div class="lightbox" id="lightbox" hidden>
  <div class="lb-bar">
    <span class="lb-title" id="lb-title"></span>
    <div class="lb-btns">
      <button type="button" id="lb-zoom-out">−</button>
      <button type="button" id="lb-zoom-fit">Fit</button>
      <button type="button" id="lb-zoom-100">100%</button>
      <button type="button" id="lb-zoom-in">+</button>
      <button type="button" id="lb-close">Fermer (Esc)</button>
    </div>
  </div>
  <div class="lb-stage" id="lb-stage"><img id="lb-img" alt="" /></div>
</div>
<script type="application/json" id="sources-data">{sources_json}</script>
<script>
(() => {{
  const sources = JSON.parse(document.getElementById('sources-data').textContent);
  const cardsContainer = document.getElementById('cards');
  const cards = Array.from(cardsContainer.querySelectorAll('.card'));
  const catSeg = document.getElementById('cat-seg');
  const vkSeg = document.getElementById('vk-seg');
  const fltDelta = document.getElementById('flt-delta');
  const fltCatia = document.getElementById('flt-catia');
  const searchBox = document.getElementById('search-box');
  const sortSel = document.getElementById('sort-sel');
  const shownCnt = document.getElementById('shown-cnt');
  let activeCat = 'all';
  let activeVk = 'all';

  function applyFilters() {{
    const q = searchBox.value.trim().toLowerCase();
    const onlyDelta = fltDelta.checked;
    const onlyCatia = fltCatia ? fltCatia.checked : false;
    let shown = 0;
    for (const c of cards) {{
      let ok = true;
      if (activeCat !== 'all' && c.dataset.category !== activeCat) ok = false;
      if (ok && activeVk !== 'all') {{
        const vks = (c.dataset.viewKinds || '').split(',').filter(Boolean);
        if (!vks.includes(activeVk)) ok = false;
      }}
      if (ok && onlyDelta && Number(c.dataset.gaps) === 0 && c.dataset.status !== 'error') ok = false;
      if (ok && onlyCatia && c.dataset.catia !== '1') ok = false;
      if (ok && q && !c.dataset.search.includes(q)) ok = false;
      c.hidden = !ok;
      if (ok) {{
        shown++;
        if (activeVk !== 'all') {{
          const panel = c.querySelector('.syssur-panel');
          const matchTab = panel && panel.querySelector(`.tab-btn[data-vk="${{activeVk}}"]`);
          if (matchTab) {{
            const idx = matchTab.dataset.tab;
            panel.querySelectorAll('.tab-btn').forEach(b => b.classList.toggle('active', b === matchTab));
            panel.querySelectorAll('.scene-pane').forEach(p => p.classList.toggle('active', p.dataset.pane === idx));
          }}
        }}
      }}
    }}
    shownCnt.textContent = `${{shown}} / ${{cards.length}} affichés`;
  }}

  function applySort() {{
    const mode = sortSel.value;
    const sorted = [...cards].sort((a, b) => {{
      if (mode === 'name') return a.dataset.id.localeCompare(b.dataset.id);
      if (mode === 'elements') return Number(b.dataset.elements) - Number(a.dataset.elements);
      const gd = Number(b.dataset.gaps) - Number(a.dataset.gaps);
      return gd !== 0 ? gd : a.dataset.id.localeCompare(b.dataset.id);
    }});
    for (const c of sorted) cardsContainer.appendChild(c);
  }}

  catSeg.addEventListener('click', (ev) => {{
    const btn = ev.target.closest('button[data-cat]');
    if (!btn) return;
    activeCat = btn.dataset.cat;
    for (const b of catSeg.querySelectorAll('button')) b.classList.toggle('active', b === btn);
    applyFilters();
  }});
  vkSeg.addEventListener('click', (ev) => {{
    const btn = ev.target.closest('button[data-vk-filter]');
    if (!btn) return;
    activeVk = btn.dataset.vkFilter;
    for (const b of vkSeg.querySelectorAll('button')) b.classList.toggle('active', b === btn);
    applyFilters();
  }});
  fltDelta.addEventListener('change', applyFilters);
  if (fltCatia) fltCatia.addEventListener('change', applyFilters);
  searchBox.addEventListener('input', applyFilters);
  sortSel.addEventListener('change', () => {{ applySort(); applyFilters(); }});

  cardsContainer.addEventListener('click', async (ev) => {{
    const tab = ev.target.closest('.tab-btn[data-tab]');
    if (tab) {{
      const panel = tab.closest('.syssur-panel');
      const idx = tab.dataset.tab;
      panel.querySelectorAll('.tab-btn').forEach(b => b.classList.toggle('active', b === tab));
      panel.querySelectorAll('.scene-pane').forEach(p => p.classList.toggle('active', p.dataset.pane === idx));
      return;
    }}
    const ctab = ev.target.closest('.tab-btn[data-ctab]');
    if (ctab) {{
      const panel = ctab.closest('.catia-panel');
      const idx = ctab.dataset.ctab;
      panel.querySelectorAll('.tab-btn').forEach(b => b.classList.toggle('active', b === ctab));
      panel.querySelectorAll('.scene-pane').forEach(p => p.classList.toggle('active', p.dataset.cpane === idx));
      return;
    }}
    const copyBtn = ev.target.closest('.copy-sysml-btn');
    if (copyBtn) {{
      const slug = copyBtn.dataset.slug;
      const txt = (sources[slug] && sources[slug].sysml) || '';
      try {{
        await navigator.clipboard.writeText(txt);
        const old = copyBtn.textContent;
        copyBtn.textContent = 'Copié !';
        setTimeout(() => copyBtn.textContent = old, 1400);
      }} catch (_e) {{
        window.prompt('Copier le code SysML v2 :', txt.slice(0, 4000));
      }}
      return;
    }}
    const srcBtn = ev.target.closest('.toggle-src-btn');
    if (srcBtn) {{
      const card = srcBtn.closest('.card');
      const drawer = card.querySelector('.src-drawer');
      drawer.hidden = !drawer.hidden;
      if (!drawer.hidden) {{
        const slug = srcBtn.dataset.slug;
        const active = drawer.querySelector('.src-tab.active');
        const kind = active ? active.dataset.kind : 'sysml';
        drawer.querySelector('.src-code').textContent = (sources[slug] && sources[slug][kind]) || '';
      }}
      return;
    }}
    const stab = ev.target.closest('.src-tab');
    if (stab) {{
      const card = stab.closest('.card');
      const drawer = stab.closest('.src-drawer');
      const slug = card.dataset.slug;
      drawer.querySelectorAll('.src-tab').forEach(b => b.classList.toggle('active', b === stab));
      drawer.querySelector('.src-code').textContent = (sources[slug] && sources[slug][stab.dataset.kind]) || '';
      return;
    }}
    const zbtn = ev.target.closest('.zoom-btn');
    if (zbtn) {{
      openLightbox(zbtn.dataset.src, zbtn.dataset.title);
    }}
  }});

  const lb = document.getElementById('lightbox');
  const lbImg = document.getElementById('lb-img');
  const lbTitle = document.getElementById('lb-title');
  let lbScale = 1;

  function setLbScale(s) {{
    lbScale = Math.max(0.15, Math.min(6, s));
    lbImg.style.width = '';
    lbImg.style.transform = `scale(${{lbScale}})`;
  }}
  function fitLb() {{
    lbImg.style.transform = 'none';
    lbImg.style.width = 'auto';
    lbImg.style.maxWidth = '95vw';
    lbImg.style.maxHeight = 'calc(100vh - 88px)';
    lbScale = 1;
  }}
  function openLightbox(src, title) {{
    lbTitle.textContent = title || '';
    lbImg.src = src;
    lb.hidden = false;
    fitLb();
  }}
  function closeLightbox() {{
    lb.hidden = true;
    lbImg.src = '';
  }}
  document.getElementById('lb-zoom-in').addEventListener('click', () => {{
    lbImg.style.maxWidth = 'none';
    lbImg.style.maxHeight = 'none';
    setLbScale(lbScale * 1.25);
  }});
  document.getElementById('lb-zoom-out').addEventListener('click', () => {{
    lbImg.style.maxWidth = 'none';
    lbImg.style.maxHeight = 'none';
    setLbScale(lbScale / 1.25);
  }});
  document.getElementById('lb-zoom-100').addEventListener('click', () => {{
    lbImg.style.maxWidth = 'none';
    lbImg.style.maxHeight = 'none';
    setLbScale(1);
  }});
  document.getElementById('lb-zoom-fit').addEventListener('click', fitLb);
  document.getElementById('lb-close').addEventListener('click', closeLightbox);
  lb.addEventListener('click', (ev) => {{ if (ev.target === lb) closeLightbox(); }});
  window.addEventListener('keydown', (ev) => {{ if (ev.key === 'Escape' && !lb.hidden) closeLightbox(); }});

  applySort();
  applyFilters();
}})();
</script>
</body>
</html>
"""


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
