//! AUTOSAR Classic Platform ARXML builder backed by `autosar-data`.

use crate::extract::{
    CustomDataTypeSpec, EcuSpec, ExtractedAutosarModel, InterfaceKind, InterfaceSpec, SwcKind,
    SwcSpec,
};
use crate::{ArxmlExportOptions, ArxmlExportReport, ArxmlExportResult, ArxmlFileOutput};
use autosar_data::{ArxmlFile, AutosarModel, AutosarVersion, Element, ElementName, EnumItem};
use std::collections::BTreeMap;
use syssur_model::PortDirection;

struct ClassicBuiltRefs {
    impl_types: BTreeMap<String, Element>,
    interfaces: BTreeMap<String, Element>,
    swcs: BTreeMap<String, Element>,
    ports: BTreeMap<(String, String), Element>,
}

pub fn build_classic_arxml(
    extracted: &ExtractedAutosarModel,
    opts: &ArxmlExportOptions,
) -> Result<ArxmlExportResult, String> {
    let version = opts.version.to_autosar_version();
    let model = AutosarModel::new();
    let mut files: Vec<(String, ArxmlFile)> = Vec::new();

    let base_name = if opts.root_package_name.trim().is_empty() {
        "syssur_autosar"
    } else {
        opts.root_package_name.trim()
    };

    let (shared_file, comp_file) = if opts.split_by_ecu {
        let f_shared = model
            .create_file("Interfaces_DataTypes.arxml", version)
            .map_err(|e| format!("ARXML create shared file failed: {e}"))?;
        let f_comp = model
            .create_file("Components.arxml", version)
            .map_err(|e| format!("ARXML create components file failed: {e}"))?;
        files.push(("Interfaces_DataTypes.arxml".to_string(), f_shared.clone()));
        files.push(("Components.arxml".to_string(), f_comp.clone()));
        (f_shared, f_comp)
    } else {
        let fname = format!("{base_name}.arxml");
        let f = model
            .create_file(&fname, version)
            .map_err(|e| format!("ARXML create file failed: {e}"))?;
        files.push((fname, f.clone()));
        (f.clone(), f)
    };

    let ar_packages = ensure_ar_packages(&model.root_element())?;
    let mut pkg_assignments: Vec<(Element, ArxmlFile)> = Vec::new();

    let mut refs = ClassicBuiltRefs {
        impl_types: BTreeMap::new(),
        interfaces: BTreeMap::new(),
        swcs: BTreeMap::new(),
        ports: BTreeMap::new(),
    };

    // 1. BaseTypes & ImplementationDataTypes
    let dt_pkg = create_ar_package(&ar_packages, "DataTypes")?;
    pkg_assignments.push((dt_pkg.clone(), shared_file.clone()));
    let dt_elems = dt_pkg
        .create_sub_element(ElementName::Elements)
        .map_err(|e| format!("DataTypes/ELEMENTS failed: {e}"))?;
    build_standard_data_types(&dt_elems, &extracted.custom_types, &mut refs.impl_types)?;

    // 2. Interfaces (SenderReceiver & ClientServer)
    if !extracted.interfaces.is_empty() {
        let if_pkg = create_ar_package(&ar_packages, "Interfaces")?;
        pkg_assignments.push((if_pkg.clone(), shared_file.clone()));
        let if_elems = if_pkg
            .create_sub_element(ElementName::Elements)
            .map_err(|e| format!("Interfaces/ELEMENTS failed: {e}"))?;
        for iface in &extracted.interfaces {
            let elem = build_classic_interface(&if_elems, iface, &refs.impl_types)?;
            refs.interfaces.insert(iface.short_name.clone(), elem);
        }
    }

    // 3. SW-Components (Application / SensorActuator / Service / CDD / Composition)
    let mut runnable_count = 0usize;
    let mut port_count = 0usize;
    let mut connector_count = 0usize;

    if !extracted.swcs.is_empty() {
        let swc_pkg = create_ar_package(&ar_packages, "Components")?;
        pkg_assignments.push((swc_pkg.clone(), comp_file.clone()));
        let swc_elems = swc_pkg
            .create_sub_element(ElementName::Elements)
            .map_err(|e| format!("Components/ELEMENTS failed: {e}"))?;
        for swc in &extracted.swcs {
            let (swc_elem, p_cnt, r_cnt) =
                build_classic_swc(&swc_elems, swc, &refs.interfaces, &mut refs.ports)?;
            port_count += p_cnt;
            runnable_count += r_cnt;
            refs.swcs.insert(swc.short_name.clone(), swc_elem);
        }
        // Populate nested composition instances & connectors on Composition SWCs
        for swc in &extracted.swcs {
            if swc.kind == SwcKind::Composition && !swc.nested_swcs.is_empty() {
                if let Some(comp_elem) = refs.swcs.get(&swc.short_name) {
                    connector_count += populate_composition(
                        comp_elem,
                        &swc.nested_swcs,
                        &swc.connectors,
                        &refs.swcs,
                        &refs.ports,
                    )?;
                }
            }
        }
    }

    // 4. ECUs (`ECU-INSTANCE` + per-ECU `COMPOSITION-SW-COMPONENT-TYPE`)
    let mut single_ecu_elems: Option<Element> = None;
    for ecu in &extracted.ecus {
        let ecu_elems = if opts.split_by_ecu {
            let fname = format!("{}.arxml", ecu.short_name);
            let f = model
                .create_file(&fname, version)
                .map_err(|e| format!("ARXML create ECU file {fname} failed: {e}"))?;
            files.push((fname, f.clone()));
            let pkg = create_ar_package(&ar_packages, &format!("Ecu_{}", ecu.short_name))?;
            pkg_assignments.push((pkg.clone(), f));
            pkg.create_sub_element(ElementName::Elements)
                .map_err(|e| format!("Ecu ELEMENTS failed: {e}"))?
        } else if let Some(ref existing) = single_ecu_elems {
            existing.clone()
        } else {
            let pkg = create_ar_package(&ar_packages, "EcuInstances")?;
            pkg_assignments.push((pkg.clone(), comp_file.clone()));
            let elems = pkg
                .create_sub_element(ElementName::Elements)
                .map_err(|e| format!("EcuInstances/ELEMENTS failed: {e}"))?;
            single_ecu_elems = Some(elems.clone());
            elems
        };

        build_classic_ecu(
            &ecu_elems,
            ecu,
            &refs.swcs,
            &refs.ports,
            &mut connector_count,
        )?;
    }

    if opts.split_by_ecu {
        apply_split_file_membership(&pkg_assignments, &files)?;
    }

    let mut outputs = Vec::with_capacity(files.len());
    for (filename, arxml_file) in files {
        let content = arxml_file
            .serialize()
            .map_err(|e| format!("ARXML serialize {filename} failed: {e}"))?;
        outputs.push(ArxmlFileOutput { filename, content });
    }

    let report = ArxmlExportReport {
        platform: opts.platform,
        version: opts.version,
        ecu_count: extracted.ecus.len(),
        swc_count: extracted.swcs.len(),
        interface_count: extracted.interfaces.len(),
        port_count,
        connector_count,
        runnable_count,
        file_count: outputs.len(),
        warnings: extracted.warnings.clone(),
    };

    Ok(ArxmlExportResult {
        files: outputs,
        report,
    })
}

