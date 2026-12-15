use crate::elements::{MetadataAnnotation, RelationshipKind};
use crate::graph::DefinitionGraph;
use crate::ids::ElementId;
use serde::{Deserialize, Serialize};

/// Comparison operator inside a SysML v2 package/view/import `filter` expression (§7.5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterCmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// Structured SysML v2 Boolean filter expression (`@Meta`, `Meta::attr`, `and`, `or`, `not`, comparisons).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterExpr {
    /// `@Meta` or `meta Meta` metadata check.
    HasMetadata(String),
    /// Metadata property value comparison (e.g. `Safety::isMandatory`, `Safety::isMandatory == true`).
    PropertyCheck {
        metaclass: Option<String>,
        property: String,
        op: Option<FilterCmpOp>,
        expected: Option<String>,
    },
    /// Chained `MetadataAccessExpression` (`target.@Meta.prop [op exp]`, §8.4.23).
    ChainedPropertyCheck {
        target: String,
        metaclass: String,
        property: String,
        op: Option<FilterCmpOp>,
        expected: Option<String>,
    },
    /// Literal Boolean (`true` / `false`).
    BoolLiteral(bool),
    /// Logical negation (`not expr`).
    Not(Box<FilterExpr>),
    /// Logical conjunction (`lhs and rhs`).
    And(Box<FilterExpr>, Box<FilterExpr>),
    /// Logical disjunction (`lhs or rhs`).
    Or(Box<FilterExpr>, Box<FilterExpr>),
    /// Fallback string token when an expression form cannot be decomposed further.
    Raw(String),
}

fn short_meta_name(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

fn strip_quotes(val: &str) -> &str {
    let trimmed = val.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    }
}

fn compare_filter_values(actual: &str, op: FilterCmpOp, expected: &str) -> bool {
    let a = strip_quotes(actual);
    let e = strip_quotes(expected);
    if let (Ok(na), Ok(ne)) = (a.parse::<f64>(), e.parse::<f64>()) {
        return match op {
            FilterCmpOp::Eq => (na - ne).abs() < f64::EPSILON,
            FilterCmpOp::Ne => (na - ne).abs() >= f64::EPSILON,
            FilterCmpOp::Lt => na < ne,
            FilterCmpOp::Le => na <= ne,
            FilterCmpOp::Gt => na > ne,
            FilterCmpOp::Ge => na >= ne,
        };
    }
    match op {
        FilterCmpOp::Eq => a.eq_ignore_ascii_case(e),
        FilterCmpOp::Ne => !a.eq_ignore_ascii_case(e),
        FilterCmpOp::Lt => a < e,
        FilterCmpOp::Le => a <= e,
        FilterCmpOp::Gt => a > e,
        FilterCmpOp::Ge => a >= e,
    }
}

