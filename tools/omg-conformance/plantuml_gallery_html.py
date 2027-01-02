#!/usr/bin/env python3
"""Focused HTML renderer for the PlantUML comparison gallery."""

from __future__ import annotations

import html
import json
from pathlib import Path
from typing import Any

CATIA_ELEMENT_LIMIT = 500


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


def _render_gallery_card(e: dict[str, Any]) -> str:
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
    return (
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


GALLERY_CSS = r"""
  :root {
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
  }
  * { box-sizing: border-box; }
  body {
    margin: 0;
    font-family: system-ui, -apple-system, Segoe UI, Roboto, sans-serif;
    background: var(--bg);
    color: var(--text);
    line-height: 1.4;
  }
  .topbar {
    position: sticky;
    top: 0;
    z-index: 20;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
    padding: 12px 20px;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.04);
  }
  .topbar-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 10px;
  }
  .topbar h1 { margin: 0; font-size: 1.15rem; font-weight: 700; }
  .stats { display: flex; flex-wrap: wrap; gap: 10px; }
  .stat {
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 4px 10px;
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .stat-val { font-weight: 700; font-size: 0.98rem; }
  .stat-lbl { font-size: 0.78rem; color: var(--muted); }
  .controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
  }
  .seg { display: inline-flex; border: 1px solid var(--border); border-radius: 8px; overflow: hidden; }
  .seg button {
    border: 0;
    background: var(--surface);
    color: var(--text);
    padding: 6px 11px;
    font-size: 0.84rem;
    cursor: pointer;
  }
  .seg button + button { border-left: 1px solid var(--border); }
  .seg button.active { background: var(--accent); color: #fff; font-weight: 600; }
  input[type="search"], select {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 6px 10px;
    font-size: 0.85rem;
    background: var(--surface);
    color: var(--text);
  }
  input[type="search"] { min-width: 240px; flex: 1; max-width: 380px; }
  .chk { font-size: 0.84rem; display: inline-flex; align-items: center; gap: 5px; cursor: pointer; }
  .shown-cnt { margin-left: auto; font-size: 0.82rem; color: var(--muted); }
  main { padding: 16px 20px 60px; display: flex; flex-direction: column; gap: 16px; }
  .card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 10px;
    overflow: hidden;
  }
  .card-hdr {
    padding: 10px 14px;
    border-bottom: 1px solid var(--border);
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    background: #fafbfd;
  }
  .card-title-row { display: flex; flex-wrap: wrap; align-items: center; gap: 7px; }
  .card-title-row h2 { margin: 0; font-size: 0.98rem; font-weight: 650; }
  .badge {
    font-size: 0.74rem;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    border: 1px solid transparent;
  }
  .cat-badge { background: #edf2f7; color: #3d4f63; }
  .cov-badge { background: #eff6ff; color: #1d4ed8; border-color: #bfdbfe; }
  .status-match, .cap-ok { background: var(--ok-bg); color: var(--ok-fg); }
  .status-delta, .cap-warn { background: var(--warn-bg); color: var(--warn-fg); }
  .status-error { background: var(--err-bg); color: var(--err-fg); }
  .card-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .files-lbl { font-size: 0.76rem; color: var(--muted); max-width: 260px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .act-btn {
    font-size: 0.78rem;
    padding: 4px 9px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text);
    cursor: pointer;
  }
  .act-btn:hover { background: #f0f4f8; }
  .compare-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 1px; background: var(--border); }
  .compare-grid.three-cols { grid-template-columns: 1fr 1fr 1fr; }
  @media (max-width: 1000px) {
    .compare-grid, .compare-grid.three-cols { grid-template-columns: 1fr; }
  }
  .panel { background: var(--surface); display: flex; flex-direction: column; min-width: 0; }
  .panel-hdr {
    padding: 7px 10px;
    border-bottom: 1px solid #eef1f6;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
    background: #fcfdff;
  }
  .panel-title { font-size: 0.8rem; font-weight: 700; color: #334155; }
  .panel-meta { font-size: 0.75rem; color: var(--muted); }
  .tabs { display: flex; gap: 4px; flex-wrap: wrap; max-width: 100%; max-height: 84px; overflow-y: auto; padding-bottom: 2px; }
  .tab-btn {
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
  }
  .tab-btn.vk-workspace { background: #eef2ff; border-color: #c7d2fe; color: #3730a3; }
  .tab-btn.vk-action { background: #ecfdf5; border-color: #a7f3d0; color: #065f46; }
  .tab-btn.vk-state { background: #f5f3ff; border-color: #ddd6fe; color: #5b21b6; }
  .tab-btn.vk-sequence { background: #fff7ed; border-color: #fed7aa; color: #9a3412; }
  .tab-btn.vk-interconnection { background: #f0f9ff; border-color: #bae6fd; color: #075985; }
  .tab-btn.active { background: var(--accent); color: #fff; border-color: var(--accent); }
  .tab-sub { opacity: 0.85; font-weight: 600; }
  .tab-cnt { opacity: 0.72; font-family: var(--mono); font-size: 0.68rem; }
  .img-stage {
    position: relative;
    height: 360px;
    background: #ffffff;
    background-image: radial-gradient(#e5e9f0 1px, transparent 1px);
    background-size: 16px 16px;
    overflow: hidden;
  }
  .scene-pane {
    display: none;
    width: 100%;
    height: 100%;
    align-items: center;
    justify-content: center;
    padding: 10px;
    position: relative;
  }
  .scene-pane.active { display: flex; }
  .scene-pane img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    background: #ffffff;
  }
  .empty-pane { color: var(--muted); font-size: 0.85rem; }
  .zoom-btn {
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
  }
  .zoom-btn:hover { opacity: 1; border-color: var(--accent); color: var(--accent); }
  .catia-note { margin: 0; padding: 6px 10px; font-size: 0.78rem; color: var(--muted); border-top: 1px solid #eef1f6; }
  .diff-drawer { border-top: 1px solid var(--border); background: #fafbfd; }
  .diff-drawer summary { padding: 7px 14px; font-size: 0.8rem; cursor: pointer; color: #334155; }
  .diff-body { padding: 8px 14px 12px; display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .diff-body .edges-meta { grid-column: 1 / -1; }
  .diff-col h4 { margin: 0 0 6px; font-size: 0.78rem; color: var(--muted); }
  .chip-wrap { display: flex; flex-wrap: wrap; gap: 5px; }
  .chip { font-family: var(--mono); font-size: 0.73rem; padding: 2px 6px; border-radius: 5px; }
  .chip-miss { background: var(--warn-bg); color: var(--warn-fg); border: 1px solid #f6d5a3; }
  .chip-extra { background: #eef2ff; color: #3730a3; border: 1px solid #c7d2fe; }
  .mono { font-family: var(--mono); font-size: 0.74rem; color: #334155; word-break: break-word; }
  .muted { color: var(--muted); font-size: 0.78rem; }
  .err-box {
    grid-column: 1 / -1;
    background: var(--err-bg);
    color: var(--err-fg);
    border: 1px solid #f5c2c2;
    border-radius: 6px;
    padding: 6px 10px;
    font-size: 0.76rem;
  }
  .err-box ul { margin: 4px 0 0 18px; padding: 0; }
  .src-drawer { border-top: 1px solid var(--border); background: #0f172a; color: #e2e8f0; }
  .src-tabs { display: flex; gap: 4px; padding: 6px 12px; border-bottom: 1px solid #1e293b; }
  .src-tab {
    font-size: 0.75rem;
    padding: 3px 9px;
    border-radius: 5px;
    border: 1px solid #334155;
    background: #1e293b;
    color: #cbd5e1;
    cursor: pointer;
  }
  .src-tab.active { background: var(--accent); color: #fff; border-color: var(--accent); }
  .src-code {
    margin: 0;
    padding: 12px 14px;
    max-height: 360px;
    overflow: auto;
    font-family: var(--mono);
    font-size: 0.76rem;
    line-height: 1.45;
  }
  .lightbox {
    position: fixed;
    inset: 0;
    z-index: 100;
    background: rgba(15, 23, 42, 0.86);
    display: flex;
    flex-direction: column;
  }
  .lightbox[hidden] { display: none; }
  .lb-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 16px;
    background: #0f172a;
    color: #f8fafc;
    gap: 10px;
  }
  .lb-title { font-size: 0.9rem; font-weight: 600; }
  .lb-btns { display: flex; gap: 6px; }
  .lb-btns button {
    background: #1e293b;
    color: #f8fafc;
    border: 1px solid #475569;
    border-radius: 6px;
    padding: 4px 10px;
    font-size: 0.82rem;
    cursor: pointer;
  }
  .lb-stage {
    flex: 1;
    overflow: auto;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding: 20px;
  }
  .lb-stage img {
    background: #ffffff;
    border-radius: 4px;
    transform-origin: top center;
    max-width: none;
  }
"""

GALLERY_SCRIPT = r"""
(() => {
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

  function applyFilters() {
    const q = searchBox.value.trim().toLowerCase();
    const onlyDelta = fltDelta.checked;
    const onlyCatia = fltCatia ? fltCatia.checked : false;
    let shown = 0;
    for (const c of cards) {
      let ok = true;
      if (activeCat !== 'all' && c.dataset.category !== activeCat) ok = false;
      if (ok && activeVk !== 'all') {
        const vks = (c.dataset.viewKinds || '').split(',').filter(Boolean);
        if (!vks.includes(activeVk)) ok = false;
      }
      if (ok && onlyDelta && Number(c.dataset.gaps) === 0 && c.dataset.status !== 'error') ok = false;
      if (ok && onlyCatia && c.dataset.catia !== '1') ok = false;
      if (ok && q && !c.dataset.search.includes(q)) ok = false;
      c.hidden = !ok;
      if (ok) {
        shown++;
        if (activeVk !== 'all') {
          const panel = c.querySelector('.syssur-panel');
          const matchTab = panel && panel.querySelector(`.tab-btn[data-vk="${activeVk}"]`);
          if (matchTab) {
            const idx = matchTab.dataset.tab;
            panel.querySelectorAll('.tab-btn').forEach(b => b.classList.toggle('active', b === matchTab));
            panel.querySelectorAll('.scene-pane').forEach(p => p.classList.toggle('active', p.dataset.pane === idx));
          }
        }
      }
    }
    shownCnt.textContent = `${shown} / ${cards.length} affichés`;
  }

  function applySort() {
    const mode = sortSel.value;
    const sorted = [...cards].sort((a, b) => {
      if (mode === 'name') return a.dataset.id.localeCompare(b.dataset.id);
      if (mode === 'elements') return Number(b.dataset.elements) - Number(a.dataset.elements);
      const gd = Number(b.dataset.gaps) - Number(a.dataset.gaps);
      return gd !== 0 ? gd : a.dataset.id.localeCompare(b.dataset.id);
    });
    for (const c of sorted) cardsContainer.appendChild(c);
  }

  catSeg.addEventListener('click', (ev) => {
    const btn = ev.target.closest('button[data-cat]');
    if (!btn) return;
    activeCat = btn.dataset.cat;
    for (const b of catSeg.querySelectorAll('button')) b.classList.toggle('active', b === btn);
    applyFilters();
  });
  vkSeg.addEventListener('click', (ev) => {
    const btn = ev.target.closest('button[data-vk-filter]');
    if (!btn) return;
    activeVk = btn.dataset.vkFilter;
    for (const b of vkSeg.querySelectorAll('button')) b.classList.toggle('active', b === btn);
    applyFilters();
  });
  fltDelta.addEventListener('change', applyFilters);
  if (fltCatia) fltCatia.addEventListener('change', applyFilters);
  searchBox.addEventListener('input', applyFilters);
  sortSel.addEventListener('change', () => { applySort(); applyFilters(); });

  cardsContainer.addEventListener('click', async (ev) => {
    const tab = ev.target.closest('.tab-btn[data-tab]');
    if (tab) {
      const panel = tab.closest('.syssur-panel');
      const idx = tab.dataset.tab;
      panel.querySelectorAll('.tab-btn').forEach(b => b.classList.toggle('active', b === tab));
      panel.querySelectorAll('.scene-pane').forEach(p => p.classList.toggle('active', p.dataset.pane === idx));
      return;
    }
    const ctab = ev.target.closest('.tab-btn[data-ctab]');
    if (ctab) {
      const panel = ctab.closest('.catia-panel');
      const idx = ctab.dataset.ctab;
      panel.querySelectorAll('.tab-btn').forEach(b => b.classList.toggle('active', b === ctab));
      panel.querySelectorAll('.scene-pane').forEach(p => p.classList.toggle('active', p.dataset.cpane === idx));
      return;
    }
    const copyBtn = ev.target.closest('.copy-sysml-btn');
    if (copyBtn) {
      const slug = copyBtn.dataset.slug;
      const txt = (sources[slug] && sources[slug].sysml) || '';
      try {
        await navigator.clipboard.writeText(txt);
        const old = copyBtn.textContent;
        copyBtn.textContent = 'Copié !';
        setTimeout(() => copyBtn.textContent = old, 1400);
      } catch (_e) {
        window.prompt('Copier le code SysML v2 :', txt.slice(0, 4000));
      }
      return;
    }
    const srcBtn = ev.target.closest('.toggle-src-btn');
    if (srcBtn) {
      const card = srcBtn.closest('.card');
      const drawer = card.querySelector('.src-drawer');
      drawer.hidden = !drawer.hidden;
      if (!drawer.hidden) {
        const slug = srcBtn.dataset.slug;
        const active = drawer.querySelector('.src-tab.active');
        const kind = active ? active.dataset.kind : 'sysml';
        drawer.querySelector('.src-code').textContent = (sources[slug] && sources[slug][kind]) || '';
      }
      return;
    }
    const stab = ev.target.closest('.src-tab');
    if (stab) {
      const card = stab.closest('.card');
      const drawer = stab.closest('.src-drawer');
      const slug = card.dataset.slug;
      drawer.querySelectorAll('.src-tab').forEach(b => b.classList.toggle('active', b === stab));
      drawer.querySelector('.src-code').textContent = (sources[slug] && sources[slug][stab.dataset.kind]) || '';
      return;
    }
    const zbtn = ev.target.closest('.zoom-btn');
    if (zbtn) {
      openLightbox(zbtn.dataset.src, zbtn.dataset.title);
    }
  });

  const lb = document.getElementById('lightbox');
  const lbImg = document.getElementById('lb-img');
  const lbTitle = document.getElementById('lb-title');
  let lbScale = 1;

  function setLbScale(s) {
    lbScale = Math.max(0.15, Math.min(6, s));
    lbImg.style.width = '';
    lbImg.style.transform = `scale(${lbScale})`;
  }
  function fitLb() {
    lbImg.style.transform = 'none';
    lbImg.style.width = 'auto';
    lbImg.style.maxWidth = '95vw';
    lbImg.style.maxHeight = 'calc(100vh - 88px)';
    lbScale = 1;
  }
  function openLightbox(src, title) {
    lbTitle.textContent = title || '';
    lbImg.src = src;
    lb.hidden = false;
    fitLb();
  }
  function closeLightbox() {
    lb.hidden = true;
    lbImg.src = '';
  }
  document.getElementById('lb-zoom-in').addEventListener('click', () => {
    lbImg.style.maxWidth = 'none';
    lbImg.style.maxHeight = 'none';
    setLbScale(lbScale * 1.25);
  });
  document.getElementById('lb-zoom-out').addEventListener('click', () => {
    lbImg.style.maxWidth = 'none';
    lbImg.style.maxHeight = 'none';
    setLbScale(lbScale / 1.25);
  });
  document.getElementById('lb-zoom-100').addEventListener('click', () => {
    lbImg.style.maxWidth = 'none';
    lbImg.style.maxHeight = 'none';
    setLbScale(1);
  });
  document.getElementById('lb-zoom-fit').addEventListener('click', fitLb);
  document.getElementById('lb-close').addEventListener('click', closeLightbox);
  lb.addEventListener('click', (ev) => { if (ev.target === lb) closeLightbox(); });
  window.addEventListener('keydown', (ev) => { if (ev.key === 'Escape' && !lb.hidden) closeLightbox(); });

  applySort();
  applyFilters();
})();
"""


def render_html_gallery(
    summary: dict[str, Any],
    entries: list[dict[str, Any]],
    sources_by_slug: dict[str, dict[str, str]],
) -> str:
    has_any_catia = summary["catia_workspaces"] > 0

    ranked = sorted(
        entries,
        key=lambda e: (-len(e["diff"]["puml_only_nodes"]), e["diff"]["coverage_pct"], e["id"]),
    )

    cards_html = [_render_gallery_card(e) for e in ranked]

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
 {GALLERY_CSS}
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
 {GALLERY_SCRIPT}
</script>
</body>
</html>
"""