pub(crate) fn ensure_ar_packages(root: &Element) -> Result<Element, String> {
    if let Some(existing) = root.get_sub_element(ElementName::ArPackages) {
        return Ok(existing);
    }
    root.create_sub_element(ElementName::ArPackages)
        .map_err(|e| format!("create AR-PACKAGES failed: {e}"))
}

pub(crate) fn create_ar_package(ar_packages: &Element, name: &str) -> Result<Element, String> {
    ar_packages
        .create_named_sub_element(ElementName::ArPackage, name)
        .map_err(|e| format!("create AR-PACKAGE '{name}' failed: {e}"))
}

pub(crate) fn apply_split_file_membership(
    assignments: &[(Element, ArxmlFile)],
    all_files: &[(String, ArxmlFile)],
) -> Result<(), String> {
    for (pkg, target) in assignments {
        pkg.add_to_file(target)
            .map_err(|e| format!("add package to target file failed: {e}"))?;
        let others: Vec<ArxmlFile> = all_files
            .iter()
            .filter(|(_, f)| f != target)
            .map(|(_, f)| f.clone())
            .collect();
        if !others.is_empty() {
            pkg.remove_from_files(&others)
                .map_err(|e| format!("remove package from non-target files failed: {e}"))?;
        }
    }
    Ok(())
}

