use crate::analysis::{
    black_box_package_summary, impact_analysis, lint_report, policy_filtered_graph,
    traceability_report, verify_report,
};
use crate::policy::{
    check_command_policy, check_file_write_policy, file_read_visibility, packages_in_file,
    AccessPolicy, PackageVisibility, WriteScope,
};
use crate::workspace::{unified_diff, WorkspaceSession};
use rhai::module_resolvers::DummyModuleResolver;
use rhai::serde::{from_dynamic, to_dynamic};
use rhai::{Array, Dynamic, Engine, EvalAltResult, Map, Scope};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use syssur_cmd::{apply_text_edit, plan_text_edit, SyssurCommand};
use syssur_export::{
    build_scene_for_scope_with_direction, export_mermaid, export_plantuml, export_png, export_svg,
    resolve_view_scope, ExportTheme, LayoutDirection, PngOptions, SvgOptions,
};
use syssur_lang::interchange::{
    export_compact_json, export_full_json, export_json_ld, export_rdf_turtle, export_xmi,
};
use syssur_lang::SysmlEngine;
use syssur_model::{DefinitionGraph, DiagnosticSeverity};

#[derive(Clone, Debug)]
pub struct CodeModeLimits {
    pub max_operations: u64,
    pub max_call_levels: usize,
    pub max_expr_depth: usize,
    pub max_string_size: usize,
    pub max_array_size: usize,
    pub max_map_size: usize,
    pub timeout_ms: u64,
}

