//! Pure-Rust AUTOSAR Classic & Adaptive ARXML gateway for SysML v2 models,
//! powered by `autosar-data` with official XSD metamodel validation (Native & WASM).
#![warn(missing_docs)]

mod adaptive;
mod classic;
mod extract;

use autosar_data::AutosarVersion;
use serde::{Deserialize, Serialize};
use syssur_model::DefinitionGraph;
use thiserror::Error;

/// Failure while producing or validating AUTOSAR ARXML.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ArxmlError {
    /// The model could not be expressed in the requested AUTOSAR schema.
    #[error("{0}")]
    Build(String),
    /// A document violates the AUTOSAR XSD.
    #[error("Strict ARXML validation failed for {filename}: {source}")]
    Validation {
        /// Name of the generated file that failed validation.
        filename: String,
        /// Validation error reported by `autosar-data`.
        #[source]
        source: autosar_data::AutosarDataError,
    },
}

/// Target AUTOSAR platform architecture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArxmlPlatform {
    /// AUTOSAR Classic Platform schema.
    #[default]
    Classic,
    /// AUTOSAR Adaptive Platform schema.
    Adaptive,
}

impl ArxmlPlatform {
    /// Returns the user-facing platform name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Classic => "AUTOSAR Classic",
            Self::Adaptive => "AUTOSAR Adaptive",
        }
    }

    /// Parses a CLI/configuration platform label.
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "classic" | "cp" => Some(Self::Classic),
            "adaptive" | "ap" => Some(Self::Adaptive),
            _ => None,
        }
    }
}

/// Supported AUTOSAR schema release versions (`autosar-data` XSD revisions).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArxmlVersion {
    /// AUTOSAR release 2022-11.
    R22_11,
    /// AUTOSAR release 2023-11.
    #[default]
    R23_11,
    /// AUTOSAR release 2024-11.
    R24_11,
}

impl ArxmlVersion {
    /// Returns the canonical release label used in UI and configuration.
    pub const fn label(self) -> &'static str {
        match self {
            Self::R22_11 => "R22-11",
            Self::R23_11 => "R23-11",
            Self::R24_11 => "R24-11",
        }
    }

    /// Parses supported release spellings and numeric schema aliases.
    pub fn parse_str(raw: &str) -> Option<Self> {
        let norm = raw.trim().to_ascii_uppercase().replace('_', "-");
        match norm.as_str() {
            "R22-11" | "22-11" | "00051" => Some(Self::R22_11),
            "R23-11" | "23-11" | "00052" => Some(Self::R23_11),
            "R24-11" | "24-11" | "00053" => Some(Self::R24_11),
            _ => None,
        }
    }

    pub(crate) fn to_autosar_version(self) -> AutosarVersion {
        classic::map_version(self)
    }
}

/// Options controlling AUTOSAR ARXML translation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArxmlExportOptions {
    /// Classic or Adaptive Platform target.
    pub platform: ArxmlPlatform,
    /// AUTOSAR schema release to emit.
    pub version: ArxmlVersion,
    /// Whether ECU content is split into separate ARXML files.
    pub split_by_ecu: bool,
    /// Name of the generated root document/package.
    pub root_package_name: String,
}

impl Default for ArxmlExportOptions {
    fn default() -> Self {
        Self {
            platform: ArxmlPlatform::Classic,
            version: ArxmlVersion::R23_11,
            split_by_ecu: false,
            root_package_name: "syssur_autosar".to_string(),
        }
    }
}

/// One generated ARXML document ready for disk write, browser download, or MCP payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArxmlFileOutput {
    /// Destination filename.
    pub filename: String,
    /// Serialized ARXML document.
    pub content: String,
}

/// Summary statistics and warnings from an ARXML export.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArxmlExportReport {
    /// Platform selected for the export.
    pub platform: ArxmlPlatform,
    /// Schema release selected for the export.
    pub version: ArxmlVersion,
    /// Number of translated ECUs.
    pub ecu_count: usize,
    /// Number of translated software components.
    pub swc_count: usize,
    /// Number of translated service, client/server and sender/receiver interfaces.
    pub interface_count: usize,
    /// Number of translated component ports.
    pub port_count: usize,
    /// Number of translated connectors.
    pub connector_count: usize,
    /// Number of translated runnable entities.
    pub runnable_count: usize,
    /// Number of generated ARXML files.
    pub file_count: usize,
    /// Non-fatal translation diagnostics.
    pub warnings: Vec<String>,
}

