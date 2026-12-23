use super::*;

pub(crate) fn push_metadata_candidates(
    sources: &CandidateSources<'_>,
    out: &mut Vec<CompletionItem>,
) {
    let graph = sources.graph;
    let external_libs = sources.external_libs;
    let include_stdlib = sources.include_stdlib;
    for meta in graph
        .generic_elements
        .values()
        .filter(|e| e.kind == SysmlElementKind::Metadata && e.is_def)
    {
        push_candidate(
            out,
            meta.name.clone(),
            meta.name.clone(),
            CompletionKind::Metadata,
            Some("metadata def".to_string()),
            meta.doc.clone(),
            1,
        );
    }
    push_candidate(
        out,
        "DiagramLayout",
        "DiagramLayout",
        CompletionKind::Metadata,
        Some("Syssur diagram layout metadata".to_string()),
        None,
        2,
    );
    push_candidate(
        out,
        "AlmItem",
        "AlmItem",
        CompletionKind::Metadata,
        Some("Syssur ALM / Codebeamer / OSLC sync binding metadata".to_string()),
        None,
        2,
    );
    push_candidate(
        out,
        "MigrationSource",
        "MigrationSource",
        CompletionKind::Metadata,
        Some("Syssur SysML v1 migration source traceability metadata".to_string()),
        None,
        2,
    );
    for (kw, detail) in [
        ("Asil", "ISO 26262 ASIL classification metadata (@Asil)"),
        (
            "AsilDecomposition",
            "ISO 26262-9 ASIL decomposition metadata (@AsilDecomposition)",
        ),
        (
            "FreedomFromInterference",
            "ISO 26262-9 Freedom From Interference justification (@FreedomFromInterference)",
        ),
        (
            "FailureMode",
            "ISO 26262 FMEA/FTA failure mode metadata (@FailureMode)",
        ),
        (
            "FaultTreeGate",
            "ISO 26262 FTA logic gate override metadata (@FaultTreeGate)",
        ),
        ("Asset", "ISO 21434 cybersecurity asset metadata (@Asset)"),
        ("Threat", "ISO 21434 threat scenario metadata (@Threat)"),
        (
            "AttackVector",
            "ISO 21434 MITRE CWE attack step metadata (@AttackVector)",
        ),
        (
            "CyberControl",
            "ISO 21434 cybersecurity countermeasure metadata (@CyberControl)",
        ),
        ("CAL", "ISO 21434 Cybersecurity Assurance Level (@CAL)"),
        (
            "Requires",
            "MBPLE cross-variation implication constraint (@Requires)",
        ),
        ("Excludes", "MBPLE mutual exclusion constraint (@Excludes)"),
        (
            "VariantGroup",
            "MBPLE variation point discipline & cardinality (@VariantGroup)",
        ),
        (
            "SuspectBaseline",
            "SysML v2 traceability upstream baseline fingerprint (@SuspectBaseline)",
        ),
        (
            "LinkReview",
            "SysML v2 traceability suspect link acknowledgement (@LinkReview)",
        ),
        (
            "IdScheme",
            "Requirements automatic numbering scheme (@IdScheme)",
        ),
        (
            "GlossaryTerm",
            "Requirements domain glossary term & constraint binding (@GlossaryTerm)",
        ),
        ("Ecu", "AUTOSAR ECU instance / machine metadata (@Ecu)"),
        (
            "SwComponent",
            "AUTOSAR Classic/Adaptive software component metadata (@SwComponent)",
        ),
        (
            "Runnable",
            "AUTOSAR SW-C runnable entity metadata (@Runnable)",
        ),
        (
            "SenderReceiver",
            "AUTOSAR Classic Sender-Receiver interface metadata (@SenderReceiver)",
        ),
        (
            "ClientServer",
            "AUTOSAR Classic Client-Server interface metadata (@ClientServer)",
        ),
        (
            "ServiceInterface",
            "AUTOSAR Adaptive SOME/IP Service-Interface metadata (@ServiceInterface)",
        ),
        (
            "AutosarDataType",
            "AUTOSAR ImplementationDataType mapping metadata (@AutosarDataType)",
        ),
        (
            "malfunction",
            "ISO 26262 MalfunctioningBehavior semantic prefix (#malfunction)",
        ),
        (
            "hazardousEvent",
            "ISO 26262 HazardousEvent semantic prefix (#hazardousEvent)",
        ),
        (
            "safetyGoal",
            "ISO 26262 SafetyGoal semantic prefix (#safetyGoal)",
        ),
        (
            "fsr",
            "ISO 26262 FunctionalSafetyRequirement semantic prefix (#fsr)",
        ),
        (
            "tsr",
            "ISO 26262 TechnicalSafetyRequirement semantic prefix (#tsr)",
        ),
        ("asset", "ISO 21434 CyberAsset semantic prefix (#asset)"),
        (
            "damageScenario",
            "ISO 21434 DamageScenario semantic prefix (#damageScenario)",
        ),
        (
            "threatScenario",
            "ISO 21434 ThreatScenario semantic prefix (#threatScenario)",
        ),
        (
            "attackPath",
            "ISO 21434 AttackPath semantic prefix (#attackPath)",
        ),
        (
            "cyberGoal",
            "ISO 21434 CybersecurityGoal semantic prefix (#cyberGoal)",
        ),
        (
            "cyberControl",
            "ISO 21434 CybersecurityControl semantic prefix (#cyberControl)",
        ),
    ] {
        push_candidate(
            out,
            kw,
            kw,
            CompletionKind::Metadata,
            Some(detail.to_string()),
            None,
            2,
        );
    }
    if include_stdlib {
        for (pkg, syms) in cached_stdlib_symbols() {
            for s in syms.iter().filter(|s| s.kind == "metadata def") {
                push_candidate(
                    out,
                    s.name.clone(),
                    s.name.clone(),
                    CompletionKind::Metadata,
                    Some(format!("{pkg} metadata def")),
                    s.doc.clone(),
                    3,
                );
            }
        }
    }
    for (lib_name, syms) in external_libs {
        for s in syms.iter().filter(|s| s.kind.contains("metadata")) {
            push_candidate(
                out,
                s.name.clone(),
                s.name.clone(),
                CompletionKind::Metadata,
                Some(format!("{lib_name} metadata")),
                s.doc.clone(),
                3,
            );
        }
    }
}