impl Default for CodeModeLimits {
    fn default() -> Self {
        Self {
            max_operations: 250_000,
            max_call_levels: 32,
            max_expr_depth: 64,
            max_string_size: 2_097_152,
            max_array_size: 10_000,
            max_map_size: 2_000,
            timeout_ms: 5_000,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileDiffEntry {
    pub file: String,
    pub unified_diff: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExecuteOutcome {
    pub committed: bool,
    pub rolled_back: bool,
    pub dry_run: bool,
    pub value: Value,
    pub logs: Vec<String>,
    pub diffs: Vec<FileDiffEntry>,
    pub diagnostics: crate::analysis::LintReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

struct TransactionState {
    files: BTreeMap<String, String>,
    external_libraries: BTreeMap<String, String>,
    graph: DefinitionGraph,
    dirty_graph: bool,
    modified_files: BTreeSet<String>,
    policy: Arc<dyn AccessPolicy>,
}

impl TransactionState {
    fn ensure_graph(&mut self) {
        if self.dirty_graph {
            self.graph = syssur_analysis::parse_and_analyze_workspace(
                &self.files,
                &self.external_libraries,
                &syssur_lang::lint::LintOptions::default(),
            )
            .graph;
            self.dirty_graph = false;
        }
    }
}

#[derive(Clone)]
pub struct SyssurApiHandle {
    state: Arc<Mutex<TransactionState>>,
}

fn rhai_err(msg: impl Into<String>) -> Box<EvalAltResult> {
    Box::new(EvalAltResult::ErrorRuntime(
        Dynamic::from(msg.into()),
        rhai::Position::NONE,
    ))
}

impl SyssurApiHandle {
    fn list_files(&mut self) -> Array {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        st.files
            .keys()
            .filter(|f| file_read_visibility(&*st.policy, &st.graph, f).is_ok())
            .cloned()
            .map(Dynamic::from)
            .collect()
    }

    fn list_packages(&mut self) -> Array {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        let mut out = Array::new();
        for pkg in st.graph.packages.values() {
            let vis = st.policy.package_visibility(pkg.id.as_str());
            if vis == PackageVisibility::Deny {
                continue;
            }
            let vis_str = match vis {
                PackageVisibility::WhiteBox => "white-box",
                PackageVisibility::BlackBox => "black-box",
                PackageVisibility::Deny => "deny",
            };
            let entry = json!({
                "id": pkg.id.as_str(),
                "name": pkg.name,
                "is_library": pkg.is_library,
                "file": pkg.span.file,
                "visibility": vis_str,
            });
            if let Ok(d) = to_dynamic(&entry) {
                out.push(d);
            }
        }
        out
    }

    fn get_source(&mut self, file: &str) -> Result<String, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        if !st.files.contains_key(file) {
            return Err(rhai_err(format!("File '{file}' not found in workspace")));
        }
        match file_read_visibility(&*st.policy, &st.graph, file).map_err(rhai_err)? {
            PackageVisibility::WhiteBox => Ok(st.files[file].clone()),
            PackageVisibility::BlackBox => {
                let mut combined = String::new();
                for pkg_id in packages_in_file(&st.graph, file) {
                    let vis = st.policy.package_visibility(&pkg_id);
                    if vis == PackageVisibility::WhiteBox || vis == PackageVisibility::BlackBox {
                        combined.push_str(&black_box_package_summary(&st.graph, &pkg_id));
                        combined.push('\n');
                    }
                }
                Ok(combined)
            }
            PackageVisibility::Deny => Err(rhai_err(format!("Permission denied reading '{file}'"))),
        }
    }

    fn list_elements(&mut self, kind_filter: Option<&str>) -> Array {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        let kf = kind_filter.map(|k| k.trim().to_ascii_lowercase());
        let matches = |k: &str| kf.as_deref().is_none_or(|f| f == k);
        let mut out = Array::new();

        let visible_pkg = |id: &str, st: &TransactionState| -> bool {
            let pkg = crate::policy::package_for_element_id(&st.graph, id);
            pkg.is_none_or(|p| st.policy.can_read_package(&p))
        };

        if matches("part_def") {
            for pd in st.graph.part_defs.values() {
                if visible_pkg(pd.id.as_str(), &st) {
                    if let Ok(d) = to_dynamic(json!({
                        "kind": "part_def",
                        "id": pd.id.as_str(),
                        "name": pd.name,
                        "file": pd.span.file,
                        "specializes": pd.specializes.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
                        "ports": pd.ports.iter().map(|p| &p.name).collect::<Vec<_>>(),
                        "parts": pd.parts.iter().map(|p| &p.name).collect::<Vec<_>>(),
                    })) {
                        out.push(d);
                    }
                }
            }
        }
        if matches("port_def") {
            for p in st.graph.port_defs.values() {
                if visible_pkg(p.id.as_str(), &st) {
                    if let Ok(d) = to_dynamic(json!({
                        "kind": "port_def",
                        "id": p.id.as_str(),
                        "name": p.name,
                        "file": p.span.file,
                    })) {
                        out.push(d);
                    }
                }
            }
        }
        if matches("part") {
            for p in st.graph.top_level_parts.values() {
                if visible_pkg(p.id.as_str(), &st) {
                    if let Ok(d) = to_dynamic(json!({
                        "kind": "part",
                        "id": p.id.as_str(),
                        "name": p.name,
                        "type_def": p.type_def.as_ref().map(|t| t.as_str()),
                        "file": p.span.file,
                    })) {
                        out.push(d);
                    }
                }
            }
        }
        if matches("requirement") {
            for r in st.graph.requirements.values() {
                if visible_pkg(r.id.as_str(), &st) {
                    if let Ok(d) = to_dynamic(json!({
                        "kind": "requirement",
                        "id": r.id.as_str(),
                        "name": r.name,
                        "short_id": r.short_id,
                        "is_usage": r.is_usage,
                        "file": r.span.file,
                    })) {
                        out.push(d);
                    }
                }
            }
        }
        if matches("view") {
            for v in st.graph.views.values() {
                if visible_pkg(v.id.as_str(), &st) {
                    if let Ok(d) = to_dynamic(json!({
                        "kind": "view",
                        "id": v.id.as_str(),
                        "name": v.name,
                        "is_usage": v.is_usage,
                        "rendering": v.rendering,
                        "expose_patterns": v.expose_patterns,
                        "file": v.span.file,
                    })) {
                        out.push(d);
                    }
                }
            }
        }
        if matches("action") {
            for a in st.graph.actions.values() {
                if visible_pkg(a.id.as_str(), &st) {
                    if let Ok(d) = to_dynamic(json!({
                        "kind": "action",
                        "id": a.id.as_str(),
                        "name": a.name,
                        "is_def": a.is_def,
                        "file": a.span.file,
                    })) {
                        out.push(d);
                    }
                }
            }
        }
        if matches("state") {
            for s in st.graph.states.values() {
                if visible_pkg(s.id.as_str(), &st) {
                    if let Ok(d) = to_dynamic(json!({
                        "kind": "state",
                        "id": s.id.as_str(),
                        "name": s.name,
                        "is_def": s.is_def,
                        "file": s.span.file,
                    })) {
                        out.push(d);
                    }
                }
            }
        }
        out
    }

    fn get_element(&mut self, id: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        if let Some(pkg) = crate::policy::package_for_element_id(&st.graph, id) {
            if !st.policy.can_read_package(&pkg) {
                return Err(rhai_err(format!("Permission denied for '{id}'")));
            }
        }
        let eid = syssur_model::ElementId::new(id);
        let val = if let Some(pd) = st.graph.part_defs.get(&eid) {
            serde_json::to_value(pd).unwrap_or(Value::Null)
        } else if let Some(pu) = st.graph.top_level_parts.get(&eid) {
            serde_json::to_value(pu).unwrap_or(Value::Null)
        } else if let Some(r) = st.graph.requirements.get(&eid) {
            serde_json::to_value(r).unwrap_or(Value::Null)
        } else if let Some(v) = st.graph.views.get(&eid) {
            serde_json::to_value(v).unwrap_or(Value::Null)
        } else if let Some(p) = st.graph.port_defs.get(&eid) {
            serde_json::to_value(p).unwrap_or(Value::Null)
        } else if let Some(a) = st.graph.actions.get(&eid) {
            serde_json::to_value(a).unwrap_or(Value::Null)
        } else if let Some(s) = st.graph.states.get(&eid) {
            serde_json::to_value(s).unwrap_or(Value::Null)
        } else if let Some(g) = st.graph.generic_elements.get(&eid) {
            serde_json::to_value(g).unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        to_dynamic(&val).map_err(|e| rhai_err(e.to_string()))
    }

    fn get_diagnostics(&mut self) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        let rep = lint_report(&st.files, &st.graph, &*st.policy, false);
        to_dynamic(&rep).map_err(|e| rhai_err(e.to_string()))
    }

    fn query_traceability(
        &mut self,
        filter_kind: Option<&str>,
    ) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        let rep = traceability_report(&st.graph, &*st.policy, filter_kind, None, None);
        to_dynamic(&rep).map_err(|e| rhai_err(e.to_string()))
    }

    fn verify_constraints(&mut self) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        let rep = verify_report(&st.files, &st.graph, &*st.policy, false);
        to_dynamic(&rep).map_err(|e| rhai_err(e.to_string()))
    }

    fn impact_analysis(
        &mut self,
        target: &str,
        max_depth: i64,
    ) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        let depth = usize::try_from(max_depth.clamp(1, 32)).unwrap_or(4);
        let rep = impact_analysis(&st.graph, &*st.policy, target, depth).map_err(rhai_err)?;
        to_dynamic(&rep).map_err(|e| rhai_err(e.to_string()))
    }

    fn export_interchange(&mut self, format: &str) -> Result<String, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        let readable_files: BTreeMap<String, String> = st
            .files
            .iter()
            .filter(|(f, _)| file_read_visibility(&*st.policy, &st.graph, f).is_ok())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        match format.trim().to_ascii_lowercase().as_str() {
            "compact-json" | "compact_json" | "json" => {
                export_compact_json(&readable_files, &st.external_libraries).map_err(rhai_err)
            }
            "full-json" | "full_json" => {
                export_full_json(&readable_files, &st.external_libraries).map_err(rhai_err)
            }
            "xmi" => export_xmi(&readable_files, &st.external_libraries).map_err(rhai_err),
            "turtle" | "rdf" | "rdf-turtle" => {
                export_rdf_turtle(&readable_files, &st.external_libraries).map_err(rhai_err)
            }
            "jsonld" | "json-ld" => {
                export_json_ld(&readable_files, &st.external_libraries).map_err(rhai_err)
            }
            other => Err(rhai_err(format!(
                "Unsupported interchange format '{other}' (expected compact-json, full-json, xmi, rdf-turtle, or json-ld)"
            ))),
        }
    }