pub(crate) fn build_standard_data_types(
    dt_elems: &Element,
    custom_types: &[CustomDataTypeSpec],
    impl_types: &mut BTreeMap<String, Element>,
) -> Result<(), String> {
    let primitives: &[(&str, &str, u32)] = &[
        ("boolean", "BOOLEAN", 8),
        ("uint8", "NONE", 8),
        ("uint16", "NONE", 16),
        ("uint32", "NONE", 32),
        ("sint32", "2C", 32),
        ("float32", "IEEE754", 32),
        ("float64", "IEEE754", 64),
    ];

    let mut base_elems: BTreeMap<String, Element> = BTreeMap::new();
    for &(name, enc, bits) in primitives {
        let base_name = format!("Base_{name}");
        let bt = dt_elems
            .create_named_sub_element(ElementName::SwBaseType, &base_name)
            .map_err(|e| format!("create SW-BASE-TYPE {base_name} failed: {e}"))?;
        bt.create_sub_element(ElementName::Category)
            .and_then(|c| c.set_character_data("FIXED_LENGTH"))
            .map_err(|e| format!("SW-BASE-TYPE category failed: {e}"))?;
        bt.create_sub_element(ElementName::BaseTypeSize)
            .and_then(|s| s.set_character_data(u64::from(bits)))
            .map_err(|e| format!("SW-BASE-TYPE size failed: {e}"))?;
        bt.create_sub_element(ElementName::BaseTypeEncoding)
            .and_then(|e_el| e_el.set_character_data(enc))
            .map_err(|e| format!("SW-BASE-TYPE encoding failed: {e}"))?;
        base_elems.insert(name.to_string(), bt.clone());

        let idt = create_impl_data_type(dt_elems, name, &bt)?;
        impl_types.insert(name.to_string(), idt);
    }

    for ct in custom_types {
        if impl_types.contains_key(&ct.short_name) {
            continue;
        }
        let base_key = ct.base_type.to_ascii_lowercase();
        let bt = if let Some(std_bt) = base_elems.get(&base_key) {
            std_bt.clone()
        } else {
            let enc = if base_key.contains("float") || base_key.contains("real") {
                "IEEE754"
            } else if ct.signed {
                "2C"
            } else {
                "NONE"
            };
            let custom_bt = dt_elems
                .create_named_sub_element(
                    ElementName::SwBaseType,
                    &format!("Base_{}", ct.short_name),
                )
                .map_err(|e| format!("create custom SW-BASE-TYPE {} failed: {e}", ct.short_name))?;
            custom_bt
                .create_sub_element(ElementName::Category)
                .and_then(|c| c.set_character_data("FIXED_LENGTH"))
                .map_err(|e| format!("custom SW-BASE-TYPE category failed: {e}"))?;
            custom_bt
                .create_sub_element(ElementName::BaseTypeSize)
                .and_then(|s| s.set_character_data(u64::from(ct.bit_length.max(8))))
                .map_err(|e| format!("custom SW-BASE-TYPE size failed: {e}"))?;
            custom_bt
                .create_sub_element(ElementName::BaseTypeEncoding)
                .and_then(|e_el| e_el.set_character_data(enc))
                .map_err(|e| format!("custom SW-BASE-TYPE encoding failed: {e}"))?;
            custom_bt
        };
        let idt = create_impl_data_type(dt_elems, &ct.short_name, &bt)?;
        impl_types.insert(ct.short_name.clone(), idt);
    }

    Ok(())
}

