use super::*;

// ---------------------------------------------------------------------------
// Tri-Valued Variability Constraint Evaluator & Backtracking CSP/SAT Solver
// ---------------------------------------------------------------------------

/// Evaluates the active configuration and identifies every incompatible variant choice.
pub fn evaluate_configuration(
    model: &VariabilityModel,
    selections: &BTreeMap<String, String>,
) -> ConfigurationEvalResult {
    let norm = normalize_selections(model, selections);
    let mut outcomes = Vec::with_capacity(model.constraints.len());
    let mut direct_violated = Vec::new();

    for c in &model.constraints {
        let status = eval_constraint_tristate(&c.expression, model, &norm);
        if status == ConstraintEvalStatus::Violated {
            direct_violated.push(c.name.clone());
        }
        outcomes.push(ConstraintEvalOutcome {
            id: c.id.clone(),
            name: c.name.clone(),
            kind: c.kind,
            expression: c.expression.clone(),
            status,
            rationale: c.rationale.clone(),
        });
    }

    let witness_opt = if direct_violated.is_empty() {
        find_valid_completion(model, &norm)
    } else {
        None
    };

    let is_consistent = direct_violated.is_empty() && witness_opt.is_some();
    let is_complete = model
        .points
        .iter()
        .filter(|p| p.min_select > 0 && !p.variants.is_empty())
        .all(|p| norm.contains_key(&p.name));

    let mut blocked_choices = Vec::new();
    for point in &model.points {
        for variant in &point.variants {
            if norm.get(&point.name) == Some(&variant.name) {
                continue;
            }
            let mut trial = norm.clone();
            trial.insert(point.name.clone(), variant.name.clone());

            let mut reasons = Vec::new();
            let mut conflicting = Vec::new();
            for c in &model.constraints {
                if eval_constraint_tristate(&c.expression, model, &trial)
                    == ConstraintEvalStatus::Violated
                {
                    conflicting.push(c.name.clone());
                    let msg = if let Some(ref rat) = c.rationale {
                        format!("{}: {rat}", c.name)
                    } else {
                        c.expression.clone()
                    };
                    reasons.push(msg);
                }
            }
            if conflicting.is_empty() && find_valid_completion(model, &trial).is_none() {
                reasons.push(format!(
                    "Selecting `{}` renders the remaining variation points unsatisfiable",
                    variant.name
                ));
                conflicting.push("CSP/SAT joint unsatisfiability".to_string());
            }
            if !reasons.is_empty() {
                blocked_choices.push(BlockedChoice {
                    point_name: point.name.clone(),
                    variant_name: variant.name.clone(),
                    reasons,
                    conflicting_constraints: conflicting,
                });
            }
        }
    }

    let unsat_core = if !direct_violated.is_empty() {
        direct_violated
    } else if !is_consistent {
        vec!["No valid global completion satisfies all constraints simultaneously.".to_string()]
    } else {
        Vec::new()
    };

    ConfigurationEvalResult {
        is_consistent,
        is_complete,
        outcomes,
        blocked_choices,
        witness_completion: witness_opt.unwrap_or_default(),
        unsat_core,
    }
}

/// Completes partial selections into a valid configuration using the CSP/SAT solver.
pub fn autocomplete_configuration(
    model: &VariabilityModel,
    partial: &BTreeMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    let norm = normalize_selections(model, partial);
    find_valid_completion(model, &norm)
}

pub(crate) fn normalize_selections(
    model: &VariabilityModel,
    raw: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut norm = BTreeMap::new();
    for (k, v) in raw {
        let trimmed_v = clean_value_token(v);
        if trimmed_v.is_empty() {
            continue;
        }
        if let Some(point) = model.points.iter().find(|p| {
            p.name == *k || p.qualified_name == *k || k.rsplit("::").next() == Some(p.name.as_str())
        }) {
            let matched = match_variant_name(&trimmed_v, point).unwrap_or(trimmed_v);
            norm.insert(point.name.clone(), matched);
        }
    }
    norm
}

pub(crate) fn find_valid_completion(
    model: &VariabilityModel,
    fixed: &BTreeMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    let mut current = fixed.clone();
    // Immediate consistency check
    if any_constraint_violated(model, &current) {
        return None;
    }
    let mut unassigned: Vec<&VariationPoint> = model
        .points
        .iter()
        .filter(|p| !p.variants.is_empty() && !current.contains_key(&p.name))
        .collect();
    // Minimum Remaining Values heuristic for fast CSP pruning
    unassigned.sort_by_key(|p| p.variants.len());
    backtrack_csp(model, &unassigned, 0, &mut current)
}