    fn export_diagram(
        &mut self,
        format: &str,
        opts: Option<Map>,
    ) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        let filtered_graph =
            policy_filtered_graph(&st.files, &st.external_libraries, &st.graph, &*st.policy);

        let opts = opts.unwrap_or_default();
        let view_query = opts.get("view").and_then(|v| {
            if v.is_unit() {
                None
            } else {
                v.clone().into_string().ok()
            }
        });
        let theme = match opts
            .get("theme")
            .and_then(|v| v.clone().into_string().ok())
            .unwrap_or_else(|| "light".to_string())
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "light" | "" => ExportTheme::Light,
            "dark" => ExportTheme::Dark,
            other => {
                return Err(rhai_err(format!(
                    "Unsupported theme '{other}' (expected 'light' or 'dark')"
                )));
            }
        };
        let scale: f32 = if let Some(val) = opts.get("scale") {
            if let Ok(f) = val.as_float() {
                f as f32
            } else if let Ok(i) = val.as_int() {
                i as f32
            } else {
                return Err(rhai_err("Invalid 'scale' option (expected number)"));
            }
        } else {
            2.0
        };
        let dir_override = if let Some(val) = opts.get("direction") {
            if val.is_unit() {
                None
            } else {
                let s = val
                    .clone()
                    .into_string()
                    .map_err(|_| rhai_err("Invalid 'direction' option (expected string)"))?;
                match s.trim().to_ascii_lowercase().as_str() {
                    "tb" | "top-to-bottom" | "top_to_bottom" => Some(LayoutDirection::TopToBottom),
                    "lr" | "left-to-right" | "left_to_right" => Some(LayoutDirection::LeftToRight),
                    other => {
                        return Err(rhai_err(format!(
                            "Unsupported direction '{other}' (expected 'tb' or 'lr')"
                        )));
                    }
                }
            }
        } else {
            None
        };

        let (scope, view_kind, title) =
            resolve_view_scope(filtered_graph.as_ref(), view_query.as_deref()).map_err(rhai_err)?;
        let scene = build_scene_for_scope_with_direction(
            filtered_graph.as_ref(),
            &scope,
            view_kind,
            dir_override,
            title,
        );

        match format.trim().to_ascii_lowercase().as_str() {
            "svg" => Ok(Dynamic::from(export_svg(
                &scene,
                &SvgOptions {
                    theme,
                    ..SvgOptions::default()
                },
            ))),
            "mermaid" | "mmd" => Ok(Dynamic::from(export_mermaid(&scene))),
            "plantuml" | "puml" => Ok(Dynamic::from(export_plantuml(&scene))),
            "png" => {
                let bytes = export_png(
                    &scene,
                    &PngOptions {
                        theme,
                        scale,
                        ..PngOptions::default()
                    },
                )
                .map_err(rhai_err)?;
                to_dynamic(json!({
                    "format": "png",
                    "byte_len": bytes.len(),
                    "base64": encode_base64(&bytes),
                }))
                .map_err(|e| rhai_err(e.to_string()))
            }
            other => Err(rhai_err(format!(
                "Unsupported diagram format '{other}' (expected svg, png, plantuml, or mermaid)"
            ))),
        }
    }

    fn generate_document(
        &mut self,
        format: &str,
        opts: Option<Map>,
    ) -> Result<Dynamic, Box<EvalAltResult>> {
        let doc_fmt = syssur_docgen::DocOutputFormat::from_str_loose(format).ok_or_else(|| {
            rhai_err(format!(
                "Unsupported document format '{format}' (expected docx, pdf, html, or md)"
            ))
        })?;
        let mut preset = syssur_docgen::DocPreset::Sdd;
        let mut locale = syssur_docgen::DocLocale::EnUs;
        let mut title: Option<String> = None;
        if let Some(map) = opts {
            if let Some(p) = map.get("preset").and_then(|v| v.clone().into_string().ok()) {
                if let Some(parsed) = syssur_docgen::DocPreset::from_id(&p) {
                    preset = parsed;
                }
            }
            if let Some(l) = map.get("locale").and_then(|v| v.clone().into_string().ok()) {
                locale = syssur_docgen::DocLocale::from_code(&l);
            }
            if let Some(t) = map.get("title").and_then(|v| v.clone().into_string().ok()) {
                title = Some(t);
            }
        }
        let mut spec = syssur_docgen::DocumentSpec::from_preset(preset, "SysML v2 Model", locale);
        if let Some(t) = title {
            spec.title = t;
        }
        let st = self.state.lock().map_err(|_| rhai_err("state poisoned"))?;
        let filtered_graph =
            policy_filtered_graph(&st.files, &st.external_libraries, &st.graph, &*st.policy);
        let gen = syssur_docgen::generate_document(
            filtered_graph.as_ref(),
            &spec,
            doc_fmt,
            &syssur_docgen::GenerateAssets::default(),
        )
        .map_err(|e| rhai_err(e.to_string()))?;
        let payload = if matches!(
            doc_fmt,
            syssur_docgen::DocOutputFormat::Html | syssur_docgen::DocOutputFormat::Markdown
        ) {
            json!({
                "format": gen.format.extension(),
                "bytes": gen.bytes.len(),
                "content": String::from_utf8_lossy(&gen.bytes),
                "outline": gen.outline,
            })
        } else {
            json!({
                "format": gen.format.extension(),
                "bytes": gen.bytes.len(),
                "base64": encode_base64(&gen.bytes),
                "outline": gen.outline,
            })
        };
        to_dynamic(payload).map_err(|e| rhai_err(e.to_string()))
    }

    fn apply_command(&mut self, cmd_map: Map) -> Result<Dynamic, Box<EvalAltResult>> {
        let cmd = parse_command_from_rhai_map(cmd_map).map_err(rhai_err)?;
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        check_command_policy(&*st.policy, &st.graph, &cmd).map_err(rhai_err)?;

        let file = cmd.target_file().to_string();
        let before = st
            .files
            .get(&file)
            .cloned()
            .ok_or_else(|| rhai_err(format!("Target file '{file}' not found in workspace")))?;
        let edit = plan_text_edit(&cmd, &before).map_err(|e| rhai_err(e.to_string()))?;
        let after = apply_text_edit(&before, &edit);
        let diff = unified_diff(&file, &before, &after);

        st.files.insert(file.clone(), after);
        st.modified_files.insert(file.clone());
        st.dirty_graph = true;

        to_dynamic(json!({
            "summary": cmd.summary(),
            "file": file,
            "diff": diff,
        }))
        .map_err(|e| rhai_err(e.to_string()))
    }

    fn propose_edit(
        &mut self,
        file: &str,
        new_content: &str,
    ) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        if !st.files.contains_key(file) {
            return Err(rhai_err(format!(
                "File '{file}' not found (use syssur.create_file for new files)"
            )));
        }
        check_file_write_policy(&*st.policy, &st.graph, file).map_err(rhai_err)?;
        let before = st.files[file].clone();
        let diff = unified_diff(file, &before, new_content);
        st.files.insert(file.to_string(), new_content.to_string());
        st.modified_files.insert(file.to_string());
        st.dirty_graph = true;
        to_dynamic(json!({ "file": file, "diff": diff })).map_err(|e| rhai_err(e.to_string()))
    }

    fn create_file(&mut self, file: &str, content: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        st.policy
            .can_write(None, WriteScope::General)
            .map_err(rhai_err)?;
        let before = st.files.get(file).cloned().unwrap_or_default();
        let diff = unified_diff(file, &before, content);
        st.files.insert(file.to_string(), content.to_string());
        st.modified_files.insert(file.to_string());
        st.dirty_graph = true;
        to_dynamic(json!({ "file": file, "diff": diff })).map_err(|e| rhai_err(e.to_string()))
    }

    fn format_file(&mut self, file: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        if !st.files.contains_key(file) {
            return Err(rhai_err(format!("File '{file}' not found")));
        }
        check_file_write_policy(&*st.policy, &st.graph, file).map_err(rhai_err)?;
        let before = st.files[file].clone();
        let formatted = SysmlEngine::format_source(&before);
        let diff = unified_diff(file, &before, &formatted);
        if before != formatted {
            st.files.insert(file.to_string(), formatted);
            st.modified_files.insert(file.to_string());
            st.dirty_graph = true;
        }
        to_dynamic(json!({ "file": file, "diff": diff })).map_err(|e| rhai_err(e.to_string()))
    }

    fn diff(&self, baseline: &BTreeMap<String, String>) -> Array {
        let st = self.state.lock().expect("tx lock");
        let mut out = Array::new();
        for f in &st.modified_files {
            let before = baseline.get(f).map(String::as_str).unwrap_or("");
            let after = st.files.get(f).map(String::as_str).unwrap_or("");
            let udiff = unified_diff(f, before, after);
            if !udiff.is_empty() {
                if let Ok(d) = to_dynamic(json!({ "file": f, "unified_diff": udiff })) {
                    out.push(d);
                }
            }
        }
        out
    }
}

