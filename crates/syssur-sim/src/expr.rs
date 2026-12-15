//! Fast, deterministic SysML v2 / KerML arithmetic & boolean expression evaluator
//! used by behavioral guards/assignments, Trade Studies, What-If sweeps, and Monte-Carlo.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Runtime scalar value used across behavioral execution, FMI, and studies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SimValue {
    Real(f64),
    Int(i64),
    Bool(bool),
    String(String),
    Enum(String),
}

impl SimValue {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Real(v) => Some(*v),
            Self::Int(v) => Some(*v as f64),
            Self::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Self::String(s) | Self::Enum(s) => s.trim().parse::<f64>().ok(),
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            Self::Int(v) => Some(*v != 0),
            Self::Real(v) => Some(v.abs() > f64::EPSILON),
            Self::String(s) | Self::Enum(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "on" | "yes" => Some(true),
                "false" | "0" | "off" | "no" => Some(false),
                _ => None,
            },
        }
    }

    pub fn display_compact(&self) -> String {
        match self {
            Self::Real(v) => {
                if (v - v.round()).abs() < 1e-9 && v.abs() < 1e12 {
                    format!("{:.1}", v)
                } else {
                    format!("{:.3}", v)
                }
            }
            Self::Int(v) => v.to_string(),
            Self::Bool(b) => b.to_string(),
            Self::String(s) => format!("\"{s}\""),
            Self::Enum(s) => s.clone(),
        }
    }

    pub fn parse_literal(raw: &str) -> Self {
        let trimmed = raw
            .trim()
            .trim_end_matches(';')
            .trim()
            .split('[')
            .next()
            .unwrap_or(raw)
            .trim();
        if trimmed.eq_ignore_ascii_case("true") {
            return Self::Bool(true);
        }
        if trimmed.eq_ignore_ascii_case("false") {
            return Self::Bool(false);
        }
        if let Some(unquoted) = trimmed
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
        {
            return Self::String(unquoted.to_string());
        }
        if let Ok(iv) = trimmed.parse::<i64>() {
            return Self::Int(iv);
        }
        if let Ok(fv) = trimmed.parse::<f64>() {
            return Self::Real(fv);
        }
        if trimmed.contains("::") {
            return Self::Enum(trimmed.to_string());
        }
        Self::String(trimmed.to_string())
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Bool(bool),
    Str(String),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
    Comma,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Not,
}

fn tokenize(src: &str) -> Vec<Tok> {
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Skip bracketed SI unit suffixes like `[km/h]`, `[degC]`, `[kW]`
        if b == b'[' {
            while i < bytes.len() && bytes[i] != b']' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        match b {
            b'+' => {
                out.push(Tok::Plus);
                i += 1;
            }
            b'-' => {
                out.push(Tok::Minus);
                i += 1;
            }
            b'*' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                    out.push(Tok::Caret);
                    i += 2;
                } else {
                    out.push(Tok::Star);
                    i += 1;
                }
            }
            b'/' => {
                out.push(Tok::Slash);
                i += 1;
            }
            b'%' => {
                out.push(Tok::Percent);
                i += 1;
            }
            b'^' => {
                out.push(Tok::Caret);
                i += 1;
            }
            b'(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            b')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            b',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            b'=' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Tok::EqEq);
                    i += 2;
                } else {
                    out.push(Tok::EqEq);
                    i += 1;
                }
            }
            b'!' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Tok::NotEq);
                    i += 2;
                } else {
                    out.push(Tok::Not);
                    i += 1;
                }
            }
            b'<' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Tok::Le);
                    i += 2;
                } else {
                    out.push(Tok::Lt);
                    i += 1;
                }
            }
            b'>' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Tok::Ge);
                    i += 2;
                } else {
                    out.push(Tok::Gt);
                    i += 1;
                }
            }
            b'&' if i + 1 < bytes.len() && bytes[i + 1] == b'&' => {
                out.push(Tok::And);
                i += 2;
            }
            b'|' if i + 1 < bytes.len() && bytes[i + 1] == b'|' => {
                out.push(Tok::Or);
                i += 2;
            }
            b'"' | b'\'' => {
                let quote = b;
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                let text = src[start..i].to_string();
                if i < bytes.len() {
                    i += 1;
                }
                out.push(Tok::Str(text));
            }
            b'0'..=b'9' => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_digit()
                        || bytes[i] == b'.'
                        || bytes[i] == b'e'
                        || bytes[i] == b'E'
                        || ((bytes[i] == b'+' || bytes[i] == b'-')
                            && i > start
                            && (bytes[i - 1] == b'e' || bytes[i - 1] == b'E')))
                {
                    i += 1;
                }
                if let Ok(n) = src[start..i].parse::<f64>() {
                    out.push(Tok::Num(n));
                }
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric()
                        || bytes[i] == b'_'
                        || bytes[i] == b'.'
                        || bytes[i] == b':')
                {
                    i += 1;
                }
                let word = &src[start..i];
                match word {
                    "true" => out.push(Tok::Bool(true)),
                    "false" => out.push(Tok::Bool(false)),
                    "and" => out.push(Tok::And),
                    "or" => out.push(Tok::Or),
                    "not" => out.push(Tok::Not),
                    _ => out.push(Tok::Ident(word.to_string())),
                }
            }
            _ => {
                i += 1;
            }
        }
    }
    out
}