fn create_impl_data_type(
    dt_elems: &Element,
    name: &str,
    base_type: &Element,
) -> Result<Element, String> {
    let idt = dt_elems
        .create_named_sub_element(ElementName::ImplementationDataType, name)
        .map_err(|e| format!("create IMPLEMENTATION-DATA-TYPE {name} failed: {e}"))?;
    idt.create_sub_element(ElementName::Category)
        .and_then(|c| c.set_character_data("VALUE"))
        .map_err(|e| format!("IDT category failed: {e}"))?;
    let props = idt
        .create_sub_element(ElementName::SwDataDefProps)
        .map_err(|e| format!("SW-DATA-DEF-PROPS failed: {e}"))?;
    let vars = props
        .create_sub_element(ElementName::SwDataDefPropsVariants)
        .map_err(|e| format!("SW-DATA-DEF-PROPS-VARIANTS failed: {e}"))?;
    let cond = vars
        .create_sub_element(ElementName::SwDataDefPropsConditional)
        .map_err(|e| format!("SW-DATA-DEF-PROPS-CONDITIONAL failed: {e}"))?;
    cond.create_sub_element(ElementName::BaseTypeRef)
        .and_then(|r| r.set_reference_target(base_type))
        .map_err(|e| format!("BASE-TYPE-REF failed: {e}"))?;
    Ok(idt)
}

fn build_classic_interface(
    if_elems: &Element,
    iface: &InterfaceSpec,
    impl_types: &BTreeMap<String, Element>,
) -> Result<Element, String> {
    let default_ty = impl_types
        .get("float64")
        .ok_or_else(|| "missing float64 type".to_string())?;

    match iface.kind {
        InterfaceKind::ClientServer => {
            let cs = if_elems
                .create_named_sub_element(ElementName::ClientServerInterface, &iface.short_name)
                .map_err(|e| {
                    format!(
                        "create CLIENT-SERVER-INTERFACE {} failed: {e}",
                        iface.short_name
                    )
                })?;
            cs.create_sub_element(ElementName::IsService)
                .and_then(|e| e.set_character_data(if iface.is_service { "true" } else { "false" }))
                .map_err(|e| format!("IS-SERVICE failed: {e}"))?;
            let ops = cs
                .create_sub_element(ElementName::Operations)
                .map_err(|e| format!("OPERATIONS failed: {e}"))?;
            for de in &iface.data_elements {
                let op = ops
                    .create_named_sub_element(ElementName::ClientServerOperation, &de.short_name)
                    .map_err(|e| format!("CLIENT-SERVER-OPERATION failed: {e}"))?;
                let args = op
                    .create_sub_element(ElementName::Arguments)
                    .map_err(|e| format!("ARGUMENTS failed: {e}"))?;
                let arg = args
                    .create_named_sub_element(ElementName::ArgumentDataPrototype, "arg")
                    .map_err(|e| format!("ARGUMENT-DATA-PROTOTYPE failed: {e}"))?;
                let ty = impl_types.get(&de.data_type).unwrap_or(default_ty);
                arg.create_sub_element(ElementName::TypeTref)
                    .and_then(|r| r.set_reference_target(ty))
                    .map_err(|e| format!("TYPE-TREF failed: {e}"))?;
                let dir_enum = match de.direction {
                    PortDirection::In => EnumItem::In,
                    PortDirection::Out => EnumItem::Out,
                    PortDirection::InOut => EnumItem::Inout,
                };
                arg.create_sub_element(ElementName::Direction)
                    .and_then(|d| d.set_character_data(dir_enum))
                    .map_err(|e| format!("DIRECTION failed: {e}"))?;
            }
            Ok(cs)
        }
        InterfaceKind::SenderReceiver | InterfaceKind::ServiceInterface => {
            let sr = if_elems
                .create_named_sub_element(ElementName::SenderReceiverInterface, &iface.short_name)
                .map_err(|e| {
                    format!(
                        "create SENDER-RECEIVER-INTERFACE {} failed: {e}",
                        iface.short_name
                    )
                })?;
            sr.create_sub_element(ElementName::IsService)
                .and_then(|e| e.set_character_data(if iface.is_service { "true" } else { "false" }))
                .map_err(|e| format!("IS-SERVICE failed: {e}"))?;
            let des = sr
                .create_sub_element(ElementName::DataElements)
                .map_err(|e| format!("DATA-ELEMENTS failed: {e}"))?;
            for de in &iface.data_elements {
                let vdp = des
                    .create_named_sub_element(ElementName::VariableDataPrototype, &de.short_name)
                    .map_err(|e| format!("VARIABLE-DATA-PROTOTYPE failed: {e}"))?;
                let ty = impl_types.get(&de.data_type).unwrap_or(default_ty);
                vdp.create_sub_element(ElementName::TypeTref)
                    .and_then(|r| r.set_reference_target(ty))
                    .map_err(|e| format!("TYPE-TREF failed: {e}"))?;
            }
            Ok(sr)
        }
    }
}

