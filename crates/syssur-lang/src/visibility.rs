//! Package visibility analysis, Black-Box public-interface projection,
//! policy-filtered `DefinitionGraph` construction, and verification-only diff checks.
//!
//! Shared identically across `syssur-server`, `syssur-cli`/`syssur-mcp`, and WASM targets.

use crate::SysmlEngine;
use std::borrow::Cow;
use std::collections::BTreeMap;
use syssur_model::policy::{AccessPolicy, PackageVisibility};
use syssur_model::{DefinitionGraph, ElementId, PortDirection};

/// Result of projecting a single `.sysml` file through an [`AccessPolicy`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileProjection {
    /// Full canonical source is visible.
    WhiteBox,
    /// Only sanitized public interfaces (`part def`, `port def`, `interface def`, public ports)
    /// are exposed as read-only content.
    BlackBox(String),
    /// Every package in the file is denied; the file must be completely hidden.
    Deny,
}

/// Extracts the deepest known package identifier from an element ID (`A::B::c` -> `A::B` or `A`).
pub fn package_for_element_id(graph: &DefinitionGraph, id_or_name: &str) -> Option<String> {
    if graph.packages.keys().any(|p| p.as_str() == id_or_name) {
        return Some(id_or_name.to_string());
    }
    if let Some((head, _)) = id_or_name.split_once("::") {
        let mut cur = id_or_name;
        while let Some((prefix, _)) = cur.rsplit_once("::") {
            if graph.packages.keys().any(|p| p.as_str() == prefix) {
                return Some(prefix.to_string());
            }
            cur = prefix;
        }
        return Some(head.to_string());
    }
    None
}

/// Lists packages declared inside a specific workspace file.
pub fn packages_in_file(graph: &DefinitionGraph, file: &str) -> Vec<String> {
    graph
        .packages
        .values()
        .filter(|p| p.span.file == file)
        .map(|p| p.id.as_str().to_string())
        .collect()
}

/// Checks whether the active policy permits reading raw source of `file`.
///
/// Returns `Ok(PackageVisibility::BlackBox)` whenever at least one package in the file is
/// `BlackBox` OR whenever the file mixes visible packages with one or more `Deny` packages
/// (so denied packages in the same file are never leaked raw).
pub fn file_read_visibility(
    policy: &dyn AccessPolicy,
    graph: &DefinitionGraph,
    file: &str,
) -> Result<PackageVisibility, String> {
    let pkgs = packages_in_file(graph, file);
    if pkgs.is_empty() {
        return Ok(PackageVisibility::WhiteBox);
    }
    let mut has_black_box = false;
    let mut visible_count = 0usize;
    for p in &pkgs {
        match policy.package_visibility(p) {
            PackageVisibility::WhiteBox => visible_count += 1,
            PackageVisibility::BlackBox => {
                visible_count += 1;
                has_black_box = true;
            }
            PackageVisibility::Deny => {}
        }
    }
    if visible_count == 0 {
        return Err(format!(
            "Permission denied: all packages in '{file}' are hidden by policy"
        ));
    }
    if has_black_box || visible_count < pkgs.len() {
        Ok(PackageVisibility::BlackBox)
    } else {
        Ok(PackageVisibility::WhiteBox)
    }
}

/// Synthesizes a read-only Black-Box public interface summary for `pkg_id`, exposing
/// `part def` signatures, public ports, `port def`s, `interface def`s, and top-level requirement names
/// while stripping all internal parts, private attributes, actions, and implementations.
pub fn black_box_package_summary(graph: &DefinitionGraph, pkg_id: &str) -> String {
    let prefix = format!("{pkg_id}::");
    let in_pkg = |id: &ElementId| -> bool {
        let s = id.as_str();
        s == pkg_id || (s.starts_with(&prefix) && !s[prefix.len()..].contains("::"))
    };

    let mut out = format!("// [BLACK-BOX INTERFACE PROJECTION] package {pkg_id}\n");
    out.push_str(&format!("package {pkg_id} {{\n"));

    for pd in graph.part_defs.values().filter(|d| in_pkg(&d.id)) {
        let spec = if pd.specializes.is_empty() {
            String::new()
        } else {
            let bases: Vec<_> = pd.specializes.iter().map(|s| s.as_str()).collect();
            format!(" :> {}", bases.join(", "))
        };
        if pd.ports.is_empty() {
            out.push_str(&format!("    part def {}{};\n", pd.name, spec));
        } else {
            out.push_str(&format!("    part def {}{} {{\n", pd.name, spec));
            for p in &pd.ports {
                let dir = match p.explicit_direction {
                    Some(PortDirection::In) => "in ",
                    Some(PortDirection::Out) => "out ",
                    Some(PortDirection::InOut) => "inout ",
                    None => "",
                };
                let ty = match (&p.port_def, p.is_conjugated) {
                    (Some(d), true) => format!(" : ~{}", d.as_str()),
                    (Some(d), false) => format!(" : {}", d.as_str()),
                    (None, _) => String::new(),
                };
                out.push_str(&format!("        {dir}port {}{ty};\n", p.name));
            }
            out.push_str("    }\n");
        }
    }

    for port_def in graph.port_defs.values().filter(|p| in_pkg(&p.id)) {
        out.push_str(&format!("    port def {};\n", port_def.name));
    }

    for iface in graph.generic_elements.values().filter(|e| {
        in_pkg(&e.id) && e.is_def && matches!(e.kind, syssur_model::SysmlElementKind::Interface)
    }) {
        out.push_str(&format!("    interface def {};\n", iface.name));
    }

    for req in graph.requirements.values().filter(|r| in_pkg(&r.id)) {
        let kw = if req.is_usage {
            "requirement"
        } else {
            "requirement def"
        };
        out.push_str(&format!("    {kw} {};\n", req.name));
    }

    out.push_str("}\n");
    out
}

