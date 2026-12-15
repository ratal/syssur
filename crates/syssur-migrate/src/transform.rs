use crate::report::{MigrationEntry, MigrationReport, MigrationVerdict, ReportDiagnostic};
use crate::v1_ir::{AggregationKind, V1ConnectorEnd, V1Element, V1Kind, V1Model, V1SlotValue};
use crate::{MigrateOptions, MigrationResult};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use syssur_lang::SysmlEngine;
use syssur_model::DiagnosticSeverity;

const RESERVED_KEYWORDS: &[&str] = &[
    "about",
    "abstract",
    "accept",
    "action",
    "actor",
    "after",
    "alias",
    "all",
    "allocate",
    "allocation",
    "analysis",
    "and",
    "as",
    "assert",
    "assign",
    "assoc",
    "assume",
    "at",
    "attribute",
    "bind",
    "binding",
    "by",
    "calc",
    "case",
    "comment",
    "concern",
    "connect",
    "connection",
    "constraint",
    "decide",
    "def",
    "default",
    "defined",
    "dependency",
    "derived",
    "do",
    "doc",
    "else",
    "end",
    "entry",
    "enum",
    "event",
    "exhibit",
    "exit",
    "expose",
    "false",
    "first",
    "flow",
    "for",
    "fork",
    "frame",
    "from",
    "hastype",
    "if",
    "implies",
    "import",
    "in",
    "include",
    "individual",
    "inout",
    "interface",
    "istype",
    "item",
    "join",
    "language",
    "library",
    "locale",
    "loop",
    "merge",
    "message",
    "meta",
    "metadata",
    "nonunique",
    "not",
    "null",
    "objective",
    "occurrence",
    "of",
    "or",
    "ordered",
    "out",
    "package",
    "parallel",
    "part",
    "perform",
    "port",
    "private",
    "protected",
    "public",
    "redefines",
    "ref",
    "references",
    "render",
    "rendering",
    "rep",
    "require",
    "requirement",
    "return",
    "satisfy",
    "send",
    "snapshot",
    "specializes",
    "stakeholder",
    "standard",
    "state",
    "subject",
    "subsets",
    "succession",
    "then",
    "timeslice",
    "to",
    "transition",
    "true",
    "type",
    "until",
    "use",
    "variant",
    "variation",
    "verification",
    "verify",
    "view",
    "viewpoint",
    "when",
    "while",
    "xor",
];

fn is_valid_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return false;
    }
    !RESERVED_KEYWORDS.contains(&s)
}

pub fn format_v2_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "'unnamed'".to_string();
    }
    if is_valid_ident(trimmed) {
        trimmed.to_string()
    } else {
        let escaped = trimmed.replace('\'', "_");
        format!("'{escaped}'")
    }
}

fn sanitize_filename_stem(raw: &str) -> String {
    let mut s = String::with_capacity(raw.len());
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            s.push(c.to_ascii_lowercase());
        } else if (c.is_whitespace() || c == '.') && !s.ends_with('_') {
            s.push('_');
        }
    }
    let trimmed = s.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "migrated_model".to_string()
    } else {
        trimmed
    }
}

fn offset_to_line_col(src: &str, byte_offset: usize) -> (usize, usize) {
    let clamped = byte_offset.min(src.len());
    let slice = &src[..clamped];
    let line = slice.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = match slice.rfind('\n') {
        Some(pos) => slice[pos + 1..].chars().count() + 1,
        None => slice.chars().count() + 1,
    };
    (line, col)
}

pub(crate) fn escape_block_comment(raw: &str) -> String {
    raw.replace("*/", "* /").trim().to_string()
}

fn format_multiplicity(lower: Option<&str>, upper: Option<&str>) -> String {
    match (lower, upper) {
        (None, None) => String::new(),
        (Some(l), None) => format!("[{l}]"),
        (None, Some(u)) => format!("[{u}]"),
        (Some(l), Some(u)) if l == u => format!("[{l}]"),
        (Some(l), Some(u)) => format!("[{l}..{u}]"),
    }
}

fn is_requirement_el(el: &V1Element) -> bool {
    el.stereotypes.iter().any(|s| {
        matches!(
            s.canonical_name.as_str(),
            "requirement"
                | "abstractrequirement"
                | "functionalrequirement"
                | "nonfunctionalrequirement"
                | "designconstraint"
                | "interfacerequirement"
                | "performancerequirement"
                | "physicalrequirement"
                | "usabilityrequirement"
                | "extendedrequirement"
        )
    })
}

fn is_block_el(el: &V1Element) -> bool {
    el.kind == V1Kind::Class && el.has_stereotype("block")
}

fn is_interface_block_el(el: &V1Element) -> bool {
    el.kind == V1Kind::Class && el.has_stereotype("interfaceblock")
}

fn is_constraint_block_el(el: &V1Element) -> bool {
    el.kind == V1Kind::Class && el.has_stereotype("constraintblock")
}

pub(crate) fn is_testcase_el(el: &V1Element) -> bool {
    el.has_stereotype("testcase")
}

fn is_value_type_el(el: &V1Element) -> bool {
    matches!(el.kind, V1Kind::DataType | V1Kind::PrimitiveType) || el.has_stereotype("valuetype")
}

#[derive(Default)]
pub(crate) struct NamingTable {
    /// xmi_id -> unquoted unique display name in owner scope
    pub(crate) local_raw: HashMap<String, String>,
    /// xmi_id -> formatted v2 qualified name (`Pkg::Sub::Element`)
    pub(crate) qname: HashMap<String, String>,
    /// xmi_id -> top-level emitted file name
    pub(crate) target_file: HashMap<String, String>,
    /// xmi_id -> top-level package raw name
    pub(crate) top_package: HashMap<String, String>,
}

