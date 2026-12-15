# `syssur-docgen`

Pure-Rust (Native & WebAssembly, zero external tools) configurable engineering document generator — equivalent to Cameo Report Wizard / Ansys DocGen — producing **Word (`.docx`)**, **vector PDF 1.4 (`.pdf`)**, **standalone HTML5 (`.html`)**, and **Markdown (`.md`)**.

## Key Capabilities & Modules
- **Declarative Specs & V-Cycle Presets (`src/spec.rs`)**:
  - **7 built-in V-Cycle presets**: `sdd` (System Design Description), `srs` (Requirements Spec), `icd` (Interface Control Document), `vv` (Verification & Validation Report), `safety` (ISO 26262 Safety Case), `cyber` (ISO/SAE 21434 Cyber TARA), and `full` (Full Model Book).
  - **14 composable sections**: `CoverPage`, `TableOfContents`, `CustomMarkdown`, `ExecutiveSummary`, `Diagrams`, `ArchitectureCatalog`, `InterfaceControl`, `BehaviorCatalog`, `RequirementsTable`, `TraceabilityMatrix`, `VerificationReport`, `SafetyCaseIso26262`, `CyberTaraIso21434`, `VariabilityMbple`.
  - Git-versionable `.syssur-doc.json` specifications editable via the GUI Wizard or executed in CI/CD.
- **Unified Document IR & Model Builder (`src/ir.rs`, `src/builder.rs`, `src/lib.rs`)**: Pulls live SysML v2 diagrams (`syssur-export`), requirements/quality/suspect links, ISO 26262 HARA/ASIL/FMEA/FTA (with FTA SVG trees), ISO 21434 TARA/CWE/UNECE R155 (with CWE attack-tree SVGs), and MBPLE variability into a structured `DocumentIR`, plus fast `preview_outline(...)` for interactive UI previews.
- **Native Vector Word `.docx` Writer & Corporate Template Merger (`src/docx_writer.rs`)**:
  - Embeds diagrams natively as vector SVG via Microsoft OOXML `<asvg:svgBlip>` (`word/media/syssur_fig_*.svg`) paired with a lightweight 1× PNG compatibility fallback (`word/media/syssur_fig_*.png`).
  - Dynamic `TOC \o "1-3"`, `PAGE`/`NUMPAGES` footers, repeating `<w:tblHeader/>`, `<w:cantSplit/>`, and East-Asian font hints (`w:rFonts w:eastAsia`, `w:lang w:eastAsia`).
  - **Corporate `.docx` template inheritance**: preserves corporate `styles.xml`, `theme1.xml`, headers, footers, and cover pages; coalesces Word-fragmented `<w:r>` runs; replaces `{{title}}`, `{{doc_id}}`, `{{version}}`, `{{author}}`, `{{date}}`, `{{project}}`, `{{classification}}`, `{{summary}}`, and injects blocks at `{{toc}}`, `{{body}}`, and `{{section:<id>}}`.
- **100% Vector PDF 1.4 Writer (`src/pdf_vector.rs`, `src/pdf_writer.rs`)**:
  - Directly translates `usvg::Tree` diagrams into native PDF `/Subtype /Form` vector XObjects (paths, fills, strokes, vector glyphs) with **zero diagram rasterization**.
  - Two-pass layout with clickable TOC `/Subtype /Link` annotations, UTF-16BE `/Outlines` bookmarks, repeating multi-page table headers, PNG logo embedding, `Page X / Y` pagination, and `FlateDecode` compression.
- **9-Locale & Full CJK Support (`src/i18n.rs`)**: Built-in translations for `en-US`, `fr`, `de`, `es`, `it`, `pt-BR`, `ja`, `ko`, and `zh-CN`, using PDF Type0 CIDFonts (`UniKS-UTF16-H` Korean, `UniJIS-UTF16-H` Japanese, `UniGB-UTF16-H` Chinese) with zero WASM binary bloat and optional `cjk_font_bytes` for CJK diagram text.
- **HTML5 & Markdown Writers (`src/html_writer.rs`, `src/md_writer.rs`)**: Inline `<svg>` standalone printable HTML5 and Git-friendly Markdown.

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`).
- Run golden tests (presets, `.docx` OOXML + `asvg:svgBlip`, corporate template coalescing, vector PDF + Korean/Japanese CJK):
  ```bash
  cargo test -p syssur-docgen
  ```
