# OMG SysML v2.0 Normative Conformance Harness

Automated conformance suite anchored directly on the official OMG
`Systems-Modeling/SysML-v2-Release` repository (cloned locally at
`SysML-v2-Release/`, ignored by git) and `docs/ptc-25-02-15.xmi`.

## Scripts

- `parse_kgbnf.py` — compiles `bnf/SysML-graphical-bnf.kgbnf` into `target/omg-conformance/kgbnf_rules.json` (27 clauses `8.2.3.1–8.2.3.27`, 639 productions, 130 compartments, 272 unique SVG glyphs).
- `check_spec_coverage.py` — verifies **89/89** concrete `8.3` XMI metaclasses in `metaclass_spec.rs`, plus `8.2.3` clause and SVG glyph validity against `kgbnf_rules.json`.
- `check_kebnf_coverage.py` — summarizes `8.2.2` textual BNF (`SysML-textual-bnf.kebnf` + `KerML-textual-bnf.kebnf`) parse coverage across all 252 `.sysml` files (`validation/`, `training/`, `examples/`).
- `generate_visual_gallery.py` — emits `target/omg-conformance/gallery.html` comparing official OMG `bnf/images/*.svg` glyphs side by side with Syssur's 27 normative snapshot SVGs.
- `upstream_known_gaps.json` — explicit traced registry of confirmed upstream `Open-MBEE/sysml-toolkit` parse/semantic gaps.

## Commands

```bash
python3 tools/omg-conformance/parse_kgbnf.py
python3 tools/omg-conformance/check_spec_coverage.py
cargo test -p syssur-lang --test omg_stdlib_xmi_conformance -- --ignored --nocapture
SYSSUR_OMG_SUITE=validation cargo test -p syssur-export --test omg_conformance_audit -- --ignored --nocapture
SYSSUR_OMG_SUITE=all cargo test -p syssur-export --test omg_conformance_audit -- --ignored --nocapture
python3 tools/omg-conformance/check_kebnf_coverage.py
python3 tools/omg-conformance/generate_visual_gallery.py
RUSTFLAGS="-D warnings" cargo test -p syssur-export --test omg_diagram_snapshots
```