fn build_naming_table(v1: &V1Model, options: &MigrateOptions) -> NamingTable {
    let mut table = NamingTable::default();
    let file_stem = options
        .root_package_override
        .clone()
        .unwrap_or_else(|| sanitize_filename_stem(&v1.source_filename));

    // Decide which elements represent top-level packages and assign files.
    let single_filename = format!("{}.sysml", sanitize_filename_stem(&file_stem));

    // Gather top-level file packages:
    // If root is a single unnamed/named uml:Model owning sub-packages and split mode is enabled,
    // keep the root wrapper in mind: OMG 2b wraps the Model as a top-level package, or if
    // split per top-level package is active we emit each top-level Package child of Model (plus
    // the Model's own root definitions) as separate `.sysml` files under the root Model package
    // or distinct package files. Even cleaner and valid in SysML v2:
    // - If Model owns child Packages and !single_file: Model's direct non-package members go in
    //   `<model>.sysml`, and each direct Package child gets `<pkg>.sysml` as a top-level package
    //   (with `private import` between them!).
    // - If Model has no Package children, or single_file == true: one file `<model>.sysml`.
    fn assign_subtree(
        v1: &V1Model,
        id: &str,
        parent_qname: Option<&str>,
        file_name: &str,
        top_pkg: &str,
        used_in_parent: &mut HashSet<String>,
        table: &mut NamingTable,
    ) {
        let Some(el) = v1.get(id) else {
            return;
        };
        let mut base = if el.name.is_empty() {
            match el.kind {
                V1Kind::Model | V1Kind::Package => "Model".to_string(),
                V1Kind::Comment => "comment".to_string(),
                V1Kind::Connector => "conn".to_string(),
                V1Kind::InformationFlow => "flow".to_string(),
                V1Kind::Constraint => "constraint".to_string(),
                _ => "element".to_string(),
            }
        } else {
            el.name.clone()
        };

        // Ensure unique name within owning namespace for named declarations.
        let needs_unique = matches!(
            el.kind,
            V1Kind::Model
                | V1Kind::Package
                | V1Kind::Class
                | V1Kind::DataType
                | V1Kind::PrimitiveType
                | V1Kind::Enumeration
                | V1Kind::Signal
                | V1Kind::Property
                | V1Kind::Port
                | V1Kind::InstanceSpecification
                | V1Kind::Actor
                | V1Kind::UseCase
                | V1Kind::StateMachine
                | V1Kind::Activity
                | V1Kind::Interaction
                | V1Kind::Operation
                | V1Kind::State
                | V1Kind::Lifeline
                | V1Kind::CallBehaviorAction
                | V1Kind::CallOperationAction
                | V1Kind::OpaqueAction
                | V1Kind::AcceptEventAction
                | V1Kind::SendSignalAction
        );
        if needs_unique {
            let mut candidate = base.clone();
            let mut n = 2usize;
            while !used_in_parent.insert(candidate.clone()) {
                candidate = format!("{base} {n}");
                n += 1;
            }
            base = candidate;
        }

        // Single Region inside a StateMachine/State is flattened in SysML v2,
        // so its children inherit the parent's qualified name directly.
        let is_flattened_single_region = el.kind == V1Kind::Region
            && el
                .owner_id
                .as_deref()
                .and_then(|oid| v1.get(oid))
                .is_some_and(|owner| {
                    owner
                        .children_ids
                        .iter()
                        .filter(|cid| v1.get(cid).is_some_and(|c| c.kind == V1Kind::Region))
                        .count()
                        == 1
                });

        let formatted = format_v2_name(&base);
        let qn = if is_flattened_single_region {
            parent_qname.unwrap_or(&formatted).to_string()
        } else {
            match parent_qname {
                Some(p) => format!("{p}::{formatted}"),
                None => formatted,
            }
        };
        table.local_raw.insert(id.to_string(), base);
        table.qname.insert(id.to_string(), qn.clone());
        table
            .target_file
            .insert(id.to_string(), file_name.to_string());
        table
            .top_package
            .insert(id.to_string(), top_pkg.to_string());

        let mut child_used = HashSet::new();
        for cid in &el.children_ids {
            assign_subtree(
                v1,
                cid,
                Some(&qn),
                file_name,
                top_pkg,
                &mut child_used,
                table,
            );
        }
    }

    let mut used_top = HashSet::new();
    for root_id in &v1.root_ids {
        let Some(root_el) = v1.get(root_id) else {
            continue;
        };
        let root_raw = if let Some(ov) = &options.root_package_override {
            ov.clone()
        } else if root_el.name.is_empty() {
            file_stem.clone()
        } else {
            root_el.name.clone()
        };

        let child_packages: Vec<&String> = root_el
            .children_ids
            .iter()
            .filter(|cid| {
                v1.get(cid)
                    .is_some_and(|c| matches!(c.kind, V1Kind::Package | V1Kind::Model))
            })
            .collect();

        if !options.single_file && !child_packages.is_empty() && root_el.kind == V1Kind::Model {
            // Split each direct Package child of the root uml:Model into its own `<pkg>.sysml`
            // top-level package, and put root-level non-package items in `<root>.sysml`.
            let root_file = format!("{}.sysml", sanitize_filename_stem(&root_raw));
            table.local_raw.insert(root_id.clone(), root_raw.clone());
            table
                .qname
                .insert(root_id.clone(), format_v2_name(&root_raw));
            table.target_file.insert(root_id.clone(), root_file.clone());
            table.top_package.insert(root_id.clone(), root_raw.clone());

            let mut root_child_used = HashSet::new();
            for cid in &root_el.children_ids {
                let Some(child) = v1.get(cid) else {
                    continue;
                };
                if matches!(child.kind, V1Kind::Package | V1Kind::Model) {
                    let pkg_raw = if child.name.is_empty() {
                        "Package".to_string()
                    } else {
                        child.name.clone()
                    };
                    let pkg_file = format!("{}.sysml", sanitize_filename_stem(&pkg_raw));
                    assign_subtree(
                        v1,
                        cid,
                        None,
                        &pkg_file,
                        &pkg_raw,
                        &mut used_top,
                        &mut table,
                    );
                } else {
                    let root_qn = format_v2_name(&root_raw);
                    assign_subtree(
                        v1,
                        cid,
                        Some(&root_qn),
                        &root_file,
                        &root_raw,
                        &mut root_child_used,
                        &mut table,
                    );
                }
            }
        } else {
            let file_name = if options.single_file {
                single_filename.clone()
            } else {
                format!("{}.sysml", sanitize_filename_stem(&root_raw))
            };
            assign_subtree(
                v1,
                root_id,
                None,
                &file_name,
                &root_raw,
                &mut used_top,
                &mut table,
            );
            // If root_package_override was set and root was unnamed, update local_raw
            if root_el.name.is_empty() || options.root_package_override.is_some() {
                let fmt = format_v2_name(&root_raw);
                table.local_raw.insert(root_id.clone(), root_raw.clone());
                table.qname.insert(root_id.clone(), fmt);
            }
        }
    }

    table
}

pub(crate) struct EmitCtx<'a> {
    pub(crate) v1: &'a V1Model,
    pub(crate) options: &'a MigrateOptions,
    pub(crate) names: &'a NamingTable,
    pub(crate) entries: Vec<MigrationEntry>,
    pub(crate) used_imports_per_file: BTreeMap<String, BTreeSet<String>>,
    /// Map client verification def xmi_id -> verified requirement qnames to embed inside `objective { verify ...; }`
    pub(crate) verify_objectives: HashMap<String, Vec<(String, String)>>,
    /// Stereotype/dependency relationships already embedded into a verification def
    pub(crate) embedded_verify_ids: HashSet<String>,
}

impl<'a> EmitCtx<'a> {
    pub(crate) fn record_cross_pkg_import(&mut self, id: &str, current_file: &str) {
        if let (Some(pkg), Some(target_file)) = (
            self.names.top_package.get(id),
            self.names.target_file.get(id),
        ) {
            if target_file != current_file {
                self.used_imports_per_file
                    .entry(current_file.to_string())
                    .or_default()
                    .insert(format_v2_name(pkg));
            }
        }
    }