/// Complete result returned by `export_arxml`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArxmlExportResult {
    /// Generated files, ready for persistence or download.
    pub files: Vec<ArxmlFileOutput>,
    /// Export counts and warnings.
    pub report: ArxmlExportReport,
}

/// Translates explicitly annotated `@Ecu` / `@SwComponent` / `@SenderReceiver` / `@ClientServer`
/// / `@ServiceInterface` SysML v2 elements into strict XSD-validated AUTOSAR ARXML.
pub fn export_arxml(
    graph: &DefinitionGraph,
    options: &ArxmlExportOptions,
) -> Result<ArxmlExportResult, ArxmlError> {
    let extracted = extract::extract_autosar_model(graph);
    match options.platform {
        ArxmlPlatform::Classic => classic::build_classic_arxml(&extracted, options),
        ArxmlPlatform::Adaptive => adaptive::build_adaptive_arxml(&extracted, options),
    }
    .map_err(ArxmlError::Build)
}

/// Validates an exported set of ARXML buffers strictly against `autosar-data`'s embedded XSD rules.
pub fn validate_arxml_strict(files: &[ArxmlFileOutput]) -> Result<usize, ArxmlError> {
    let model = autosar_data::AutosarModel::new();
    let mut warnings_total = 0usize;
    for f in files {
        let (_, warns) = model
            .load_buffer(f.content.as_bytes(), &f.filename, true)
            .map_err(|source| ArxmlError::Validation {
                filename: f.filename.clone(),
                source,
            })?;
        warnings_total += warns.len();
    }
    Ok(warnings_total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use syssur_lang::SysmlEngine;

    fn sample_autosar_sysml() -> BTreeMap<String, String> {
        let mut files = BTreeMap::new();
        files.insert(
            "autosar_ecu.sysml".to_string(),
            r#"
package VehicleAutosar {
    private import ScalarValues::*;
    private import AutomotiveAutosar::AUTOSAR::*;

    // Non-annotated mechanical part must be excluded from ARXML!
    part def SteelChassisFrame {
        attribute massKg : Real = 240.0;
    }

    port def BrakeCommandPort {
        @SenderReceiver {
            interfaceName = "If_BrakeCommand";
            isService = false;
        }
        out item targetDecel : Real;
        out item emergencyFlag : Boolean;
    }

    port def TorqueLimitPort {
        @ClientServer {
            interfaceName = "If_TorqueLimit";
            isService = false;
        }
        in item requestedNm : Real;
    }

    port def PerceptionServicePort {
        @ServiceInterface {
            interfaceName = "Svc_PerceptionObjects";
            serviceId = 4096;
            majorVersion = 2;
            minorVersion = 1;
            protocol = "SOME/IP";
        }
        out item obstacleDistanceM : Real;
    }

    part def AebFusionSwc {
        @SwComponent {
            componentKind = "Application";
            shortName = "Swc_AebFusion";
            periodMs = 10.0;
        }
        port perceptionIn : ~PerceptionServicePort;
        port brakeCmdOut : BrakeCommandPort;
        port torqueClient : TorqueLimitPort;

        action aebCycleStep {
            @Runnable {
                symbol = "AebFusion_Main10ms";
                periodMs = 10.0;
                canBeInvokedConcurrently = false;
            }
        }
    }

    part def BrakeActuatorSwc {
        @SwComponent {
            componentKind = "SensorActuator";
            shortName = "Swc_BrakeActuator";
            periodMs = 20.0;
        }
        port brakeCmdIn : ~BrakeCommandPort;
    }

    part def AdasControllerEcu {
        @Ecu {
            ecuName = "Ecu_AdasController";
            platform = "Classic";
            busType = "CAN-FD";
            asilLevel = "ASIL D";
        }
        part fusion : AebFusionSwc;
        part brakeAct : BrakeActuatorSwc;
        connect fusion.brakeCmdOut to brakeAct.brakeCmdIn;
    }
}
"#
            .to_string(),
        );
        files
    }

    #[test]
    fn classic_and_adaptive_arxml_export_strict_xsd_and_excludes_non_annotated() {
        let files = sample_autosar_sysml();
        let parsed = SysmlEngine::parse_workspace(&files);
        let errs: Vec<_> = parsed
            .graph
            .diagnostics
            .iter()
            .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
            .collect();
        assert!(errs.is_empty(), "AUTOSAR SysML fixture errors: {errs:?}");

        // 1. Classic single-file across R22-11, R23-11, R24-11
        for ver in [
            ArxmlVersion::R22_11,
            ArxmlVersion::R23_11,
            ArxmlVersion::R24_11,
        ] {
            let res = export_arxml(
                &parsed.graph,
                &ArxmlExportOptions {
                    platform: ArxmlPlatform::Classic,
                    version: ver,
                    split_by_ecu: false,
                    root_package_name: "adas_system".to_string(),
                },
            )
            .expect("Classic ARXML export must succeed");
            assert_eq!(res.files.len(), 1);
            assert_eq!(res.report.ecu_count, 1);
            assert_eq!(res.report.swc_count, 2);
            assert_eq!(res.report.interface_count, 3);
            assert!(res.report.port_count >= 4);
            assert_eq!(res.report.connector_count, 1);
            assert!(res.report.runnable_count >= 2);

            let xml = &res.files[0].content;
            assert!(xml.contains("ECU-INSTANCE"));
            assert!(xml.contains("Ecu_AdasController"));
            assert!(xml.contains("APPLICATION-SW-COMPONENT-TYPE"));
            assert!(xml.contains("SENSOR-ACTUATOR-SW-COMPONENT-TYPE"));
            assert!(xml.contains("SENDER-RECEIVER-INTERFACE"));
            assert!(xml.contains("CLIENT-SERVER-INTERFACE"));
            assert!(xml.contains("ASSEMBLY-SW-CONNECTOR"));
            assert!(xml.contains("RUNNABLE-ENTITY"));
            assert!(xml.contains("AebFusion_Main10ms"));
            assert!(
                !xml.contains("SteelChassisFrame"),
                "non-annotated mechanical part must NOT appear in ARXML"
            );

            let warns = validate_arxml_strict(&res.files)
                .expect("strict autosar-data XSD validation must pass");
            assert_eq!(
                warns, 0,
                "expected 0 strict XSD warnings for Classic {ver:?}"
            );
        }

        // 2. Classic split-by-ecu multi-file export + cross-file strict XSD validation
        let split_res = export_arxml(
            &parsed.graph,
            &ArxmlExportOptions {
                platform: ArxmlPlatform::Classic,
                version: ArxmlVersion::R23_11,
                split_by_ecu: true,
                root_package_name: "adas_split".to_string(),
            },
        )
        .expect("Classic split-by-ecu export must succeed");
        assert_eq!(split_res.files.len(), 3);
        assert_eq!(
            validate_arxml_strict(&split_res.files).expect("multi-file strict XSD must pass"),
            0
        );

        // 3. Adaptive platform single-file + strict XSD validation
        let adaptive_res = export_arxml(
            &parsed.graph,
            &ArxmlExportOptions {
                platform: ArxmlPlatform::Adaptive,
                version: ArxmlVersion::R23_11,
                split_by_ecu: false,
                root_package_name: "adas_ap".to_string(),
            },
        )
        .expect("Adaptive ARXML export must succeed");
        let ap_xml = &adaptive_res.files[0].content;
        assert!(ap_xml.contains("ADAPTIVE-APPLICATION-SW-COMPONENT-TYPE"));
        assert!(ap_xml.contains("SERVICE-INTERFACE"));
        assert!(ap_xml.contains("SOMEIP-SERVICE-INTERFACE-DEPLOYMENT"));
        assert!(ap_xml.contains("4096"));
        assert!(ap_xml.contains("MACHINE"));
        assert!(ap_xml.contains("EXECUTABLE"));
        assert!(!ap_xml.contains("SteelChassisFrame"));
        assert_eq!(
            validate_arxml_strict(&adaptive_res.files).expect("Adaptive strict XSD must pass"),
            0
        );
    }
}
