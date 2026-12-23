use super::*;

pub(crate) fn push_graph_definitions(graph: &DefinitionGraph, out: &mut Vec<CompletionItem>) {
    for pd in graph.part_defs.values() {
        push_candidate(
            out,
            pd.name.clone(),
            pd.name.clone(),
            CompletionKind::Definition,
            Some(format!("part def ({})", pd.id.as_str())),
            None,
            1,
        );
    }
    for port_def in graph.port_defs.values() {
        push_candidate(
            out,
            port_def.name.clone(),
            port_def.name.clone(),
            CompletionKind::Definition,
            Some(format!("port def ({})", port_def.id.as_str())),
            None,
            1,
        );
    }
    for act in graph.actions.values().filter(|a| a.is_def) {
        push_candidate(
            out,
            act.name.clone(),
            act.name.clone(),
            CompletionKind::Definition,
            Some(format!("action def ({})", act.id.as_str())),
            None,
            1,
        );
    }
    for st in graph.states.values().filter(|s| s.is_def) {
        push_candidate(
            out,
            st.name.clone(),
            st.name.clone(),
            CompletionKind::Definition,
            Some(format!("state def ({})", st.id.as_str())),
            None,
            1,
        );
    }
    for req in graph.requirements.values() {
        push_candidate(
            out,
            req.name.clone(),
            req.name.clone(),
            CompletionKind::Definition,
            Some(format!("requirement ({})", req.id.as_str())),
            None,
            2,
        );
    }
    for view in graph.views.values().filter(|v| !v.is_usage) {
        push_candidate(
            out,
            view.name.clone(),
            view.name.clone(),
            CompletionKind::Definition,
            Some(format!("view def ({})", view.id.as_str())),
            None,
            2,
        );
    }
    for elem in graph.generic_elements.values().filter(|e| e.is_def) {
        push_candidate(
            out,
            elem.name.clone(),
            elem.name.clone(),
            CompletionKind::Definition,
            Some(format!("{:?} def ({})", elem.kind, elem.id.as_str())),
            elem.doc.clone(),
            2,
        );
    }
}

pub(crate) fn push_stdlib_types(out: &mut Vec<CompletionItem>) {
    for (scalar, doc) in [
        ("ScalarValues::Real", "IEEE 64-bit real scalar"),
        ("ScalarValues::Integer", "Signed integer scalar"),
        ("ScalarValues::Natural", "Non-negative integer scalar"),
        ("ScalarValues::Positive", "Positive integer scalar"),
        ("ScalarValues::Boolean", "Logical true/false scalar"),
        ("ScalarValues::String", "UTF-8 string scalar"),
        ("Real", "ScalarValues::Real"),
        ("Integer", "ScalarValues::Integer"),
        ("Boolean", "ScalarValues::Boolean"),
        ("String", "ScalarValues::String"),
    ] {
        push_candidate(
            out,
            scalar,
            scalar,
            CompletionKind::Stdlib,
            Some("SysML v2 ScalarValues".to_string()),
            Some(doc.to_string()),
            3,
        );
    }
    for (pkg, syms) in cached_stdlib_symbols() {
        if !matches!(
            pkg.as_str(),
            "ScalarValues" | "ISQ" | "ISQBase" | "SI" | "SysML" | "Ports" | "Items" | "Parts"
        ) {
            continue;
        }
        for s in syms
            .iter()
            .filter(|s| {
                s.kind.contains("def")
                    || matches!(
                        s.kind.as_str(),
                        "datatype" | "class" | "struct" | "classifier"
                    )
            })
            .take(40)
        {
            let label = format!("{pkg}::{}", s.name);
            push_candidate(
                out,
                label.clone(),
                label,
                CompletionKind::Stdlib,
                Some(s.kind.clone()),
                s.doc.clone(),
                4,
            );
        }
    }
}