pub(crate) fn push_import_candidates(
    sources: &CandidateSources<'_>,
    out: &mut Vec<CompletionItem>,
) {
    let graph = sources.graph;
    let external_libs = sources.external_libs;
    let include_stdlib = sources.include_stdlib;
    for pkg in graph.packages.values() {
        let qn = pkg.id.as_str();
        push_candidate(
            out,
            format!("{qn}::*"),
            format!("{qn}::*;"),
            CompletionKind::Package,
            Some("Import all members from workspace package".to_string()),
            None,
            1,
        );
        push_candidate(
            out,
            qn.to_string(),
            qn.to_string(),
            CompletionKind::Package,
            Some("Workspace package".to_string()),
            None,
            2,
        );
    }
    if include_stdlib {
        for entry in stdlib_catalog() {
            let pkg = &entry.package_name;
            let rank = if matches!(
                pkg.as_str(),
                "ScalarValues" | "ISQ" | "SI" | "Views" | "SysML"
            ) {
                2
            } else {
                4
            };
            push_candidate(
                out,
                format!("{pkg}::*"),
                format!("{pkg}::*;"),
                CompletionKind::Stdlib,
                Some(entry.category.label().to_string()),
                None,
                rank,
            );
        }
    }
    for lib_name in external_libs.keys() {
        push_candidate(
            out,
            format!("{lib_name}::*"),
            format!("{lib_name}::*;"),
            CompletionKind::Library,
            Some("External library package".to_string()),
            None,
            3,
        );
    }
}