pub(crate) fn backtrack_csp(
    model: &VariabilityModel,
    vars: &[&VariationPoint],
    idx: usize,
    current: &mut BTreeMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    if idx >= vars.len() {
        let all_sat = model.constraints.iter().all(|c| {
            eval_constraint_tristate(&c.expression, model, current)
                != ConstraintEvalStatus::Violated
        });
        return if all_sat { Some(current.clone()) } else { None };
    }
    let vp = vars[idx];
    for variant in &vp.variants {
        current.insert(vp.name.clone(), variant.name.clone());
        if !any_constraint_violated(model, current) {
            if let Some(found) = backtrack_csp(model, vars, idx + 1, current) {
                return Some(found);
            }
        }
        current.remove(&vp.name);
    }
    None
}

pub(crate) fn any_constraint_violated(
    model: &VariabilityModel,
    selections: &BTreeMap<String, String>,
) -> bool {
    model.constraints.iter().any(|c| {
        eval_constraint_tristate(&c.expression, model, selections) == ConstraintEvalStatus::Violated
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ExprVal {
    Bool(Option<bool>),
    Num(Option<f64>),
    Str(Option<String>),
}

impl ExprVal {
    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => *b,
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Token {
    LParen,
    RParen,
    And,
    Or,
    Xor,
    Implies,
    Iff,
    Not,
    Eq,
    Ne,
    Le,
    Ge,
    Lt,
    Gt,
    Plus,
    Minus,
    Mul,
    Div,
    Bool(bool),
    Num(f64),
    Str(String),
    Ident(String),
}

pub(crate) fn tokenize_expr(input: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' => {
                tokens.push(Token::Mul);
                i += 1;
            }
            '/' => {
                tokens.push(Token::Div);
                i += 1;
            }
            '!' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Ne);
                    i += 2;
                } else {
                    tokens.push(Token::Not);
                    i += 1;
                }
            }
            '=' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Eq);
                    i += 2;
                } else if i + 1 < chars.len() && chars[i + 1] == '>' {
                    tokens.push(Token::Implies);
                    i += 2;
                } else {
                    tokens.push(Token::Eq);
                    i += 1;
                }
            }
            '<' => {
                if i + 2 < chars.len() && chars[i + 1] == '=' && chars[i + 2] == '>' {
                    tokens.push(Token::Iff);
                    i += 3;
                } else if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Le);
                    i += 2;
                } else {
                    tokens.push(Token::Lt);
                    i += 1;
                }
            }
            '>' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Ge);
                    i += 2;
                } else {
                    tokens.push(Token::Gt);
                    i += 1;
                }
            }
            '&' if i + 1 < chars.len() && chars[i + 1] == '&' => {
                tokens.push(Token::And);
                i += 2;
            }
            '|' if i + 1 < chars.len() && chars[i + 1] == '|' => {
                tokens.push(Token::Or);
                i += 2;
            }
            '"' | '\'' => {
                let quote = c;
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != quote {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                tokens.push(Token::Str(s));
                if i < chars.len() {
                    i += 1;
                }
            }
            c if c.is_ascii_digit() => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let num_str: String = chars[start..i].iter().collect();
                if let Ok(v) = num_str.parse::<f64>() {
                    tokens.push(Token::Num(v));
                }
            }
            c if c.is_alphanumeric() || c == '_' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '.' | ':'))
                {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                match word.to_ascii_lowercase().as_str() {
                    "and" => tokens.push(Token::And),
                    "or" => tokens.push(Token::Or),
                    "xor" => tokens.push(Token::Xor),
                    "implies" => tokens.push(Token::Implies),
                    "iff" => tokens.push(Token::Iff),
                    "not" => tokens.push(Token::Not),
                    "true" => tokens.push(Token::Bool(true)),
                    "false" => tokens.push(Token::Bool(false)),
                    _ => tokens.push(Token::Ident(word)),
                }
            }
            _ => {
                i += 1;
            }
        }
    }
    tokens
}

pub(crate) fn eval_constraint_tristate(
    expr: &str,
    model: &VariabilityModel,
    selections: &BTreeMap<String, String>,
) -> ConstraintEvalStatus {
    let tokens = tokenize_expr(expr);
    if tokens.is_empty() {
        return ConstraintEvalStatus::Undecided;
    }
    let mut parser = ExprParser {
        tokens: &tokens,
        pos: 0,
        model,
        selections,
    };
    match parser.parse_iff().as_bool() {
        Some(true) => ConstraintEvalStatus::Satisfied,
        Some(false) => ConstraintEvalStatus::Violated,
        None => ConstraintEvalStatus::Undecided,
    }
}

