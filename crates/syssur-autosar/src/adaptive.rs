//! AUTOSAR Adaptive Platform ARXML builder backed by `autosar-data`.

use crate::classic::{
    apply_split_file_membership, build_standard_data_types, create_ar_package, ensure_ar_packages,
};
use crate::extract::{EcuSpec, ExtractedAutosarModel, InterfaceKind, InterfaceSpec, SwcSpec};
use crate::{ArxmlExportOptions, ArxmlExportReport, ArxmlExportResult, ArxmlFileOutput};
use autosar_data::{ArxmlFile, AutosarModel, Element, ElementName, EnumItem};
use std::collections::BTreeMap;
use syssur_model::PortDirection;

pub fn build_adaptive_arxml(
    extracted: &ExtractedAutosarModel,
    opts: &ArxmlExportOptions,
) -> Result<ArxmlExportResult, String> {
    let version = opts.version.to_autosar_version();
    let model = AutosarModel::new();
    let mut files: Vec<(String, ArxmlFile)> = Vec::new();

    let base_name = if opts.root_package_name.trim().is_empty() {
        "syssur_adaptive"
    } else {
        opts.root_package_name.trim()
    };

    let (shared_file, comp_file) = if opts.split_by_ecu {
        let f_shared = model
            .create_file("ServiceInterfaces_DataTypes.arxml", version)
            .map_err(|e| format!("Adaptive ARXML create shared file failed: {e}"))?;
        let f_comp = model
            .create_file("AdaptiveComponents.arxml", version)
            .map_err(|e| format!("Adaptive ARXML create components file failed: {e}"))?;
        files.push((
            "ServiceInterfaces_DataTypes.arxml".to_string(),
            f_shared.clone(),
        ));
        files.push(("AdaptiveComponents.arxml".to_string(), f_comp.clone()));
        (f_shared, f_comp)
    } else {
        let fname = format!("{base_name}_adaptive.arxml");
        let f = model
            .create_file(&fname, version)
            .map_err(|e| format!("Adaptive ARXML create file failed: {e}"))?;
        files.push((fname, f.clone()));
        (f.clone(), f)
    };

    let ar_packages = ensure_ar_packages(&model.root_element())?;
    let mut pkg_assignments: Vec<(Element, ArxmlFile)> = Vec::new();

    // 1. DataTypes
    let dt_pkg = create_ar_package(&ar_packages, "DataTypes")?;
    pkg_assignments.push((dt_pkg.clone(), shared_file.clone()));
    let dt_elems = dt_pkg
        .create_sub_element(ElementName::Elements)
        .map_err(|e| format!("Adaptive DataTypes/ELEMENTS failed: {e}"))?;
    let mut impl_types = BTreeMap::new();
    build_standard_data_types(&dt_elems, &extracted.custom_types, &mut impl_types)?;

    // 2. ServiceInterfaces (+ optional SOME/IP deployment)
    let mut svc_ifaces: BTreeMap<String, Element> = BTreeMap::new();
    if !extracted.interfaces.is_empty() {
        let si_pkg = create_ar_package(&ar_packages, "ServiceInterfaces")?;
        pkg_assignments.push((si_pkg.clone(), shared_file.clone()));
        let si_elems = si_pkg
            .create_sub_element(ElementName::Elements)
            .map_err(|e| format!("ServiceInterfaces/ELEMENTS failed: {e}"))?;
        for iface in &extracted.interfaces {
            let si_el = build_adaptive_service_interface(&si_elems, iface, &impl_types)?;
            if let Some(sid) = iface.service_id {
                build_someip_deployment(&si_elems, iface, &si_el, sid)?;
            }
            svc_ifaces.insert(iface.short_name.clone(), si_el);
        }
    }

    // 3. AdaptiveApplicationSwComponentTypes
    let mut swc_refs: BTreeMap<String, Element> = BTreeMap::new();
    let mut port_count = 0usize;
    if !extracted.swcs.is_empty() {
        let swc_pkg = create_ar_package(&ar_packages, "AdaptiveComponents")?;
        pkg_assignments.push((swc_pkg.clone(), comp_file.clone()));
        let swc_elems = swc_pkg
            .create_sub_element(ElementName::Elements)
            .map_err(|e| format!("AdaptiveComponents/ELEMENTS failed: {e}"))?;
        for swc in &extracted.swcs {
            let (swc_el, p_cnt) = build_adaptive_swc(&swc_elems, swc, &svc_ifaces)?;
            port_count += p_cnt;
            swc_refs.insert(swc.short_name.clone(), swc_el);
        }
    }

    // 4. Machines & Executables per `@Ecu`
    let mut single_mach_elems: Option<Element> = None;
    for ecu in &extracted.ecus {
        let mach_elems = if opts.split_by_ecu {
            let fname = format!("{}_adaptive.arxml", ecu.short_name);
            let f = model
                .create_file(&fname, version)
                .map_err(|e| format!("Adaptive ARXML create ECU file {fname} failed: {e}"))?;
            files.push((fname, f.clone()));
            let pkg = create_ar_package(&ar_packages, &format!("Machine_{}", ecu.short_name))?;
            pkg_assignments.push((pkg.clone(), f));
            pkg.create_sub_element(ElementName::Elements)
                .map_err(|e| format!("Machine ELEMENTS failed: {e}"))?
        } else if let Some(ref existing) = single_mach_elems {
            existing.clone()
        } else {
            let pkg = create_ar_package(&ar_packages, "Machines")?;
            pkg_assignments.push((pkg.clone(), comp_file.clone()));
            let elems = pkg
                .create_sub_element(ElementName::Elements)
                .map_err(|e| format!("Machines/ELEMENTS failed: {e}"))?;
            single_mach_elems = Some(elems.clone());
            elems
        };

        build_adaptive_machine(&mach_elems, ecu, &swc_refs)?;
    }

    if opts.split_by_ecu {
        apply_split_file_membership(&pkg_assignments, &files)?;
    }

    let mut outputs = Vec::with_capacity(files.len());
    for (filename, arxml_file) in files {
        let content = arxml_file
            .serialize()
            .map_err(|e| format!("Adaptive ARXML serialize {filename} failed: {e}"))?;
        outputs.push(ArxmlFileOutput { filename, content });
    }

    let report = ArxmlExportReport {
        platform: opts.platform,
        version: opts.version,
        ecu_count: extracted.ecus.len(),
        swc_count: extracted.swcs.len(),
        interface_count: extracted.interfaces.len(),
        port_count,
        connector_count: 0,
        runnable_count: 0,
        file_count: outputs.len(),
        warnings: extracted.warnings.clone(),
    };

    Ok(ArxmlExportResult {
        files: outputs,
        report,
    })
}