struct Parser<'a> {
    toks: Vec<Tok>,
    pos: usize,
    vars: &'a BTreeMap<String, SimValue>,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn bump(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn lookup_var(&self, name: &str) -> SimValue {
        if let Some(v) = self.vars.get(name) {
            return v.clone();
        }
        let tail = name
            .rsplit('.')
            .next()
            .unwrap_or(name)
            .rsplit("::")
            .next()
            .unwrap_or(name);
        if let Some(v) = self.vars.get(tail) {
            return v.clone();
        }
        for (k, v) in self.vars {
            let kt = k
                .rsplit('.')
                .next()
                .unwrap_or(k)
                .rsplit("::")
                .next()
                .unwrap_or(k);
            if kt == tail {
                return v.clone();
            }
        }
        if name.contains("::") {
            SimValue::Enum(name.to_string())
        } else {
            SimValue::Real(0.0)
        }
    }

    fn parse_or(&mut self) -> Result<SimValue, String> {
        let mut lhs = self.parse_and()?;
        while matches!(self.peek(), Some(Tok::Or)) {
            self.bump();
            let rhs = self.parse_and()?;
            let lb = lhs.as_bool().unwrap_or(false);
            let rb = rhs.as_bool().unwrap_or(false);
            lhs = SimValue::Bool(lb || rb);
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<SimValue, String> {
        let mut lhs = self.parse_cmp()?;
        while matches!(self.peek(), Some(Tok::And)) {
            self.bump();
            let rhs = self.parse_cmp()?;
            let lb = lhs.as_bool().unwrap_or(false);
            let rb = rhs.as_bool().unwrap_or(false);
            lhs = SimValue::Bool(lb && rb);
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> Result<SimValue, String> {
        let lhs = self.parse_add()?;
        let op = match self.peek() {
            Some(Tok::EqEq | Tok::NotEq | Tok::Lt | Tok::Le | Tok::Gt | Tok::Ge) => self.bump(),
            _ => return Ok(lhs),
        };
        let rhs = self.parse_add()?;
        let res = match op.unwrap() {
            Tok::EqEq => values_equal(&lhs, &rhs),
            Tok::NotEq => !values_equal(&lhs, &rhs),
            Tok::Lt => lhs.as_f64().unwrap_or(0.0) < rhs.as_f64().unwrap_or(0.0),
            Tok::Le => lhs.as_f64().unwrap_or(0.0) <= rhs.as_f64().unwrap_or(0.0),
            Tok::Gt => lhs.as_f64().unwrap_or(0.0) > rhs.as_f64().unwrap_or(0.0),
            Tok::Ge => lhs.as_f64().unwrap_or(0.0) >= rhs.as_f64().unwrap_or(0.0),
            _ => false,
        };
        Ok(SimValue::Bool(res))
    }

    fn parse_add(&mut self) -> Result<SimValue, String> {
        let mut lhs = self.parse_mul()?;
        while matches!(self.peek(), Some(Tok::Plus | Tok::Minus)) {
            let op = self.bump().unwrap();
            let rhs = self.parse_mul()?;
            let a = lhs.as_f64().unwrap_or(0.0);
            let b = rhs.as_f64().unwrap_or(0.0);
            lhs = SimValue::Real(if op == Tok::Plus { a + b } else { a - b });
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<SimValue, String> {
        let mut lhs = self.parse_pow()?;
        while matches!(self.peek(), Some(Tok::Star | Tok::Slash | Tok::Percent)) {
            let op = self.bump().unwrap();
            let rhs = self.parse_pow()?;
            let a = lhs.as_f64().unwrap_or(0.0);
            let b = rhs.as_f64().unwrap_or(0.0);
            let v = match op {
                Tok::Star => a * b,
                Tok::Slash => {
                    if b.abs() < 1e-15 {
                        0.0
                    } else {
                        a / b
                    }
                }
                Tok::Percent => {
                    if b.abs() < 1e-15 {
                        0.0
                    } else {
                        a % b
                    }
                }
                _ => a,
            };
            lhs = SimValue::Real(v);
        }
        Ok(lhs)
    }

    fn parse_pow(&mut self) -> Result<SimValue, String> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Tok::Caret)) {
            self.bump();
            let exp = self.parse_pow()?;
            return Ok(SimValue::Real(
                base.as_f64().unwrap_or(0.0).powf(exp.as_f64().unwrap_or(1.0)),
            ));
        }
        Ok(base)
    }

    fn parse_unary(&mut self) -> Result<SimValue, String> {
        match self.peek() {
            Some(Tok::Minus) => {
                self.bump();
                let v = self.parse_unary()?;
                Ok(SimValue::Real(-v.as_f64().unwrap_or(0.0)))
            }
            Some(Tok::Plus) => {
                self.bump();
                self.parse_unary()
            }
            Some(Tok::Not) => {
                self.bump();
                let v = self.parse_unary()?;
                Ok(SimValue::Bool(!v.as_bool().unwrap_or(false)))
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<SimValue, String> {
        match self.bump() {
            Some(Tok::Num(n)) => Ok(SimValue::Real(n)),
            Some(Tok::Bool(b)) => Ok(SimValue::Bool(b)),
            Some(Tok::Str(s)) => Ok(SimValue::String(s)),
            Some(Tok::Ident(name)) => {
                if matches!(self.peek(), Some(Tok::LParen)) {
                    self.bump();
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Tok::RParen)) {
                        loop {
                            args.push(self.parse_or()?);
                            if matches!(self.peek(), Some(Tok::Comma)) {
                                self.bump();
                            } else {
                                break;
                            }
                        }
                    }
                    if matches!(self.peek(), Some(Tok::RParen)) {
                        self.bump();
                    }
                    Ok(eval_builtin_fn(&name, &args))
                } else {
                    Ok(self.lookup_var(&name))
                }
            }
            Some(Tok::LParen) => {
                let inner = self.parse_or()?;
                if matches!(self.peek(), Some(Tok::RParen)) {
                    self.bump();
                }
                Ok(inner)
            }
            other => Err(format!("Unexpected token in expression: {other:?}")),
        }
    }
}

fn values_equal(lhs: &SimValue, rhs: &SimValue) -> bool {
    if let (Some(a), Some(b)) = (lhs.as_f64(), rhs.as_f64()) {
        return (a - b).abs() < 1e-9;
    }
    match (lhs, rhs) {
        (SimValue::Bool(a), SimValue::Bool(b)) => a == b,
        (SimValue::String(a) | SimValue::Enum(a), SimValue::String(b) | SimValue::Enum(b)) => {
            a == b
                || a.rsplit("::").next() == b.rsplit("::").next()
        }
        _ => false,
    }
}

fn eval_builtin_fn(name: &str, args: &[SimValue]) -> SimValue {
    let f = |idx: usize| args.get(idx).and_then(SimValue::as_f64).unwrap_or(0.0);
    match name.to_ascii_lowercase().as_str() {
        "abs" => SimValue::Real(f(0).abs()),
        "sqrt" => SimValue::Real(f(0).max(0.0).sqrt()),
        "sin" => SimValue::Real(f(0).sin()),
        "cos" => SimValue::Real(f(0).cos()),
        "exp" => SimValue::Real(f(0).exp()),
        "ln" | "log" => SimValue::Real(f(0).max(1e-12).ln()),
        "min" => SimValue::Real(f(0).min(f(1))),
        "max" => SimValue::Real(f(0).max(f(1))),
        "clamp" => SimValue::Real(f(0).clamp(f(1), f(2))),
        "round" => SimValue::Real(f(0).round()),
        _ => SimValue::Real(f(0)),
    }
}

/// Evaluates an expression against a variable map.
pub fn eval_expr(expr: &str, vars: &BTreeMap<String, SimValue>) -> Result<SimValue, String> {
    let toks = tokenize(expr);
    if toks.is_empty() {
        return Ok(SimValue::Bool(true));
    }
    let mut parser = Parser {
        toks,
        pos: 0,
        vars,
    };
    parser.parse_or()
}

/// Evaluates a guard / boolean constraint expression.
pub fn eval_bool(expr: &str, vars: &BTreeMap<String, SimValue>) -> bool {
    let trimmed = expr.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("else") {
        return true;
    }
    eval_expr(trimmed, vars)
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

/// Evaluates a numeric expression to `f64`.
pub fn eval_f64(expr: &str, vars: &BTreeMap<String, SimValue>) -> Result<f64, String> {
    eval_expr(expr, vars)?
        .as_f64()
        .ok_or_else(|| format!("Expression '{expr}' did not evaluate to a number"))
}

/// Applies an assignment statement like `x := x + 1.0` or `assign target := expr` to `vars`.
pub fn apply_assignment(stmt: &str, vars: &mut BTreeMap<String, SimValue>) -> Option<(String, SimValue)> {
    let cleaned = stmt
        .trim()
        .trim_start_matches("assign ")
        .trim_end_matches(';')
        .trim();
    let (lhs, rhs) = cleaned
        .split_once(":=")
        .or_else(|| cleaned.split_once('='))?;
    let target = lhs.trim();
    if target.is_empty() || target.contains('!') || target.contains('<') || target.contains('>') {
        return None;
    }
    let val = eval_expr(rhs.trim(), vars).ok()?;
    let key = target.to_string();
    vars.insert(key.clone(), val.clone());
    if let Some(short) = target.rsplit('.').next() {
        if short != target {
            vars.insert(short.to_string(), val.clone());
        }
    }
    Some((key, val))
}
