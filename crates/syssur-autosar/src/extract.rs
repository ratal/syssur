//! Strict opt-in extraction of AUTOSAR ECUs, SWCs, Ports, Interfaces,
//! Runnables, DataTypes, and Connectors from a SysML v2 `DefinitionGraph`.

use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    DefinitionGraph, ElementId, MetadataAnnotation, PartDef, PartUsage, PortDef, PortDirection,
    PortUsage,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwcKind {
    Application,
    SensorActuator,
    Service,
    ComplexDeviceDriver,
    Composition,
    Adaptive,
}

impl SwcKind {
    fn parse(raw: &str) -> Self {
        match clean_val(raw).to_ascii_lowercase().as_str() {
            "sensoractuator" | "sensor_actuator" | "sensor" | "actuator" => Self::SensorActuator,
            "service" => Self::Service,
            "cdd" | "complexdevicedriver" | "complex_device_driver" => Self::ComplexDeviceDriver,
            "composition" => Self::Composition,
            "adaptive" => Self::Adaptive,
            _ => Self::Application,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterfaceKind {
    SenderReceiver,
    ClientServer,
    ServiceInterface,
}

#[derive(Clone, Debug)]
pub struct DataElementSpec {
    pub short_name: String,
    pub data_type: String,
    pub direction: PortDirection,
}

#[derive(Clone, Debug)]
pub struct InterfaceSpec {
    pub short_name: String,
    pub kind: InterfaceKind,
    pub is_service: bool,
    pub service_id: Option<u32>,
    pub major_version: u32,
    pub minor_version: u32,
    pub data_elements: Vec<DataElementSpec>,
}

#[derive(Clone, Debug)]
pub struct PortSpec {
    pub short_name: String,
    pub interface_short_name: String,
    pub is_provided: bool,
}

#[derive(Clone, Debug)]
pub struct RunnableSpec {
    pub short_name: String,
    pub symbol: String,
    pub period_ms: Option<f64>,
    pub concurrent: bool,
}

#[derive(Clone, Debug)]
pub struct SwcInstanceSpec {
    pub short_name: String,
    pub swc_short_name: String,
}

#[derive(Clone, Debug)]
pub struct ConnectorSpec {
    pub short_name: String,
    pub provider_comp: String,
    pub provider_port: String,
    pub requester_comp: String,
    pub requester_port: String,
}

#[derive(Clone, Debug)]
pub struct SwcSpec {
    pub short_name: String,
    pub kind: SwcKind,
    pub ports: Vec<PortSpec>,
    pub runnables: Vec<RunnableSpec>,
    pub nested_swcs: Vec<SwcInstanceSpec>,
    pub connectors: Vec<ConnectorSpec>,
}

#[derive(Clone, Debug)]
pub struct EcuSpec {
    pub short_name: String,
    pub bus_type: Option<String>,
    pub asil_level: Option<String>,
    pub platform_hint: Option<String>,
    pub sw_instances: Vec<SwcInstanceSpec>,
    pub connectors: Vec<ConnectorSpec>,
}

#[derive(Clone, Debug)]
pub struct CustomDataTypeSpec {
    pub short_name: String,
    pub base_type: String,
    pub bit_length: u32,
    pub signed: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ExtractedAutosarModel {
    pub ecus: Vec<EcuSpec>,
    pub swcs: Vec<SwcSpec>,
    pub interfaces: Vec<InterfaceSpec>,
    pub custom_types: Vec<CustomDataTypeSpec>,
    pub warnings: Vec<String>,
}

pub fn clean_val(raw: &str) -> String {
    raw.trim()
        .trim_end_matches(';')
        .trim()
        .trim_matches('"')
        .to_string()
}

/// Sanitizes any SysML v2 identifier into a valid AUTOSAR short name (`[A-Za-z][A-Za-z0-9_]*`, max 128 chars).
pub fn sanitize_short_name(raw: &str) -> String {
    let tail = raw.rsplit("::").next().unwrap_or(raw).trim();
    let mut out = String::with_capacity(tail.len().min(128));
    for c in tail.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() || !out.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
        out = format!("Ar_{out}");
    }
    if out.len() > 128 {
        out.truncate(128);
    }
    out
}

fn find_ann<'a>(
    graph: &'a DefinitionGraph,
    id: &ElementId,
    metaclass_tail: &str,
) -> Option<&'a MetadataAnnotation> {
    let short = id.short_name();
    graph.metadata_annotations.iter().find(|a| {
        a.metaclass.rsplit("::").next() == Some(metaclass_tail)
            && (a.target == *id || a.target.short_name() == short)
    })
}

fn has_ann(graph: &DefinitionGraph, id: &ElementId, metaclass_tail: &str) -> bool {
    find_ann(graph, id, metaclass_tail).is_some()
}

/// Maps SysML v2 scalar/attribute type names to canonical AUTOSAR ImplementationDataType names.
pub fn map_scalar_to_autosar_type(raw_type: Option<&str>) -> String {
    let Some(ty) = raw_type else {
        return "float64".to_string();
    };
    let tail = ty
        .trim()
        .rsplit("::")
        .next()
        .unwrap_or(ty)
        .to_ascii_lowercase();
    match tail.as_str() {
        "boolean" | "bool" => "boolean".to_string(),
        "integer" | "int" | "sint32" | "int32" | "natural" => "sint32".to_string(),
        "uint8" | "byte" => "uint8".to_string(),
        "uint16" => "uint16".to_string(),
        "uint32" | "positive" => "uint32".to_string(),
        "float32" | "f32" => "float32".to_string(),
        "real" | "float64" | "f64" | "number" => "float64".to_string(),
        "string" => "uint8".to_string(),
        other => sanitize_short_name(other),
    }
}

/// Strictly extracts ONLY elements explicitly annotated with `AutomotiveAutosar::AUTOSAR`
/// metadata (`@Ecu`, `@SwComponent`, `@SenderReceiver`, `@ClientServer`, `@ServiceInterface`,
/// `@Runnable`, `@AutosarDataType`) and their owned ports/connectors.
pub fn extract_autosar_model(graph: &DefinitionGraph) -> ExtractedAutosarModel {
    let mut model = ExtractedAutosarModel::default();

    // 1. Custom `@AutosarDataType` definitions
    for ann in &graph.metadata_annotations {
        if ann.metaclass.rsplit("::").next() != Some("AutosarDataType") {
            continue;
        }
        let base_type = ann
            .properties
            .get("baseType")
            .map(|s| clean_val(s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "uint32".to_string());
        let bit_length = ann
            .properties
            .get("bitLength")
            .and_then(|s| clean_val(s).parse::<u32>().ok())
            .unwrap_or(32);
        let signed = ann
            .properties
            .get("signed")
            .map(|s| clean_val(s).eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        model.custom_types.push(CustomDataTypeSpec {
            short_name: sanitize_short_name(ann.target.short_name()),
            base_type,
            bit_length,
            signed,
        });
    }

    // 2. Explicitly annotated Interfaces (`@SenderReceiver`, `@ClientServer`, `@ServiceInterface`)
    let mut iface_by_id: BTreeMap<ElementId, InterfaceSpec> = BTreeMap::new();
    for pdef in graph.port_defs.values() {
        if let Some(spec) = extract_interface_from_port_def(graph, pdef, false) {
            iface_by_id.insert(pdef.id.clone(), spec);
        }
    }
    for el in graph.generic_elements.values() {
        if iface_by_id.contains_key(&el.id) {
            continue;
        }
        let kind = if has_ann(graph, &el.id, "ServiceInterface") {
            Some(InterfaceKind::ServiceInterface)
        } else if has_ann(graph, &el.id, "ClientServer") {
            Some(InterfaceKind::ClientServer)
        } else if has_ann(graph, &el.id, "SenderReceiver") {
            Some(InterfaceKind::SenderReceiver)
        } else {
            None
        };
        if let Some(ik) = kind {
            let ann = find_ann(graph, &el.id, "ServiceInterface")
                .or_else(|| find_ann(graph, &el.id, "ClientServer"))
                .or_else(|| find_ann(graph, &el.id, "SenderReceiver"));
            let short_name = ann
                .and_then(|a| a.properties.get("interfaceName"))
                .map(|s| sanitize_short_name(&clean_val(s)))
                .unwrap_or_else(|| sanitize_short_name(&el.name));
            let service_id = ann
                .and_then(|a| a.properties.get("serviceId"))
                .and_then(|s| clean_val(s).parse::<u32>().ok());
            let major_version = ann
                .and_then(|a| a.properties.get("majorVersion"))
                .and_then(|s| clean_val(s).parse::<u32>().ok())
                .unwrap_or(1);
            let minor_version = ann
                .and_then(|a| a.properties.get("minorVersion"))
                .and_then(|s| clean_val(s).parse::<u32>().ok())
                .unwrap_or(0);
            let is_service = ann
                .and_then(|a| a.properties.get("isService"))
                .map(|s| clean_val(s).eq_ignore_ascii_case("true"))
                .unwrap_or(matches!(ik, InterfaceKind::ServiceInterface));
            let data_elements = vec![DataElementSpec {
                short_name: sanitize_short_name(&el.name),
                data_type: map_scalar_to_autosar_type(el.type_ref.as_ref().map(|t| t.short_name())),
                direction: PortDirection::Out,
            }];
            iface_by_id.insert(
                el.id.clone(),
                InterfaceSpec {
                    short_name,
                    kind: ik,
                    is_service,
                    service_id,
                    major_version,
                    minor_version,
                    data_elements,
                },
            );
        }
    }

    // 3. Explicitly annotated `@SwComponent` part definitions
    let mut swc_by_id: BTreeMap<ElementId, SwcSpec> = BTreeMap::new();
    for def in graph.part_defs.values() {
        let Some(ann) = find_ann(graph, &def.id, "SwComponent") else {
            continue;
        };
        let short_name = ann
            .properties
            .get("shortName")
            .map(|s| sanitize_short_name(&clean_val(s)))
            .unwrap_or_else(|| sanitize_short_name(&def.name));
        let kind = ann
            .properties
            .get("componentKind")
            .map(|s| SwcKind::parse(s))
            .unwrap_or(SwcKind::Application);
        let default_period_ms = ann
            .properties
            .get("periodMs")
            .and_then(|s| clean_val(s).parse::<f64>().ok());

        let ports = extract_ports_for_def(graph, def, &mut iface_by_id);
        let mut runnables = extract_runnables_for_owner(graph, &def.id);
        if runnables.is_empty() {
            if let Some(p_ms) = default_period_ms {
                runnables.push(RunnableSpec {
                    short_name: sanitize_short_name(&format!("{short_name}_Step")),
                    symbol: sanitize_short_name(&format!("{short_name}_Step")),
                    period_ms: Some(p_ms),
                    concurrent: false,
                });
            }
        }
        swc_by_id.insert(
            def.id.clone(),
            SwcSpec {
                short_name,
                kind,
                ports,
                runnables,
                nested_swcs: Vec::new(),
                connectors: Vec::new(),
            },
        );
    }

    // Resolve nested SWCs & connectors on Composition SWCs
    let swc_name_lookup: BTreeMap<ElementId, String> = swc_by_id
        .iter()
        .map(|(id, s)| (id.clone(), s.short_name.clone()))
        .collect();
    let port_dir_lookup: BTreeMap<(String, String), bool> = swc_by_id
        .values()
        .flat_map(|s| {
            s.ports
                .iter()
                .map(|p| ((s.short_name.clone(), p.short_name.clone()), p.is_provided))
        })
        .collect();

    for (def_id, swc) in &mut swc_by_id {
        if let Some(def) = graph.part_defs.get(def_id) {
            let (nested, conns) = extract_composition_parts_and_connectors(
                graph,
                def_id,
                &def.parts,
                &swc_name_lookup,
                &port_dir_lookup,
            );
            swc.nested_swcs = nested;
            swc.connectors = conns;
        }
    }

    // 4. Explicitly annotated `@Ecu` part defs and top-level part usages
    let mut seen_ecu_names = BTreeSet::new();
    for def in graph.part_defs.values() {
        let Some(ann) = find_ann(graph, &def.id, "Ecu") else {
            continue;
        };
        let short_name = ann
            .properties
            .get("ecuName")
            .map(|s| sanitize_short_name(&clean_val(s)))
            .unwrap_or_else(|| sanitize_short_name(&def.name));
        if !seen_ecu_names.insert(short_name.clone()) {
            continue;
        }
        let (sw_instances, connectors) = extract_composition_parts_and_connectors(
            graph,
            &def.id,
            &def.parts,
            &swc_name_lookup,
            &port_dir_lookup,
        );
        model.ecus.push(EcuSpec {
            short_name,
            bus_type: ann.properties.get("busType").map(|s| clean_val(s)),
            asil_level: ann.properties.get("asilLevel").map(|s| clean_val(s)),
            platform_hint: ann.properties.get("platform").map(|s| clean_val(s)),
            sw_instances,
            connectors,
        });
    }

    for pu in graph.top_level_parts.values() {
        let Some(ann) = find_ann(graph, &pu.id, "Ecu") else {
            continue;
        };
        let short_name = ann
            .properties
            .get("ecuName")
            .map(|s| sanitize_short_name(&clean_val(s)))
            .unwrap_or_else(|| sanitize_short_name(&pu.name));
        if !seen_ecu_names.insert(short_name.clone()) {
            continue;
        }
        let nested_slice: Vec<PartUsage> = if !pu.nested_parts.is_empty() {
            pu.nested_parts.clone()
        } else if let Some(ref td) = pu.type_def {
            graph
                .resolve_part_def(td)
                .map(|d| d.parts.clone())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let scope_id = pu
            .type_def
            .as_ref()
            .and_then(|td| graph.resolve_part_def(td))
            .map(|d| d.id.clone())
            .unwrap_or_else(|| pu.id.clone());
        let (sw_instances, connectors) = extract_composition_parts_and_connectors(
            graph,
            &scope_id,
            &nested_slice,
            &swc_name_lookup,
            &port_dir_lookup,
        );
        model.ecus.push(EcuSpec {
            short_name,
            bus_type: ann.properties.get("busType").map(|s| clean_val(s)),
            asil_level: ann.properties.get("asilLevel").map(|s| clean_val(s)),
            platform_hint: ann.properties.get("platform").map(|s| clean_val(s)),
            sw_instances,
            connectors,
        });
    }

    model.interfaces = iface_by_id.into_values().collect();
    model.swcs = swc_by_id.into_values().collect();

    if model.ecus.is_empty() && model.swcs.is_empty() && model.interfaces.is_empty() {
        model.warnings.push(
            "No `@Ecu`, `@SwComponent`, `@SenderReceiver`, `@ClientServer`, or `@ServiceInterface` annotations found in workspace."
                .to_string(),
        );
    }

    model
}

fn extract_interface_from_port_def(
    graph: &DefinitionGraph,
    pdef: &PortDef,
    force_promote: bool,
) -> Option<InterfaceSpec> {
    let ann_sr = find_ann(graph, &pdef.id, "SenderReceiver");
    let ann_cs = find_ann(graph, &pdef.id, "ClientServer");
    let ann_si = find_ann(graph, &pdef.id, "ServiceInterface");
    let kind = if ann_si.is_some() {
        InterfaceKind::ServiceInterface
    } else if ann_cs.is_some() {
        InterfaceKind::ClientServer
    } else if ann_sr.is_some() || force_promote {
        InterfaceKind::SenderReceiver
    } else {
        return None;
    };
    let ann = ann_si.or(ann_cs).or(ann_sr);
    let short_name = ann
        .and_then(|a| a.properties.get("interfaceName"))
        .map(|s| sanitize_short_name(&clean_val(s)))
        .unwrap_or_else(|| sanitize_short_name(&pdef.name));
    let service_id = ann
        .and_then(|a| a.properties.get("serviceId"))
        .and_then(|s| clean_val(s).parse::<u32>().ok());
    let major_version = ann
        .and_then(|a| a.properties.get("majorVersion"))
        .and_then(|s| clean_val(s).parse::<u32>().ok())
        .unwrap_or(1);
    let minor_version = ann
        .and_then(|a| a.properties.get("minorVersion"))
        .and_then(|s| clean_val(s).parse::<u32>().ok())
        .unwrap_or(0);
    let is_service = ann
        .and_then(|a| a.properties.get("isService"))
        .map(|s| clean_val(s).eq_ignore_ascii_case("true"))
        .unwrap_or(matches!(kind, InterfaceKind::ServiceInterface));

    let mut data_elements = Vec::new();
    for feat in &pdef.features {
        if let Some(de) = parse_port_feature_data_element(feat) {
            data_elements.push(de);
        }
    }
    if data_elements.is_empty() {
        let ty_name = pdef.item_type.as_deref();
        data_elements.push(DataElementSpec {
            short_name: sanitize_short_name(&format!("{}Data", pdef.name)),
            data_type: map_scalar_to_autosar_type(ty_name),
            direction: pdef.direction,
        });
    }

    Some(InterfaceSpec {
        short_name,
        kind,
        is_service,
        service_id,
        major_version,
        minor_version,
        data_elements,
    })
}

fn parse_port_feature_data_element(feat: &str) -> Option<DataElementSpec> {
    let trimmed = feat.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut rest = trimmed;
    let direction = if let Some(r) = rest.strip_prefix("in ") {
        rest = r.trim();
        PortDirection::In
    } else if let Some(r) = rest.strip_prefix("out ") {
        rest = r.trim();
        PortDirection::Out
    } else if let Some(r) = rest.strip_prefix("inout ") {
        rest = r.trim();
        PortDirection::InOut
    } else {
        PortDirection::Out
    };
    for kw in ["item ", "attribute ", "attr ", "ref ", "part "] {
        if let Some(r) = rest.strip_prefix(kw) {
            rest = r.trim();
            break;
        }
    }
    let (name_part, ty_part) = match rest.split_once(':') {
        Some((n, t)) => (
            n.trim(),
            Some(t.trim().split('=').next().unwrap_or(t).trim()),
        ),
        None => (rest.split('=').next().unwrap_or(rest).trim(), None),
    };
    if name_part.is_empty() {
        return None;
    }
    Some(DataElementSpec {
        short_name: sanitize_short_name(name_part),
        data_type: map_scalar_to_autosar_type(ty_part),
        direction,
    })
}

fn extract_ports_for_def(
    graph: &DefinitionGraph,
    def: &PartDef,
    iface_by_id: &mut BTreeMap<ElementId, InterfaceSpec>,
) -> Vec<PortSpec> {
    let mut out = Vec::new();
    let eff_ports = graph.effective_ports_for_def(&def.id);
    let ports_slice: Vec<PortUsage> = if eff_ports.is_empty() {
        def.ports.clone()
    } else {
        eff_ports
    };
    for p in ports_slice {
        let Some(ref pdef_id) = p.port_def else {
            continue;
        };
        let resolved_pdef = graph.port_defs.get(pdef_id).or_else(|| {
            let short = pdef_id.short_name();
            graph.port_defs.values().find(|cand| {
                cand.name == short || cand.id.as_str().ends_with(&format!("::{short}"))
            })
        });
        let iface_name = if let Some(pdef) = resolved_pdef {
            if !iface_by_id.contains_key(&pdef.id) {
                if let Some(promoted) = extract_interface_from_port_def(graph, pdef, true) {
                    iface_by_id.insert(pdef.id.clone(), promoted);
                }
            }
            iface_by_id
                .get(&pdef.id)
                .map(|i| i.short_name.clone())
                .unwrap_or_else(|| sanitize_short_name(&pdef.name))
        } else {
            let synth_id = pdef_id.clone();
            let sname = sanitize_short_name(pdef_id.short_name());
            iface_by_id
                .entry(synth_id)
                .or_insert_with(|| InterfaceSpec {
                    short_name: sname.clone(),
                    kind: InterfaceKind::SenderReceiver,
                    is_service: false,
                    service_id: None,
                    major_version: 1,
                    minor_version: 0,
                    data_elements: vec![DataElementSpec {
                        short_name: sanitize_short_name(&format!("{sname}Data")),
                        data_type: "float64".to_string(),
                        direction: PortDirection::Out,
                    }],
                });
            sname
        };

        let is_provided = infer_port_is_provided(&p);
        out.push(PortSpec {
            short_name: sanitize_short_name(&p.name),
            interface_short_name: iface_name,
            is_provided,
        });
    }
    out
}

fn infer_port_is_provided(p: &PortUsage) -> bool {
    match p.direction {
        PortDirection::Out => true,
        PortDirection::In => false,
        PortDirection::InOut => !p.is_conjugated,
    }
}

fn extract_runnables_for_owner(graph: &DefinitionGraph, owner_id: &ElementId) -> Vec<RunnableSpec> {
    let prefix = format!("{}::", owner_id.as_str());
    let mut out = Vec::new();
    for act in graph.actions.values() {
        if !act.id.as_str().starts_with(&prefix) {
            continue;
        }
        let Some(ann) = find_ann(graph, &act.id, "Runnable") else {
            continue;
        };
        let short_name = sanitize_short_name(&act.name);
        let symbol = ann
            .properties
            .get("symbol")
            .map(|s| sanitize_short_name(&clean_val(s)))
            .unwrap_or_else(|| short_name.clone());
        let period_ms = ann
            .properties
            .get("periodMs")
            .and_then(|s| clean_val(s).parse::<f64>().ok());
        let concurrent = ann
            .properties
            .get("canBeInvokedConcurrently")
            .map(|s| clean_val(s).eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        out.push(RunnableSpec {
            short_name,
            symbol,
            period_ms,
            concurrent,
        });
    }
    out
}

fn extract_composition_parts_and_connectors(
    graph: &DefinitionGraph,
    scope_id: &ElementId,
    parts: &[PartUsage],
    swc_name_lookup: &BTreeMap<ElementId, String>,
    port_dir_lookup: &BTreeMap<(String, String), bool>,
) -> (Vec<SwcInstanceSpec>, Vec<ConnectorSpec>) {
    let mut instances = Vec::new();
    let mut part_to_inst: BTreeMap<String, (String, String)> = BTreeMap::new();

    for p in parts {
        let Some(ref td) = p.type_def else {
            continue;
        };
        let resolved_def_id = graph
            .resolve_part_def(td)
            .map(|d| d.id.clone())
            .unwrap_or_else(|| td.clone());
        if let Some(swc_name) = swc_name_lookup.get(&resolved_def_id) {
            let inst_short = sanitize_short_name(&p.name);
            part_to_inst.insert(p.name.clone(), (inst_short.clone(), swc_name.clone()));
            instances.push(SwcInstanceSpec {
                short_name: inst_short,
                swc_short_name: swc_name.clone(),
            });
        }
    }

    let mut connectors = Vec::new();
    let mut idx = 0usize;
    for conn in &graph.connections {
        if conn.owner_scope != *scope_id && conn.owner_scope.short_name() != scope_id.short_name() {
            continue;
        }
        let Some((src_comp, src_port)) = split_endpoint(&conn.source_path) else {
            continue;
        };
        let Some((dst_comp, dst_port)) = split_endpoint(&conn.target_path) else {
            continue;
        };
        let Some((src_inst, src_swc)) = part_to_inst.get(src_comp) else {
            continue;
        };
        let Some((dst_inst, dst_swc)) = part_to_inst.get(dst_comp) else {
            continue;
        };
        let sp = sanitize_short_name(src_port);
        let dp = sanitize_short_name(dst_port);
        let src_is_p = port_dir_lookup
            .get(&(src_swc.clone(), sp.clone()))
            .copied()
            .unwrap_or(true);
        let dst_is_p = port_dir_lookup
            .get(&(dst_swc.clone(), dp.clone()))
            .copied()
            .unwrap_or(false);

        let (provider_comp, provider_port, requester_comp, requester_port) =
            if src_is_p && !dst_is_p {
                (src_inst.clone(), sp, dst_inst.clone(), dp)
            } else if dst_is_p && !src_is_p {
                (dst_inst.clone(), dp, src_inst.clone(), sp)
            } else {
                continue;
            };
        idx += 1;
        let cname = conn
            .name
            .as_deref()
            .map(sanitize_short_name)
            .unwrap_or_else(|| {
                sanitize_short_name(&format!("Conn_{idx}_{provider_comp}_{requester_comp}"))
            });
        connectors.push(ConnectorSpec {
            short_name: cname,
            provider_comp,
            provider_port,
            requester_comp,
            requester_port,
        });
    }

    (instances, connectors)
}

fn split_endpoint(raw: &str) -> Option<(&str, &str)> {
    let trimmed = raw.trim();
    let (comp_full, port) = trimmed
        .rsplit_once('.')
        .or_else(|| trimmed.rsplit_once("::"))?;
    let comp = comp_full
        .rsplit("::")
        .next()
        .unwrap_or(comp_full)
        .rsplit('.')
        .next()
        .unwrap_or(comp_full)
        .trim();
    Some((comp, port.trim()))
}