    pub(crate) fn type_expr(&mut self, el: &V1Element, current_file: &str) -> Option<String> {
        if let Some(prim) = &el.type_primitive {
            return Some(format!("ScalarValues::{prim}"));
        }
        if let Some(tid) = &el.type_ref {
            self.record_cross_pkg_import(tid, current_file);
            if let Some(qn) = self.names.qname.get(tid) {
                return Some(qn.clone());
            }
        }
        None
    }

    pub(crate) fn emit_migration_source(&self, out: &mut String, indent: &str, el: &V1Element) {
        if !self.options.trace_ids {
            return;
        }
        let stereos = el.stereotype_names();
        let kind_str = if stereos.is_empty() {
            el.kind.label().to_string()
        } else {
            format!("{} ({})", el.kind.label(), stereos.join(","))
        };
        let escaped_id = el.xmi_id.replace('"', "\\\"");
        let escaped_kind = kind_str.replace('"', "\\\"");
        let dialect = self.v1.detected_dialect.as_str();
        let _ = writeln!(out, "{indent}@MigrationSource {{");
        let _ = writeln!(out, "{indent}    xmiId = \"{escaped_id}\";");
        let _ = writeln!(out, "{indent}    sourceKind = \"{escaped_kind}\";");
        let _ = writeln!(out, "{indent}    dialect = \"{dialect}\";");
        let _ = writeln!(out, "{indent}}}");
    }

    pub(crate) fn push_entry(
        &mut self,
        el: &V1Element,
        verdict: MigrationVerdict,
        v2_target: Option<String>,
        target_file: Option<String>,
        note: impl Into<String>,
    ) {
        self.entries.push(MigrationEntry {
            xmi_id: el.xmi_id.clone(),
            source_name: if el.name.is_empty() {
                el.raw_type.clone()
            } else {
                el.name.clone()
            },
            source_kind: el.kind.label().to_string(),
            stereotypes: el.stereotype_names(),
            verdict,
            v2_target,
            target_file,
            note: note.into(),
        });
    }
}

pub fn transform_model(v1: &V1Model, options: &MigrateOptions) -> MigrationResult {
    let names = build_naming_table(v1, options);
    let mut ctx = EmitCtx {
        v1,
        options,
        names: &names,
        entries: Vec::new(),
        used_imports_per_file: BTreeMap::new(),
        verify_objectives: HashMap::new(),
        embedded_verify_ids: HashSet::new(),
    };

    // Pre-pass: pair «Verify» relationships where client is a «TestCase» so we can emit
    // `objective { verify <Req>; }` natively inside `verification def`.
    for el in v1.elements.values() {
        if el.has_stereotype("verify") {
            if let (Some(client_id), Some(supp_id)) =
                (el.client_ids.first(), el.supplier_ids.first())
            {
                if ctx.v1.get(client_id).is_some_and(is_testcase_el) {
                    if let (Some(req_qn), Some(client_file)) = (
                        ctx.names.qname.get(supp_id).cloned(),
                        ctx.names.target_file.get(client_id).cloned(),
                    ) {
                        ctx.record_cross_pkg_import(supp_id, &client_file);
                        ctx.verify_objectives
                            .entry(client_id.clone())
                            .or_default()
                            .push((el.xmi_id.clone(), req_qn));
                        ctx.embedded_verify_ids.insert(el.xmi_id.clone());
                    }
                }
            }
        }
    }

    // Record skipped profiles & libraries
    for sk in &v1.skipped {
        ctx.entries.push(MigrationEntry {
            xmi_id: sk.xmi_id.clone(),
            source_name: sk.name.clone(),
            source_kind: sk.kind.clone(),
            stereotypes: Vec::new(),
            verdict: MigrationVerdict::Skipped,
            v2_target: None,
            target_file: None,
            note: sk.reason.clone(),
        });
    }

    // Emit packages into per-file buffers (`file_name -> Vec<(pkg_name, body)>`)
    let mut file_bodies: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();

    for root_id in &v1.root_ids {
        let Some(root_el) = v1.get(root_id) else {
            continue;
        };
        let root_file = names
            .target_file
            .get(root_id)
            .cloned()
            .unwrap_or_else(|| "migrated_model.sysml".to_string());
        let root_raw = names
            .local_raw
            .get(root_id)
            .cloned()
            .unwrap_or_else(|| "Model".to_string());
        let root_pkg_v2 = format_v2_name(&root_raw);

        let child_packages: Vec<String> = root_el
            .children_ids
            .iter()
            .filter(|cid| {
                v1.get(cid)
                    .is_some_and(|c| matches!(c.kind, V1Kind::Package | V1Kind::Model))
            })
            .cloned()
            .collect();

        if !options.single_file && !child_packages.is_empty() && root_el.kind == V1Kind::Model {
            // Emit root Model's non-package children into root_file if any exist
            let non_pkg_children: Vec<String> = root_el
                .children_ids
                .iter()
                .filter(|cid| {
                    v1.get(cid)
                        .is_some_and(|c| !matches!(c.kind, V1Kind::Package | V1Kind::Model))
                })
                .cloned()
                .collect();
            if !non_pkg_children.is_empty() {
                let mut buf = String::new();
                ctx.emit_migration_source(&mut buf, "    ", root_el);
                for cid in &non_pkg_children {
                    emit_member(&mut ctx, cid, "    ", &root_file, &mut buf);
                }
                file_bodies
                    .entry(root_file.clone())
                    .or_default()
                    .push((root_pkg_v2.clone(), buf));
            }
            ctx.push_entry(
                root_el,
                if root_el.name.is_empty() {
                    MigrationVerdict::Approximated
                } else {
                    MigrationVerdict::Mapped
                },
                Some(root_pkg_v2),
                Some(root_file.clone()),
                if root_el.name.is_empty() {
                    "Unnamed uml:Model mapped using filename stem; child packages split into separate files"
                } else {
                    "Root uml:Model split per top-level package"
                },
            );

            for pkg_id in child_packages {
                let pkg_file = names
                    .target_file
                    .get(&pkg_id)
                    .cloned()
                    .unwrap_or_else(|| root_file.clone());
                let mut buf = String::new();
                if let Some(pkg_el) = v1.get(&pkg_id) {
                    let pkg_v2 = format_v2_name(
                        names
                            .local_raw
                            .get(&pkg_id)
                            .map(String::as_str)
                            .unwrap_or(&pkg_el.name),
                    );
                    ctx.emit_migration_source(&mut buf, "    ", pkg_el);
                    for cid in &pkg_el.children_ids {
                        emit_member(&mut ctx, cid, "    ", &pkg_file, &mut buf);
                    }
                    ctx.push_entry(
                        pkg_el,
                        MigrationVerdict::Mapped,
                        Some(pkg_v2.clone()),
                        Some(pkg_file.clone()),
                        "Package mapped to top-level SysML v2 package file",
                    );
                    file_bodies.entry(pkg_file).or_default().push((pkg_v2, buf));
                }
            }
        } else {
            let mut buf = String::new();
            ctx.emit_migration_source(&mut buf, "    ", root_el);
            for cid in &root_el.children_ids {
                emit_member(&mut ctx, cid, "    ", &root_file, &mut buf);
            }
            let note = if root_el.name.is_empty() {
                "Unnamed root uml:Model named after source file"
            } else {
                "Mapped to SysML v2 package"
            };
            ctx.push_entry(
                root_el,
                if root_el.name.is_empty() {
                    MigrationVerdict::Approximated
                } else {
                    MigrationVerdict::Mapped
                },
                Some(root_pkg_v2.clone()),
                Some(root_file.clone()),
                note,
            );
            file_bodies
                .entry(root_file)
                .or_default()
                .push((root_pkg_v2, buf));
        }
    }

    // Assemble final `.sysml` files with `private import ScalarValues::*;` and cross-file imports.
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    for (fname, pkgs) in file_bodies {
        let mut out = String::new();
        let extra_imports = ctx
            .used_imports_per_file
            .get(&fname)
            .cloned()
            .unwrap_or_default();
        for (idx, (pkg_name, body)) in pkgs.into_iter().enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            let _ = writeln!(out, "package {pkg_name} {{");
            let _ = writeln!(out, "    private import ScalarValues::*;");
            for imp in &extra_imports {
                if imp != &pkg_name {
                    let _ = writeln!(out, "    private import {imp}::*;");
                }
            }
            if !body.trim().is_empty() {
                out.push('\n');
                out.push_str(&body);
            }
            let _ = writeln!(out, "}}");
        }
        files.insert(fname, out);
    }

    // Emit migrated SysML v1 diagrams into dedicated `views.sysml` (or append in `--single-file` mode).
    let primary_root_raw = v1
        .root_ids
        .first()
        .and_then(|id| names.local_raw.get(id))
        .cloned()
        .unwrap_or_else(|| sanitize_filename_stem(&v1.source_filename));
    let target_views_file = if options.single_file {
        files
            .keys()
            .next()
            .cloned()
            .unwrap_or_else(|| "views.sysml".to_string())
    } else if !files.contains_key("views.sysml") {
        "views.sysml".to_string()
    } else {
        "migrated_views.sysml".to_string()
    };
    if let Some((_views_pkg, views_src)) = crate::views_emit::emit_migrated_views_package(
        &mut ctx,
        &primary_root_raw,
        &target_views_file,
    ) {
        if options.single_file {
            if let Some(existing) = files.get_mut(&target_views_file) {
                existing.push('\n');
                existing.push_str(&views_src);
            } else {
                files.insert(target_views_file, views_src);
            }
        } else {
            files.insert(target_views_file, views_src);
        }
    }

    // Post-migration validation against bundled OMG 2026-10 stdlib via `syssur-lang`.
    let mut validation_diagnostics = Vec::new();
    let mut report_diagnostics = Vec::new();
    if options.validate && !files.is_empty() {
        let parsed = SysmlEngine::parse_workspace(&files);
        for d in parsed.graph.diagnostics {
            let sev = match d.severity {
                DiagnosticSeverity::Error => "error",
                DiagnosticSeverity::Warning => "warning",
                DiagnosticSeverity::Info => "info",
                DiagnosticSeverity::Hint => "hint",
            };
            let (line, column) = files
                .get(&d.span.file)
                .map(|src| offset_to_line_col(src, d.span.start))
                .unwrap_or((1, 1));
            report_diagnostics.push(ReportDiagnostic {
                severity: sev.to_string(),
                file: d.span.file.clone(),
                line,
                column,
                message: d.message.clone(),
            });
            validation_diagnostics.push(d);
        }
    }

    let mut report = MigrationReport {
        source_filename: v1.source_filename.clone(),
        detected_dialect: v1.detected_dialect.as_str().to_string(),
        summary: Default::default(),
        entries: ctx.entries,
        diagnostics: report_diagnostics,
    };
    report.recompute_summary(files.len());

    MigrationResult {
        detected_dialect: v1.detected_dialect,
        files,
        report,
        validation_diagnostics,
    }
}