fn build_classic_swc(
    swc_elems: &Element,
    swc: &SwcSpec,
    interfaces: &BTreeMap<String, Element>,
    ports_map: &mut BTreeMap<(String, String), Element>,
) -> Result<(Element, usize, usize), String> {
    let tag = match swc.kind {
        SwcKind::SensorActuator => ElementName::SensorActuatorSwComponentType,
        SwcKind::Service => ElementName::ServiceSwComponentType,
        SwcKind::ComplexDeviceDriver => ElementName::ComplexDeviceDriverSwComponentType,
        SwcKind::Composition => ElementName::CompositionSwComponentType,
        SwcKind::Application | SwcKind::Adaptive => ElementName::ApplicationSwComponentType,
    };
    let swc_el = swc_elems
        .create_named_sub_element(tag, &swc.short_name)
        .map_err(|e| format!("create SWC {} failed: {e}", swc.short_name))?;

    let mut p_cnt = 0usize;
    if !swc.ports.is_empty() {
        let ports_el = swc_el
            .create_sub_element(ElementName::Ports)
            .map_err(|e| format!("PORTS failed: {e}"))?;
        for port in &swc.ports {
            let Some(iface_el) = interfaces.get(&port.interface_short_name) else {
                continue;
            };
            let port_el = if port.is_provided {
                let p = ports_el
                    .create_named_sub_element(ElementName::PPortPrototype, &port.short_name)
                    .map_err(|e| format!("P-PORT-PROTOTYPE {} failed: {e}", port.short_name))?;
                p.create_sub_element(ElementName::ProvidedInterfaceTref)
                    .and_then(|r| r.set_reference_target(iface_el))
                    .map_err(|e| format!("PROVIDED-INTERFACE-TREF failed: {e}"))?;
                p
            } else {
                let r = ports_el
                    .create_named_sub_element(ElementName::RPortPrototype, &port.short_name)
                    .map_err(|e| format!("R-PORT-PROTOTYPE {} failed: {e}", port.short_name))?;
                r.create_sub_element(ElementName::RequiredInterfaceTref)
                    .and_then(|t| t.set_reference_target(iface_el))
                    .map_err(|e| format!("REQUIRED-INTERFACE-TREF failed: {e}"))?;
                r
            };
            ports_map.insert((swc.short_name.clone(), port.short_name.clone()), port_el);
            p_cnt += 1;
        }
    }

    let mut r_cnt = 0usize;
    if swc.kind != SwcKind::Composition && !swc.runnables.is_empty() {
        let ibs = swc_el
            .create_sub_element(ElementName::InternalBehaviors)
            .map_err(|e| format!("INTERNAL-BEHAVIORS failed: {e}"))?;
        let ib = ibs
            .create_named_sub_element(
                ElementName::SwcInternalBehavior,
                &format!("{}_InternalBehavior", swc.short_name),
            )
            .map_err(|e| format!("SWC-INTERNAL-BEHAVIOR failed: {e}"))?;

        let events_el = ib
            .create_sub_element(ElementName::Events)
            .map_err(|e| format!("EVENTS failed: {e}"))?;
        let runnables_el = ib
            .create_sub_element(ElementName::Runnables)
            .map_err(|e| format!("RUNNABLES failed: {e}"))?;

        for run in &swc.runnables {
            let r_el = runnables_el
                .create_named_sub_element(ElementName::RunnableEntity, &run.short_name)
                .map_err(|e| format!("RUNNABLE-ENTITY {} failed: {e}", run.short_name))?;
            r_el.create_sub_element(ElementName::CanBeInvokedConcurrently)
                .and_then(|c| c.set_character_data(if run.concurrent { "true" } else { "false" }))
                .map_err(|e| format!("CAN-BE-INVOKED-CONCURRENTLY failed: {e}"))?;
            r_el.create_sub_element(ElementName::Symbol)
                .and_then(|s| s.set_character_data(run.symbol.as_str()))
                .map_err(|e| format!("SYMBOL failed: {e}"))?;
            r_cnt += 1;

            if let Some(p_ms) = run.period_ms {
                let te = events_el
                    .create_named_sub_element(
                        ElementName::TimingEvent,
                        &format!("TE_{}", run.short_name),
                    )
                    .map_err(|e| format!("TIMING-EVENT failed: {e}"))?;
                te.create_sub_element(ElementName::StartOnEventRef)
                    .and_then(|r| r.set_reference_target(&r_el))
                    .map_err(|e| format!("START-ON-EVENT-REF failed: {e}"))?;
                te.create_sub_element(ElementName::Period)
                    .and_then(|p| p.set_character_data(p_ms / 1000.0))
                    .map_err(|e| format!("PERIOD failed: {e}"))?;
            }
        }
    }

    Ok((swc_el, p_cnt, r_cnt))
}

