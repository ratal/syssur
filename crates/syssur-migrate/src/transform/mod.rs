use crate::mapping::{rule, rule_id_for_element};
use crate::report::{MigrationEntry, MigrationReport, MigrationVerdict, ReportDiagnostic};
use crate::v1_ir::{AggregationKind, V1ConnectorEnd, V1Element, V1Kind, V1Model, V1SlotValue};
use crate::{MigrateOptions, MigrationResult};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

// Formatting into String is infallible; ignored fmt results below are intentional.
use syssur_lang::SysmlEngine;
use syssur_model::DiagnosticSeverity;

mod naming;
mod relations;
mod structure;

pub use self::naming::format_v2_name;
use self::naming::*;
pub(crate) use self::naming::{escape_block_comment, is_testcase_el, NamingTable};
use self::relations::*;
use self::structure::*;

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
        self.push_entry_rule(
            el,
            rule_id_for_element(el),
            verdict,
            v2_target,
            target_file,
            note,
        );
    }

    pub(crate) fn push_entry_rule(
        &mut self,
        el: &V1Element,
        mapping_rule: &str,
        verdict: MigrationVerdict,
        v2_target: Option<String>,
        target_file: Option<String>,
        note: impl Into<String>,
    ) {
        let mapping = rule(mapping_rule);
        let entry = MigrationEntry {
            xmi_id: el.xmi_id.clone(),
            source_name: if el.name.is_empty() {
                el.raw_type.clone()
            } else {
                el.name.clone()
            },
            source_kind: el.kind.label().to_string(),
            stereotypes: el.stereotype_names(),
            verdict,
            mapping_rule: mapping_rule.to_string(),
            support_level: mapping.support_level,
            target_kind: mapping.target_kind.clone(),
            limitations: mapping.limitations.clone(),
            v2_target,
            target_file,
            note: note.into(),
        };
        if self.v1.elements.contains_key(&el.xmi_id) {
            if let Some(previous) = self
                .entries
                .iter_mut()
                .find(|candidate| candidate.xmi_id == entry.xmi_id)
            {
                *previous = entry;
                return;
            }
        }
        self.entries.push(entry);
    }

    fn reconcile_source_elements(&mut self) {
        for el in self.v1.elements.values() {
            if self.entries.iter().any(|entry| entry.xmi_id == el.xmi_id) {
                continue;
            }
            let (verdict, note) = match el.kind {
                V1Kind::Property
                    if el
                        .owner_id
                        .as_deref()
                        .and_then(|id| self.v1.get(id))
                        .is_some_and(|owner| {
                            matches!(owner.kind, V1Kind::Association | V1Kind::AssociationClass)
                        }) =>
                {
                    (
                        MigrationVerdict::Skipped,
                        "Association end represented by the relationship's member usages",
                    )
                }
                V1Kind::Parameter => (
                    MigrationVerdict::Mapped,
                    "Parameter represented by its owning operation or behavior",
                ),
                V1Kind::Slot => (
                    MigrationVerdict::Mapped,
                    "Slot represented by nested instance usage values",
                ),
                V1Kind::ActivityParameterNode
                | V1Kind::InputPin
                | V1Kind::OutputPin
                | V1Kind::MessageOccurrenceSpecification => (
                    MigrationVerdict::Mapped,
                    "Element represented as part of its owning behavior mapping",
                ),
                V1Kind::Region => (
                    MigrationVerdict::Approximated,
                    "Region container represented by its containing state structure",
                ),
                V1Kind::CombinedFragment | V1Kind::InteractionOperand => (
                    MigrationVerdict::Approximated,
                    "Interaction grouping/operator preserved as structured documentation",
                ),
                V1Kind::Trigger
                | V1Kind::CallEvent
                | V1Kind::SignalEvent
                | V1Kind::TimeEvent
                | V1Kind::ChangeEvent
                | V1Kind::OpaqueBehavior
                | V1Kind::BehaviorExecutionSpecification
                | V1Kind::Profile => (
                    MigrationVerdict::Skipped,
                    "Auxiliary UML element consumed by, or omitted from, its owning mapping",
                ),
                V1Kind::Other if el.is_legacy_auxiliary() => (
                    MigrationVerdict::Skipped,
                    "Metaclass-preserving source value consumed by its owning legacy emitter",
                ),
                V1Kind::Other => (
                    MigrationVerdict::Unmapped,
                    "Loaded metaclass-preserving source element was not handled by the legacy migration emitter",
                ),
                _ => (
                    MigrationVerdict::Unmapped,
                    "Loaded source element was not handled by the migration emitter",
                ),
            };
            let target_file = self.names.target_file.get(&el.xmi_id).cloned();
            self.push_entry(
                el,
                verdict,
                self.names.qname.get(&el.xmi_id).cloned(),
                target_file,
                note,
            );
        }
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
            mapping_rule: "tool:Profile.skip".to_string(),
            support_level: crate::mapping::rule("tool:Profile.skip").support_level,
            target_kind: crate::mapping::rule("tool:Profile.skip")
                .target_kind
                .clone(),
            limitations: crate::mapping::rule("tool:Profile.skip")
                .limitations
                .clone(),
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
    if !options.include_diagrams {
        for diagram in &v1.diagrams {
            ctx.entries.push(MigrationEntry {
                xmi_id: diagram.id.clone(),
                source_name: diagram.name.clone(),
                source_kind: format!("Diagram ({})", diagram.kind.label()),
                stereotypes: Vec::new(),
                verdict: MigrationVerdict::Skipped,
                mapping_rule: "tool:Diagram".to_string(),
                support_level: crate::mapping::rule("tool:Diagram").support_level,
                target_kind: crate::mapping::rule("tool:Diagram").target_kind.clone(),
                limitations: crate::mapping::rule("tool:Diagram").limitations.clone(),
                v2_target: None,
                target_file: None,
                note: "Diagram migration disabled by migration options".to_string(),
            });
        }
    }

    ctx.reconcile_source_elements();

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
    let source_inventory = v1.elements.len() + v1.skipped.len() + v1.diagrams.len();
    report.recompute_summary_for_inventory(files.len(), source_inventory);

    MigrationResult {
        detected_dialect: v1.detected_dialect,
        files,
        report,
        validation_diagnostics,
    }
}
