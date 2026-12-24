use crate::contract::Part2bContract;
use std::collections::BTreeSet;
use syssur_model::CanonicalModel;

pub const SYSML_V1_LIBRARY_SYSML: &str = include_str!("../sysml_v1_library.sysml");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SysMLv1LibraryArtifact {
    pub text: &'static str,
    pub canonical: CanonicalModel,
    pub qualified_names: BTreeSet<String>,
    pub validation_diagnostics: Vec<String>,
}

pub fn sysml_v1_library() -> Result<SysMLv1LibraryArtifact, String> {
    let files = std::collections::BTreeMap::from([(
        "SysMLv1Library.sysml".to_string(),
        SYSML_V1_LIBRARY_SYSML.to_string(),
    )]);
    let parsed = syssur_lang::SysmlEngine::parse_workspace(&files);
    let validation_diagnostics = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == syssur_model::DiagnosticSeverity::Error)
        .map(|diagnostic| {
            let line = SYSML_V1_LIBRARY_SYSML[..diagnostic.span.start]
                .bytes()
                .filter(|byte| *byte == b'\n')
                .count()
                + 1;
            format!("{}:{}: {}", diagnostic.span.file, line, diagnostic.message)
        })
        .collect::<Vec<_>>();
    let user_qualified_names = parsed
        .canonical
        .elements
        .values()
        .filter_map(|element| element.qualified_name.clone())
        .collect();
    let canonical = parsed.canonical;
    Ok(SysMLv1LibraryArtifact {
        text: SYSML_V1_LIBRARY_SYSML,
        canonical,
        qualified_names: user_qualified_names,
        validation_diagnostics,
    })
}

pub fn validate_contract_library(
    contract: &Part2bContract,
    artifact: &SysMLv1LibraryArtifact,
) -> Result<usize, String> {
    let expected = contract
        .requirements
        .iter()
        .filter(|requirement| requirement.requirement_type == "v1-library-member")
        .map(|requirement| requirement.name.as_str())
        .collect::<BTreeSet<_>>();
    let missing = expected
        .iter()
        .filter(|name| !artifact.qualified_names.contains(**name))
        .map(|name| (*name).to_string())
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Err(format!(
            "Clause 7.3.2 library members missing after canonical parse: {}",
            missing.join(", ")
        ));
    }
    Ok(expected.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clause_7_3_2_library_is_complete_and_canonical() {
        let artifact = sysml_v1_library().expect("Clause 7.3.2 library must install");
        assert_eq!(
            validate_contract_library(crate::contract::part2b_contract(), &artifact)
                .expect("all contract library names"),
            18
        );
        assert!(artifact
            .qualified_names
            .contains("SysMLv1Library::AddValueAction"));
        assert!(artifact
            .qualified_names
            .contains("SysMLv1Library::Enumerations::ControlValueKind"));
        assert!(artifact.canonical.elements.values().any(|element| {
            element.qualified_name.as_deref() == Some("SysMLv1Library::AddValueAction")
        }));
        assert_eq!(
            artifact
                .validation_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.contains("validateFeatureReferenceExpression"))
                .count(),
            2,
            "unexpected validation drift in the exact Clause 7.3.2 text"
        );
    }
}
