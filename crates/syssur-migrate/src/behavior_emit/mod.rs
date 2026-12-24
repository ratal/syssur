//! OMG SysML v2.1 Part 2b behavioral emitters:
//! - `uml:StateMachine` -> `state def` (regions, parallel regions, states, pseudostates,
//!   entry/do/exit actions, transitions with accept/if/do/then, and auto-synthesized signals)
//! - `uml:Activity` -> `action def` / `verification def` (parameters, action nodes,
//!   start/done/fork/join/decide/merge, ControlFlow, ObjectFlow, ActivityPartition)
//! - `uml:Interaction` -> `occurrence def` (lifelines, ordered event occurrences,
//!   messages, CombinedFragment)
//! - `uml:Operation` -> typed `action` with `in`/`out`/`inout`/`return` parameters
//! - `uml:UseCase` -> `use case def` with `actor`, `include use case`, and `extend`

use crate::report::MigrationVerdict;
use crate::transform::{escape_block_comment, format_v2_name, is_testcase_el, EmitCtx};
use crate::v1_ir::{V1Element, V1Kind};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

mod activity;
mod interaction;
mod state_machine;

pub(crate) use self::activity::emit_activity;
use self::interaction::unique_name;
pub(crate) use self::interaction::{emit_interaction, emit_operation, emit_use_case};
pub(crate) use self::state_machine::emit_state_machine;
use self::state_machine::resolve_trigger_signal;

/// Checks whether a UML guard expression is safe to emit directly in SysML v2 `if <guard>`
/// syntax (simple boolean/comparison expression with valid tokens, no unparsed prose).
pub(crate) fn sanitize_guard_expr(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("else") {
        return None;
    }
    if trimmed.contains(';')
        || trimmed.contains('{')
        || trimmed.contains('}')
        || trimmed.contains('\n')
        || trimmed.contains("->")
        || trimmed.contains('|')
    {
        return None;
    }
    // Reject obvious multi-word prose sentences (two consecutive identifier words without operator).
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    let is_word = |w: &str| {
        !w.is_empty()
            && w.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
            && !matches!(
                w,
                "and" | "or" | "not" | "xor" | "implies" | "true" | "false"
            )
    };
    for pair in words.windows(2) {
        if is_word(pair[0]) && is_word(pair[1]) {
            return None;
        }
    }
    // Normalize single `=` (not `==`, `!=`, `<=`, `>=`) to `==` for SysML v2 boolean equality.
    let mut normalized = String::with_capacity(trimmed.len() + 4);
    let chars: Vec<char> = trimmed.chars().collect();
    for i in 0..chars.len() {
        let c = chars[i];
        if c == '<' && chars.get(i + 1) == Some(&'>') {
            normalized.push('!');
            continue;
        }
        if c == '>' && i.checked_sub(1).and_then(|p| chars.get(p)) == Some(&'<') {
            normalized.push('=');
            continue;
        }
        if c == '=' {
            let prev = i.checked_sub(1).and_then(|p| chars.get(p).copied());
            let next = chars.get(i + 1).copied();
            if !matches!(prev, Some('=' | '!' | '<' | '>')) && next != Some('=') {
                normalized.push_str("==");
                continue;
            }
        }
        normalized.push(c);
    }
    Some(normalized)
}

/// Collects simple identifier references inside a guard expression so undeclared guard variables
/// can be declared locally as attributes and avoid unresolved-reference warnings.
pub(super) fn collect_guard_identifiers(expr: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in expr.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else {
            if !cur.is_empty() {
                push_if_var(&cur, &mut out);
                cur.clear();
            }
        }
    }
    if !cur.is_empty() {
        push_if_var(&cur, &mut out);
    }
    out
}

pub(super) fn push_if_var(tok: &str, out: &mut Vec<String>) {
    let Some(first) = tok.chars().next() else {
        return;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return;
    }
    if matches!(
        tok,
        "true" | "false" | "null" | "and" | "or" | "not" | "xor" | "implies"
    ) {
        return;
    }
    if !out.iter().any(|s| s == tok) {
        out.push(tok.to_string());
    }
}

pub(super) fn sanitize_signal_ident(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strip trailing call parens like `start()` -> `start`
    let base = trimmed.split('(').next().unwrap_or(trimmed).trim();
    if base.is_empty() {
        return None;
    }
    Some(format_v2_name(base))
}

pub(super) fn sanitize_behavior_action_name(raw: &str, fallback: &str) -> (String, Option<String>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (fallback.to_string(), None);
    }
    // If it looks like a short identifier/label without statement syntax, use it as the action name.
    if !trimmed.contains(';')
        && !trimmed.contains('\n')
        && !trimmed.contains('=')
        && !trimmed.contains('(')
        && trimmed.len() <= 48
    {
        (format_v2_name(trimmed), None)
    } else {
        (fallback.to_string(), Some(escape_block_comment(trimmed)))
    }
}

// ============================================================================
// 1. StateMachine -> `state def`
// ============================================================================