fn build_adaptive_service_interface(
    si_elems: &Element,
    iface: &InterfaceSpec,
    impl_types: &BTreeMap<String, Element>,
) -> Result<Element, String> {
    let default_ty = impl_types
        .get("float64")
        .ok_or_else(|| "missing float64 type".to_string())?;
    let si = si_elems
        .create_named_sub_element(ElementName::ServiceInterface, &iface.short_name)
        .map_err(|e| format!("create SERVICE-INTERFACE {} failed: {e}", iface.short_name))?;
    si.create_sub_element(ElementName::MajorVersion)
        .and_then(|v| v.set_character_data(u64::from(iface.major_version)))
        .map_err(|e| format!("MAJOR-VERSION failed: {e}"))?;
    si.create_sub_element(ElementName::MinorVersion)
        .and_then(|v| v.set_character_data(u64::from(iface.minor_version)))
        .map_err(|e| format!("MINOR-VERSION failed: {e}"))?;

    match iface.kind {
        InterfaceKind::ClientServer => {
            let methods = si
                .create_sub_element(ElementName::Methods)
                .map_err(|e| format!("METHODS failed: {e}"))?;
            for de in &iface.data_elements {
                let op = methods
                    .create_named_sub_element(ElementName::ClientServerOperation, &de.short_name)
                    .map_err(|e| format!("Adaptive method {} failed: {e}", de.short_name))?;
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
                let dir = match de.direction {
                    PortDirection::In => EnumItem::In,
                    PortDirection::Out => EnumItem::Out,
                    PortDirection::InOut => EnumItem::Inout,
                };
                arg.create_sub_element(ElementName::Direction)
                    .and_then(|d| d.set_character_data(dir))
                    .map_err(|e| format!("DIRECTION failed: {e}"))?;
            }
        }
        InterfaceKind::SenderReceiver | InterfaceKind::ServiceInterface => {
            let events = si
                .create_sub_element(ElementName::Events)
                .map_err(|e| format!("EVENTS failed: {e}"))?;
            for de in &iface.data_elements {
                let ev = events
                    .create_named_sub_element(ElementName::VariableDataPrototype, &de.short_name)
                    .map_err(|e| format!("Adaptive event {} failed: {e}", de.short_name))?;
                let ty = impl_types.get(&de.data_type).unwrap_or(default_ty);
                ev.create_sub_element(ElementName::TypeTref)
                    .and_then(|r| r.set_reference_target(ty))
                    .map_err(|e| format!("TYPE-TREF failed: {e}"))?;
            }
        }
    }

    Ok(si)
}