pub fn parse_command_from_rhai_map(cmd_map: Map) -> Result<SyssurCommand, String> {
    let val: Value =
        from_dynamic(&Dynamic::from(cmd_map)).map_err(|e| format!("Invalid command map: {e}"))?;
    parse_command_from_json(val)
}

pub fn parse_command_from_json(val: Value) -> Result<SyssurCommand, String> {
    if let Value::Object(mut obj) = val {
        if let Some(Value::String(kind)) = obj.remove("kind") {
            if !obj.contains_key("package") {
                if let Some(pkg_val) = obj.remove("pkg") {
                    obj.insert("package".to_string(), pkg_val);
                }
            }
            let wrapped = Value::Object({
                let mut m = serde_json::Map::new();
                m.insert(kind, Value::Object(obj));
                m
            });
            return serde_json::from_value::<SyssurCommand>(wrapped)
                .map_err(|e| format!("Invalid SyssurCommand fields: {e}"));
        }
        return serde_json::from_value::<SyssurCommand>(Value::Object(obj))
            .map_err(|e| format!("Invalid SyssurCommand JSON: {e}"));
    }
    Err("Expected a map/object describing SyssurCommand".to_string())
}

fn build_sandboxed_rhai_engine(
    limits: &CodeModeLimits,
    baseline_files: Arc<BTreeMap<String, String>>,
    logs: Arc<Mutex<Vec<String>>>,
) -> Engine {
    let mut engine = Engine::new();
    engine.set_max_operations(limits.max_operations);
    engine.set_max_call_levels(limits.max_call_levels);
    engine.set_max_expr_depths(limits.max_expr_depth, limits.max_expr_depth);
    engine.set_max_string_size(limits.max_string_size);
    engine.set_max_array_size(limits.max_array_size);
    engine.set_max_map_size(limits.max_map_size);
    engine.set_module_resolver(DummyModuleResolver::new());
    engine.disable_symbol("eval");

    let start = std::time::Instant::now();
    let timeout = std::time::Duration::from_millis(limits.timeout_ms);
    engine.on_progress(move |_ops| {
        if start.elapsed() > timeout {
            Some(Dynamic::from(format!(
                "Code Mode execution timed out after {}ms",
                timeout.as_millis()
            )))
        } else {
            None
        }
    });

    let print_logs = logs.clone();
    engine.on_print(move |s| {
        if let Ok(mut buf) = print_logs.lock() {
            buf.push(s.to_string());
        }
    });
    let debug_logs = logs;
    engine.on_debug(move |s, _src, _pos| {
        if let Ok(mut buf) = debug_logs.lock() {
            buf.push(format!("[debug] {s}"));
        }
    });

    engine
        .register_type_with_name::<SyssurApiHandle>("SyssurApi")
        .register_fn("list_files", |api: &mut SyssurApiHandle| api.list_files())
        .register_fn("list_packages", |api: &mut SyssurApiHandle| {
            api.list_packages()
        })
        .register_fn("get_source", |api: &mut SyssurApiHandle, file: &str| {
            api.get_source(file)
        })
        .register_fn("list_elements", |api: &mut SyssurApiHandle| {
            api.list_elements(None)
        })
        .register_fn("list_elements", |api: &mut SyssurApiHandle, kind: &str| {
            api.list_elements(Some(kind))
        })
        .register_fn("get_element", |api: &mut SyssurApiHandle, id: &str| {
            api.get_element(id)
        })
        .register_fn("get_diagnostics", |api: &mut SyssurApiHandle| {
            api.get_diagnostics()
        })
        .register_fn("query_traceability", |api: &mut SyssurApiHandle| {
            api.query_traceability(None)
        })
        .register_fn(
            "query_traceability",
            |api: &mut SyssurApiHandle, kind: &str| api.query_traceability(Some(kind)),
        )
        .register_fn("verify_constraints", |api: &mut SyssurApiHandle| {
            api.verify_constraints()
        })
        .register_fn(
            "impact_analysis",
            |api: &mut SyssurApiHandle, target: &str| api.impact_analysis(target, 4),
        )
        .register_fn(
            "impact_analysis",
            |api: &mut SyssurApiHandle, target: &str, depth: i64| {
                api.impact_analysis(target, depth)
            },
        )
        .register_fn(
            "export_interchange",
            |api: &mut SyssurApiHandle, format: &str| api.export_interchange(format),
        )
        .register_fn(
            "export_diagram",
            |api: &mut SyssurApiHandle, format: &str| api.export_diagram(format, None),
        )
        .register_fn(
            "export_diagram",
            |api: &mut SyssurApiHandle, format: &str, opts: Map| {
                api.export_diagram(format, Some(opts))
            },
        )
        .register_fn(
            "generate_document",
            |api: &mut SyssurApiHandle, format: &str| api.generate_document(format, None),
        )
        .register_fn(
            "generate_document",
            |api: &mut SyssurApiHandle, format: &str, opts: Map| {
                api.generate_document(format, Some(opts))
            },
        )
        .register_fn(
            "apply_command",
            |api: &mut SyssurApiHandle, cmd_map: Map| api.apply_command(cmd_map),
        )
        .register_fn(
            "propose_edit",
            |api: &mut SyssurApiHandle, file: &str, content: &str| api.propose_edit(file, content),
        )
        .register_fn(
            "create_file",
            |api: &mut SyssurApiHandle, file: &str, content: &str| api.create_file(file, content),
        )
        .register_fn("format_file", |api: &mut SyssurApiHandle, file: &str| {
            api.format_file(file)
        })
        .register_fn("diff", move |api: &mut SyssurApiHandle| {
            api.diff(&baseline_files)
        });

    engine
}