impl FilterExpr {
    /// Evaluates this filter expression against an element's optional metaclass (e.g. `"PartUsage"`)
    /// and its applied metadata annotations.
    pub fn evaluate(&self, metaclass: Option<&str>, annotations: &[&MetadataAnnotation]) -> bool {
        match self {
            FilterExpr::HasMetadata(meta) => {
                let short = short_meta_name(meta);
                if let Some(rest) = meta.strip_prefix("SysML::") {
                    if let Some(mc) = metaclass {
                        if mc.eq_ignore_ascii_case(rest) {
                            return true;
                        }
                    }
                } else if meta.ends_with("Definition") || meta.ends_with("Usage") {
                    if let Some(mc) = metaclass {
                        if mc.eq_ignore_ascii_case(meta) {
                            return true;
                        }
                    }
                }
                annotations.iter().any(|ann| {
                    ann.metaclass == *meta
                        || short_meta_name(&ann.metaclass).eq_ignore_ascii_case(short)
                })
            }
            FilterExpr::PropertyCheck {
                metaclass: meta_filter,
                property,
                op,
                expected,
            } => annotations.iter().any(|ann| {
                Self::annotation_matches_property(
                    ann,
                    meta_filter.as_deref(),
                    property,
                    *op,
                    expected.as_deref(),
                )
            }),
            FilterExpr::ChainedPropertyCheck {
                metaclass: meta_filter,
                property,
                op,
                expected,
                ..
            } => annotations.iter().any(|ann| {
                Self::annotation_matches_property(
                    ann,
                    Some(meta_filter.as_str()),
                    property,
                    *op,
                    expected.as_deref(),
                )
            }),
            FilterExpr::BoolLiteral(b) => *b,
            FilterExpr::Not(inner) => !inner.evaluate(metaclass, annotations),
            FilterExpr::And(lhs, rhs) => {
                lhs.evaluate(metaclass, annotations) && rhs.evaluate(metaclass, annotations)
            }
            FilterExpr::Or(lhs, rhs) => {
                lhs.evaluate(metaclass, annotations) || rhs.evaluate(metaclass, annotations)
            }
            FilterExpr::Raw(token) => {
                if token == "false" {
                    false
                } else if token == "true" {
                    true
                } else if let Some(rest) = token.strip_prefix("SysML::") {
                    metaclass.is_some_and(|mc| mc.eq_ignore_ascii_case(rest))
                } else if token.ends_with("Definition") || token.ends_with("Usage") {
                    metaclass.is_some_and(|mc| mc.eq_ignore_ascii_case(token))
                } else {
                    let short = short_meta_name(token);
                    annotations.iter().any(|ann| {
                        ann.metaclass == *token
                            || short_meta_name(&ann.metaclass).eq_ignore_ascii_case(short)
                    })
                }
            }
        }
    }

    fn annotation_matches_property(
        ann: &MetadataAnnotation,
        meta_filter: Option<&str>,
        property: &str,
        op: Option<FilterCmpOp>,
        expected: Option<&str>,
    ) -> bool {
        if let Some(mf) = meta_filter {
            let short_mf = short_meta_name(mf);
            if ann.metaclass != mf
                && !short_meta_name(&ann.metaclass).eq_ignore_ascii_case(short_mf)
            {
                return false;
            }
        }
        let Some(actual) = ann.properties.get(property) else {
            return false;
        };
        match (op, expected) {
            (None, None) => !actual.trim().eq_ignore_ascii_case("false") && actual.trim() != "0",
            (Some(cmp), Some(exp)) => compare_filter_values(actual, cmp, exp),
            _ => false,
        }
    }

    /// Evaluates this filter expression with access to the full `DefinitionGraph` so
    /// chained `MetadataAccessExpression` (`target.@Meta.prop`) can inspect annotations
    /// on referenced elements (§8.4.23).
    pub fn evaluate_in_graph(
        &self,
        graph: &DefinitionGraph,
        metaclass: Option<&str>,
        annotations: &[&MetadataAnnotation],
    ) -> bool {
        match self {
            FilterExpr::ChainedPropertyCheck {
                target,
                metaclass: meta_filter,
                property,
                op,
                expected,
            } => {
                let target_id = ElementId::new(target.as_str());
                let resolved_id = graph.resolve_alias(&target_id);
                let resolved_str = resolved_id.as_str();
                let short = resolved_id.short_name();
                let pool: Vec<&MetadataAnnotation> = if target.is_empty() || target == "self" {
                    annotations.to_vec()
                } else {
                    graph
                        .metadata_annotations
                        .iter()
                        .filter(|ann| {
                            let t = ann.target.as_str();
                            t == target
                                || t == resolved_str
                                || t == short
                                || t.ends_with(&format!("::{target}"))
                                || resolved_str.ends_with(&format!("::{t}"))
                        })
                        .collect()
                };
                let meta_opt = (!meta_filter.is_empty()).then_some(meta_filter.as_str());
                pool.iter().any(|ann| {
                    Self::annotation_matches_property(
                        ann,
                        meta_opt,
                        property,
                        *op,
                        expected.as_deref(),
                    )
                })
            }
            FilterExpr::Not(inner) => !inner.evaluate_in_graph(graph, metaclass, annotations),
            FilterExpr::And(lhs, rhs) => {
                lhs.evaluate_in_graph(graph, metaclass, annotations)
                    && rhs.evaluate_in_graph(graph, metaclass, annotations)
            }
            FilterExpr::Or(lhs, rhs) => {
                lhs.evaluate_in_graph(graph, metaclass, annotations)
                    || rhs.evaluate_in_graph(graph, metaclass, annotations)
            }
            _ => self.evaluate(metaclass, annotations),
        }
    }
}