fn build_someip_deployment(
    si_elems: &Element,
    iface: &InterfaceSpec,
    si_el: &Element,
    service_id: u32,
) -> Result<(), String> {
    let dep = si_elems
        .create_named_sub_element(
            ElementName::SomeipServiceInterfaceDeployment,
            &format!("{}_SomeIp", iface.short_name),
        )
        .map_err(|e| format!("SOMEIP-SERVICE-INTERFACE-DEPLOYMENT failed: {e}"))?;
    dep.create_sub_element(ElementName::ServiceInterfaceRef)
        .and_then(|r| r.set_reference_target(si_el))
        .map_err(|e| format!("SERVICE-INTERFACE-REF failed: {e}"))?;
    dep.create_sub_element(ElementName::ServiceInterfaceId)
        .and_then(|id| id.set_character_data(u64::from(service_id)))
        .map_err(|e| format!("SERVICE-INTERFACE-ID failed: {e}"))?;
    let ver = dep
        .create_sub_element(ElementName::ServiceInterfaceVersion)
        .map_err(|e| format!("SERVICE-INTERFACE-VERSION failed: {e}"))?;
    ver.create_sub_element(ElementName::MajorVersion)
        .and_then(|v| v.set_character_data(u64::from(iface.major_version)))
        .map_err(|e| format!("SOMEIP MAJOR-VERSION failed: {e}"))?;
    ver.create_sub_element(ElementName::MinorVersion)
        .and_then(|v| v.set_character_data(u64::from(iface.minor_version)))
        .map_err(|e| format!("SOMEIP MINOR-VERSION failed: {e}"))?;
    Ok(())
}

fn build_adaptive_swc(
    swc_elems: &Element,
    swc: &SwcSpec,
    svc_ifaces: &BTreeMap<String, Element>,
) -> Result<(Element, usize), String> {
    let swc_el = swc_elems
        .create_named_sub_element(
            ElementName::AdaptiveApplicationSwComponentType,
            &swc.short_name,
        )
        .map_err(|e| {
            format!(
                "ADAPTIVE-APPLICATION-SW-COMPONENT-TYPE {} failed: {e}",
                swc.short_name
            )
        })?;

    let mut p_cnt = 0usize;
    if !swc.ports.is_empty() {
        let ports = swc_el
            .create_sub_element(ElementName::Ports)
            .map_err(|e| format!("Adaptive PORTS failed: {e}"))?;
        for port in &swc.ports {
            let Some(si_el) = svc_ifaces.get(&port.interface_short_name) else {
                continue;
            };
            if port.is_provided {
                let p = ports
                    .create_named_sub_element(ElementName::PPortPrototype, &port.short_name)
                    .map_err(|e| format!("Adaptive P-PORT-PROTOTYPE failed: {e}"))?;
                p.create_sub_element(ElementName::ProvidedInterfaceTref)
                    .and_then(|r| r.set_reference_target(si_el))
                    .map_err(|e| format!("Adaptive PROVIDED-INTERFACE-TREF failed: {e}"))?;
            } else {
                let r = ports
                    .create_named_sub_element(ElementName::RPortPrototype, &port.short_name)
                    .map_err(|e| format!("Adaptive R-PORT-PROTOTYPE failed: {e}"))?;
                r.create_sub_element(ElementName::RequiredInterfaceTref)
                    .and_then(|t| t.set_reference_target(si_el))
                    .map_err(|e| format!("Adaptive REQUIRED-INTERFACE-TREF failed: {e}"))?;
            }
            p_cnt += 1;
        }
    }

    Ok((swc_el, p_cnt))
}

fn build_adaptive_machine(
    mach_elems: &Element,
    ecu: &EcuSpec,
    swc_refs: &BTreeMap<String, Element>,
) -> Result<(), String> {
    let mach = mach_elems
        .create_named_sub_element(ElementName::Machine, &ecu.short_name)
        .map_err(|e| format!("create MACHINE {} failed: {e}", ecu.short_name))?;

    let mut desc_parts = Vec::new();
    if let Some(ref p) = ecu.platform_hint {
        desc_parts.push(format!("Platform: {p}"));
    }
    if let Some(ref b) = ecu.bus_type {
        desc_parts.push(format!("Network: {b}"));
    }
    if let Some(ref a) = ecu.asil_level {
        desc_parts.push(format!("ASIL: {a}"));
    }
    if !desc_parts.is_empty() {
        let desc = mach
            .create_sub_element(ElementName::Desc)
            .map_err(|e| format!("MACHINE DESC failed: {e}"))?;
        let l2 = desc
            .create_sub_element(ElementName::L2)
            .map_err(|e| format!("MACHINE L-2 failed: {e}"))?;
        let _ = l2.set_attribute(autosar_data::AttributeName::L, EnumItem::ForAll);
        l2.set_character_data(desc_parts.join(" | ").as_str())
            .map_err(|e| format!("MACHINE L-2 text failed: {e}"))?;
    }

    for inst in &ecu.sw_instances {
        let Some(swc_el) = swc_refs.get(&inst.swc_short_name) else {
            continue;
        };
        let exe = mach_elems
            .create_named_sub_element(
                ElementName::Executable,
                &format!("{}_{}_Exe", ecu.short_name, inst.short_name),
            )
            .map_err(|e| format!("create EXECUTABLE failed: {e}"))?;
        let root_proto = exe
            .create_named_sub_element(ElementName::RootSwComponentPrototype, &inst.short_name)
            .map_err(|e| format!("ROOT-SW-COMPONENT-PROTOTYPE failed: {e}"))?;
        root_proto
            .create_sub_element(ElementName::ApplicationTypeTref)
            .and_then(|r| r.set_reference_target(swc_el))
            .map_err(|e| format!("APPLICATION-TYPE-TREF failed: {e}"))?;
    }

    Ok(())
}
