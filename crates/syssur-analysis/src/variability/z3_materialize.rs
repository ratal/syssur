use super::*;

// ---------------------------------------------------------------------------
// Native Z3 / sysmlv2-solve Verification Bridge
// ---------------------------------------------------------------------------

/// Verifies a configuration using `sysmlv2-solve` + Z3 (when installed on PATH)
/// over a synthesized SysML v2 constraint model, combined with our exact CSP/SAT check.
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_configuration_with_z3(
    model: &VariabilityModel,
    selections: &BTreeMap<String, String>,
) -> Z3VariabilityCheckResult {
    let csp = evaluate_configuration(model, selections);
    let synth_src = synthesize_variability_smt_sysml(model, selections);
    let mut files = BTreeMap::new();
    files.insert("_variability_z3.sysml".to_string(), synth_src);
    let smt = crate::eval::verify_workspace_with_solver(&files, &BTreeMap::new(), true);

    let smt_violated = smt.violated > 0;
    let sat_status = if !csp.is_consistent || smt_violated {
        "UNSAT".to_string()
    } else if smt.z3_available {
        "SAT (Z3 Verified)".to_string()
    } else {
        "SAT (CSP/Interval Verified)".to_string()
    };

    let mut unsat_reasons = csp.unsat_core.clone();
    if smt_violated {
        for c in &smt.constraints {
            if c.eval_status == "Violated"
                || c.smt_status
                    .as_deref()
                    .is_some_and(|s| s.contains("Violated"))
            {
                unsat_reasons.push(format!("SMT violated: {}", c.name));
            }
        }
    }

    Z3VariabilityCheckResult {
        z3_available: smt.z3_available,
        engine: if smt.z3_available {
            smt.engine.clone()
        } else {
            "Embedded Backtracking CSP/SAT + sysmlv2-solve Interval".to_string()
        },
        z3_version: smt.z3_version.clone(),
        sat_status,
        witness: csp.witness_completion,
        unsat_reasons,
        smt_report: Some(smt),
    }
}