/// Evaluates SysML v2 `view` / `expose` scope filters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewFilter {
    pub expose_patterns: Vec<String>,
    #[serde(default)]
    pub element_filters: Vec<String>,
    #[serde(default)]
    pub filter_exprs: Vec<FilterExpr>,
    pub include_relationships: Vec<RelationshipKind>,
}

impl ViewFilter {
    /// Evaluates structured `filter_exprs` (if any) against an element's metaclass and metadata annotations.
    /// Returns `true` when all structured `filter_exprs` hold (or when `filter_exprs` is empty).
    pub fn matches_filter_exprs(
        &self,
        metaclass: Option<&str>,
        annotations: &[&MetadataAnnotation],
    ) -> bool {
        if self.filter_exprs.is_empty() {
            return true;
        }
        self.filter_exprs
            .iter()
            .all(|expr| expr.evaluate(metaclass, annotations))
    }

    pub fn matches_filter_exprs_in_graph(
        &self,
        graph: &DefinitionGraph,
        metaclass: Option<&str>,
        annotations: &[&MetadataAnnotation],
    ) -> bool {
        if self.filter_exprs.is_empty() {
            return true;
        }
        self.filter_exprs
            .iter()
            .all(|expr| expr.evaluate_in_graph(graph, metaclass, annotations))
    }
    pub fn matches_element(&self, id: &ElementId) -> bool {
        if self.expose_patterns.is_empty() {
            return true;
        }
        let qn = id.as_str();
        self.expose_patterns.iter().any(|pattern| {
            if let Some(prefix) = pattern.strip_suffix("::**") {
                qn == prefix
                    || qn.starts_with(&format!("{prefix}::"))
                    || qn.ends_with(&format!("::{prefix}"))
                    || qn.contains(&format!("::{prefix}::"))
            } else if let Some(prefix) = pattern.strip_suffix("::*") {
                let direct_root = qn
                    .strip_prefix(&format!("{prefix}::"))
                    .is_some_and(|rest| !rest.contains("::"));
                let direct_relative = qn
                    .rsplit_once(&format!("::{prefix}::"))
                    .is_some_and(|(_, rest)| !rest.contains("::"));
                direct_root || direct_relative
            } else {
                qn == pattern || qn.ends_with(&format!("::{pattern}"))
            }
        })
    }

    pub fn allows_metaclass(&self, metaclass: &str) -> bool {
        if self.element_filters.is_empty() {
            return true;
        }
        if self.element_filters.iter().any(|f| f == "false") {
            return false;
        }
        let sysml_tokens: Vec<&str> = self
            .element_filters
            .iter()
            .filter_map(|f| {
                if let Some(rest) = f.strip_prefix("SysML::") {
                    Some(rest)
                } else if f.ends_with("Definition") || f.ends_with("Usage") {
                    Some(f.as_str())
                } else {
                    None
                }
            })
            .collect();
        if sysml_tokens.is_empty() {
            return true;
        }
        sysml_tokens
            .iter()
            .any(|t| t.eq_ignore_ascii_case(metaclass))
    }

    pub fn allows_relationship(&self, kind: RelationshipKind) -> bool {
        self.include_relationships.is_empty() || self.include_relationships.contains(&kind)
    }
}
