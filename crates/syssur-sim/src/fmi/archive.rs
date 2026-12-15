//! FMI 2.0 & 3.0 `.fmu` archive inspection (wrapping `fmi-schema 0.7`),
//! FMI-LS-BUS terminal detection, FMI-LS-WASM binary detection, and FMI 3.0
//! virtual `.fmu` archive packaging (100% pure-Rust, Native & WASM).

use crate::fmi::zip_util::{read_zip_entries, write_zip_entries};
use fmi_schema::fmi2::Fmi2ModelDescription;
use fmi_schema::fmi3::{Fmi3ModelDescription, Variable as Fmi3Variable};
use fmi_schema::minimal::MinModelDescription;
use fmi_schema::traits::FmiModelDescription;
use fmi_schema::MajorVersion;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FmiStandardVersion {
    Fmi2,
    Fmi3,
}

impl FmiStandardVersion {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fmi2 => "FMI 2.0",
            Self::Fmi3 => "FMI 3.0",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FmiMode {
    #[default]
    CoSimulation,
    ModelExchange,
}

impl FmiMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::CoSimulation => "Co-Simulation (CS)",
            Self::ModelExchange => "Model Exchange (ME)",
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cs" | "cosim" | "co-simulation" | "cosimulation" => Some(Self::CoSimulation),
            "me" | "modelexchange" | "model-exchange" => Some(Self::ModelExchange),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FmuVariableInfo {
    pub name: String,
    pub value_reference: u32,
    pub data_type: String,
    pub causality: String,
    pub variability: String,
    pub start: Option<String>,
    pub description: Option<String>,
}

/// Complete portable manifest extracted from an `.fmu` archive (`modelDescription.xml` + layout).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FmuManifest {
    pub fmi_version: FmiStandardVersion,
    pub version_string: String,
    pub model_name: String,
    pub description: Option<String>,
    pub supports_co_simulation: bool,
    pub supports_model_exchange: bool,
    pub default_stop_time: Option<f64>,
    pub default_step_size: Option<f64>,
    pub continuous_state_count: usize,
    pub event_indicator_count: usize,
    pub variables: Vec<FmuVariableInfo>,
    pub has_ls_bus: bool,
    pub has_ls_wasm: bool,
    pub wasm_binary_path: Option<String>,
    pub native_binaries: Vec<String>,
}

/// Inspects a raw `.fmu` ZIP archive on both Native and WASM using `fmi-schema`.
pub fn inspect_fmu_bytes(archive_bytes: &[u8]) -> Result<FmuManifest, String> {
    let entries = read_zip_entries(archive_bytes)?;
    let xml_bytes = entries
        .get("modelDescription.xml")
        .ok_or_else(|| "FMU archive missing root 'modelDescription.xml'".to_string())?;
    let xml = std::str::from_utf8(xml_bytes)
        .map_err(|e| format!("modelDescription.xml is not valid UTF-8: {e}"))?;

    let mut manifest = inspect_model_description_xml(xml)?;
    manifest.has_ls_bus = manifest.has_ls_bus
        || entries.keys().any(|k| {
            k.contains("org.fmi-standard.fmi-ls-bus") || k.ends_with("terminalsAndIcons.xml")
        });
    manifest.wasm_binary_path = entries
        .keys()
        .find(|k| k.starts_with("binaries/wasm") && k.ends_with(".wasm"))
        .cloned();
    manifest.has_ls_wasm = manifest.wasm_binary_path.is_some()
        || entries
            .keys()
            .any(|k| k.contains("org.fmi-standard.fmi-ls-wasm"));
    manifest.native_binaries = entries
        .keys()
        .filter(|k| {
            k.starts_with("binaries/")
                && (k.ends_with(".so") || k.ends_with(".dll") || k.ends_with(".dylib"))
        })
        .cloned()
        .collect();
    Ok(manifest)
}

