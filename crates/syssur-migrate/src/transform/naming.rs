use super::*;

pub(super) const RESERVED_KEYWORDS: &[&str] = &[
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

pub(super) fn is_valid_ident(s: &str) -> bool {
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

pub(super) fn sanitize_filename_stem(raw: &str) -> String {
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

pub(super) fn offset_to_line_col(src: &str, byte_offset: usize) -> (usize, usize) {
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

pub(super) fn format_multiplicity(lower: Option<&str>, upper: Option<&str>) -> String {
    match (lower, upper) {
        (None, None) => String::new(),
        (Some(l), None) => format!("[{l}]"),
        (None, Some(u)) => format!("[{u}]"),
        (Some(l), Some(u)) if l == u => format!("[{l}]"),
        (Some(l), Some(u)) => format!("[{l}..{u}]"),
    }
}

pub(super) fn is_requirement_el(el: &V1Element) -> bool {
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

pub(super) fn is_block_el(el: &V1Element) -> bool {
    el.kind == V1Kind::Class && el.has_stereotype("block")
}

pub(super) fn is_interface_block_el(el: &V1Element) -> bool {
    el.kind == V1Kind::Class && el.has_stereotype("interfaceblock")
}

pub(super) fn is_constraint_block_el(el: &V1Element) -> bool {
    el.kind == V1Kind::Class && el.has_stereotype("constraintblock")
}

pub(crate) fn is_testcase_el(el: &V1Element) -> bool {
    el.has_stereotype("testcase")
}

pub(super) fn is_value_type_el(el: &V1Element) -> bool {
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

pub(super) fn build_naming_table(v1: &V1Model, options: &MigrateOptions) -> NamingTable {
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
                | V1Kind::Association
                | V1Kind::AssociationClass
                | V1Kind::InformationItem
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