fn specializations_suffix(ctx: &mut EmitCtx<'_>, el: &V1Element, current_file: &str) -> String {
    let mut parts = Vec::new();
    for gid in &el.general_ids {
        ctx.record_cross_pkg_import(gid, current_file);
        if let Some(qn) = ctx.names.qname.get(gid) {
            parts.push(qn.clone());
        }
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" :> {}", parts.join(", "))
    }
}

fn emit_member(
    ctx: &mut EmitCtx<'_>,
    id: &str,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let Some(el) = ctx.v1.get(id).cloned() else {
        return;
    };
    let qn = ctx.names.qname.get(id).cloned();
    let local_raw = ctx
        .names
        .local_raw
        .get(id)
        .cloned()
        .unwrap_or_else(|| el.name.clone());
    let local_v2 = format_v2_name(&local_raw);

    match el.kind {
        V1Kind::Package | V1Kind::Model => {
            let _ = writeln!(out, "{indent}package {local_v2} {{");
            let next_indent = format!("{indent}    ");
            ctx.emit_migration_source(out, &next_indent, &el);
            for cid in &el.children_ids {
                emit_member(ctx, cid, &next_indent, current_file, out);
            }
            let _ = writeln!(out, "{indent}}}");
            ctx.push_entry(
                &el,
                MigrationVerdict::Mapped,
                qn,
                Some(current_file.to_string()),
                "Nested package mapped to SysML v2 package",
            );
        }

        V1Kind::Class => {
            if is_interface_block_el(&el) {
                emit_classifier_block(
                    ctx,
                    &el,
                    ClassifierEmitSpec {
                        local_v2: &local_v2,
                        qn,
                        kw: "port def",
                        indent,
                        current_file,
                        note: "«InterfaceBlock» mapped to `port def`",
                    },
                    out,
                );
            } else if is_constraint_block_el(&el) {
                emit_constraint_block(ctx, &el, &local_v2, qn, indent, current_file, out);
            } else if is_requirement_el(&el) {
                emit_requirement(ctx, &el, &local_v2, qn, indent, current_file, out);
            } else if is_testcase_el(&el) {
                emit_verification_def(ctx, &el, &local_v2, qn, indent, current_file, out);
            } else if is_block_el(&el) {
                emit_classifier_block(
                    ctx,
                    &el,
                    ClassifierEmitSpec {
                        local_v2: &local_v2,
                        qn,
                        kw: "part def",
                        indent,
                        current_file,
                        note: "«Block» mapped to `part def`",
                    },
                    out,
                );
            } else {
                emit_classifier_block(
                    ctx,
                    &el,
                    ClassifierEmitSpec {
                        local_v2: &local_v2,
                        qn,
                        kw: "occurrence def",
                        indent,
                        current_file,
                        note: "Plain UML Class mapped to `occurrence def`",
                    },
                    out,
                );
            }
        }

        V1Kind::DataType | V1Kind::PrimitiveType => {
            let spec = specializations_suffix(ctx, &el, current_file);
            let has_members = !el.children_ids.is_empty() || ctx.options.trace_ids;
            if has_members {
                let _ = writeln!(out, "{indent}attribute def {local_v2}{spec} {{");
                let next_indent = format!("{indent}    ");
                ctx.emit_migration_source(out, &next_indent, &el);
                if let Some(st) = el.stereotype("valuetype") {
                    if let Some(u) = st.tags.get("unit") {
                        let _ = writeln!(
                            out,
                            "{next_indent}doc /* v1 unit: {} */",
                            escape_block_comment(u)
                        );
                    }
                    if let Some(q) = st.tags.get("quantityKind") {
                        let _ = writeln!(
                            out,
                            "{next_indent}doc /* v1 quantityKind: {} */",
                            escape_block_comment(q)
                        );
                    }
                }
                for cid in &el.children_ids {
                    emit_member(ctx, cid, &next_indent, current_file, out);
                }
                let _ = writeln!(out, "{indent}}}");
            } else {
                let _ = writeln!(out, "{indent}attribute def {local_v2}{spec};");
            }
            ctx.push_entry(
                &el,
                MigrationVerdict::Mapped,
                qn,
                Some(current_file.to_string()),
                "«ValueType» / DataType mapped to `attribute def`",
            );
        }

        V1Kind::Signal => {
            let spec = specializations_suffix(ctx, &el, current_file);
            let has_members = !el.children_ids.is_empty() || ctx.options.trace_ids;
            if has_members {
                let _ = writeln!(out, "{indent}item def {local_v2}{spec} {{");
                let next_indent = format!("{indent}    ");
                ctx.emit_migration_source(out, &next_indent, &el);
                for cid in &el.children_ids {
                    emit_member(ctx, cid, &next_indent, current_file, out);
                }
                let _ = writeln!(out, "{indent}}}");
            } else {
                let _ = writeln!(out, "{indent}item def {local_v2}{spec};");
            }
            ctx.push_entry(
                &el,
                MigrationVerdict::Mapped,
                qn,
                Some(current_file.to_string()),
                "UML Signal mapped to `item def`",
            );
        }

        V1Kind::Enumeration => {
            let _ = writeln!(out, "{indent}enum def {local_v2} {{");
            let next_indent = format!("{indent}    ");
            ctx.emit_migration_source(out, &next_indent, &el);
            for cid in &el.children_ids {
                if let Some(lit) = ctx.v1.get(cid).cloned() {
                    if lit.kind == V1Kind::EnumerationLiteral {
                        let l_v2 = format_v2_name(&lit.name);
                        let _ = writeln!(out, "{next_indent}enum {l_v2};");
                        let lit_qn = ctx.names.qname.get(cid).cloned();
                        ctx.push_entry(
                            &lit,
                            MigrationVerdict::Mapped,
                            lit_qn,
                            Some(current_file.to_string()),
                            "EnumerationLiteral mapped to `enum` literal",
                        );
                    }
                }
            }
            let _ = writeln!(out, "{indent}}}");
            ctx.push_entry(
                &el,
                MigrationVerdict::Mapped,
                qn,
                Some(current_file.to_string()),
                "Enumeration mapped to `enum def`",
            );
        }

        V1Kind::Property => {
            emit_property(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::Port => {
            emit_port(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::Connector => {
            emit_connector(ctx, &el, qn, indent, current_file, out);
        }

        V1Kind::InformationFlow => {
            emit_information_flow(ctx, &el, qn, indent, current_file, out);
        }

        V1Kind::Constraint => {
            emit_owned_constraint(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::InstanceSpecification => {
            emit_instance_spec(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::Dependency | V1Kind::Abstraction | V1Kind::Realization | V1Kind::Usage => {
            emit_relationship(ctx, &el, qn, indent, current_file, out);
        }

        V1Kind::Comment => {
            if let Some(body) = &el.comment_body {
                let clean = escape_block_comment(body);
                if el.annotated_ids.is_empty() {
                    let _ = writeln!(out, "{indent}doc /* {clean} */");
                } else {
                    let mut targets = Vec::new();
                    for aid in &el.annotated_ids {
                        ctx.record_cross_pkg_import(aid, current_file);
                        if let Some(tqn) = ctx.names.qname.get(aid) {
                            targets.push(tqn.clone());
                        }
                    }
                    if targets.is_empty() {
                        let _ = writeln!(out, "{indent}doc /* {clean} */");
                    } else {
                        let _ = writeln!(
                            out,
                            "{indent}comment about {} /* {clean} */",
                            targets.join(", ")
                        );
                    }
                }
                ctx.push_entry(
                    &el,
                    MigrationVerdict::Mapped,
                    qn,
                    Some(current_file.to_string()),
                    "UML Comment mapped to SysML v2 `doc` / `comment`",
                );
            } else {
                ctx.push_entry(
                    &el,
                    MigrationVerdict::Skipped,
                    None,
                    Some(current_file.to_string()),
                    "Empty comment skipped",
                );
            }
        }

        V1Kind::Actor => {
            let _ = writeln!(out, "{indent}part {local_v2};");
            ctx.push_entry(
                &el,
                MigrationVerdict::Mapped,
                qn,
                Some(current_file.to_string()),
                "Actor mapped to `part` usage",
            );
        }

        V1Kind::Operation => {
            crate::behavior_emit::emit_operation(
                ctx,
                &el,
                &local_v2,
                qn,
                indent,
                current_file,
                out,
            );
        }

        V1Kind::StateMachine => {
            crate::behavior_emit::emit_state_machine(
                ctx,
                &el,
                &local_v2,
                qn,
                indent,
                current_file,
                out,
            );
        }

        V1Kind::Activity => {
            crate::behavior_emit::emit_activity(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::UseCase => {
            crate::behavior_emit::emit_use_case(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::Interaction => {
            crate::behavior_emit::emit_interaction(
                ctx,
                &el,
                &local_v2,
                qn,
                indent,
                current_file,
                out,
            );
        }

        V1Kind::Association | V1Kind::AssociationClass | V1Kind::InformationItem => {
            ctx.push_entry(
                &el,
                MigrationVerdict::Skipped,
                None,
                Some(current_file.to_string()),
                "Association/InformationItem metadata realized via member properties & flows",
            );
        }

        V1Kind::CallEvent | V1Kind::SignalEvent | V1Kind::TimeEvent | V1Kind::ChangeEvent => {
            ctx.push_entry(
                &el,
                MigrationVerdict::Skipped,
                None,
                Some(current_file.to_string()),
                "UML Event wrapper resolved directly on referencing state transitions / actions",
            );
        }

        V1Kind::Profile
        | V1Kind::EnumerationLiteral
        | V1Kind::Slot
        | V1Kind::Parameter
        | V1Kind::Region
        | V1Kind::State
        | V1Kind::FinalState
        | V1Kind::Pseudostate
        | V1Kind::Transition
        | V1Kind::Trigger
        | V1Kind::OpaqueBehavior
        | V1Kind::InitialNode
        | V1Kind::ActivityFinalNode
        | V1Kind::FlowFinalNode
        | V1Kind::DecisionNode
        | V1Kind::MergeNode
        | V1Kind::ForkNode
        | V1Kind::JoinNode
        | V1Kind::CallBehaviorAction
        | V1Kind::CallOperationAction
        | V1Kind::OpaqueAction
        | V1Kind::AcceptEventAction
        | V1Kind::SendSignalAction
        | V1Kind::ActivityParameterNode
        | V1Kind::InputPin
        | V1Kind::OutputPin
        | V1Kind::ControlFlow
        | V1Kind::ObjectFlow
        | V1Kind::ActivityPartition
        | V1Kind::Lifeline
        | V1Kind::Message
        | V1Kind::MessageOccurrenceSpecification
        | V1Kind::BehaviorExecutionSpecification
        | V1Kind::CombinedFragment
        | V1Kind::InteractionOperand
        | V1Kind::Include
        | V1Kind::Extend => {
            // Handled within parent behavioral emitters or skipped profiles.
        }

        V1Kind::Unknown => {
            ctx.push_entry(
                &el,
                MigrationVerdict::Unmapped,
                None,
                Some(current_file.to_string()),
                format!("Unsupported UML element `{}` left unmapped", el.raw_type),
            );
        }
    }
}

struct ClassifierEmitSpec<'a> {
    local_v2: &'a str,
    qn: Option<String>,
    kw: &'a str,
    indent: &'a str,
    current_file: &'a str,
    note: &'a str,
}

fn emit_classifier_block(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    spec_opts: ClassifierEmitSpec<'_>,
    out: &mut String,
) {
    let ClassifierEmitSpec {
        local_v2,
        qn,
        kw,
        indent,
        current_file,
        note,
    } = spec_opts;
    let abs = if el.is_abstract { "abstract " } else { "" };
    let spec = specializations_suffix(ctx, el, current_file);
    let has_body = !el.children_ids.is_empty() || ctx.options.trace_ids;
    if has_body {
        let _ = writeln!(out, "{indent}{abs}{kw} {local_v2}{spec} {{");
        let next_indent = format!("{indent}    ");
        ctx.emit_migration_source(out, &next_indent, el);
        for cid in &el.children_ids {
            emit_member(ctx, cid, &next_indent, current_file, out);
        }
        let _ = writeln!(out, "{indent}}}");
    } else {
        let _ = writeln!(out, "{indent}{abs}{kw} {local_v2}{spec};");
    }
    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        note,
    );
}

fn emit_constraint_block(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let spec = specializations_suffix(ctx, el, current_file);
    let mut dropped_visibility = false;
    let _ = writeln!(out, "{indent}constraint def {local_v2}{spec} {{");
    let next_indent = format!("{indent}    ");
    ctx.emit_migration_source(out, &next_indent, el);

    for cid in &el.children_ids {
        let Some(child) = ctx.v1.get(cid).cloned() else {
            continue;
        };
        if child.kind == V1Kind::Property || child.kind == V1Kind::Port {
            if child.visibility == "private" || child.visibility == "protected" {
                dropped_visibility = true;
            }
            let p_name = format_v2_name(
                ctx.names
                    .local_raw
                    .get(cid)
                    .map(String::as_str)
                    .unwrap_or(&child.name),
            );
            let t_suffix = ctx
                .type_expr(&child, current_file)
                .map(|t| format!(" : {t}"))
                .unwrap_or_else(|| " : ScalarValues::Real".to_string());
            let mult = format_multiplicity(child.lower.as_deref(), child.upper.as_deref());
            let _ = writeln!(out, "{next_indent}in attribute {p_name}{t_suffix}{mult};");
            let cqn = ctx.names.qname.get(cid).cloned();
            ctx.push_entry(
                &child,
                if dropped_visibility {
                    MigrationVerdict::Approximated
                } else {
                    MigrationVerdict::Mapped
                },
                cqn,
                Some(current_file.to_string()),
                if dropped_visibility {
                    "Constraint parameter emitted public `in attribute` (v1 visibility dropped for binding access)"
                } else {
                    "Constraint parameter mapped to `in attribute`"
                },
            );
        } else {
            emit_member(ctx, cid, &next_indent, current_file, out);
        }
    }

    let _ = writeln!(out, "{indent}}}");
    ctx.push_entry(
        el,
        if dropped_visibility {
            MigrationVerdict::Approximated
        } else {
            MigrationVerdict::Mapped
        },
        qn,
        Some(current_file.to_string()),
        "«ConstraintBlock» mapped to `constraint def`",
    );
}

fn emit_requirement(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let req_st = el.stereotypes.iter().find(|s| {
        matches!(
            s.canonical_name.as_str(),
            "requirement"
                | "abstractrequirement"
                | "functionalrequirement"
                | "nonfunctionalrequirement"
                | "designconstraint"
                | "interfacerequirement"
                | "performancerequirement"
                | "physicalrequirement"
                | "usabilityrequirement"
                | "extendedrequirement"
        )
    });
    let req_id = req_st
        .and_then(|st| st.tags.get("id"))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let req_text = req_st
        .and_then(|st| st.tags.get("text"))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());

    let id_part = req_id
        .map(|id| format!(" <'{}'>", id.replace('\'', "_")))
        .unwrap_or_default();
    let spec = specializations_suffix(ctx, el, current_file);

    let _ = writeln!(out, "{indent}requirement{id_part} {local_v2}{spec} {{");
    let next_indent = format!("{indent}    ");
    ctx.emit_migration_source(out, &next_indent, el);
    if let Some(text) = req_text {
        let _ = writeln!(out, "{next_indent}doc /* {} */", escape_block_comment(text));
    }
    for cid in &el.children_ids {
        emit_member(ctx, cid, &next_indent, current_file, out);
    }
    let _ = writeln!(out, "{indent}}}");

    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        "«Requirement» mapped to SysML v2 `requirement` usage",
    );
}

fn emit_verification_def(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let verified = ctx
        .verify_objectives
        .get(&el.xmi_id)
        .cloned()
        .unwrap_or_default();
    let _ = writeln!(out, "{indent}verification def {local_v2} {{");
    let next_indent = format!("{indent}    ");
    ctx.emit_migration_source(out, &next_indent, el);
    if !verified.is_empty() {
        let _ = writeln!(out, "{next_indent}objective {{");
        for (_, req_qn) in &verified {
            let _ = writeln!(out, "{next_indent}    verify {req_qn};");
        }
        let _ = writeln!(out, "{next_indent}}}");
    }
    for cid in &el.children_ids {
        emit_member(ctx, cid, &next_indent, current_file, out);
    }
    let _ = writeln!(out, "{indent}}}");

    ctx.push_entry(
        el,
        MigrationVerdict::Approximated,
        qn,
        Some(current_file.to_string()),
        "«TestCase» mapped to `verification def` (behavioral steps deferred to Phase 5B)",
    );
}

fn emit_property(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let owner_is_interface = el
        .owner_id
        .as_deref()
        .and_then(|oid| ctx.v1.get(oid))
        .is_some_and(is_interface_block_el);
    let type_el = el.type_ref.as_deref().and_then(|tid| ctx.v1.get(tid));
    let type_is_block = type_el.is_some_and(is_block_el);
    let type_is_constraint = type_el.is_some_and(is_constraint_block_el);
    let type_is_signal = type_el.is_some_and(|t| t.kind == V1Kind::Signal);
    let type_is_value = type_el.is_some_and(is_value_type_el) || el.type_primitive.is_some();

    let dir_prefix = if let Some(st) = el.stereotype("flowproperty") {
        match st.tags.get("direction").map(String::as_str) {
            Some("in") => "in ",
            Some("out") => "out ",
            Some("inout") => "inout ",
            _ => {
                if owner_is_interface {
                    "inout "
                } else {
                    ""
                }
            }
        }
    } else {
        ""
    };

    let (decl_kw, note) = if type_is_constraint {
        (
            "constraint",
            "ConstraintProperty mapped to `constraint` usage",
        )
    } else if el.has_stereotype("partproperty")
        || (type_is_block && el.aggregation == AggregationKind::Composite)
    {
        ("part", "Composite block Property mapped to `part` usage")
    } else if el.has_stereotype("referenceproperty")
        || (type_is_block && el.aggregation != AggregationKind::Composite)
    {
        (
            "ref part",
            "Reference block Property mapped to `ref part` usage",
        )
    } else if type_is_signal {
        if el.aggregation == AggregationKind::Composite || !dir_prefix.is_empty() {
            ("item", "Signal/FlowProperty mapped to `item` usage")
        } else {
            ("ref item", "Reference Signal Property mapped to `ref item`")
        }
    } else if type_is_value || dir_prefix.is_empty() {
        ("attribute", "Value/DataType Property mapped to `attribute`")
    } else {
        ("item", "FlowProperty mapped to `item` usage")
    };

    let t_str = ctx
        .type_expr(el, current_file)
        .map(|t| format!(" : {t}"))
        .unwrap_or_default();
    let mult = format_multiplicity(el.lower.as_deref(), el.upper.as_deref());

    let mut rel_parts = Vec::new();
    for sid in &el.subsetted_ids {
        ctx.record_cross_pkg_import(sid, current_file);
        if let Some(sq) = ctx.names.qname.get(sid) {
            rel_parts.push(format!(":> {sq}"));
        }
    }
    for rid in &el.redefined_ids {
        ctx.record_cross_pkg_import(rid, current_file);
        if let Some(rq) = ctx.names.qname.get(rid) {
            rel_parts.push(format!(":>> {rq}"));
        }
    }
    let rel_str = if rel_parts.is_empty() {
        String::new()
    } else {
        format!(" {}", rel_parts.join(" "))
    };
    let def_str = el
        .default_value
        .as_deref()
        .map(|d| format!(" = {d}"))
        .unwrap_or_default();

    let _ = writeln!(
        out,
        "{indent}{dir_prefix}{decl_kw} {local_v2}{t_str}{mult}{rel_str}{def_str};"
    );
    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        note,
    );
}

fn emit_port(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let type_el = el.type_ref.as_deref().and_then(|tid| ctx.v1.get(tid));
    let type_is_block = type_el.is_some_and(is_block_el);
    let conjugated = el.is_conjugated
        || el
            .stereotype("proxyport")
            .and_then(|s| s.tags.get("isConjugated"))
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        || el
            .stereotype("fullport")
            .and_then(|s| s.tags.get("isConjugated"))
            .is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let mult = format_multiplicity(el.lower.as_deref(), el.upper.as_deref());

    if type_is_block {
        // SysML v2 forbids typing a `port` with a `part def`; FullPorts typed by a Block map to `part`.
        let t_str = ctx
            .type_expr(el, current_file)
            .map(|t| format!(" : {t}"))
            .unwrap_or_default();
        let _ = writeln!(out, "{indent}part {local_v2}{t_str}{mult};");
        ctx.push_entry(
            el,
            MigrationVerdict::Approximated,
            qn,
            Some(current_file.to_string()),
            "«FullPort» typed by a «Block» mapped to `part` usage (SysML v2 ports require `port def` types)",
        );
        return;
    }

    let t_str = ctx
        .type_expr(el, current_file)
        .map(|t| {
            if conjugated {
                format!(" : ~{t}")
            } else {
                format!(" : {t}")
            }
        })
        .unwrap_or_default();
    let _ = writeln!(out, "{indent}port {local_v2}{t_str}{mult};");
    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        if conjugated {
            "Conjugated Port mapped to `port : ~PortDef`"
        } else {
            "Port mapped to `port` usage"
        },
    );
}

fn format_connector_end(ctx: &EmitCtx<'_>, end: &V1ConnectorEnd) -> Option<String> {
    let role_name = end
        .role_id
        .as_deref()
        .and_then(|rid| ctx.names.local_raw.get(rid))
        .map(|r| format_v2_name(r))?;
    if let Some(pwp) = end
        .part_with_port_id
        .as_deref()
        .and_then(|pid| ctx.names.local_raw.get(pid))
        .map(|p| format_v2_name(p))
    {
        Some(format!("{pwp}.{role_name}"))
    } else {
        Some(role_name)
    }
}

fn emit_connector(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let ends: Vec<String> = el
        .connector_ends
        .iter()
        .filter_map(|e| format_connector_end(ctx, e))
        .collect();
    if ends.len() < 2 {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "Connector had fewer than 2 resolvable ends",
        );
        return;
    }
    let name_part = if el.name.is_empty() {
        String::new()
    } else {
        format!(" {}", format_v2_name(&el.name))
    };
    if el.has_stereotype("bindingconnector") {
        let _ = writeln!(out, "{indent}bind {} = {};", ends[0], ends[1]);
        ctx.push_entry(
            el,
            MigrationVerdict::Mapped,
            qn,
            Some(current_file.to_string()),
            "«BindingConnector» mapped to `bind`",
        );
    } else {
        let _ = writeln!(
            out,
            "{indent}connection{name_part} connect {} to {};",
            ends[0], ends[1]
        );
        ctx.push_entry(
            el,
            MigrationVerdict::Mapped,
            qn,
            Some(current_file.to_string()),
            "Connector mapped to `connection ... connect ... to ...`",
        );
    }
}

fn emit_information_flow(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let Some(src_id) = el.info_source_ids.first() else {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "InformationFlow missing informationSource",
        );
        return;
    };
    let Some(dst_id) = el.info_target_ids.first() else {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "InformationFlow missing informationTarget",
        );
        return;
    };
    ctx.record_cross_pkg_import(src_id, current_file);
    ctx.record_cross_pkg_import(dst_id, current_file);
    let src_name = ctx
        .names
        .local_raw
        .get(src_id)
        .map(|s| format_v2_name(s))
        .unwrap_or_else(|| format_v2_name(src_id));
    let dst_name = ctx
        .names
        .local_raw
        .get(dst_id)
        .map(|s| format_v2_name(s))
        .unwrap_or_else(|| format_v2_name(dst_id));

    let of_part = el
        .conveyed_ids
        .first()
        .and_then(|cid| {
            ctx.record_cross_pkg_import(cid, current_file);
            ctx.names.qname.get(cid)
        })
        .map(|c| format!("of {c} "))
        .unwrap_or_default();

    let _ = writeln!(out, "{indent}flow {of_part}from {src_name} to {dst_name};");
    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        "InformationFlow mapped to SysML v2 `flow`",
    );
}

fn emit_owned_constraint(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let name_part = if el.name.is_empty() {
        String::new()
    } else {
        format!(" {local_v2}")
    };
    let expr = el
        .constraint_expr
        .as_deref()
        .unwrap_or("true")
        .trim()
        .to_string();
    let _ = writeln!(
        out,
        "{indent}assert constraint{name_part} {{ doc /* {} */ true }}",
        escape_block_comment(&expr)
    );
    ctx.push_entry(
        el,
        MigrationVerdict::Approximated,
        qn,
        Some(current_file.to_string()),
        "Owned v1 Constraint preserved in `assert constraint` doc (raw OCL/body preserved safely)",
    );
}

fn emit_instance_spec(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let first_cls_id = el.classifier_ids.first().cloned();
    let cls_el = first_cls_id.as_deref().and_then(|cid| ctx.v1.get(cid));
    let (kw, is_subset) = if let Some(c) = cls_el {
        if is_interface_block_el(c) {
            ("port", false)
        } else if is_constraint_block_el(c) {
            ("constraint", false)
        } else if is_value_type_el(c) {
            ("attribute", false)
        } else if c.kind == V1Kind::Signal {
            ("item", false)
        } else if is_requirement_el(c) {
            ("requirement", true)
        } else if c.kind == V1Kind::Actor {
            ("part", true)
        } else if is_block_el(c) {
            ("part", false)
        } else {
            ("occurrence", false)
        }
    } else {
        ("part", false)
    };

    let type_rel = first_cls_id
        .as_deref()
        .and_then(|cid| {
            ctx.record_cross_pkg_import(cid, current_file);
            ctx.names.qname.get(cid)
        })
        .map(|cq| {
            if is_subset {
                format!(" :> {cq}")
            } else {
                format!(" : {cq}")
            }
        })
        .unwrap_or_default();

    let slot_children: Vec<V1Element> = el
        .children_ids
        .iter()
        .filter_map(|cid| ctx.v1.get(cid).cloned())
        .filter(|c| c.kind == V1Kind::Slot)
        .collect();

    if slot_children.is_empty() && !ctx.options.trace_ids {
        let _ = writeln!(out, "{indent}{kw} {local_v2}{type_rel};");
    } else {
        let _ = writeln!(out, "{indent}{kw} {local_v2}{type_rel} {{");
        let next_indent = format!("{indent}    ");
        ctx.emit_migration_source(out, &next_indent, el);
        for slot in &slot_children {
            let Some(feat_id) = &slot.defining_feature_id else {
                continue;
            };
            let feat_el = ctx.v1.get(feat_id);
            let feat_name = ctx
                .names
                .local_raw
                .get(feat_id)
                .map(|s| format_v2_name(s))
                .unwrap_or_else(|| format_v2_name(feat_id));
            let slot_kw = if feat_el.is_some_and(|f| {
                f.type_ref
                    .as_deref()
                    .and_then(|t| ctx.v1.get(t))
                    .is_some_and(is_block_el)
            }) {
                "part"
            } else {
                "attribute"
            };
            let vals: Vec<String> = slot
                .slot_values
                .iter()
                .map(|v| match v {
                    V1SlotValue::Literal(lit) => lit.clone(),
                    V1SlotValue::InstanceRef(iid) => {
                        ctx.record_cross_pkg_import(iid, current_file);
                        ctx.names
                            .qname
                            .get(iid)
                            .cloned()
                            .unwrap_or_else(|| format_v2_name(iid))
                    }
                })
                .collect();
            if vals.is_empty() {
                let _ = writeln!(out, "{next_indent}{slot_kw} :>> {feat_name};");
            } else if vals.len() == 1 {
                let _ = writeln!(out, "{next_indent}{slot_kw} :>> {feat_name} = {};", vals[0]);
            } else {
                let _ = writeln!(
                    out,
                    "{next_indent}{slot_kw} :>> {feat_name} = ({});",
                    vals.join(", ")
                );
            }
        }
        let _ = writeln!(out, "{indent}}}");
    }

    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        "InstanceSpecification mapped to usage with nested `:>>` slot values",
    );
}

fn emit_relationship(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    if ctx.embedded_verify_ids.contains(&el.xmi_id) {
        ctx.push_entry(
            el,
            MigrationVerdict::Mapped,
            qn,
            Some(current_file.to_string()),
            "«Verify» embedded inside TestCase `verification def objective { verify ...; }`",
        );
        return;
    }

    let Some(client_id) = el.client_ids.first() else {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "Relationship missing client reference",
        );
        return;
    };
    let Some(supp_id) = el.supplier_ids.first() else {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "Relationship missing supplier reference",
        );
        return;
    };

    ctx.record_cross_pkg_import(client_id, current_file);
    ctx.record_cross_pkg_import(supp_id, current_file);
    let Some(client_qn) = ctx.names.qname.get(client_id).cloned() else {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "Relationship client element not in model",
        );
        return;
    };
    let Some(supp_qn) = ctx.names.qname.get(supp_id).cloned() else {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "Relationship supplier element not in model",
        );
        return;
    };

    if el.has_stereotype("satisfy") {
        let _ = writeln!(out, "{indent}satisfy {supp_qn} by {client_qn};");
        ctx.push_entry(
            el,
            MigrationVerdict::Mapped,
            Some(format!("satisfy {supp_qn} by {client_qn}")),
            Some(current_file.to_string()),
            "«Satisfy» mapped to `satisfy ... by ...`",
        );
    } else if el.has_stereotype("allocate") {
        let _ = writeln!(out, "{indent}allocate {client_qn} to {supp_qn};");
        ctx.push_entry(
            el,
            MigrationVerdict::Mapped,
            Some(format!("allocate {client_qn} to {supp_qn}")),
            Some(current_file.to_string()),
            "«Allocate» mapped to `allocate ... to ...`",
        );
    } else {
        let name_part = if el.name.is_empty() {
            String::new()
        } else {
            format!(" {}", format_v2_name(&el.name))
        };
        let _ = writeln!(
            out,
            "{indent}dependency{name_part} from {client_qn} to {supp_qn};"
        );
        let note = if el.has_stereotype("verify") {
            "«Verify» from non-TestCase mapped to `dependency`"
        } else if el.has_stereotype("derivereqt") {
            "«DeriveReqt» mapped to `dependency`"
        } else if el.has_stereotype("refine") {
            "«Refine» mapped to `dependency`"
        } else if el.has_stereotype("trace") {
            "«Trace» mapped to `dependency`"
        } else {
            "Dependency/Abstraction mapped to `dependency`"
        };
        ctx.push_entry(
            el,
            MigrationVerdict::Mapped,
            Some(format!("dependency from {client_qn} to {supp_qn}")),
            Some(current_file.to_string()),
            note,
        );
    }
}