/// Parses an FMI 2.0 or FMI 3.0 `modelDescription.xml` string via `fmi-schema`.
pub fn inspect_model_description_xml(xml: &str) -> Result<FmuManifest, String> {
    let min: MinModelDescription =
        fmi_schema::deserialize(xml).map_err(|e| format!("FMI XML parse error: {e}"))?;
    let major = min
        .major_version()
        .map_err(|e| format!("Invalid FMI version '{}': {e}", min.fmi_version))?;

    match major {
        MajorVersion::FMI3 => {
            let md: Fmi3ModelDescription = fmi_schema::deserialize(xml)
                .map_err(|e| format!("FMI 3.0 modelDescription.xml error: {e}"))?;
            let mut has_ls_bus = false;
            let variables: Vec<FmuVariableInfo> = md
                .model_variables
                .variables
                .iter()
                .map(|v| {
                    let (name, vr, dtype, caus, var, start, desc) = match v {
                        Fmi3Variable::Float64(x) => (
                            x.name.clone(),
                            x.value_reference,
                            "Float64".to_string(),
                            format!("{:?}", x.causality),
                            format!("{:?}", x.variability),
                            x.start
                                .as_ref()
                                .and_then(|s| s.first())
                                .map(|f| f.to_string()),
                            x.description.clone(),
                        ),
                        Fmi3Variable::Float32(x) => (
                            x.name.clone(),
                            x.value_reference,
                            "Float32".to_string(),
                            format!("{:?}", x.causality),
                            format!("{:?}", x.variability),
                            x.start
                                .as_ref()
                                .and_then(|s| s.first())
                                .map(|f| f.to_string()),
                            x.description.clone(),
                        ),
                        Fmi3Variable::Int32(x) => (
                            x.name.clone(),
                            x.value_reference,
                            "Int32".to_string(),
                            format!("{:?}", x.causality),
                            format!("{:?}", x.variability),
                            x.start
                                .as_ref()
                                .and_then(|s| s.first())
                                .map(|n| n.to_string()),
                            x.description.clone(),
                        ),
                        Fmi3Variable::Boolean(x) => (
                            x.name.clone(),
                            x.value_reference,
                            "Boolean".to_string(),
                            format!("{:?}", x.causality),
                            format!("{:?}", x.variability),
                            x.start
                                .as_ref()
                                .and_then(|s| s.first())
                                .map(|b| b.to_string()),
                            x.description.clone(),
                        ),
                        Fmi3Variable::Binary(x) => {
                            if x.mime_type
                                .as_deref()
                                .is_some_and(|m| m.contains("fmi-ls-bus"))
                            {
                                has_ls_bus = true;
                            }
                            (
                                x.name.clone(),
                                x.value_reference,
                                "Binary".to_string(),
                                format!("{:?}", x.causality),
                                format!("{:?}", x.variability),
                                None,
                                x.description.clone(),
                            )
                        }
                        other => {
                            let abs = match other {
                                Fmi3Variable::Int8(x) => {
                                    x as &dyn fmi_schema::fmi3::AbstractVariableTrait
                                }
                                Fmi3Variable::UInt8(x) => x,
                                Fmi3Variable::Int16(x) => x,
                                Fmi3Variable::UInt16(x) => x,
                                Fmi3Variable::UInt32(x) => x,
                                Fmi3Variable::Int64(x) => x,
                                Fmi3Variable::UInt64(x) => x,
                                Fmi3Variable::String(x) => x,
                                Fmi3Variable::Clock(x) => x,
                                _ => unreachable!(),
                            };
                            (
                                abs.name().to_string(),
                                abs.value_reference(),
                                format!("{:?}", abs.data_type()),
                                format!("{:?}", abs.causality()),
                                format!("{:?}", abs.variability()),
                                None,
                                abs.description().map(str::to_string),
                            )
                        }
                    };
                    FmuVariableInfo {
                        name,
                        value_reference: vr,
                        data_type: dtype,
                        causality: caus,
                        variability: var,
                        start,
                        description: desc,
                    }
                })
                .collect();

            Ok(FmuManifest {
                fmi_version: FmiStandardVersion::Fmi3,
                version_string: md.fmi_version,
                model_name: md.model_name,
                description: md.description,
                supports_co_simulation: md.co_simulation.is_some(),
                supports_model_exchange: md.model_exchange.is_some(),
                default_stop_time: md.default_experiment.as_ref().and_then(|e| e.stop_time),
                default_step_size: md.default_experiment.as_ref().and_then(|e| e.step_size),
                continuous_state_count: md.model_structure.continuous_state_derivatives().count(),
                event_indicator_count: md.model_structure.event_indicators().count(),
                variables,
                has_ls_bus,
                has_ls_wasm: false,
                wasm_binary_path: None,
                native_binaries: Vec::new(),
            })
        }
        MajorVersion::FMI2 => {
            let md: Fmi2ModelDescription = fmi_schema::deserialize(xml)
                .map_err(|e| format!("FMI 2.0 modelDescription.xml error: {e}"))?;
            let variables: Vec<FmuVariableInfo> = md
                .model_variables
                .variables
                .iter()
                .map(|sv| FmuVariableInfo {
                    name: sv.name.clone(),
                    value_reference: sv.value_reference,
                    data_type: format!("{:?}", sv.elem),
                    causality: format!("{:?}", sv.causality),
                    variability: format!("{:?}", sv.variability),
                    start: None,
                    description: sv.description.clone(),
                })
                .collect();

            Ok(FmuManifest {
                fmi_version: FmiStandardVersion::Fmi2,
                version_string: md.fmi_version,
                model_name: md.model_name,
                description: md.description,
                supports_co_simulation: md.co_simulation.is_some(),
                supports_model_exchange: md.model_exchange.is_some(),
                default_stop_time: md.default_experiment.as_ref().and_then(|e| e.stop_time),
                default_step_size: md.default_experiment.as_ref().and_then(|e| e.step_size),
                continuous_state_count: md.model_structure.derivatives.unknowns.len(),
                event_indicator_count: md.number_of_event_indicators.unwrap_or(0) as usize,
                variables,
                has_ls_bus: false,
                has_ls_wasm: false,
                wasm_binary_path: None,
                native_binaries: Vec::new(),
            })
        }
        other => Err(format!("Unsupported FMI version: {other}")),
    }
}