/// Synthesizes a valid SysML v2 constraint package encoding discrete variation points
/// as `Integer` domain indices (`1..=N`) for `sysmlv2-solve` and Z3.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn synthesize_variability_smt_sysml(
    model: &VariabilityModel,
    selections: &BTreeMap<String, String>,
) -> String {
    let norm = normalize_selections(model, selections);
    let mut out = String::from(
        "package _VariabilityZ3Check {\n    private import ScalarValues::*;\n    part def ConfigSpace {\n",
    );
    let mut point_index_map: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for p in &model.points {
        if p.variants.is_empty() {
            continue;
        }
        let mut idx_map = BTreeMap::new();
        for (idx, v) in p.variants.iter().enumerate() {
            idx_map.insert(v.name.to_ascii_lowercase(), idx + 1);
        }
        if let Some(sel) = norm.get(&p.name) {
            if let Some(idx) = idx_map.get(&sel.to_ascii_lowercase()) {
                out.push_str(&format!(
                    "        attribute {} : Integer = {};\n",
                    p.name, idx
                ));
            }
        } else {
            out.push_str(&format!("        attribute {} : Integer;\n", p.name));
            out.push_str(&format!(
                "        assert constraint domain_{} {{ {} >= 1 and {} <= {} }}\n",
                p.name,
                p.name,
                p.name,
                p.variants.len()
            ));
        }
        point_index_map.insert(p.name.clone(), idx_map);
    }

    for (idx, c) in model.constraints.iter().enumerate() {
        if let Some(translated) = translate_constraint_to_sysml_int(&c.expression, &point_index_map)
        {
            out.push_str(&format!(
                "        assert constraint vc_{}_{} {{ {} }}\n",
                idx + 1,
                sanitize_ident(&c.name),
                translated
            ));
        }
    }
    out.push_str("    }\n}\n");
    out
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn translate_constraint_to_sysml_int(
    expr: &str,
    map: &BTreeMap<String, BTreeMap<String, usize>>,
) -> Option<String> {
    let tokens = tokenize_expr(expr);
    let mut parts = Vec::with_capacity(tokens.len());
    let mut i = 0usize;
    while i < tokens.len() {
        // Detect `<point> == <variant>` or `<point> != <variant>` and replace variant with its index.
        if i + 2 < tokens.len() {
            if let (Token::Ident(lhs), op @ (Token::Eq | Token::Ne), Token::Ident(rhs)) =
                (&tokens[i], &tokens[i + 1], &tokens[i + 2])
            {
                let p_short = lhs.rsplit(['.', ':']).next().unwrap_or(lhs);
                let v_short = rhs.rsplit(['.', ':']).next().unwrap_or(rhs);
                if let Some(vmap) = map.get(p_short) {
                    if let Some(&v_idx) = vmap.get(&v_short.to_ascii_lowercase()) {
                        let op_str = if matches!(op, Token::Eq) { "==" } else { "!=" };
                        parts.push(format!("{p_short} {op_str} {v_idx}"));
                        i += 3;
                        continue;
                    }
                }
            }
        }
        let s = match &tokens[i] {
            Token::LParen => "(".to_string(),
            Token::RParen => ")".to_string(),
            Token::And => "and".to_string(),
            Token::Or => "or".to_string(),
            Token::Xor => "xor".to_string(),
            Token::Implies => "implies".to_string(),
            Token::Iff => "==".to_string(),
            Token::Not => "not".to_string(),
            Token::Eq => "==".to_string(),
            Token::Ne => "!=".to_string(),
            Token::Le => "<=".to_string(),
            Token::Ge => ">=".to_string(),
            Token::Lt => "<".to_string(),
            Token::Gt => ">".to_string(),
            Token::Plus => "+".to_string(),
            Token::Minus => "-".to_string(),
            Token::Mul => "*".to_string(),
            Token::Div => "/".to_string(),
            Token::Bool(b) => b.to_string(),
            Token::Num(n) => n.to_string(),
            Token::Str(_) => return None,
            Token::Ident(id) => {
                if id.contains('.') {
                    return None;
                }
                id.clone()
            }
        };
        parts.push(s);
        i += 1;
    }
    Some(parts.join(" "))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sanitize_ident(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

// ---------------------------------------------------------------------------
// Materialization & Exports
// ---------------------------------------------------------------------------

/// Generates a clean SysML v2 specialization/configuration block from the chosen variants.
pub fn materialize_configuration_sysml(
    model: &VariabilityModel,
    config_name: &str,
    base_part_def: &str,
    selections: &BTreeMap<String, String>,
) -> String {
    let norm = normalize_selections(model, selections);
    let safe_name = config_name.trim();
    let base_clause = if base_part_def.trim().is_empty() {
        String::new()
    } else {
        format!(" : {}", base_part_def.trim())
    };
    let mut out = format!(
        "    part {safe_name}{base_clause} {{\n        doc /* Materialized MBPLE Product Configuration */\n"
    );
    for point in &model.points {
        let Some(chosen) = norm.get(&point.name) else {
            continue;
        };
        let variant = point.variants.iter().find(|v| v.name == *chosen);
        match point.discipline {
            VariationDiscipline::Parameters => {
                let rhs = match point.type_name.as_deref() {
                    Some(ty)
                        if !ty.eq_ignore_ascii_case("String")
                            && !ty.eq_ignore_ascii_case("Real")
                            && !ty.eq_ignore_ascii_case("Integer")
                            && !ty.eq_ignore_ascii_case("Boolean") =>
                    {
                        format!("{ty}::{chosen}")
                    }
                    _ => format!("\"{chosen}\""),
                };
                out.push_str(&format!(
                    "        attribute :>> {} = {};\n",
                    point.name, rhs
                ));
            }
            VariationDiscipline::Requirements => {
                out.push_str(&format!(
                    "        // Selected requirement variant: {} -> {}\n",
                    point.name, chosen
                ));
            }
            VariationDiscipline::Behavior => {
                out.push_str(&format!(
                    "        // Selected behavioral variant: {} -> {}\n",
                    point.name, chosen
                ));
            }
            VariationDiscipline::Architecture | VariationDiscipline::SafetyCyber => {
                if let Some(v) = variant {
                    if let Some(ref td) = v.type_name {
                        out.push_str(&format!("        part :>> {} : {};\n", point.name, td));
                    } else {
                        out.push_str(&format!(
                            "        part {}_variant = {};\n",
                            point.name, v.name
                        ));
                    }
                } else {
                    out.push_str(&format!(
                        "        // Variant selection: {} -> {}\n",
                        point.name, chosen
                    ));
                }
            }
        }
    }
    out.push_str("    }");
    out
}

/// Formats the MBPLE configuration matrix as RFC 4180 CSV.
pub fn format_variability_csv(
    model: &VariabilityModel,
    eval: &ConfigurationEvalResult,
    active_selections: &BTreeMap<String, String>,
) -> String {
    let mut out =
        String::from("Discipline,VariationPoint,Variant,ActiveSelected,Status,BlockedReason");
    for cfg in &model.configurations {
        out.push(',');
        out.push_str(&crate::csv::csv_escape(&cfg.name));
    }
    out.push('\n');

    let norm = normalize_selections(model, active_selections);
    for point in &model.points {
        for variant in &point.variants {
            let active = norm.get(&point.name) == Some(&variant.name);
            let blocked = eval
                .blocked_choices
                .iter()
                .find(|b| b.point_name == point.name && b.variant_name == variant.name);
            let status = if active {
                "Selected"
            } else if blocked.is_some() {
                "Blocked"
            } else {
                "Available"
            };
            let reason = blocked.map(|b| b.reasons.join("; ")).unwrap_or_default();
            out.push_str(&format!(
                "{},{},{},{},{},{}",
                crate::csv::csv_escape(point.discipline.label()),
                crate::csv::csv_escape(&point.name),
                crate::csv::csv_escape(&variant.name),
                if active { "true" } else { "false" },
                status,
                crate::csv::csv_escape(&reason)
            ));
            for cfg in &model.configurations {
                let mark = if cfg.selections.get(&point.name) == Some(&variant.name) {
                    "X"
                } else {
                    ""
                };
                out.push(',');
                out.push_str(mark);
            }
            out.push('\n');
        }
    }
    out
}

/// Formats the MBPLE configuration matrix & constraint verdicts as GitHub-flavored Markdown.
pub fn format_variability_markdown(
    model: &VariabilityModel,
    eval: &ConfigurationEvalResult,
    active_selections: &BTreeMap<String, String>,
) -> String {
    let norm = normalize_selections(model, active_selections);
    let mut out = String::from(
        "### MBPLE Configuration Matrix\n\n| Discipline | Variation Point | Active Selection |",
    );
    for cfg in &model.configurations {
        out.push_str(&format!(" {} |", cfg.name.replace('|', "\\|")));
    }
    out.push_str(" Available / Blocked |\n|---|---|---|");
    for _ in &model.configurations {
        out.push_str("---|");
    }
    out.push_str("---|\n");

    for point in &model.points {
        let active = norm.get(&point.name).map_or("—", String::as_str);
        let opts: Vec<String> = point
            .variants
            .iter()
            .map(|v| {
                if eval
                    .blocked_choices
                    .iter()
                    .any(|b| b.point_name == point.name && b.variant_name == v.name)
                {
                    format!("~~{}~~", v.name)
                } else if Some(&v.name) == norm.get(&point.name) {
                    format!("**{}**", v.name)
                } else {
                    v.name.clone()
                }
            })
            .collect();
        out.push_str(&format!(
            "| {} | {} | {} |",
            point.discipline.label(),
            point.name.replace('|', "\\|"),
            active.replace('|', "\\|"),
        ));
        for cfg in &model.configurations {
            let val = cfg.selections.get(&point.name).map_or("—", String::as_str);
            out.push_str(&format!(" {} |", val.replace('|', "\\|")));
        }
        out.push_str(&format!(" {} |\n", opts.join(", ").replace('|', "\\|")));
    }

    if !eval.outcomes.is_empty() {
        out.push_str("\n### Inter-Variation Constraints\n\n| Constraint | Kind | Expression | Status |\n|---|---|---|---|\n");
        for o in &eval.outcomes {
            out.push_str(&format!(
                "| {} | {} | `{}` | {} |\n",
                o.name.replace('|', "\\|"),
                o.kind.label(),
                o.expression.replace('|', "\\|"),
                o.status.label()
            ));
        }
    }
    out
}
