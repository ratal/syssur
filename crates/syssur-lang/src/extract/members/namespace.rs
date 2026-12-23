use super::*;

pub(super) fn extract_package(ctx: &mut MemberContext<'_>, kind: &MemberKind, span: Span) {
    let MemberKind::Package(pkg) = kind else {
        return;
    };
    let MemberContext {
        file, scope, graph, ..
    } = ctx;
    let name = pkg
        .id
        .name
        .as_ref()
        .or(pkg.id.short_name.as_ref())
        .map(|n| n.value.clone())
        .unwrap_or_else(|| "<anonymous>".to_string());
    let pkg_id = match scope {
        Some(parent) => parent.child(&name),
        None => ElementId::new(&name),
    };

    let mut imports = Vec::new();
    let mut import_entries = Vec::new();
    let mut filter_exprs = Vec::new();
    if let Some(body) = &pkg.body {
        for child in body {
            match &child.kind {
                MemberKind::Import(imp) => {
                    let target_raw = imp.target.to_display_string();
                    let mut target = target_raw.clone();
                    if imp.is_recursive {
                        target.push_str("::**");
                    } else if imp.is_namespace {
                        target.push_str("::*");
                    }
                    let imp_filters: Vec<FilterExpr> =
                        imp.filters.iter().map(expr_to_filter_expr).collect();
                    if !imp_filters.is_empty() {
                        let rendered_filters: Vec<String> =
                            imp.filters.iter().map(format_expr).collect();
                        target.push('[');
                        target.push_str(&rendered_filters.join("]["));
                        target.push(']');
                    }
                    imports.push(target);
                    import_entries.push(PackageImport {
                        target: target_raw,
                        is_private: matches!(child.visibility, Some(Visibility::Private)),
                        is_namespace: imp.is_namespace,
                        is_recursive: imp.is_recursive,
                        filter_exprs: imp_filters,
                    });
                }
                MemberKind::Filter(expr) => {
                    filter_exprs.push(expr_to_filter_expr(expr));
                }
                _ => {}
            }
        }
        extract_members(file, Some(&pkg_id), None, body, graph);
    }

    extract_prefix_metadata(&pkg.metadata, &pkg_id, &span, graph);
    graph.packages.insert(
        pkg_id.clone(),
        PackageNode {
            id: pkg_id,
            name,
            is_library: pkg.is_library,
            is_standard: pkg.is_standard,
            imports,
            import_entries,
            filter_exprs,
            filtered_members: Vec::new(),
            span,
        },
    );
}

pub(super) fn extract_dependency(ctx: &mut MemberContext<'_>, kind: &MemberKind, span: Span) {
    let MemberKind::Dependency(dep) = kind else {
        return;
    };
    let MemberContext { scope, graph, .. } = ctx;
    let owner = scope.cloned().unwrap_or_else(|| ElementId::new(""));
    let name = dep
        .id
        .name
        .as_ref()
        .or(dep.id.short_name.as_ref())
        .map(|n| n.value.clone());
    let is_refinement = dep.metadata.iter().any(|m| {
        let s = m.to_display_string();
        s.rsplit("::")
            .next()
            .unwrap_or(&s)
            .eq_ignore_ascii_case("refinement")
    });
    let dep_kind = if is_refinement {
        RelationshipKind::Refinement
    } else {
        RelationshipKind::Dependency
    };
    for client in &dep.clients {
        for supplier in &dep.suppliers {
            let id = owner.child(name.as_deref().unwrap_or("dep"));
            extract_prefix_metadata(&dep.metadata, &id, &span, graph);
            graph.connections.push(ConnectionEdge {
                id,
                name: name.clone(),
                kind: dep_kind,
                interface_def: None,
                owner_scope: owner.clone(),
                source_path: client.to_display_string(),
                target_path: supplier.to_display_string(),
                end_labels: None,
                is_definition: false,
                span: span.clone(),
            });
        }
    }
}
