use serde::Deserialize;
use std::sync::OnceLock;

pub const PART2B_REQUIREMENTS_JSON: &str =
    include_str!("../../../tools/omg-conformance/part2b_requirements.json");

#[derive(Clone, Debug, Deserialize)]
pub struct Part2bContract {
    pub schema_version: u32,
    pub expected_named_units: usize,
    pub revision: Part2bRevision,
    pub requirements: Vec<Part2bRequirement>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Part2bRevision {
    pub release: String,
    #[serde(rename = "release_pdf")]
    pub pdf: Part2bPdfRevision,
    pub toolkit: Option<String>,
    pub part2a_requirements_sha256: Option<String>,
    pub canonical_model_sha256: String,
    pub canonical_metamodel_sha256: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Part2bPdfRevision {
    pub path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Part2bRequirement {
    pub id: String,
    pub clause: String,
    pub name: String,
    pub kind: String,
    #[serde(rename = "type")]
    pub requirement_type: String,
    pub status: String,
    pub details: Part2bRequirementDetails,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Part2bRequirementDetails {
    #[serde(default)]
    pub source_type: Option<String>,
    #[serde(default)]
    pub target_type: Option<String>,
    #[serde(default)]
    pub general_mappings: Vec<String>,
    #[serde(default)]
    pub owned_mappings: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub qualifiers: Vec<String>,
    #[serde(default)]
    pub filters: Option<String>,
    #[serde(default)]
    pub blocked_markers: Vec<String>,
    #[serde(default)]
    pub operations: Vec<Part2bOperation>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Part2bOperation {
    #[serde(default)]
    pub owner: Option<String>,
    pub name: String,
    #[serde(default)]
    pub signature: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default, rename = "abstract")]
    pub is_abstract: bool,
}

pub fn part2b_contract() -> &'static Part2bContract {
    static CONTRACT: OnceLock<Part2bContract> = OnceLock::new();
    CONTRACT.get_or_init(|| {
        serde_json::from_str(PART2B_REQUIREMENTS_JSON)
            .expect("embedded Part 2b contract must be valid")
    })
}

pub fn named_units() -> impl Iterator<Item = &'static Part2bRequirement> {
    part2b_contract().requirements.iter().filter(|requirement| {
        matches!(
            requirement.requirement_type.as_str(),
            "initializer-unit" | "factory-unit" | "mapping-unit"
        )
    })
}

pub fn mapping_rules() -> impl Iterator<Item = &'static Part2bRequirement> {
    named_units().filter(|requirement| requirement.requirement_type == "mapping-unit")
}

pub fn initializer_units() -> impl Iterator<Item = &'static Part2bRequirement> {
    named_units().filter(|requirement| requirement.requirement_type == "initializer-unit")
}

pub fn factory_units() -> impl Iterator<Item = &'static Part2bRequirement> {
    named_units().filter(|requirement| requirement.requirement_type == "factory-unit")
}
