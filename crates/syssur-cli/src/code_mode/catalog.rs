use super::*;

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