fn populate_composition(
    comp_el: &Element,
    instances: &[crate::extract::SwcInstanceSpec],
    connectors: &[crate::extract::ConnectorSpec],
    swcs: &BTreeMap<String, Element>,
    ports: &BTreeMap<(String, String), Element>,
) -> Result<usize, String> {
    let mut proto_elems: BTreeMap<String, (Element, String)> = BTreeMap::new();
    if !instances.is_empty() {
        let comps = comp_el
            .create_sub_element(ElementName::Components)
            .map_err(|e| format!("COMPONENTS failed: {e}"))?;
        for inst in instances {
            let Some(swc_el) = swcs.get(&inst.swc_short_name) else {
                continue;
            };
            let proto = comps
                .create_named_sub_element(ElementName::SwComponentPrototype, &inst.short_name)
                .map_err(|e| format!("SW-COMPONENT-PROTOTYPE {} failed: {e}", inst.short_name))?;
            proto
                .create_sub_element(ElementName::TypeTref)
                .and_then(|r| r.set_reference_target(swc_el))
                .map_err(|e| format!("SW-COMPONENT-PROTOTYPE TYPE-TREF failed: {e}"))?;
            proto_elems.insert(
                inst.short_name.clone(),
                (proto, inst.swc_short_name.clone()),
            );
        }
    }

    let mut conn_cnt = 0usize;
    if !connectors.is_empty() {
        let conns_el = comp_el
            .create_sub_element(ElementName::Connectors)
            .map_err(|e| format!("CONNECTORS failed: {e}"))?;
        for conn in connectors {
            let Some((prov_proto, prov_swc)) = proto_elems.get(&conn.provider_comp) else {
                continue;
            };
            let Some((req_proto, req_swc)) = proto_elems.get(&conn.requester_comp) else {
                continue;
            };
            let Some(p_port) = ports.get(&(prov_swc.clone(), conn.provider_port.clone())) else {
                continue;
            };
            let Some(r_port) = ports.get(&(req_swc.clone(), conn.requester_port.clone())) else {
                continue;
            };

            let asc = conns_el
                .create_named_sub_element(ElementName::AssemblySwConnector, &conn.short_name)
                .map_err(|e| format!("ASSEMBLY-SW-CONNECTOR {} failed: {e}", conn.short_name))?;
            let p_iref = asc
                .create_sub_element(ElementName::ProviderIref)
                .map_err(|e| format!("PROVIDER-IREF failed: {e}"))?;
            p_iref
                .create_sub_element(ElementName::ContextComponentRef)
                .and_then(|r| r.set_reference_target(prov_proto))
                .map_err(|e| format!("CONTEXT-COMPONENT-REF failed: {e}"))?;
            p_iref
                .create_sub_element(ElementName::TargetPPortRef)
                .and_then(|r| r.set_reference_target(p_port))
                .map_err(|e| format!("TARGET-P-PORT-REF failed: {e}"))?;

            let r_iref = asc
                .create_sub_element(ElementName::RequesterIref)
                .map_err(|e| format!("REQUESTER-IREF failed: {e}"))?;
            r_iref
                .create_sub_element(ElementName::ContextComponentRef)
                .and_then(|r| r.set_reference_target(req_proto))
                .map_err(|e| format!("CONTEXT-COMPONENT-REF failed: {e}"))?;
            r_iref
                .create_sub_element(ElementName::TargetRPortRef)
                .and_then(|r| r.set_reference_target(r_port))
                .map_err(|e| format!("TARGET-R-PORT-REF failed: {e}"))?;
            conn_cnt += 1;
        }
    }

    Ok(conn_cnt)
}