/// Executes a Rhai Code Mode script transactionally against `session`.
pub async fn execute_script(
    session: &mut WorkspaceSession,
    policy: Arc<dyn AccessPolicy>,
    code: &str,
    dry_run: bool,
    allow_errors: bool,
    limits: &CodeModeLimits,
) -> Result<ExecuteOutcome, String> {
    let baseline_files = Arc::new(session.files.clone());
    let before_graph = session.graph.clone();
    let tx_state = Arc::new(Mutex::new(TransactionState {
        files: session.files.clone(),
        external_libraries: session.external_libraries.clone(),
        graph: before_graph.clone(),
        dirty_graph: false,
        modified_files: BTreeSet::new(),
        policy: policy.clone(),
    }));
    let api_handle = SyssurApiHandle {
        state: tx_state.clone(),
    };
    let logs = Arc::new(Mutex::new(Vec::<String>::new()));
    let mut engine = build_sandboxed_rhai_engine(limits, baseline_files.clone(), logs.clone());
    let _sil_cap = syssur_sim::rhai_sil::register_sil_functions(&mut engine, before_graph.clone());

    let mut scope = Scope::new();
    scope.push("syssur", api_handle);

    let eval_res = engine.eval_with_scope::<Dynamic>(&mut scope, code);
    let captured_logs = logs.lock().map(|l| l.clone()).unwrap_or_default();

    let dyn_val = match eval_res {
        Ok(v) => v,
        Err(err) => {
            return Err(if captured_logs.is_empty() {
                format!("Rhai execution failed (rolled back): {err}")
            } else {
                format!(
                    "Rhai execution failed (rolled back): {err}\nLogs:\n{}",
                    captured_logs.join("\n")
                )
            });
        }
    };

    let json_val: Value =
        from_dynamic(&dyn_val).unwrap_or_else(|_| Value::String(dyn_val.to_string()));

    let (staged_files, modified_list, final_graph) = {
        let mut st = tx_state.lock().expect("tx lock");
        st.ensure_graph();
        let mods: Vec<String> = st.modified_files.iter().cloned().collect();
        (st.files.clone(), mods, st.graph.clone())
    };

    let mut diffs = Vec::new();
    for f in &modified_list {
        let before = baseline_files.get(f).map(String::as_str).unwrap_or("");
        let after = staged_files.get(f).map(String::as_str).unwrap_or("");
        let udiff = unified_diff(f, before, after);
        if !udiff.is_empty() {
            diffs.push(FileDiffEntry {
                file: f.clone(),
                unified_diff: udiff,
            });
        }
    }

    let diag_report = lint_report(&staged_files, &final_graph, &*policy, false);

    // Check if edits introduced new syntax/semantic errors in modified files or overall.
    let before_errs = before_graph
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, DiagnosticSeverity::Error))
        .count();
    let after_errs = final_graph
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, DiagnosticSeverity::Error))
        .count();
    let modified_set: BTreeSet<String> = modified_list.iter().cloned().collect();
    let errs_in_modified = final_graph
        .diagnostics
        .iter()
        .filter(|d| {
            matches!(d.severity, DiagnosticSeverity::Error) && modified_set.contains(&d.span.file)
        })
        .count();
    let before_errs_in_modified = before_graph
        .diagnostics
        .iter()
        .filter(|d| {
            matches!(d.severity, DiagnosticSeverity::Error) && modified_set.contains(&d.span.file)
        })
        .count();

    let introduced_errors = !modified_list.is_empty()
        && (errs_in_modified > before_errs_in_modified || after_errs > before_errs);

    if dry_run || modified_list.is_empty() {
        return Ok(ExecuteOutcome {
            committed: false,
            rolled_back: false,
            dry_run,
            value: json_val,
            logs: captured_logs,
            diffs,
            diagnostics: diag_report,
            error: None,
        });
    }

    if introduced_errors && !allow_errors {
        return Ok(ExecuteOutcome {
            committed: false,
            rolled_back: true,
            dry_run: false,
            value: json_val,
            logs: captured_logs,
            diffs,
            diagnostics: diag_report,
            error: Some(
                "Transaction rolled back because edits introduced SysML errors (pass allow_errors: true to override)"
                    .to_string(),
            ),
        });
    }

    session.commit_files(staged_files, &modified_list).await?;

    Ok(ExecuteOutcome {
        committed: true,
        rolled_back: false,
        dry_run: false,
        value: json_val,
        logs: captured_logs,
        diffs,
        diagnostics: diag_report,
        error: None,
    })
}