pub(crate) struct ExprParser<'a> {
    pub(super) tokens: &'a [Token],
    pub(super) pos: usize,
    pub(super) model: &'a VariabilityModel,
    pub(super) selections: &'a BTreeMap<String, String>,
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&Token> {
        let tok = self.tokens.get(self.pos);
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn parse_iff(&mut self) -> ExprVal {
        let mut lhs = self.parse_implies();
        while matches!(self.peek(), Some(Token::Iff)) {
            self.next();
            let rhs = self.parse_implies();
            let res = match (lhs.as_bool(), rhs.as_bool()) {
                (Some(a), Some(b)) => Some(a == b),
                _ => None,
            };
            lhs = ExprVal::Bool(res);
        }
        lhs
    }

    fn parse_implies(&mut self) -> ExprVal {
        let lhs = self.parse_or();
        if matches!(self.peek(), Some(Token::Implies)) {
            self.next();
            let rhs = self.parse_implies();
            let res = match (lhs.as_bool(), rhs.as_bool()) {
                (Some(false), _) => Some(true),
                (_, Some(true)) => Some(true),
                (Some(true), Some(false)) => Some(false),
                _ => None,
            };
            return ExprVal::Bool(res);
        }
        lhs
    }

    fn parse_or(&mut self) -> ExprVal {
        let mut lhs = self.parse_xor();
        while matches!(self.peek(), Some(Token::Or)) {
            self.next();
            let rhs = self.parse_xor();
            let res = match (lhs.as_bool(), rhs.as_bool()) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            };
            lhs = ExprVal::Bool(res);
        }
        lhs
    }

    fn parse_xor(&mut self) -> ExprVal {
        let mut lhs = self.parse_and();
        while matches!(self.peek(), Some(Token::Xor)) {
            self.next();
            let rhs = self.parse_and();
            let res = match (lhs.as_bool(), rhs.as_bool()) {
                (Some(a), Some(b)) => Some(a ^ b),
                _ => None,
            };
            lhs = ExprVal::Bool(res);
        }
        lhs
    }

    fn parse_and(&mut self) -> ExprVal {
        let mut lhs = self.parse_not();
        while matches!(self.peek(), Some(Token::And)) {
            self.next();
            let rhs = self.parse_not();
            let res = match (lhs.as_bool(), rhs.as_bool()) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            };
            lhs = ExprVal::Bool(res);
        }
        lhs
    }

    fn parse_not(&mut self) -> ExprVal {
        if matches!(self.peek(), Some(Token::Not)) {
            self.next();
            let inner = self.parse_not();
            return ExprVal::Bool(inner.as_bool().map(|b| !b));
        }
        self.parse_cmp()
    }

    fn parse_cmp(&mut self) -> ExprVal {
        let lhs = self.parse_add();
        let Some(op) = self.peek().cloned() else {
            return lhs;
        };
        if matches!(
            op,
            Token::Eq | Token::Ne | Token::Le | Token::Ge | Token::Lt | Token::Gt
        ) {
            self.next();
            let rhs = self.parse_add();
            return ExprVal::Bool(compare_vals(&lhs, &rhs, &op));
        }
        lhs
    }

    fn parse_add(&mut self) -> ExprVal {
        let mut lhs = self.parse_mul();
        while let Some(op @ (Token::Plus | Token::Minus)) = self.peek().cloned() {
            self.next();
            let rhs = self.parse_mul();
            lhs = match (to_f64(&lhs), to_f64(&rhs)) {
                (Some(a), Some(b)) => ExprVal::Num(Some(match op {
                    Token::Plus => a + b,
                    _ => a - b,
                })),
                _ => ExprVal::Num(None),
            };
        }
        lhs
    }

    fn parse_mul(&mut self) -> ExprVal {
        let mut lhs = self.parse_atom();
        while let Some(op @ (Token::Mul | Token::Div)) = self.peek().cloned() {
            self.next();
            let rhs = self.parse_atom();
            lhs = match (to_f64(&lhs), to_f64(&rhs)) {
                (Some(a), Some(b)) => ExprVal::Num(match op {
                    Token::Mul => Some(a * b),
                    _ if b.abs() > f64::EPSILON => Some(a / b),
                    _ => None,
                }),
                _ => ExprVal::Num(None),
            };
        }
        lhs
    }

    fn parse_atom(&mut self) -> ExprVal {
        let Some(tok) = self.next().cloned() else {
            return ExprVal::Bool(None);
        };
        match tok {
            Token::LParen => {
                let inner = self.parse_iff();
                if matches!(self.peek(), Some(Token::RParen)) {
                    self.next();
                }
                inner
            }
            Token::Bool(b) => ExprVal::Bool(Some(b)),
            Token::Num(n) => ExprVal::Num(Some(n)),
            Token::Str(s) => ExprVal::Str(Some(s)),
            Token::Ident(ident) => self.resolve_ident(&ident),
            _ => ExprVal::Bool(None),
        }
    }

    fn resolve_ident(&self, ident: &str) -> ExprVal {
        let tail = ident.rsplit(['.', ':']).next().unwrap_or(ident);
        // 1. Direct variation point reference (`powertrain` or `Vehicle::powertrain`)
        if let Some(point) = self.model.points.iter().find(|p| {
            p.name.eq_ignore_ascii_case(ident)
                || p.name.eq_ignore_ascii_case(tail)
                || p.qualified_name.eq_ignore_ascii_case(ident)
        }) {
            return match self.selections.get(&point.name) {
                Some(sel) => {
                    // Check if the variant has a numeric value expression / literal
                    if let Ok(n) = sel.parse::<f64>() {
                        ExprVal::Num(Some(n))
                    } else if sel.eq_ignore_ascii_case("true") {
                        ExprVal::Bool(Some(true))
                    } else if sel.eq_ignore_ascii_case("false") {
                        ExprVal::Bool(Some(false))
                    } else {
                        ExprVal::Str(Some(sel.clone()))
                    }
                }
                None => ExprVal::Str(None),
            };
        }

        // 2. Dotted attribute on a variation point (`powertrain.massKg` or `energyStorage.capacityKwh`)
        if let Some((p_part, attr_part)) = ident.rsplit_once(['.', ':']) {
            let p_short = p_part.rsplit(['.', ':']).next().unwrap_or(p_part);
            if let Some(point) = self
                .model
                .points
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(p_short))
            {
                if let Some(variant_ref) = point
                    .variants
                    .iter()
                    .find(|v| v.name.eq_ignore_ascii_case(attr_part))
                {
                    return ExprVal::Str(Some(variant_ref.name.clone()));
                }
                let Some(sel_name) = self.selections.get(&point.name) else {
                    return ExprVal::Num(None);
                };
                if let Some(variant) = point.variants.iter().find(|v| &v.name == sel_name) {
                    if let Some(raw_attr) = variant.attributes.get(attr_part) {
                        if let Ok(n) = raw_attr.parse::<f64>() {
                            return ExprVal::Num(Some(n));
                        }
                        if raw_attr.eq_ignore_ascii_case("true") {
                            return ExprVal::Bool(Some(true));
                        }
                        if raw_attr.eq_ignore_ascii_case("false") {
                            return ExprVal::Bool(Some(false));
                        }
                        return ExprVal::Str(Some(raw_attr.clone()));
                    }
                }
                return ExprVal::Num(None);
            }
        }

        // 3. Variant literal identifier (`electricDrive`, `fuelTank`, `ElectricDrive`, ...)
        ExprVal::Str(Some(tail.to_string()))
    }
}

