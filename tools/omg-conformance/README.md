# OMG Language Corpus and Rendering Audit

This directory contains a **language-corpus, rendering, and inventory audit**.
It does not establish unqualified OMG conformance. The workflow checks the
official `Systems-Modeling/SysML-v2-Release` inputs available in the pinned
checkout and reports structural assertions with the exact release, toolkit,
BNF, PDF, and Syssur revisions used.

The default release ref in the workflow is the audited commit
`15e8a465123a86a928d0021febdcaddcd8294679`. Production counts, source-file
counts, and audit workspace counts are always derived from that checkout. The
workflow's explicit ref input is an override and causes a fresh, revision-scoped
report.

## Claim scope

| Dimension | Harness evidence | Normative claim |
| --- | --- | --- |
| Abstract syntax / metamodel | live release XMI inventory plus representative normalized semantic differential | partially evidenced |
| Textual syntax | corpus parse diagnostics | broad parser usability evidence |
| Graphical syntax | scene/SVG assertions, snapshots, visual gallery | partial implementation evidence |
| Semantics | representative standard-library XMI facts and resolved-library comparison | partial normalized evidence |
| Model interchange | normalized implied-XMI library differential (not arbitrary payload round-trip) | representative evidence |
| Domain libraries | representative domain package in the XMI semantic differential | representative evidence |
| REST/OSLC | outside scope | not evaluated |
| Part 2b transformation | outside scope | not evaluated |

## Reports and scripts

- `audit_identity.py` derives revision identity, BNF hashes and counts, source
  file/workspace counts, metamodel URIs, PDF identities, and a live official XMI
  library inventory.
- `parse_kgbnf.py` compiles the checked-out graphical BNF and includes the BNF
  file hash/release revision in its JSON output.
- `check_spec_coverage.py` compares Syssur mappings with the live
  `sysml.library.xmi.implied` metaclass inventory. It never substitutes an
  embedded snapshot for a missing normative metamodel XMI. An explicit XMI can
  be supplied with `--metamodel-xmi` (or `SYSSUR_OMG_XMI_PATH`).
- `check_kebnf_coverage.py` summarizes textual BNF inventory counts and exact
  parse diagnostic classifications.
- `generate_production_coverage.py` inventories every named production and
  top-level alternative in all three pinned BNF files. Its manifest links
  explicitly registered parser, extractor, renderer, test, and snapshot
  evidence to stable production/alternative IDs. Every unlinked entry is marked
  `unsupported`; partial coverage is not presented as full compliance.
- `finalize_audit_reports.py` reclassifies every diagnostic by exact
  revision-scoped fingerprint, recomputes summaries, and renders reports that
  explicitly avoid an OMG conformance claim. It includes the production
  coverage summary when the manifest is present.
- `generate_visual_gallery.py` emits a visual inventory; visual presence is not
  a normative conformance verdict.
- `upstream_known_gaps.json` contains exact diagnostic fingerprints. It also
  retains a legacy file list for the Rust audit, but finalization never treats
  that list as proof that an unrelated diagnostic is upstream.

## Commands

```bash
python3 tools/omg-conformance/parse_kgbnf.py
python3 tools/omg-conformance/audit_identity.py
python3 tools/omg-conformance/generate_production_coverage.py --check
python3 tools/omg-conformance/check_spec_coverage.py
python3 tools/omg-conformance/check_kebnf_coverage.py
python3 tools/omg-conformance/generate_visual_gallery.py
RUSTFLAGS="-D warnings" cargo test -p syssur-export --test omg_diagram_snapshots
RUSTFLAGS="-D warnings" cargo test -p syssur-lang --test omg_production_fixtures
```

For the raw Rust audit/report pipeline:

```bash
set +e
SYSSUR_OMG_SUITE=validation \
  cargo test -p syssur-export --test omg_conformance_audit -- --ignored --nocapture
raw_status=$?
set -e
python3 tools/omg-conformance/finalize_audit_reports.py \
  --raw-status "$raw_status" --strict
```

The full-corpus workflow records local gaps but is diagnostic/non-gating;
the PR validation workflow is strict. Exact upstream classifications are active
only when both the release and toolkit revisions in the registry match the
derived identity.

## XMI scope

The ignored `omg_stdlib_xmi_conformance` test emits a normalized fact differential
between the official `sysml.library.xmi.implied` representation and the toolkit
full JSON resolved from Syssur's embedded library bundle. The representative
corpus covers `ScalarValues` (kernel), `Parts` (systems), and `ISQ` (domain).
It compares named qualified identity, metaclass, owner, direct typing, exposed
important scalar properties, and explicit plus implied binary relationship
type/source/target. The generated Markdown and JSON list matched, missing,
unexpected, and mismatched facts, exact release/toolkit revisions, and features
that cannot be normalized. It is not a complete OMG Clause 8.4 oracle.

## PlantUML comparison

The optional `generate_plantuml_compare_gallery.py` consumes
`target/omg-compare/syssur_manifest.json`. The pinned release currently does not
contain the `sysml/src/examples/diagrams` assumptions used by the older
`omg_examples_compare` test, so this is not part of the workflow. Re-enable it
only with matching reference assets for an explicitly identified release.
