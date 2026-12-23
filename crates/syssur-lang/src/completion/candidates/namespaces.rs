use super::*;

pub(crate) fn push_namespace_members(
    ns: &str,
    sources: &CandidateSources<'_>,
    out: &mut Vec<CompletionItem>,
) {
    let graph = sources.graph;
    let external_libs = sources.external_libs;
    let include_stdlib = sources.include_stdlib;
    let prefix = format!("{ns}::");

    // 1. Subpackages and definitions/usages in workspace graph
    for pkg in graph.packages.values() {
        if let Some(rest) = pkg.id.as_str().strip_prefix(&prefix) {
            if !rest.is_empty() && !rest.contains("::") {
                push_candidate(
                    out,
                    rest,
                    rest,
                    CompletionKind::Package,
                    Some(format!("package {}", pkg.id.as_str())),
                    None,
                    1,
                );
            }
        }
    }

    let mut push_if_direct = |id: &ElementId, name: &str, kind: CompletionKind, detail: &str| {
        if let Some(rest) = id.as_str().strip_prefix(&prefix) {
            if !rest.is_empty() && !rest.contains("::") {
                push_candidate(out, name, name, kind, Some(detail.to_string()), None, 1);
            }
        }
    };

    for pd in graph.part_defs.values() {
        push_if_direct(&pd.id, &pd.name, CompletionKind::Definition, "part def");
    }
    for port in graph.port_defs.values() {
        push_if_direct(&port.id, &port.name, CompletionKind::Definition, "port def");
    }
    for pu in graph.top_level_parts.values() {
        push_if_direct(&pu.id, &pu.name, CompletionKind::Usage, "part");
    }
    for act in graph.actions.values() {
        let k = if act.is_def {
            CompletionKind::Definition
        } else {
            CompletionKind::Usage
        };
        push_if_direct(
            &act.id,
            &act.name,
            k,
            if act.is_def { "action def" } else { "action" },
        );
    }
    for st in graph.states.values() {
        let k = if st.is_def {
            CompletionKind::Definition
        } else {
            CompletionKind::Usage
        };
        push_if_direct(
            &st.id,
            &st.name,
            k,
            if st.is_def { "state def" } else { "state" },
        );
    }
    for req in graph.requirements.values() {
        push_if_direct(
            &req.id,
            &req.name,
            CompletionKind::Definition,
            "requirement",
        );
    }
    for view in graph.views.values() {
        push_if_direct(
            &view.id,
            &view.name,
            if view.is_usage {
                CompletionKind::Usage
            } else {
                CompletionKind::Definition
            },
            if view.is_usage { "view" } else { "view def" },
        );
    }
    for elem in graph.generic_elements.values() {
        push_if_direct(
            &elem.id,
            &elem.name,
            if elem.is_def {
                CompletionKind::Definition
            } else {
                CompletionKind::Usage
            },
            &format!("{:?}", elem.kind),
        );
    }

    // 2. Embedded OMG SysML v2 Standard Library
    if include_stdlib {
        for (pkg, syms) in cached_stdlib_symbols() {
            if pkg == ns || pkg.ends_with(&format!("::{ns}")) {
                for sym in syms {
                    let kind = if sym.kind.contains("package") {
                        CompletionKind::Package
                    } else {
                        CompletionKind::Stdlib
                    };
                    push_candidate(
                        out,
                        sym.name.clone(),
                        sym.name.clone(),
                        kind,
                        Some(format!("{pkg} — {}", sym.kind)),
                        sym.doc.clone(),
                        2,
                    );
                }
            }
        }
    }

    // 3. Mounted external libraries
    for (lib_name, syms) in external_libs {
        for sym in syms {
            if sym.qualified_name.starts_with(&prefix) {
                let member = &sym.qualified_name[prefix.len()..];
                if !member.is_empty() && !member.contains("::") {
                    push_candidate(
                        out,
                        member,
                        member,
                        CompletionKind::Library,
                        Some(format!("{lib_name} — {}", sym.kind)),
                        sym.doc.clone(),
                        2,
                    );
                }
            } else if lib_name == ns && !sym.name.is_empty() {
                push_candidate(
                    out,
                    sym.name.clone(),
                    sym.name.clone(),
                    CompletionKind::Library,
                    Some(format!("{lib_name} — {}", sym.kind)),
                    sym.doc.clone(),
                    2,
                );
            }
        }
    }

    // `::*` wildcard import convenience when inside or starting namespace member list
    push_candidate(
        out,
        "*",
        "*",
        CompletionKind::Keyword,
        Some(format!("Import all members of {ns}")),
        None,
        8,
    );
}