pub(crate) fn to_f64(val: &ExprVal) -> Option<f64> {
    match val {
        ExprVal::Num(n) => *n,
        ExprVal::Str(Some(s)) => s.parse::<f64>().ok(),
        _ => None,
    }
}

pub(crate) fn compare_vals(lhs: &ExprVal, rhs: &ExprVal, op: &Token) -> Option<bool> {
    match op {
        Token::Eq | Token::Ne => {
            let eq_opt = match (lhs, rhs) {
                (ExprVal::Str(Some(a)), ExprVal::Str(Some(b))) => Some(a.eq_ignore_ascii_case(b)),
                (ExprVal::Bool(Some(a)), ExprVal::Bool(Some(b))) => Some(a == b),
                (ExprVal::Num(Some(a)), ExprVal::Num(Some(b))) => Some((*a - *b).abs() <= 1e-9),
                _ => match (to_f64(lhs), to_f64(rhs)) {
                    (Some(a), Some(b)) => Some((a - b).abs() <= 1e-9),
                    _ => None,
                },
            };
            eq_opt.map(|eq| if matches!(op, Token::Eq) { eq } else { !eq })
        }
        Token::Lt | Token::Le | Token::Gt | Token::Ge => {
            let (a, b) = (to_f64(lhs)?, to_f64(rhs)?);
            Some(match op {
                Token::Lt => a < b,
                Token::Le => a <= b,
                Token::Gt => a > b,
                Token::Ge => a >= b,
                _ => false,
            })
        }
        _ => None,
    }
}
