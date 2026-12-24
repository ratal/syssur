#!/usr/bin/env python3
"""Generate a side-by-side HTML visual gallery comparing OMG kgbnf SVG glyphs vs Syssur snapshots."""

import argparse
import base64
import html
import json
import os
import sys
from pathlib import Path


def snapshot_for_clause(clause_num: int, snapshots_dir: Path) -> list[Path]:
    key = f"sec_8_2_3_{clause_num:02d}"
    matches = sorted(snapshots_dir.glob(f"{key}*.svg"))
    if matches:
        return matches
    merged = {
        1: "sec_8_2_3_01_02_structure_compartments.svg",
        2: "sec_8_2_3_01_02_structure_compartments.svg",
        22: "sec_8_2_3_22_23_table_21_cases_analysis.svg",
        23: "sec_8_2_3_22_23_table_21_cases_analysis.svg",
    }
    if clause_num in merged:
        p = snapshots_dir / merged[clause_num]
        if p.is_file():
            return [p]
    return []


def svg_data_uri(path: Path) -> str:
    raw = path.read_bytes()
    b64 = base64.b64encode(raw).decode("ascii")
    return f"data:image/svg+xml;base64,{b64}"


def resolve_glyph_path(bnf_dir: Path, glyph: str) -> Path | None:
    cand1 = bnf_dir / glyph
    if cand1.is_file():
        return cand1
    cand2 = bnf_dir / "images" / glyph
    if cand2.is_file():
        return cand2
    return None


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--release-dir",
        default=os.environ.get("SYSSUR_OMG_RELEASE_DIR", "SysML-v2-Release"),
    )
    parser.add_argument(
        "--kgbnf-rules",
        default="target/omg-conformance/kgbnf_rules.json",
    )
    parser.add_argument(
        "--report",
        default="target/omg-conformance/report.json",
    )
    parser.add_argument(
        "--snapshots-dir",
        default="crates/syssur-export/tests/snapshots",
    )
    parser.add_argument(
        "--output",
        default="target/omg-conformance/gallery.html",
    )
    args = parser.parse_args()

    rel = Path(args.release_dir).resolve()
    bnf_dir = rel / "bnf"
    rules = json.loads(Path(args.kgbnf_rules).read_text(encoding="utf-8"))
    snaps_dir = Path(args.snapshots_dir).resolve()
    out_path = Path(args.output).resolve()
    out_path.parent.mkdir(parents=True, exist_ok=True)

    by_clause_stats: dict[str, dict] = {}
    report_path = Path(args.report)
    if report_path.is_file():
        by_clause_stats = json.loads(report_path.read_text(encoding="utf-8")).get(
            "by_clause", {}
        )

    rendered_omg_glyphs = 0
    rendered_snaps = 0
    sections = []

    for clause, info in rules["clauses"].items():
        cnum = int(clause.rsplit(".", 1)[1])
        title = html.escape(info["title"])
        stats = by_clause_stats.get(clause)
        if stats:
            ok = stats["missing_elements"] == 0 and stats["shape_mismatches"] == 0
            badge_cls = "ok" if ok else "warn"
            badge_txt = (
                f"{stats['elements_checked']} checked · "
                f"{stats['missing_elements']} missing · "
                f"{stats['shape_mismatches']} shape"
            )
        else:
            badge_cls = "muted"
            badge_txt = f"{len(info['glyphs'])} OMG glyphs"

        omg_imgs = []
        for g in info["glyphs"][:18]:
            gp = resolve_glyph_path(bnf_dir, g)
            if gp is not None:
                uri = svg_data_uri(gp)
                alt = html.escape(gp.name)
                omg_imgs.append(
                    f'<figure class="glyph"><img src="{uri}" alt="{alt}" /><figcaption>{alt}</figcaption></figure>'
                )
                rendered_omg_glyphs += 1
        extra_note = (
            f'<p class="muted">… +{len(info["glyphs"]) - 18} more glyphs</p>'
            if len(info["glyphs"]) > 18
            else ""
        )

        syssur_svgs = []
        for sp in snapshot_for_clause(cnum, snaps_dir):
            uri = svg_data_uri(sp)
            alt = html.escape(sp.name)
            syssur_svgs.append(
                f'<figure class="snap"><img src="{uri}" alt="{alt}" /><figcaption>{alt}</figcaption></figure>'
            )
            rendered_snaps += 1

        sections.append(
            f"""
<section id="{clause}">
  <h2><code>{clause}</code> — {title} <span class="badge {badge_cls}">{html.escape(badge_txt)}</span></h2>
  <div class="grid">
    <div class="col">
      <h3>OMG Normative Glyphs (<code>bnf/images/</code>)</h3>
      <div class="glyph-grid">{''.join(omg_imgs) or '<p class="muted">No SVG glyphs</p>'}</div>
      {extra_note}
    </div>
    <div class="col">
      <h3>Syssur Snapshot Output</h3>
      {''.join(syssur_svgs) or '<p class="muted">No snapshot</p>'}
    </div>
  </div>
</section>"""
        )

    doc = f"""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>OMG SysML 8.2.3 vs Syssur Visual Gallery</title>
  <style>
    body {{ font-family: system-ui, sans-serif; margin: 24px; background: #0f172a; color: #e2e8f0; }}
    h1 {{ margin-bottom: 8px; }}
    h2 {{ border-bottom: 1px solid #334155; padding-bottom: 6px; margin-top: 32px; display: flex; gap: 12px; align-items: center; }}
    .badge {{ font-size: 12px; padding: 2px 8px; border-radius: 999px; font-weight: 600; }}
    .badge.ok {{ background: #14532d; color: #86efac; }}
    .badge.warn {{ background: #7c2d12; color: #fdba74; }}
    .badge.muted {{ background: #1e293b; color: #94a3b8; }}
    .grid {{ display: grid; grid-template-columns: 1fr 1fr; gap: 16px; }}
    .col {{ background: #1e293b; border-radius: 8px; padding: 12px; overflow: auto; }}
    .glyph-grid {{ display: flex; flex-wrap: wrap; gap: 8px; }}
    figure {{ margin: 0; background: #fff; color: #0f172a; border-radius: 6px; padding: 8px; }}
    figure img {{ max-width: 100%; height: auto; display: block; }}
    figure.glyph img {{ max-height: 110px; }}
    figcaption {{ font-size: 11px; color: #475569; margin-top: 4px; font-family: monospace; }}
    .muted {{ color: #94a3b8; font-size: 13px; }}
  </style>
</head>
<body>
  <h1>OMG SysML — Visual Gallery (<code>8.2.3.1–8.2.3.27</code>)</h1>
  <p class="muted">Live BNF inventory for the pinned release; visual presence is not a normative conformance verdict.</p>
  <p class="muted">Release <code>{html.escape(rules.get('release_revision') or 'unknown')}</code> · toolkit <code>{html.escape(rules.get('toolkit_revision') or 'unknown')}</code> · BNF SHA-256 <code>{html.escape(rules.get('source_sha256') or 'unknown')}</code></p>
  <p class="muted">{rendered_omg_glyphs} OMG reference glyphs rendered, {rendered_snaps} Syssur snapshots rendered (base64 isolated SVGs, zero clipPath collisions).</p>
  {''.join(sections)}
</body>
</html>
"""
    out_path.write_text(doc, encoding="utf-8")
    print(
        f"Wrote visual gallery ({len(sections)} clauses, {rendered_omg_glyphs} OMG glyphs, {rendered_snaps} Syssur snapshots) -> {out_path}"
    )
    if rendered_omg_glyphs == 0:
        print("ERROR: 0 OMG reference glyphs rendered!", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
