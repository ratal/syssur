//! Auto-generated interactive UI Mock-up descriptors derived purely from native
//! SysML v2 attributes, ports, enumerations, constraints, and behavioral triggers
//! (zero proprietary `@UiWidget` metadata required).

use crate::expr::SimValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use syssur_model::{ActionNode, ActionNodeKind, DefinitionGraph, SysmlElementKind};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MockupWidgetKind {
    Slider { min: f64, max: f64, step: f64 },
    Toggle,
    EnumSelector { options: Vec<String> },
    SignalButton { signal_name: String },
    Gauge { min: f64, max: f64, unit: String },
    Led,
    Readout { unit: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MockupWidget {
    pub id: String,
    pub label: String,
    pub owner: String,
    pub variable_key: String,
    pub kind: MockupWidgetKind,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AutoMockupSpec {
    pub controls: Vec<MockupWidget>,
    pub triggers: Vec<MockupWidget>,
    pub indicators: Vec<MockupWidget>,
}

/// Automatically derives interactive UI Mock-up controls, signal push-buttons, and
/// live indicators directly from native SysML v2 model elements.
pub fn derive_auto_mockup(graph: &DefinitionGraph) -> AutoMockupSpec {
    let mut spec = AutoMockupSpec::default();
    let mut seen_vars = BTreeSet::new();
    let mut seen_signals = BTreeSet::new();

    // Collect enum literals per enum def name
    let mut enums_by_name = std::collections::BTreeMap::<String, Vec<String>>::new();
    for el in graph.generic_elements.values() {
        if el.kind == SysmlElementKind::Enum && el.is_def {
            let lits: Vec<String> = el
                .members
                .iter()
                .map(|m| m.trim().to_string())
                .filter(|m| !m.is_empty())
                .collect();
            if !lits.is_empty() {
                enums_by_name.insert(el.name.clone(), lits);
            }
        }
    }

    // 1. Derive Controls & Indicators from PartDef / PartUsage attributes
    for def in graph.part_defs.values() {
        for au in &def.attribute_usages {
            if !seen_vars.insert(au.name.clone()) {
                continue;
            }
            let ty = au
                .type_name
                .as_deref()
                .unwrap_or("Real")
                .rsplit("::")
                .next()
                .unwrap_or("Real");
            let init_val = au
                .value_expr
                .as_deref()
                .map(SimValue::parse_literal)
                .unwrap_or(SimValue::Real(0.0));
            let unit = extract_unit_hint(au.value_expr.as_deref().unwrap_or(""));

            if let Some(opts) = enums_by_name.get(ty) {
                spec.controls.push(MockupWidget {
                    id: format!("ctrl_{}", au.name),
                    label: au.name.clone(),
                    owner: def.name.clone(),
                    variable_key: au.name.clone(),
                    kind: MockupWidgetKind::EnumSelector {
                        options: opts.clone(),
                    },
                });
                continue;
            }

            if ty.eq_ignore_ascii_case("boolean") || matches!(init_val, SimValue::Bool(_)) {
                spec.controls.push(MockupWidget {
                    id: format!("ctrl_{}", au.name),
                    label: au.name.clone(),
                    owner: def.name.clone(),
                    variable_key: au.name.clone(),
                    kind: MockupWidgetKind::Toggle,
                });
                spec.indicators.push(MockupWidget {
                    id: format!("led_{}", au.name),
                    label: au.name.clone(),
                    owner: def.name.clone(),
                    variable_key: au.name.clone(),
                    kind: MockupWidgetKind::Led,
                });
            } else if let Some(num) = init_val.as_f64() {
                let (min, max) = infer_slider_bounds(num);
                let step = if ty.eq_ignore_ascii_case("integer") {
                    1.0
                } else {
                    ((max - min) / 100.0).max(0.01)
                };
                spec.controls.push(MockupWidget {
                    id: format!("ctrl_{}", au.name),
                    label: au.name.clone(),
                    owner: def.name.clone(),
                    variable_key: au.name.clone(),
                    kind: MockupWidgetKind::Slider { min, max, step },
                });
                spec.indicators.push(MockupWidget {
                    id: format!("gauge_{}", au.name),
                    label: au.name.clone(),
                    owner: def.name.clone(),
                    variable_key: au.name.clone(),
                    kind: MockupWidgetKind::Gauge { min, max, unit },
                });
            } else {
                spec.indicators.push(MockupWidget {
                    id: format!("read_{}", au.name),
                    label: au.name.clone(),
                    owner: def.name.clone(),
                    variable_key: au.name.clone(),
                    kind: MockupWidgetKind::Readout { unit },
                });
            }
        }
    }

    // 2. Derive Signal Push-Buttons from StateTransition triggers and AcceptAction nodes
    for tr in &graph.transitions {
        let Some(ref trig) = tr.trigger else {
            continue;
        };
        let cleaned = trig
            .trim()
            .trim_start_matches("accept ")
            .trim()
            .split(':')
            .next()
            .unwrap_or(trig)
            .trim();
        if cleaned.is_empty()
            || cleaned.starts_with("after ")
            || cleaned.starts_with("when ")
            || !seen_signals.insert(cleaned.to_string())
        {
            continue;
        }
        spec.triggers.push(MockupWidget {
            id: format!("sig_{cleaned}"),
            label: cleaned.to_string(),
            owner: tr.owner_scope.short_name().to_string(),
            variable_key: cleaned.to_string(),
            kind: MockupWidgetKind::SignalButton {
                signal_name: cleaned.to_string(),
            },
        });
    }

    for act in graph.actions.values() {
        collect_accept_signals(act, &mut seen_signals, &mut spec.triggers);
    }

    spec
}

fn collect_accept_signals(
    node: &ActionNode,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<MockupWidget>,
) {
    if matches!(node.kind, ActionNodeKind::Accept) {
        let sig = node
            .detail
            .as_deref()
            .unwrap_or(&node.name)
            .trim()
            .trim_start_matches("accept ")
            .split(':')
            .next()
            .unwrap_or(&node.name)
            .trim();
        if !sig.is_empty() && seen.insert(sig.to_string()) {
            out.push(MockupWidget {
                id: format!("sig_{sig}"),
                label: sig.to_string(),
                owner: node.id.short_name().to_string(),
                variable_key: sig.to_string(),
                kind: MockupWidgetKind::SignalButton {
                    signal_name: sig.to_string(),
                },
            });
        }
    }
    for ch in &node.children {
        collect_accept_signals(ch, seen, out);
    }
}

fn infer_slider_bounds(initial: f64) -> (f64, f64) {
    if initial.abs() < 1e-9 {
        (0.0, 100.0)
    } else if initial > 0.0 {
        (0.0, (initial * 2.5).max(10.0))
    } else {
        (initial * 2.0, initial.abs() * 2.0)
    }
}

fn extract_unit_hint(expr: &str) -> String {
    if let Some(start) = expr.find('[') {
        if let Some(end) = expr[start + 1..].find(']') {
            return expr[start + 1..start + 1 + end].trim().to_string();
        }
    }
    String::new()
}
