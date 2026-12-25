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
| Part 2b transformation | 903 clause-qualified units, 897 structurally executable units, helper/library inventory, typed runtime properties, source preservation, certificate gate | partial; not fully conformant |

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
- `generate_part2a_requirements.py` generates the versioned Phase 0
  `part2a_requirements.json` contract. It extracts all pinned BNF alternatives
  and graphical features, Part 2a PDF metaclass/property/constraint identities,
  observable semantic clauses, standard views, and the official text/XMI/KPAR
  library representations. `--check` regenerates this input set and fails if
  any pinned hash, census, identity, registry name, or checked-in artifact has
  drifted. Phase statuses are changed only by their explicitly registered
  executable evidence. Phase 6 records all 94 text/XMI pairs, the 10 official
  KPAR packages, source/diagnostic/UUID/root evidence, and exact revision-scoped
  external XMI blockers in `library_phase6_blockers.json`.
- `generate_textual_cases.py` deterministically expands every textual BNF
  alternative that is reachable from `RootNamespace`. The executable Phase 2
  harness verifies exact parser AST/formatter round trips, canonical model
  stability and CRUD where applicable. Lexical-only alternatives have separate
  recognition/negative tests. Exact parser/formatter blockers are retained in
  `textual_production_blockers.json`; these are not counted as passing.
- `generate_graphical_oracles.py` independently inventories all 525 KGBNF
  productions, 902 alternatives, 130 `*-compartment` productions, and 272
  checked-in reference SVG glyphs. It records reference-SVG tag, geometry,
  style, text, and hash structure plus the five graphical standard views. The
  oracle reads only pinned OMG inputs; it does not inspect renderer code.
- `finalize_audit_reports.py` reclassifies every diagnostic by exact
  revision-scoped fingerprint, recomputes summaries, and renders reports that
  explicitly avoid an OMG conformance claim. It includes the production
  coverage summary when the manifest is present.
- `generate_part2a_claim_certificate.py` combines the independently generated
  requirements, strict graphical audit, semantic XMI differential,
  interchange/library blocker evidence, and exact revision identities into a
  machine-readable certificate plus a public Markdown summary. It derives the
  result from reviewed requirement statuses and never promotes a blocker to a
  pass. `--require-full` is the release gate.
- `generate_part2b_requirements.py` extracts all 78 initializers, 43 factories,
  18 common mappings, 579 Clause 7.7 headings, and 185 Clause 7.8 headings from
  the pinned PDF. It retains clause-qualified duplicate names, OCL/property
  bodies, mapping ancestry, qualifier/filter data, helper operations, the exact
  `SysMLv1Library` member inventory, and every specification or unresolved
  dependency marker. The inventory marks all 897 units executable by the
  contract evaluator as `partial`; only full independent target facts may
  promote them, while the six unspecified PDF units remain blocked.
- `generate_part2b_claim_certificate.py` records the separate Part 2b target
  result. It hard-blocks unsupported/partial requirements, unresolved PDF
  dependencies, the failing Part 2a prerequisite, library validation drift,
  missing/non-zero suite evidence, and a dirty release worktree. `--require-full`
  is the Part 2b release gate.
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
python3 tools/omg-conformance/generate_textual_cases.py --check
python3 tools/omg-conformance/generate_graphical_oracles.py
python3 tools/omg-conformance/generate_part2a_requirements.py --check
python3 tools/omg-conformance/generate_part2b_requirements.py --check
python3 tools/omg-conformance/check_spec_coverage.py
python3 tools/omg-conformance/check_kebnf_coverage.py
python3 tools/omg-conformance/generate_visual_gallery.py
RUSTFLAGS="-D warnings" cargo test -p syssur-export --test omg_diagram_snapshots
RUSTFLAGS="-D warnings" cargo test -p syssur-lang --test omg_production_fixtures
cargo test -p syssur-lang --test textual_production_conformance
cargo test -p syssur-lang --test library_phase6 -- --test-threads=1
cargo test -p syssur-lang --test kpar_conformance
cargo test -p syssur-export --test graphical_notation_conformance
cargo test -p syssur-migrate --lib runtime::tests
cargo test -p syssur-migrate --lib foundations::tests
cargo test -p syssur-migrate --lib evaluator::tests
cargo test -p syssur-migrate --test source_model
python3 tools/omg-conformance/generate_part2a_claim_certificate.py
python3 tools/omg-conformance/generate_part2b_claim_certificate.py
```

The Phase 2 pinned revision currently verifies 1,247 of 1,352 textual BNF
alternatives; 104 remain unsupported and one is blocked upstream. The exact
parser/formatter blocker inventory has 93 generated cases. The 20
official-corpus ambiguous-reference sites remain exact revision/file/offset
scoped blockers in `upstream_known_gaps.json`; form-feed whitespace is
separately blocked by the upstream lexer.

Phase 3 currently verifies 130 exact compartment requirements and the five
graphical standard views. The 902 graphical BNF alternatives, 271 distinct
glyph-style requirements, stereotypes, cardinalities, and labels remain
explicitly unsupported unless exact renderer evidence is registered. The
independent inventory is complete, but inventory coverage is not a renderer
conformance claim.

The strict 118-workspace graphical audit currently passes 14 workspaces and has
104 local-gap workspaces: 2,217 missing elements, 10 shape mismatches, and 23
missing edges. The full 94-file semantic differential also retains missing,
unexpected, and mismatched element/relationship facts. These are exact release
blockers, not exceptions that may be counted as passing.

Phase 6 proves exact bundled source identity, zero official-library diagnostics,
all Clause 9 domain coverage, normative roots, KPAR aggregate semantics, and
cache invalidation inputs. It deliberately keeps the 94 base and 94 implied XMI
requirements partial because the pinned release/toolkit differs on UUID and
canonical semantic facts. It also records the prepared-library ambient
`directedFeature` blocker exactly; every file's XMI blocker, missing-ID count,
and deterministic ID digest are checked.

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

The full-corpus workflow records local gaps but is diagnostic/non-gating. PR
suites run independently for abstract syntax/CRUD, textual, graphical,
semantic, interchange, and libraries. The full workflow generates the report
and claim certificate, while the tagged-release workflow applies
`--require-full` and cannot publish while the certificate fails. Exact upstream
classifications are active only when both the release and toolkit revisions in
the registry match the derived identity.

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
