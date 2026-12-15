//! Pure-Rust Trade Studies (`TradeStudies::TradeStudy`), parametric What-If sweeps,
//! 2D Pareto frontier computation, Tornado sensitivity analysis, and deterministic
//! Monte-Carlo simulation (Uniform, Normal, Triangular, LogNormal + Latin Hypercube Sampling).

use crate::expr::{eval_bool, eval_f64, SimValue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use syssur_model::DefinitionGraph;

type NamedMetrics = (String, BTreeMap<String, f64>);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TradeCriterion {
    pub name: String,
    pub attribute: String,
    pub weight: f64,
    /// `true` = higher is better, `false` = lower is better
    pub maximize: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TradeAlternativeScore {
    pub name: String,
    pub values: BTreeMap<String, f64>,
    pub weighted_score: f64,
    pub constraints_satisfied: bool,
    pub pareto_optimal: bool,
    pub rank: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TornadoBar {
    pub parameter: String,
    pub base_value: f64,
    pub low_output: f64,
    pub high_output: f64,
    pub swing: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TradeStudyReport {
    pub study_name: String,
    pub criteria: Vec<TradeCriterion>,
    pub alternatives: Vec<TradeAlternativeScore>,
    pub recommended: Option<String>,
    pub tornado: Vec<TornadoBar>,
}

impl TradeStudyReport {
    pub fn to_markdown(&self) -> String {
        let mut out = format!("# Trade Study: {}\n\n", self.study_name);
        if let Some(ref rec) = self.recommended {
            out.push_str(&format!("**Recommended Alternative:** `{rec}`\n\n"));
        }
        out.push_str("| Rank | Alternative | Weighted Score | Pareto | Constraints |");
        for c in &self.criteria {
            out.push_str(&format!(" {} |", c.name));
        }
        out.push_str("\n|---:|---|---:|:---:|:---:|");
        for _ in &self.criteria {
            out.push_str("---:|");
        }
        out.push('\n');
        for alt in &self.alternatives {
            out.push_str(&format!(
                "| {} | {} | {:.3} | {} | {} |",
                alt.rank,
                alt.name,
                alt.weighted_score,
                if alt.pareto_optimal { "Yes" } else { "-" },
                if alt.constraints_satisfied { "PASS" } else { "FAIL" },
            ));
            for c in &self.criteria {
                let v = alt.values.get(&c.attribute).copied().unwrap_or(0.0);
                out.push_str(&format!(" {v:.3} |"));
            }
            out.push('\n');
        }
        out
    }

    pub fn to_csv(&self) -> String {
        let mut out = String::from("rank,alternative,weighted_score,pareto_optimal,constraints_satisfied");
        for c in &self.criteria {
            out.push(',');
            out.push_str(&c.attribute);
        }
        out.push('\n');
        for alt in &self.alternatives {
            out.push_str(&format!(
                "{},\"{}\",{:.6},{},{}",
                alt.rank,
                alt.name.replace('"', "\"\""),
                alt.weighted_score,
                alt.pareto_optimal,
                alt.constraints_satisfied
            ));
            for c in &self.criteria {
                let v = alt.values.get(&c.attribute).copied().unwrap_or(0.0);
                out.push_str(&format!(",{v:.6}"));
            }
            out.push('\n');
        }
        out
    }
}

/// Evaluates all `TradeStudyNode` alternatives (or synthesizes alternatives from top-level
/// `PartDef`s when no explicit `TradeStudy` exists), computing weighted scores, Pareto
/// dominance, and Tornado sensitivity.
pub fn run_trade_study(
    graph: &DefinitionGraph,
    study_filter: Option<&str>,
    custom_criteria: &[TradeCriterion],
    what_if_overrides: &BTreeMap<String, f64>,
) -> TradeStudyReport {
    let selected_study = graph.trade_studies.values().find(|ts| {
        study_filter.is_none_or(|q| {
            ts.name.eq_ignore_ascii_case(q) || ts.id.as_str().eq_ignore_ascii_case(q)
        })
    });

    let (study_name, mut raw_alts): (String, Vec<NamedMetrics>) =
        if let Some(ts) = selected_study {
            let alts = ts
                .alternatives
                .iter()
                .map(|a| {
                    let mut m = BTreeMap::new();
                    for (k, v) in &a.attributes {
                        if let Some(num) = SimValue::parse_literal(v).as_f64() {
                            m.insert(k.clone(), num);
                        }
                    }
                    // Also inherit numeric attributes from a matching PartDef if alternative has none
                    if m.is_empty() {
                        let alt_low = a.name.to_ascii_lowercase();
                        if let Some(pd) = graph.part_defs.values().find(|d| {
                            let dl = d.name.to_ascii_lowercase();
                            dl == alt_low || dl.starts_with(&alt_low) || alt_low.contains(&dl)
                        }) {
                            for au in &pd.attribute_usages {
                                if let Some(num) = au
                                    .value_expr
                                    .as_deref()
                                    .and_then(|e| SimValue::parse_literal(e).as_f64())
                                {
                                    m.insert(au.name.clone(), num);
                                }
                            }
                        }
                    }
                    (a.name.clone(), m)
                })
                .collect();
            (ts.name.clone(), alts)
        } else {
            // Fall back to numeric PartDefs in the workspace
            let alts = graph
                .part_defs
                .values()
                .filter_map(|d| {
                    let mut m = BTreeMap::new();
                    for au in &d.attribute_usages {
                        if let Some(num) = au
                            .value_expr
                            .as_deref()
                            .and_then(|e| SimValue::parse_literal(e).as_f64())
                        {
                            m.insert(au.name.clone(), num);
                        }
                    }
                    if m.is_empty() {
                        None
                    } else {
                        Some((d.name.clone(), m))
                    }
                })
                .collect();
            ("WorkspaceTradeStudy".to_string(), alts)
        };

    // Apply What-If overrides (multiplicative or direct override by attribute name)
    for (_, vals) in &mut raw_alts {
        for (k, &ov) in what_if_overrides {
            if vals.contains_key(k) {
                vals.insert(k.clone(), ov);
            }
        }
    }

    // Build criteria list
    let criteria: Vec<TradeCriterion> = if !custom_criteria.is_empty() {
        custom_criteria.to_vec()
    } else {
        let mut attr_names = std::collections::BTreeSet::new();
        for (_, vals) in &raw_alts {
            for k in vals.keys() {
                attr_names.insert(k.clone());
            }
        }
        let n = attr_names.len().max(1) as f64;
        attr_names
            .into_iter()
            .map(|attr| {
                let lower = attr.to_ascii_lowercase();
                let maximize = lower.contains("eff")
                    || lower.contains("range")
                    || lower.contains("power")
                    || lower.contains("score")
                    || lower.contains("capacity")
                    || lower.contains("cooling")
                    || lower.contains("margin");
                TradeCriterion {
                    name: attr.clone(),
                    attribute: attr,
                    weight: 1.0 / n,
                    maximize,
                }
            })
            .collect()
    };

    // Normalize per criterion across alternatives
    let mut min_max = BTreeMap::<String, (f64, f64)>::new();
    for c in &criteria {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for (_, vals) in &raw_alts {
            let v = vals.get(&c.attribute).copied().unwrap_or(0.0);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        if !lo.is_finite() {
            lo = 0.0;
            hi = 1.0;
        }
        min_max.insert(c.attribute.clone(), (lo, hi));
    }

    let req_constraints: Vec<String> = graph
        .requirements
        .values()
        .flat_map(|r| r.require_constraints.iter().cloned())
        .collect();

    let weight_sum: f64 = criteria.iter().map(|c| c.weight.max(0.0)).sum::<f64>().max(1e-9);
    let mut scored: Vec<TradeAlternativeScore> = raw_alts
        .into_iter()
        .map(|(name, values)| {
            let mut score = 0.0;
            for c in &criteria {
                let v = values.get(&c.attribute).copied().unwrap_or(0.0);
                let (lo, hi) = min_max.get(&c.attribute).copied().unwrap_or((0.0, 1.0));
                let norm = if (hi - lo).abs() < 1e-12 {
                    1.0
                } else if c.maximize {
                    (v - lo) / (hi - lo)
                } else {
                    (hi - v) / (hi - lo)
                };
                score += (c.weight.max(0.0) / weight_sum) * norm;
            }
            let sim_env: BTreeMap<String, SimValue> = values
                .iter()
                .map(|(k, &v)| (k.clone(), SimValue::Real(v)))
                .collect();
            let constraints_ok = req_constraints.iter().all(|expr| {
                // Only enforce constraints whose referenced symbols overlap this alternative
                let touches = values.keys().any(|k| expr.contains(k.as_str()));
                !touches || eval_bool(expr, &sim_env)
            });
            TradeAlternativeScore {
                name,
                values,
                weighted_score: score,
                constraints_satisfied: constraints_ok,
                pareto_optimal: true,
                rank: 0,
            }
        })
        .collect();

    // Compute Pareto dominance across all criteria
    let n_alts = scored.len();
    for i in 0..n_alts {
        for j in 0..n_alts {
            if i == j {
                continue;
            }
            let mut all_ge = true;
            let mut any_gt = false;
            for c in &criteria {
                let vi = scored[i].values.get(&c.attribute).copied().unwrap_or(0.0);
                let vj = scored[j].values.get(&c.attribute).copied().unwrap_or(0.0);
                let better_j = if c.maximize { vj > vi + 1e-9 } else { vj + 1e-9 < vi };
                let worse_j = if c.maximize { vj + 1e-9 < vi } else { vj > vi + 1e-9 };
                if worse_j {
                    all_ge = false;
                    break;
                }
                if better_j {
                    any_gt = true;
                }
            }
            if all_ge && any_gt && scored[j].constraints_satisfied {
                scored[i].pareto_optimal = false;
                break;
            }
        }
    }

    scored.sort_by(|a, b| {
        b.constraints_satisfied
            .cmp(&a.constraints_satisfied)
            .then_with(|| {
                b.weighted_score
                    .partial_cmp(&a.weighted_score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });
    for (idx, alt) in scored.iter_mut().enumerate() {
        alt.rank = idx + 1;
    }

    let recommended = scored
        .iter()
        .find(|a| a.constraints_satisfied)
        .or_else(|| scored.first())
        .map(|a| a.name.clone());

    // Tornado sensitivity around top alternative (±20% per criterion)
    let mut tornado = Vec::new();
    if let Some(best) = scored.first() {
        for c in &criteria {
            let base = best.values.get(&c.attribute).copied().unwrap_or(0.0);
            let (lo, hi) = min_max.get(&c.attribute).copied().unwrap_or((0.0, 1.0));
            let span = (hi - lo).abs().max(1e-6);
            let delta = (base.abs() * 0.2).max(0.1 * span);
            let norm_fn = |val: f64| {
                let n = if c.maximize {
                    (val - lo) / span
                } else {
                    (hi - val) / span
                };
                (c.weight.max(0.0) / weight_sum) * n.clamp(0.0, 1.5)
            };
            let base_c = norm_fn(base);
            let low_out = best.weighted_score - base_c + norm_fn(base - delta);
            let high_out = best.weighted_score - base_c + norm_fn(base + delta);
            tornado.push(TornadoBar {
                parameter: c.name.clone(),
                base_value: base,
                low_output: low_out.min(high_out),
                high_output: low_out.max(high_out),
                swing: (high_out - low_out).abs(),
            });
        }
        tornado.sort_by(|a, b| {
            b.swing
                .partial_cmp(&a.swing)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    TradeStudyReport {
        study_name,
        criteria,
        alternatives: scored,
        recommended,
        tornado,
    }
}

// ============================================================================
// Monte-Carlo Simulation (Deterministic PRNG + LHS + Quantiles + Req Pass Rate)
// ============================================================================

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Distribution {
    Uniform { min: f64, max: f64 },
    Normal { mean: f64, std_dev: f64 },
    Triangular { min: f64, mode: f64, max: f64 },
    LogNormal { mu: f64, sigma: f64 },
}

impl Distribution {
    /// Inverse CDF (quantile function) for `u in (0, 1)` — supports both random and LHS sampling.
    pub fn inverse_cdf(&self, u_raw: f64) -> f64 {
        let u = u_raw.clamp(1e-7, 1.0 - 1e-7);
        match *self {
            Self::Uniform { min, max } => min + u * (max - min),
            Self::Normal { mean, std_dev } => mean + std_dev.abs() * inv_normal_cdf(u),
            Self::Triangular { min, mode, max } => {
                let span = (max - min).max(1e-12);
                let m = mode.clamp(min, max);
                let fc = (m - min) / span;
                if u < fc {
                    min + (u * span * (m - min)).max(0.0).sqrt()
                } else {
                    max - ((1.0 - u) * span * (max - m)).max(0.0).sqrt()
                }
            }
            Self::LogNormal { mu, sigma } => (mu + sigma.abs() * inv_normal_cdf(u)).exp(),
        }
    }
}

/// Rational Acklam approximation of the standard normal inverse CDF $\Phi^{-1}(p)$.
fn inv_normal_cdf(p: f64) -> f64 {
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
    ];
    let plow = 0.02425;
    let phigh = 1.0 - plow;
    if p < plow {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= phigh {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonteCarloInput {
    pub name: String,
    pub distribution: Distribution,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonteCarloOutputExpr {
    pub name: String,
    pub expression: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonteCarloConfig {
    pub samples: usize,
    pub seed: u64,
    pub latin_hypercube: bool,
    pub inputs: Vec<MonteCarloInput>,
    pub outputs: Vec<MonteCarloOutputExpr>,
    /// Named boolean requirement constraints `(label, expression)`
    pub constraints: Vec<(String, String)>,
}

impl Default for MonteCarloConfig {
    fn default() -> Self {
        Self {
            samples: 500,
            seed: 42,
            latin_hypercube: true,
            inputs: Vec::new(),
            outputs: Vec::new(),
            constraints: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistogramBin {
    pub lo: f64,
    pub hi: f64,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutputStats {
    pub name: String,
    pub mean: f64,
    pub std_dev: f64,
    pub min: f64,
    pub p5: f64,
    pub p50: f64,
    pub p95: f64,
    pub max: f64,
    pub histogram: Vec<HistogramBin>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RequirementPassRate {
    pub label: String,
    pub expression: String,
    pub passed: usize,
    pub total: usize,
    pub pass_rate_pct: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonteCarloReport {
    pub samples: usize,
    pub seed: u64,
    pub latin_hypercube: bool,
    pub outputs: Vec<OutputStats>,
    pub requirement_pass_rates: Vec<RequirementPassRate>,
    pub overall_pass_rate_pct: f64,
}

impl MonteCarloReport {
    pub fn to_markdown(&self) -> String {
        let mut out = format!(
            "# Monte-Carlo Simulation ({} samples, LHS={}, seed={})\n\n",
            self.samples, self.latin_hypercube, self.seed
        );
        out.push_str(&format!(
            "**Overall Requirement Satisfaction:** {:.1}%\n\n",
            self.overall_pass_rate_pct
        ));
        out.push_str("| Output | Mean | Std Dev | P5 | P50 | P95 | Min | Max |\n");
        out.push_str("|---|---:|---:|---:|---:|---:|---:|---:|\n");
        for o in &self.outputs {
            out.push_str(&format!(
                "| {} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} |\n",
                o.name, o.mean, o.std_dev, o.p5, o.p50, o.p95, o.min, o.max
            ));
        }
        if !self.requirement_pass_rates.is_empty() {
            out.push_str("\n## Requirement Satisfaction Rates\n\n");
            out.push_str("| Requirement | Constraint | Pass Rate |\n|---|---|---:|\n");
            for r in &self.requirement_pass_rates {
                out.push_str(&format!(
                    "| {} | `{}` | {:.1}% ({}/{}) |\n",
                    r.label, r.expression, r.pass_rate_pct, r.passed, r.total
                ));
            }
        }
        out
    }

    pub fn to_csv(&self) -> String {
        let mut out = String::from("output,mean,std_dev,min,p5,p50,p95,max\n");
        for o in &self.outputs {
            out.push_str(&format!(
                "\"{}\",{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6}\n",
                o.name.replace('"', "\"\""),
                o.mean,
                o.std_dev,
                o.min,
                o.p5,
                o.p50,
                o.p95,
                o.max
            ));
        }
        out
    }
}

/// Deterministic SplitMix64 PRNG (zero external RNG crate required, identical on Native & WASM).
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        (bits as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    fn shuffle(&mut self, slice: &mut [usize]) {
        for i in (1..slice.len()).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            slice.swap(i, j);
        }
    }
}

/// Derives a default `MonteCarloConfig` directly from a workspace `DefinitionGraph`
/// (numeric part attributes ±10% Normal uncertainty + `require constraint` checks).
pub fn default_monte_carlo_from_graph(graph: &DefinitionGraph) -> MonteCarloConfig {
    let mut cfg = MonteCarloConfig::default();
    let mut seen = std::collections::BTreeSet::new();
    for def in graph.part_defs.values() {
        for au in &def.attribute_usages {
            if !seen.insert(au.name.clone()) {
                continue;
            }
            if let Some(val) = au
                .value_expr
                .as_deref()
                .and_then(|e| SimValue::parse_literal(e).as_f64())
            {
                let std_dev = (val.abs() * 0.08).max(0.5);
                cfg.inputs.push(MonteCarloInput {
                    name: au.name.clone(),
                    distribution: Distribution::Normal {
                        mean: val,
                        std_dev,
                    },
                });
            }
        }
    }
    for req in graph.requirements.values() {
        for (i, c) in req.require_constraints.iter().enumerate() {
            let lbl = if req.require_constraints.len() == 1 {
                req.name.clone()
            } else {
                format!("{}#{}", req.name, i + 1)
            };
            cfg.constraints.push((lbl, c.clone()));
        }
    }
    if cfg.outputs.is_empty() {
        for inp in cfg.inputs.iter().take(4) {
            cfg.outputs.push(MonteCarloOutputExpr {
                name: inp.name.clone(),
                expression: inp.name.clone(),
            });
        }
    }
    cfg
}

/// Runs a deterministic Monte-Carlo simulation with optional Latin Hypercube Sampling.
pub fn run_monte_carlo(cfg: &MonteCarloConfig) -> Result<MonteCarloReport, String> {
    let n = cfg.samples.clamp(10, 50_000);
    let mut rng = SplitMix64(cfg.seed);

    // Pre-generate sample columns per input (with stratified LHS permutations when enabled)
    let mut input_columns: Vec<Vec<f64>> = Vec::with_capacity(cfg.inputs.len());
    for inp in &cfg.inputs {
        let mut col = Vec::with_capacity(n);
        if cfg.latin_hypercube {
            let mut strata: Vec<usize> = (0..n).collect();
            rng.shuffle(&mut strata);
            for s in strata {
                let u = (s as f64 + rng.next_f64()) / (n as f64);
                col.push(inp.distribution.inverse_cdf(u));
            }
        } else {
            for _ in 0..n {
                col.push(inp.distribution.inverse_cdf(rng.next_f64()));
            }
        }
        input_columns.push(col);
    }

    let mut out_samples: Vec<Vec<f64>> = cfg
        .outputs
        .iter()
        .map(|_| Vec::with_capacity(n))
        .collect();
    let mut req_pass_counts = vec![0usize; cfg.constraints.len()];
    let mut all_pass_count = 0usize;

    let mut env = BTreeMap::<String, SimValue>::new();
    for sample_idx in 0..n {
        env.clear();
        for (inp, col) in cfg.inputs.iter().zip(input_columns.iter()) {
            env.insert(inp.name.clone(), SimValue::Real(col[sample_idx]));
        }
        for (o_idx, o_expr) in cfg.outputs.iter().enumerate() {
            let v = eval_f64(&o_expr.expression, &env).unwrap_or(0.0);
            env.insert(o_expr.name.clone(), SimValue::Real(v));
            out_samples[o_idx].push(v);
        }
        let mut sample_ok = true;
        for (c_idx, (_, c_expr)) in cfg.constraints.iter().enumerate() {
            if eval_bool(c_expr, &env) {
                req_pass_counts[c_idx] += 1;
            } else {
                sample_ok = false;
            }
        }
        if sample_ok {
            all_pass_count += 1;
        }
    }

    let outputs: Vec<OutputStats> = cfg
        .outputs
        .iter()
        .zip(out_samples.iter_mut())
        .map(|(o_expr, vals)| compute_output_stats(&o_expr.name, vals))
        .collect();

    let requirement_pass_rates: Vec<RequirementPassRate> = cfg
        .constraints
        .iter()
        .zip(req_pass_counts)
        .map(|((label, expr), passed)| RequirementPassRate {
            label: label.clone(),
            expression: expr.clone(),
            passed,
            total: n,
            pass_rate_pct: (passed as f64) * 100.0 / (n as f64),
        })
        .collect();

    let overall_pass_rate_pct = if cfg.constraints.is_empty() {
        100.0
    } else {
        (all_pass_count as f64) * 100.0 / (n as f64)
    };

    Ok(MonteCarloReport {
        samples: n,
        seed: cfg.seed,
        latin_hypercube: cfg.latin_hypercube,
        outputs,
        requirement_pass_rates,
        overall_pass_rate_pct,
    })
}

fn compute_output_stats(name: &str, vals: &mut [f64]) -> OutputStats {
    if vals.is_empty() {
        return OutputStats {
            name: name.to_string(),
            mean: 0.0,
            std_dev: 0.0,
            min: 0.0,
            p5: 0.0,
            p50: 0.0,
            p95: 0.0,
            max: 0.0,
            histogram: Vec::new(),
        };
    }
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = vals.len() as f64;
    let mean = vals.iter().sum::<f64>() / n;
    let var = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
    let min = vals[0];
    let max = vals[vals.len() - 1];
    let quantile = |q: f64| -> f64 {
        let pos = (q * (vals.len().saturating_sub(1) as f64)).clamp(0.0, (vals.len() - 1) as f64);
        let lo = pos.floor() as usize;
        let hi = pos.ceil() as usize;
        let frac = pos - (lo as f64);
        vals[lo] * (1.0 - frac) + vals[hi] * frac
    };

    let n_bins = 20usize;
    let span = (max - min).max(1e-9);
    let bin_w = span / (n_bins as f64);
    let mut counts = vec![0usize; n_bins];
    for &v in vals.iter() {
        let idx = (((v - min) / bin_w).floor() as usize).min(n_bins - 1);
        counts[idx] += 1;
    }
    let histogram = counts
        .into_iter()
        .enumerate()
        .map(|(i, count)| HistogramBin {
            lo: min + (i as f64) * bin_w,
            hi: min + ((i + 1) as f64) * bin_w,
            count,
        })
        .collect();

    OutputStats {
        name: name.to_string(),
        mean,
        std_dev: var.sqrt(),
        min,
        p5: quantile(0.05),
        p50: quantile(0.50),
        p95: quantile(0.95),
        max,
        histogram,
    }
}