/// Searchable API catalog returned by MCP `search_api`.
pub fn search_api(query: Option<&str>) -> Value {
    let q = query
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let matches = |haystack: &str| -> bool {
        q.as_deref()
            .is_none_or(|needle| haystack.to_ascii_lowercase().contains(needle))
    };

    let all_methods = vec![
        json!({
            "signature": "syssur.list_files()",
            "returns": "Array<String>",
            "description": "Lists readable .sysml/.kerml file paths in the workspace.",
            "example": "syssur.list_files()"
        }),
        json!({
            "signature": "syssur.list_packages()",
            "returns": "Array<{ id, name, is_library, file, visibility }>",
            "description": "Lists SysML v2 packages visible under the active RBAC policy.",
            "example": "syssur.list_packages().filter(|p| !p.is_library)"
        }),
        json!({
            "signature": "syssur.get_source(file)",
            "returns": "String",
            "description": "Returns .sysml source for white-box packages or a public interface projection for black-box packages.",
            "example": "syssur.get_source(\"vehicle.sysml\")"
        }),
        json!({
            "signature": "syssur.list_elements([kind])",
            "returns": "Array<Object>",
            "description": "Lists elements; optional kind filter: part_def, port_def, part, requirement, view, action, state.",
            "example": "syssur.list_elements(\"part_def\").map(|d| d.id)"
        }),
        json!({
            "signature": "syssur.get_element(id)",
            "returns": "Object | ()",
            "description": "Fetches full semantic details for a qualified ElementId.",
            "example": "syssur.get_element(\"Rover::power\")"
        }),
        json!({
            "signature": "syssur.get_diagnostics()",
            "returns": "{ passed, error_count, warning_count, info_count, diagnostics }",
            "description": "Runs SysML v2 syntax and semantic validation diagnostics.",
            "example": "syssur.get_diagnostics()"
        }),
        json!({
            "signature": "syssur.query_traceability([kind])",
            "returns": "{ passed, total_requirements, satisfy_coverage_pct, verify_coverage_pct, uncovered_requirements, links }",
            "description": "Queries satisfy/verify/allocate/derivation/refinement traceability links and coverage.",
            "example": "syssur.query_traceability(\"satisfy\")"
        }),
        json!({
            "signature": "syssur.verify_constraints()",
            "returns": "{ passed, total, satisfied, violated, undecided, verdicts }",
            "description": "Evaluates SysML v2 constraints and requirements for satisfaction or violation.",
            "example": "syssur.verify_constraints()"
        }),
        json!({
            "signature": "syssur.impact_analysis(target, [max_depth])",
            "returns": "{ root, max_depth, upstream, downstream, affected_requirements, affected_views }",
            "description": "Computes transitive upstream/downstream impact graph from an ElementId or short name.",
            "example": "syssur.impact_analysis(\"Battery\", 4)"
        }),
        json!({
            "signature": "syssur.export_interchange(format)",
            "returns": "String",
            "description": "Exports visible workspace files as 'compact-json', 'full-json', 'xmi', 'rdf-turtle', or 'json-ld'.",
            "example": "syssur.export_interchange(\"compact-json\")"
        }),
        json!({
            "signature": "syssur.export_diagram(format, [opts])",
            "returns": "String (svg/mermaid/plantuml) or { format: \"png\", byte_len, base64 }",
            "description": "Renders a visible view or package as 'svg', 'png', 'plantuml', or 'mermaid'. Optional `opts` map accepts `{ view, theme: \"light\"|\"dark\", scale: 2.0, direction: \"tb\"|\"lr\" }`.",
            "example": "syssur.export_diagram(\"mermaid\", #{ view: \"RoverSystem\", direction: \"lr\" })"
        }),
        json!({
            "signature": "syssur.apply_command(cmd_map)",
            "returns": "{ summary, file, diff }",
            "description": "Executes a typed SyssurCommand atomically in the transaction. Pass #{ kind: \"Variant\", ...fields }. Use `pkg` (or quoted `\"package\"`) because `package` is a Rhai reserved keyword.",
            "example": "syssur.apply_command(#{ kind: \"CreatePartDef\", file: \"model.sysml\", pkg: \"Model\", name: \"Sensor\", specializes: () })"
        }),
        json!({
            "signature": "syssur.propose_edit(file, new_content)",
            "returns": "{ file, diff }",
            "description": "Replaces file content inside the transaction and stages unified diff.",
            "example": "syssur.propose_edit(\"model.sysml\", src)"
        }),
        json!({
            "signature": "syssur.create_file(file, content)",
            "returns": "{ file, diff }",
            "description": "Creates a new .sysml/.kerml file inside the transaction.",
            "example": "syssur.create_file(\"new_pkg.sysml\", \"package NewPkg {}\\n\")"
        }),
        json!({
            "signature": "syssur.format_file(file)",
            "returns": "{ file, diff }",
            "description": "Formats a .sysml file using SysmlEngine::format_source inside the transaction.",
            "example": "syssur.format_file(\"model.sysml\")"
        }),
        json!({
            "signature": "syssur.diff()",
            "returns": "Array<{ file, unified_diff }>",
            "description": "Returns all staged unified diffs modified so far in this script.",
            "example": "syssur.diff()"
        }),
    ];

    let all_commands = vec![
        json!({ "kind": "CreatePackage", "fields": ["file", "name"] }),
        json!({ "kind": "CreatePartDef", "fields": ["file", "package", "name", "specializes?"] }),
        json!({ "kind": "CreatePartUsage", "fields": ["file", "owner_def", "name", "type_def"] }),
        json!({ "kind": "CreatePort", "fields": ["file", "owner_def", "name", "port_def", "conjugated"] }),
        json!({ "kind": "CreateConnection", "fields": ["file", "owner_def", "source", "target"] }),
        json!({ "kind": "CreateInterface", "fields": ["file", "owner_def", "name", "interface_def", "source", "target"] }),
        json!({ "kind": "CreateRequirement", "fields": ["file", "package", "short_id?", "name", "doc", "is_usage"] }),
        json!({ "kind": "LinkSatisfy", "fields": ["file", "package", "requirement", "by_target"] }),
        json!({ "kind": "CreateView", "fields": ["file", "package", "name", "view_kind", "expose"] }),
        json!({ "kind": "ExposeInView", "fields": ["file", "view_name", "target_pattern"] }),
        json!({ "kind": "AddViewFilter", "fields": ["file", "view_name", "filter_expr"] }),
        json!({ "kind": "SetViewRendering", "fields": ["file", "view_name", "rendering?"] }),
        json!({ "kind": "SetViewLayout", "fields": ["file", "view_name", "layout_data?"] }),
        json!({ "kind": "AddViewSatisfyViewpoint", "fields": ["file", "view_name", "viewpoint"] }),
        json!({ "kind": "SetViewType", "fields": ["file", "view_name", "is_def", "base_view?"] }),
        json!({ "kind": "CreateAttribute", "fields": ["file", "owner_name", "name", "type_name?", "value_expr?"] }),
        json!({ "kind": "UpdateElementDoc", "fields": ["file", "element_name", "new_doc"] }),
        json!({ "kind": "RenameElement", "fields": ["file", "old_name", "new_name"] }),
        json!({ "kind": "DeleteElement", "fields": ["file", "kind_hint?", "name"] }),
        json!({ "kind": "SetDirection", "fields": ["file", "owner_name?", "element_name", "direction?"] }),
        json!({ "kind": "TogglePortConjugation", "fields": ["file", "owner_name?", "port_name"] }),
        json!({ "kind": "AddPackageImport", "fields": ["file", "package_name", "target", "is_private"] }),
    ];

    let methods: Vec<Value> = all_methods
        .into_iter()
        .filter(|v| matches(&v.to_string()))
        .collect();
    let commands: Vec<Value> = all_commands
        .into_iter()
        .filter(|v| matches(&v.to_string()))
        .collect();

    json!({
        "rhai_notes": {
            "map_syntax": "Use `#{ key: value }` for maps and `()` for null/None. Quote reserved keywords like `\"package\"` or use alias `pkg`.",
            "lambdas": "Use `.filter(|x| ...)` and `.map(|x| ...)` on arrays.",
            "transactions": "Mutations are staged in memory per execute() call and committed atomically only if the script succeeds without new SysML syntax errors.",
            "return_value": "The final expression of the script is returned as JSON."
        },
        "methods": methods,
        "commands": commands
    })
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}