fn build_classic_ecu(
    ecu_elems: &Element,
    ecu: &EcuSpec,
    swcs: &BTreeMap<String, Element>,
    ports: &BTreeMap<(String, String), Element>,
    connector_count: &mut usize,
) -> Result<(), String> {
    let ecu_el = ecu_elems
        .create_named_sub_element(ElementName::EcuInstance, &ecu.short_name)
        .map_err(|e| format!("create ECU-INSTANCE {} failed: {e}", ecu.short_name))?;

    let mut desc_parts = Vec::new();
    if let Some(ref p) = ecu.platform_hint {
        desc_parts.push(format!("Platform: {p}"));
    }
    if let Some(ref b) = ecu.bus_type {
        desc_parts.push(format!("Bus: {b}"));
    }
    if let Some(ref a) = ecu.asil_level {
        desc_parts.push(format!("ASIL: {a}"));
    }
    if !desc_parts.is_empty() {
        let desc = ecu_el
            .create_sub_element(ElementName::Desc)
            .map_err(|e| format!("ECU DESC failed: {e}"))?;
        let l2 = desc
            .create_sub_element(ElementName::L2)
            .map_err(|e| format!("ECU L-2 failed: {e}"))?;
        let _ = l2.set_attribute(autosar_data::AttributeName::L, EnumItem::ForAll);
        l2.set_character_data(desc_parts.join(" | ").as_str())
            .map_err(|e| format!("ECU L-2 text failed: {e}"))?;
    }

    if !ecu.sw_instances.is_empty() {
        let comp_el = ecu_elems
            .create_named_sub_element(
                ElementName::CompositionSwComponentType,
                &format!("{}_Composition", ecu.short_name),
            )
            .map_err(|e| format!("create ECU Composition failed: {e}"))?;
        *connector_count +=
            populate_composition(&comp_el, &ecu.sw_instances, &ecu.connectors, swcs, ports)?;
    }

    Ok(())
}

pub(crate) fn map_version(v: crate::ArxmlVersion) -> AutosarVersion {
    match v {
        crate::ArxmlVersion::R22_11 => AutosarVersion::Autosar_00051,
        crate::ArxmlVersion::R23_11 => AutosarVersion::Autosar_00052,
        crate::ArxmlVersion::R24_11 => AutosarVersion::Autosar_00053,
    }
}