/// Projects a single workspace file according to `policy`.
pub fn project_file_for_policy(
    graph: &DefinitionGraph,
    file: &str,
    policy: &dyn AccessPolicy,
) -> FileProjection {
    match file_read_visibility(policy, graph, file) {
        Ok(PackageVisibility::WhiteBox) => FileProjection::WhiteBox,
        Ok(PackageVisibility::BlackBox) => {
            let mut combined = String::new();
            for pkg_id in packages_in_file(graph, file) {
                let vis = policy.package_visibility(&pkg_id);
                if vis == PackageVisibility::WhiteBox || vis == PackageVisibility::BlackBox {
                    combined.push_str(&black_box_package_summary(graph, &pkg_id));
                    combined.push('\n');
                }
            }
            FileProjection::BlackBox(combined)
        }
        Ok(PackageVisibility::Deny) | Err(_) => FileProjection::Deny,
    }
}

/// Builds a policy-filtered `DefinitionGraph` (black-boxing restricted packages to their
/// public interfaces and completely omitting denied packages).
pub fn policy_filtered_graph<'a>(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
    graph: &'a DefinitionGraph,
    policy: &dyn AccessPolicy,
) -> Cow<'a, DefinitionGraph> {
    let mut all_white_box = true;
    let mut filtered_files = BTreeMap::new();
    for (file, content) in files {
        match project_file_for_policy(graph, file, policy) {
            FileProjection::WhiteBox => {
                filtered_files.insert(file.clone(), content.clone());
            }
            FileProjection::BlackBox(summary) => {
                all_white_box = false;
                filtered_files.insert(file.clone(), summary);
            }
            FileProjection::Deny => {
                all_white_box = false;
            }
        }
    }
    if all_white_box {
        Cow::Borrowed(graph)
    } else {
        Cow::Owned(
            SysmlEngine::parse_workspace_with_libraries(&filtered_files, external_libraries).graph,
        )
    }
}

/// Returns `true` when changing `file` from `old_content` to `new_content` leaves all
/// non-verification architectural definitions (parts, ports, interfaces, connections,
/// actions, states, constraints) structurally unchanged, allowing only requirement,
/// verification, satisfy/verify traceability, and comment edits (`Role::Verifier`).
pub fn is_verification_only_diff(file: &str, old_content: &str, new_content: &str) -> bool {
    let mut before_map = BTreeMap::new();
    before_map.insert(file.to_string(), old_content.to_string());
    let mut after_map = BTreeMap::new();
    after_map.insert(file.to_string(), new_content.to_string());

    let before = SysmlEngine::parse_workspace(&before_map);
    let after = SysmlEngine::parse_workspace(&after_map);

    if after.graph.diagnostics.iter().any(|d| {
        matches!(d.severity, syssur_model::DiagnosticSeverity::Error) && d.span.file == file
    }) {
        return false;
    }

    architecture_signature(&before.graph) == architecture_signature(&after.graph)
}

#[derive(PartialEq, Eq)]
struct PartDefSig {
    id: String,
    ports: Vec<String>,
    parts: Vec<String>,
    attrs: Vec<String>,
}

#[derive(PartialEq, Eq)]
struct ArchSig {
    part_defs: Vec<PartDefSig>,
    port_defs: Vec<String>,
    top_level_parts: Vec<(String, Option<String>)>,
    connections: Vec<(String, String, String)>,
    actions: Vec<String>,
    states: Vec<String>,
    non_verif_generics: Vec<(String, String)>,
}

fn architecture_signature(g: &DefinitionGraph) -> ArchSig {
    let part_defs = g
        .part_defs
        .values()
        .map(|pd| {
            let ports = pd
                .ports
                .iter()
                .map(|p| format!("{}:{:?}:{:?}", p.name, p.explicit_direction, p.port_def))
                .collect();
            let parts = pd
                .parts
                .iter()
                .map(|p| format!("{}:{:?}", p.name, p.type_def))
                .collect();
            let attrs = pd.attributes.clone();
            PartDefSig {
                id: pd.id.as_str().to_string(),
                ports,
                parts,
                attrs,
            }
        })
        .collect();
    let port_defs = g.port_defs.keys().map(|k| k.as_str().to_string()).collect();
    let top_level_parts = g
        .top_level_parts
        .values()
        .map(|p| {
            (
                p.id.as_str().to_string(),
                p.type_def.as_ref().map(|t| t.as_str().to_string()),
            )
        })
        .collect();
    let connections = g
        .connections
        .iter()
        .map(|c| {
            (
                c.name.clone().unwrap_or_default(),
                c.source_path.clone(),
                c.target_path.clone(),
            )
        })
        .collect();
    let actions = g.actions.keys().map(|k| k.as_str().to_string()).collect();
    let states = g.states.keys().map(|k| k.as_str().to_string()).collect();
    let non_verif_generics = g
        .generic_elements
        .values()
        .filter(|e| {
            !matches!(
                e.kind,
                syssur_model::SysmlElementKind::VerificationCase
                    | syssur_model::SysmlElementKind::Comment
            )
        })
        .map(|e| (e.id.as_str().to_string(), format!("{:?}", e.kind)))
        .collect();
    ArchSig {
        part_defs,
        port_defs,
        top_level_parts,
        connections,
        actions,
        states,
        non_verif_generics,
    }
}
