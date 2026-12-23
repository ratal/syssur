use super::candidates::push_candidate;
use super::{CompletionItem, CompletionKind};

pub(super) fn push_general_keywords_and_snippets(out: &mut Vec<CompletionItem>) {
    const SNIPPETS: &[(&str, &str, &str)] = &[
        (
            "part def",
            "part def Name {\n    \n}",
            "Define a part block",
        ),
        (
            "part",
            "part name : Type;",
            "Instantiate a typed part usage",
        ),
        (
            "port def",
            "port def Name {\n    \n}",
            "Define a port interface",
        ),
        ("in port", "in port name : Type;", "Input port usage"),
        ("out port", "out port name : Type;", "Output port usage"),
        (
            "attribute",
            "attribute name : Real;",
            "Typed attribute usage",
        ),
        ("item def", "item def Name;", "Define an item type"),
        (
            "action def",
            "action def Name {\n    \n}",
            "Define an action",
        ),
        (
            "state def",
            "state def Name {\n    \n}",
            "Define a state machine",
        ),
        (
            "requirement def",
            "requirement def Name {\n    doc /* */\n}",
            "Define a requirement",
        ),
        (
            "requirement",
            "requirement name : ReqDef;",
            "Requirement usage",
        ),
        (
            "constraint def",
            "constraint def Name {\n    \n}",
            "Constraint definition",
        ),
        (
            "calc def",
            "calc def Name {\n    in x : Real;\n    return : Real;\n}",
            "Calculation definition",
        ),
        (
            "enum def",
            "enum def Name {\n    enum literal;\n}",
            "Enumeration definition",
        ),
        (
            "view",
            "view Name : StandardViewDefinitions::GeneralView {\n    expose *;\n}",
            "SysML v2 view usage",
        ),
        ("view def", "view def Name;", "SysML v2 view definition"),
        (
            "private import",
            "private import ScalarValues::*;",
            "Private namespace import",
        ),
        ("public import", "public import ", "Public namespace import"),
        ("package", "package Name {\n    \n}", "SysML v2 package"),
        (
            "connect ... to ...",
            "connect src to dst;",
            "Connect two features/ports",
        ),
        (
            "satisfy ... by ...",
            "satisfy req by impl;",
            "Requirement satisfaction link",
        ),
        (
            "verify ... by ...",
            "verify req by testCase;",
            "Requirement verification link",
        ),
        (
            "allocate ... to ...",
            "allocate source to target;",
            "Allocation link",
        ),
        (
            "doc /* ... */",
            "doc /* Documentation */",
            "Documentation block",
        ),
    ];
    for (label, insert_text, detail) in SNIPPETS {
        push_candidate(
            out,
            *label,
            *insert_text,
            CompletionKind::Snippet,
            Some((*detail).to_string()),
            None,
            3,
        );
    }

    const KEYWORDS: &[&str] = &[
        "about",
        "abstract",
        "accept",
        "action",
        "actor",
        "alias",
        "allocate",
        "analysis",
        "assert",
        "assign",
        "assume",
        "attribute",
        "bind",
        "calc",
        "case",
        "comment",
        "concern",
        "connect",
        "connection",
        "constraint",
        "decide",
        "def",
        "dependency",
        "derived",
        "doc",
        "else",
        "end",
        "entry",
        "enum",
        "exhibit",
        "exit",
        "expose",
        "filter",
        "first",
        "flow",
        "fork",
        "frame",
        "from",
        "if",
        "import",
        "in",
        "include",
        "individual",
        "inout",
        "interface",
        "item",
        "join",
        "merge",
        "message",
        "metadata",
        "namespace",
        "objective",
        "occurrence",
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
        "render",
        "rendering",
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
        "use",
        "variant",
        "variation",
        "verification",
        "verify",
        "via",
        "view",
        "viewpoint",
    ];
    for kw in KEYWORDS {
        push_candidate(
            out,
            *kw,
            *kw,
            CompletionKind::Keyword,
            Some("SysML v2 keyword".to_string()),
            None,
            5,
        );
    }
}

pub(super) fn match_score(label: &str, prefix: &str) -> Option<u8> {
    if prefix.is_empty() {
        return Some(1);
    }
    let label_lc = label.to_ascii_lowercase();
    let pref_lc = prefix.to_ascii_lowercase();
    if label_lc == pref_lc {
        Some(0)
    } else if label.starts_with(prefix) {
        Some(1)
    } else if label_lc.starts_with(&pref_lc) {
        Some(2)
    } else if label_lc.contains(&pref_lc) {
        Some(3)
    } else {
        // Ordered subsequence match for quick camelCase/acronym typing (e.g., `pd` -> `part def`)
        let mut chars = pref_lc.chars();
        let mut target = chars.next();
        for c in label_lc.chars() {
            if Some(c) == target {
                target = chars.next();
                if target.is_none() {
                    return Some(4);
                }
            }
        }
        None
    }
}
