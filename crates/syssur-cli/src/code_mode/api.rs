use super::*;

impl SyssurApiHandle {
    pub(super) fn list_files(&mut self) -> Array {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        st.files
            .keys()
            .filter(|f| file_read_visibility(&*st.policy, &st.graph, f).is_ok())
            .cloned()
            .map(Dynamic::from)
            .collect()
    }

    pub(super) fn list_packages(&mut self) -> Array {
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

    pub(super) fn get_source(&mut self, file: &str) -> Result<String, Box<EvalAltResult>> {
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

    pub(super) fn list_elements(&mut self, kind_filter: Option<&str>) -> Array {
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

    pub(super) fn get_element(&mut self, id: &str) -> Result<Dynamic, Box<EvalAltResult>> {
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

    pub(super) fn get_diagnostics(&mut self) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        let rep = lint_report(&st.files, &st.graph, &*st.policy, false);
        to_dynamic(&rep).map_err(|e| rhai_err(e.to_string()))
    }

    pub(super) fn query_traceability(
        &mut self,
        filter_kind: Option<&str>,
    ) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        let rep = traceability_report(&st.graph, &*st.policy, filter_kind, None, None);
        to_dynamic(&rep).map_err(|e| rhai_err(e.to_string()))
    }

    pub(super) fn verify_constraints(&mut self) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_graph();
        let rep = verify_report(&st.files, &st.graph, &*st.policy, false);
        to_dynamic(&rep).map_err(|e| rhai_err(e.to_string()))
    }

    pub(super) fn impact_analysis(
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

    pub(super) fn export_interchange(
        &mut self,
        format: &str,
    ) -> Result<String, Box<EvalAltResult>> {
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

    pub(super) fn export_diagram(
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

    pub(super) fn generate_document(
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

    pub(super) fn apply_command(&mut self, cmd_map: Map) -> Result<Dynamic, Box<EvalAltResult>> {
        let cmd = parse_command_from_rhai_map(cmd_map).map_err(rhai_err)?;
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_policy_graph();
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

    pub(super) fn propose_edit(
        &mut self,
        file: &str,
        new_content: &str,
    ) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_policy_graph();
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

    pub(super) fn create_file(
        &mut self,
        file: &str,
        content: &str,
    ) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_policy_graph();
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

    pub(super) fn format_file(&mut self, file: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut st = self.state.lock().expect("tx lock");
        st.ensure_policy_graph();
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

    pub(super) fn diff(&self, baseline: &BTreeMap<String, String>) -> Array {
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