/// Generates a valid FMI 3.0 `modelDescription.xml` supporting both Co-Simulation & Model Exchange
/// plus optional FMI-LS-BUS CAN binary variables, and packages it into an `.fmu` ZIP archive.
pub fn build_fmi3_virtual_archive(
    model_name: &str,
    vars: &[(&str, &str, f64)],
    include_ls_bus: bool,
) -> Result<Vec<u8>, String> {
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<fmiModelDescription fmiVersion="3.0" modelName="{model_name}" instantiationToken="syssur-{model_name}" description="Syssur Virtual FMI 3.0 FMU (CS + ME + LS-BUS)">
  <ModelExchange modelIdentifier="{model_name}"/>
  <CoSimulation modelIdentifier="{model_name}"/>
  <DefaultExperiment startTime="0.0" stopTime="10.0" stepSize="0.05"/>
  <ModelVariables>
    <Float64 name="time" valueReference="0" causality="independent" variability="continuous"/>
"#
    );
    let mut vr = 1u32;
    for &(name, causality, start) in vars {
        xml.push_str(&format!(
            "    <Float64 name=\"{name}\" valueReference=\"{vr}\" causality=\"{causality}\" start=\"{start}\"/>\n"
        ));
        vr += 1;
    }
    if include_ls_bus {
        xml.push_str(&format!(
            "    <Binary name=\"can_tx\" valueReference=\"{vr}\" causality=\"output\" mimeType=\"application/org.fmi-standard.fmi-ls-bus.can\"/>\n"
        ));
        vr += 1;
        xml.push_str(&format!(
            "    <Binary name=\"can_rx\" valueReference=\"{vr}\" causality=\"input\" mimeType=\"application/org.fmi-standard.fmi-ls-bus.can\"/>\n"
        ));
    }
    xml.push_str("  </ModelVariables>\n  <ModelStructure/>\n</fmiModelDescription>\n");

    // Verify with fmi-schema!
    let _check: Fmi3ModelDescription = fmi_schema::deserialize(&xml)
        .map_err(|e| format!("Generated FMI 3.0 XML failed schema check: {e}"))?;

    write_zip_entries(&[("modelDescription.xml", xml.as_bytes())])
}
