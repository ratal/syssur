use super::*;

pub(crate) fn build_tools_list(mode: McpMode) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "search_api",
            "description": "Search the Rhai Code Mode `syssur.*` API methods, syntax tips, and SyssurCommand schemas before calling execute.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Optional substring filter (e.g. 'part', 'trace', 'command', 'diff'). Omit to list all APIs."
                    }
                }
            }
        }),
        json!({
            "name": "execute",
            "description": "Execute a sandboxed Rhai script with a prebound `syssur` API object for batch queries, verification, impact analysis, and transactional SysML v2 model mutations.",
            "inputSchema": {
                "type": "object",
                "required": ["code"],
                "properties": {
                    "code": {
                        "type": "string",
                        "description": "Rhai script using `syssur.*` methods. Final expression value is returned as JSON."
                    },
                    "dry_run": {
                        "type": "boolean",
                        "description": "If true, stages edits and returns diffs + diagnostics without committing.",
                        "default": false
                    },
                    "allow_errors": {
                        "type": "boolean",
                        "description": "If true, allows committing even if new SysML diagnostics were introduced.",
                        "default": false
                    }
                }
            }
        }),
    ];

    if mode == McpMode::Hybrid {
        tools.extend([
            json!({
                "name": "alm_diff",
                "description": "Compute a 3-way dry-run diff between workspace SysML v2 requirements/constraints and configured ALM trackers (.syssur/alm.json).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "connection": { "type": "string", "description": "Optional connection profile name from .syssur/alm.json." },
                        "tracker": { "type": "string", "description": "Optional tracker ID or name filter." },
                        "direction": { "type": "string", "enum": ["pull", "push", "bidirectional"], "default": "bidirectional" }
                    }
                }
            }),
            json!({
                "name": "alm_sync",
                "description": "Synchronize SysML v2 requirements/constraints with configured ALM trackers (Codebeamer/OSLC/ReqIF) using 3-way conflict resolution and RBAC policy checks.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "connection": { "type": "string" },
                        "tracker": { "type": "string" },
                        "direction": { "type": "string", "enum": ["pull", "push", "bidirectional"], "default": "bidirectional" },
                        "conflict_strategy": { "type": "string", "enum": ["skip", "keep-local", "take-remote"], "default": "skip" },
                        "dry_run": { "type": "boolean", "default": true }
                    }
                }
            }),
            json!({
                "name": "reqif_import",
                "description": "Import requirements and constraints from a .reqif/.reqifz file path or inline ReqIF XML string into a SysML v2 target package.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Path to .reqif or .reqifz file." },
                        "content_xml": { "type": "string", "description": "Inline ReqIF XML string (alternative to path)." },
                        "target_file": { "type": "string", "default": "requirements.sysml" },
                        "target_package": { "type": "string", "default": "Requirements" },
                        "item_kind": { "type": "string", "enum": ["requirement", "constraint"], "default": "requirement" },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "reqif_export",
                "description": "Export workspace requirements and constraints (respecting RBAC visibility) as OMG ReqIF 1.2 XML or .reqifz archive.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "out_path": { "type": "string", "description": "Optional output file path (.reqif or .reqifz). Omit to return inline XML/base64." },
                        "format": { "type": "string", "enum": ["reqif", "reqifz"], "default": "reqif" },
                        "title": { "type": "string", "default": "Syssur SysML v2 Export" },
                        "package_filter": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "migrate_sysml_v1",
                "description": "Import and migrate a SysML v1 model (.xmi, Papyrus .uml, Cameo .mdzip, Enterprise Architect XMI) into SysML v2 files with validation and Migration Report.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Path to .xmi, .uml, .mdzip, .zip, or .xml file." },
                        "notation_path": { "type": "string", "description": "Optional path to a Papyrus .notation file (auto-detected alongside .uml when omitted)." },
                        "notation_xml": { "type": "string", "description": "Optional inline Papyrus .notation XML string." },
                        "content_xml": { "type": "string", "description": "Inline SysML v1 XMI/XML string (alternative to path)." },
                        "content_base64": { "type": "string", "description": "Base64-encoded .mdzip, .zip, or XMI bytes (alternative to path)." },
                        "filename": { "type": "string", "default": "model.xmi" },
                        "mode": { "type": "string", "enum": ["extend", "new"], "default": "extend" },
                        "collision": { "type": "string", "enum": ["rename", "merge", "skip"], "default": "rename" },
                        "dialect": { "type": "string", "enum": ["auto", "omg-xmi", "papyrus", "cameo", "ea"], "default": "auto" },
                        "single_file": { "type": "boolean", "default": false },
                        "trace_ids": { "type": "boolean", "default": false },
                        "include_diagrams": { "type": "boolean", "default": true },
                        "include_layouts": { "type": "boolean", "default": true },
                        "dry_run": { "type": "boolean", "default": true }
                    }
                }
            }),
            json!({
                "name": "list_packages",
                "description": "List readable SysML v2 packages and their visibility.",
                "inputSchema": { "type": "object", "properties": {} }
            }),
            json!({
                "name": "get_sysml_source",
                "description": "Read .sysml source for a workspace file (black-box projection if restricted by policy).",
                "inputSchema": {
                    "type": "object",
                    "required": ["file"],
                    "properties": {
                        "file": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "query_traceability",
                "description": "Query requirement satisfaction and verification traceability links and coverage.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "get_diagnostics",
                "description": "Run SysML v2 syntax and semantic diagnostics across visible files.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "deny_warnings": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "impact_analysis",
                "description": "Compute transitive upstream/downstream impact graph from a target element.",
                "inputSchema": {
                    "type": "object",
                    "required": ["target"],
                    "properties": {
                        "target": { "type": "string" },
                        "max_depth": { "type": "integer", "default": 4 }
                    }
                }
            }),
            json!({
                "name": "verify_asil_decompositions",
                "description": "Verify ISO 26262-9 ASIL decompositions via SMT algebraic solver and architectural Freedom From Interference (FFI/CCF) analysis.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "use_z3": { "type": "boolean", "default": true }
                    }
                }
            }),
            json!({
                "name": "generate_fmea",
                "description": "Derive an ISO 26262 / AIAG-VDA FMEA/FMECA grid from SysML v2 instances, actions, connections, and @FailureMode metadata.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "csv", "markdown"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "generate_fta",
                "description": "Derive Fault Trees (FTA) with AND/OR gates, Minimal Cut Sets (SPF/DPF), and ISO 26262-5 PMHF metrics.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "mermaid", "svg", "openpsa"], "default": "json" },
                        "mission_hours": { "type": "number", "default": 10000.0 },
                        "top_event": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "generate_tara",
                "description": "Derive ISO/SAE 21434 TARA risk matrix (assets, STRIDE, UNECE R155, Impact S/F/O/P, Attack Potential, Risk 1..5, CAL).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "csv", "markdown"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "generate_attack_paths",
                "description": "Derive MITRE CWE attack trees and discover multi-hop architectural attack paths across connections.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "mermaid", "svg"], "default": "json" },
                        "target": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "check_iso21434",
                "description": "Evaluate ISO/SAE 21434 compliance rules and UNECE R155 Annex 5 threat coverage.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "markdown"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "list_variations",
                "description": "List SysML v2 variation points grouped by discipline, named configurations, and inter-variation constraints.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "csv", "markdown"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "solve_configuration",
                "description": "Evaluate partial/full variant selections, report blocked options, auto-complete via CSP/SAT, and optionally verify via Z3.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "selections": { "type": "object", "additionalProperties": { "type": "string" } },
                        "autocomplete": { "type": "boolean", "default": false },
                        "verify_z3": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "materialize_variant",
                "description": "Generate concrete SysML v2 specialization code for a product configuration, optionally splicing into a workspace file.",
                "inputSchema": {
                    "type": "object",
                    "required": ["name", "selections"],
                    "properties": {
                        "name": { "type": "string" },
                        "base_def": { "type": "string", "default": "" },
                        "selections": { "type": "object", "additionalProperties": { "type": "string" } },
                        "file": { "type": "string" },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "list_suspect_links",
                "description": "Analyze Satisfy, Verify, Refine, and Derive links for direct or transitive upstream drift against @SuspectBaseline.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "csv", "markdown"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "baseline_suspect_links",
                "description": "Write or refresh @SuspectBaseline annotations on all upstream traceability elements.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "actor": { "type": "string", "default": "syssur-mcp" },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "acknowledge_suspect_link",
                "description": "Write @LinkReview acknowledgements on downstream elements for specified link IDs (or all suspect links).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "link_ids": { "type": "array", "items": { "type": "string" } },
                        "all": { "type": "boolean", "default": false },
                        "reviewer": { "type": "string", "default": "syssur-mcp" },
                        "rationale": { "type": "string", "default": "Reviewed and verified downstream consistency" },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "check_requirements",
                "description": "Audit requirement ID uniqueness, INCOSE/EARS textual quality scores, domain glossary matches, and formalization suggestions.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "csv", "markdown"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "assign_requirement_ids",
                "description": "Assign unique requirement short IDs to requirements missing IDs (preserving existing IDs) and optionally resolve duplicates.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "fix_duplicates": { "type": "boolean", "default": false },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "formalize_requirement",
                "description": "Synthesize (and optionally insert) a SysML v2 `require constraint { ... }` for a requirement using the glossary and quantitative analysis.",
                "inputSchema": {
                    "type": "object",
                    "required": ["requirement"],
                    "properties": {
                        "requirement": { "type": "string" },
                        "apply": { "type": "boolean", "default": false },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "export_arxml",
                "description": "Export explicitly annotated AUTOSAR ECUs, SWCs, ports, interfaces, runnables, and connectors (`@Ecu`, `@SwComponent`, `@SenderReceiver`, `@ClientServer`, `@ServiceInterface`, `@Runnable`) to strict XSD-validated AUTOSAR Classic or Adaptive ARXML.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "platform": { "type": "string", "enum": ["classic", "adaptive"], "default": "classic" },
                        "version": { "type": "string", "enum": ["R22-11", "R23-11", "R24-11"], "default": "R23-11" },
                        "split_by_ecu": { "type": "boolean", "default": false },
                        "name": { "type": "string", "default": "syssur_autosar" }
                    }
                }
            }),
            json!({
                "name": "generate_document",
                "description": "Generate a configurable Word (.docx with native vector SVG), vector PDF (.pdf with CJK/Korean/Japanese support), standalone HTML, or Markdown engineering report (SDD, SRS, ICD, V&V, ISO 26262 Safety Case, ISO 21434 Cyber TARA, Full Model Book) with optional corporate .docx template.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["docx", "pdf", "html", "md"], "default": "docx" },
                        "preset": { "type": "string", "enum": ["sdd", "srs", "icd", "vv", "safety", "cyber", "full"], "default": "sdd" },
                        "spec_json": { "type": "string", "description": "Optional full .syssur-doc.json specification string." },
                        "template_path": { "type": "string", "description": "Optional corporate .docx template path." },
                        "logo_path": { "type": "string", "description": "Optional PNG logo path." },
                        "out_path": { "type": "string", "description": "Optional output file path; omit to return inline content/base64." },
                        "title": { "type": "string" },
                        "doc_id": { "type": "string" },
                        "version": { "type": "string" },
                        "author": { "type": "string" },
                        "locale": { "type": "string", "default": "en-US" },
                        "packages": { "type": "array", "items": { "type": "string" } }
                    }
                }
            }),
            json!({
                "name": "sim_execute_behavior",
                "description": "Execute a native SysML v2 / KerML Action, State, or Sequence behavior step-by-step and return Occurrences, Snapshots, or SysML v2 snapshot trace.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string" },
                        "steps": { "type": "integer", "default": 10 },
                        "dt": { "type": "number", "default": 0.5 },
                        "triggers": { "type": "array", "items": { "type": "string" } },
                        "format": { "type": "string", "enum": ["json", "csv", "sysml"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "sim_run_fmu",
                "description": "Run an FMI 2.0/3.0 Co-Simulation or Model Exchange FMU (base64 `.fmu` archive) or a sandboxed Rhai SIL co-simulation script.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "fmu_base64": { "type": "string" },
                        "script": { "type": "string" },
                        "mode": { "type": "string", "enum": ["cs", "me"], "default": "me" },
                        "ode": { "type": "string", "enum": ["euler", "rk4", "rk45"], "default": "rk4" },
                        "duration": { "type": "number", "default": 5.0 },
                        "dt": { "type": "number", "default": 0.25 }
                    }
                }
            }),
            json!({
                "name": "sim_run_trade_study",
                "description": "Evaluate SysML v2 TradeStudy alternatives with weighted scoring, 2D Pareto frontier, and Tornado sensitivity.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "study": { "type": "string" },
                        "format": { "type": "string", "enum": ["json", "markdown", "csv"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "sim_run_monte_carlo",
                "description": "Run deterministic Monte-Carlo uncertainty propagation (Random or Latin Hypercube Sampling) with P5/P50/P95 quantiles and requirement satisfaction probabilities.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "samples": { "type": "integer", "default": 500 },
                        "seed": { "type": "integer", "default": 42 },
                        "lhs": { "type": "boolean", "default": true },
                        "format": { "type": "string", "enum": ["json", "markdown", "csv"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "sim_eval_solver",
                "description": "Probe or invoke an external multiphysics solver adapter (OpenModelica, MATLAB/Simulink, Mathematica, HTTP/JSON).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "probe_only": { "type": "boolean", "default": false },
                        "backend": { "type": "string", "enum": ["openmodelica", "matlab", "mathematica", "http"] },
                        "script": { "type": "string" },
                        "endpoint_url": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "apply_command",
                "description": "Apply a single typed SyssurCommand atomically to the workspace.",
                "inputSchema": {
                    "type": "object",
                    "required": ["command"],
                    "properties": {
                        "command": { "type": "object" },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "propose_sysml_edit",
                "description": "Replace file content transactionally and return unified diff + diagnostics (optional dry_run).",
                "inputSchema": {
                    "type": "object",
                    "required": ["file", "content"],
                    "properties": {
                        "file": { "type": "string" },
                        "content": { "type": "string" },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
        ]);
    }

    tools
}
