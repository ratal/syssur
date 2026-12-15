use crate::{
    migrate_bytes, migrate_xml, plan_workspace_merge, CollisionStrategy, MigrateOptions,
    MigrationVerdict, SourceDialect,
};
use std::collections::BTreeMap;
use syssur_lang::interchange::write_zip;

const OMG_XMI_FIXTURE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
         xmlns:uml="http://www.omg.org/spec/UML/20161101"
         xmlns:sysml="http://www.omg.org/spec/SysML/20181001/SysML">
  <uml:Model xmi:id="m1" name="RoverModel">
    <packagedElement xmi:type="uml:Package" xmi:id="pkg_struct" name="Structure">
      <packagedElement xmi:type="uml:DataType" xmi:id="vt_mass" name="MassKg"/>
      <packagedElement xmi:type="uml:Signal" xmi:id="sig_cmd" name="DriveCmd"/>
      <packagedElement xmi:type="uml:Enumeration" xmi:id="enum_mode" name="DriveMode">
        <ownedLiteral xmi:type="uml:EnumerationLiteral" xmi:id="lit_eco" name="Eco"/>
        <ownedLiteral xmi:type="uml:EnumerationLiteral" xmi:id="lit_sport" name="Sport"/>
      </packagedElement>
      <packagedElement xmi:type="uml:Class" xmi:id="ib_power" name="PowerPort">
        <ownedAttribute xmi:type="uml:Property" xmi:id="fp_v" name="voltage">
          <type href="http://www.omg.org/spec/SysML/20181001/SysML.xmi#Real"/>
        </ownedAttribute>
      </packagedElement>
      <packagedElement xmi:type="uml:Class" xmi:id="blk_bat" name="Battery"/>
      <packagedElement xmi:type="uml:Class" xmi:id="blk_mot" name="Motor"/>
      <packagedElement xmi:type="uml:Class" xmi:id="blk_rover" name="Rover">
        <ownedAttribute xmi:type="uml:Property" xmi:id="prop_mass" name="totalMass" type="vt_mass"/>
        <ownedAttribute xmi:type="uml:Property" xmi:id="prop_bat" name="battery" type="blk_bat" aggregation="composite"/>
        <ownedAttribute xmi:type="uml:Property" xmi:id="prop_mot" name="motor" type="blk_mot" aggregation="composite"/>
        <ownedAttribute xmi:type="uml:Port" xmi:id="prt_out" name="powerOut" type="ib_power" isConjugated="false"/>
        <ownedAttribute xmi:type="uml:Port" xmi:id="prt_in" name="powerIn" type="ib_power" isConjugated="true"/>
        <ownedConnector xmi:type="uml:Connector" xmi:id="conn_pwr" name="powerBus">
          <end xmi:id="ce1" role="prt_out" partWithPort="prop_bat"/>
          <end xmi:id="ce2" role="prt_in" partWithPort="prop_mot"/>
        </ownedConnector>
      </packagedElement>
      <packagedElement xmi:type="uml:Class" xmi:id="cb_budget" name="MassBudgetConstraint">
        <ownedAttribute xmi:type="uml:Property" xmi:id="cp_m1" name="m1" visibility="private">
          <type href="http://www.omg.org/spec/SysML/20181001/SysML.xmi#Real"/>
        </ownedAttribute>
      </packagedElement>
      <packagedElement xmi:type="uml:InstanceSpecification" xmi:id="inst_rover" name="nominalRover" classifier="blk_rover">
        <slot xmi:type="uml:Slot" xmi:id="sl1" definingFeature="prop_mass">
          <value xmi:type="uml:LiteralReal" xmi:id="lv1" value="42.5"/>
        </slot>
      </packagedElement>
    </packagedElement>
    <packagedElement xmi:type="uml:Package" xmi:id="pkg_reqs" name="Requirements">
      <packagedElement xmi:type="uml:Class" xmi:id="req_1" name="RoverMassReq"/>
      <packagedElement xmi:type="uml:Class" xmi:id="tc_1" name="VerifyMassTest"/>
      <packagedElement xmi:type="uml:Abstraction" xmi:id="sat_1" client="inst_rover" supplier="req_1"/>
      <packagedElement xmi:type="uml:Abstraction" xmi:id="ver_1" client="tc_1" supplier="req_1"/>
      <packagedElement xmi:type="uml:Abstraction" xmi:id="alloc_1" client="prop_bat" supplier="prop_mot"/>
    </packagedElement>
  </uml:Model>
  <sysml:ValueType xmi:id="st_vt" base_DataType="vt_mass"/>
  <sysml:InterfaceBlock xmi:id="st_ib" base_Class="ib_power"/>
  <sysml:FlowProperty xmi:id="st_fp" base_Property="fp_v" direction="out"/>
  <sysml:Block xmi:id="st_b1" base_Class="blk_bat"/>
  <sysml:Block xmi:id="st_b2" base_Class="blk_mot"/>
  <sysml:Block xmi:id="st_b3" base_Class="blk_rover"/>
  <sysml:ProxyPort xmi:id="st_p1" base_Port="prt_out"/>
  <sysml:ProxyPort xmi:id="st_p2" base_Port="prt_in"/>
  <sysml:ConstraintBlock xmi:id="st_cb" base_Class="cb_budget"/>
  <sysml:Requirement xmi:id="st_r1" base_Class="req_1" id="REQ-001" text="Rover mass shall not exceed 50 kg."/>
  <sysml:TestCase xmi:id="st_tc" base_Operation="tc_1" base_Behavior="tc_1"/>
  <sysml:Satisfy xmi:id="st_sat" base_Abstraction="sat_1"/>
  <sysml:Verify xmi:id="st_ver" base_Abstraction="ver_1"/>
  <sysml:Allocate xmi:id="st_alloc" base_Abstraction="alloc_1"/>
</xmi:XMI>"#;

const PAPYRUS_UML_FIXTURE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmi:version="20131001"
         xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
         xmlns:uml="http://www.eclipse.org/uml2/5.0.0/UML"
         xmlns:Blocks="http://www.eclipse.org/papyrus/sysml/1.6/SysML/Blocks"
         xmlns:Requirements="http://www.eclipse.org/papyrus/sysml/1.6/SysML/Requirements">
  <uml:Model xmi:id="_m_pap" name="PapyrusDrone">
    <packagedElement xmi:type="uml:Class" xmi:id="_blk_fc" name="Flight Controller"/>
    <packagedElement xmi:type="uml:Class" xmi:id="_req_lat" name="LatencyRequirement"/>
    <packagedElement xmi:type="uml:Package" xmi:id="_prof_skip" name="StandardProfile"/>
  </uml:Model>
  <Blocks:Block xmi:id="_st_fc" base_Class="_blk_fc"/>
  <Requirements:Requirement xmi:id="_st_req" base_Class="_req_lat" id="DR-10" text="Control loop &lt; 5 ms."/>
</xmi:XMI>"#;

const CAMEO_XML_FIXTURE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
         xmlns:uml="http://www.omg.org/spec/UML/20131001"
         xmlns:SysML="http:///SysML/blocks.ecore">
  <uml:Model xmi:id="c_root" name="CameoSatellite">
    <packagedElement xmi:type="uml:Class" xmi:id="c_payload" name="OpticalPayload"/>
    <packagedElement xmi:type="uml:Package" xmi:id="c_custom" name="DSL_Customization"/>
  </uml:Model>
  <SysML:Block xmi:id="c_st1" base_Class="c_payload"/>
</xmi:XMI>"#;

const EA_XMI_FIXTURE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmi:version="2.1"
         xmlns:xmi="http://schema.omg.org/spec/XMI/2.1"
         xmlns:uml="http://schema.omg.org/spec/UML/2.1">
  <xmi:Documentation exporter="Enterprise Architect" exporterVersion="6.5"/>
  <uml:Model xmi:type="uml:Model" xmi:id="EAID_MODEL" name="EaBrakingSystem">
    <packagedElement xmi:type="uml:Class" xmi:id="EAID_C1" name="BrakeCaliper"/>
    <packagedElement xmi:type="uml:Class" xmi:id="EAID_R1" name="StopDistance"/>
  </uml:Model>
  <xmi:Extension extender="Enterprise Architect" extenderID="6.5">
    <elements>
      <element xmi:idref="EAID_C1">
        <properties stereotype="block"/>
      </element>
      <element xmi:idref="EAID_R1">
        <properties stereotype="requirement"/>
        <tags>
          <tag name="id" value="BRK-01"/>
          <tag name="text" value="Stop within 30 meters."/>
        </tags>
      </element>
    </elements>
  </xmi:Extension>
</xmi:XMI>"#;

#[test]
fn omg_xmi_fixture_migrates_with_zero_validation_errors() {
    let opts = MigrateOptions {
        trace_ids: true,
        ..Default::default()
    };
    let res = migrate_xml("rover.xmi", OMG_XMI_FIXTURE, &opts).expect("migrate OMG XMI");
    assert_eq!(res.detected_dialect, SourceDialect::OmgXmi);
    assert!(
        res.files.contains_key("structure.sysml") && res.files.contains_key("requirements.sysml"),
        "expected per-package split files, got: {:?}",
        res.files.keys().collect::<Vec<_>>()
    );
    let structure = &res.files["structure.sysml"];
    assert!(structure.contains("part def Rover"), "{structure}");
    assert!(structure.contains("port def PowerPort"), "{structure}");
    assert!(structure.contains("~Structure::PowerPort"), "{structure}");
    assert!(structure.contains("@MigrationSource"), "{structure}");

    let reqs = &res.files["requirements.sysml"];
    assert!(
        reqs.contains("requirement <'REQ-001'> RoverMassReq"),
        "{reqs}"
    );
    assert!(reqs.contains("verification def VerifyMassTest"), "{reqs}");
    assert!(reqs.contains("verify Requirements::RoverMassReq"), "{reqs}");

    assert_eq!(
        res.report.summary.validation_errors, 0,
        "validation diagnostics: {:#?}\n\nFILES:\n{:#?}",
        res.report.diagnostics, res.files
    );
}

#[test]
fn papyrus_cameo_mdzip_and_ea_fixtures_all_validate_cleanly() {
    let opts = MigrateOptions::default();

    // Papyrus .uml
    let pap = migrate_xml("drone.uml", PAPYRUS_UML_FIXTURE, &opts).expect("papyrus");
    assert_eq!(pap.detected_dialect, SourceDialect::Papyrus);
    let drone = pap.files.values().next().unwrap();
    assert!(drone.contains("part def 'Flight Controller'"), "{drone}");
    assert!(
        drone.contains("requirement <'DR-10'> LatencyRequirement"),
        "{drone}"
    );
    assert!(pap
        .report
        .entries
        .iter()
        .any(|e| e.verdict == MigrationVerdict::Skipped && e.source_name == "StandardProfile"));
    assert_eq!(
        pap.report.summary.validation_errors, 0,
        "{:?}",
        pap.report.diagnostics
    );

    // Cameo .mdzip (ZIP archive containing com.nomagic.magicdraw.uml_model.model)
    let mdzip_bytes = write_zip(&[(
        "com.nomagic.magicdraw.uml_model.model",
        CAMEO_XML_FIXTURE.as_bytes(),
    )])
    .expect("pack mdzip");
    let cameo = migrate_bytes("sat.mdzip", &mdzip_bytes, &opts).expect("cameo mdzip");
    assert_eq!(cameo.detected_dialect, SourceDialect::Cameo);
    let sat = cameo.files.values().next().unwrap();
    assert!(sat.contains("part def OpticalPayload"), "{sat}");
    assert!(cameo
        .report
        .entries
        .iter()
        .any(|e| e.verdict == MigrationVerdict::Skipped && e.source_name == "DSL_Customization"));
    assert_eq!(
        cameo.report.summary.validation_errors, 0,
        "{:?}",
        cameo.report.diagnostics
    );

    // Enterprise Architect XMI
    let ea = migrate_xml("brakes.xml", EA_XMI_FIXTURE, &opts).expect("ea");
    assert_eq!(ea.detected_dialect, SourceDialect::EnterpriseArchitect);
    let brk = ea.files.values().next().unwrap();
    assert!(brk.contains("part def BrakeCaliper"), "{brk}");
    assert!(brk.contains("requirement <'BRK-01'> StopDistance"), "{brk}");
    assert_eq!(
        ea.report.summary.validation_errors, 0,
        "{:?}",
        ea.report.diagnostics
    );

    let md = ea.report.to_markdown();
    assert!(md.contains("# SysML v1 -> v2 Migration Report"));
    assert!(md.contains("StopDistance"));
}

#[test]
fn single_file_option_and_workspace_collision_strategies_work() {
    let opts = MigrateOptions {
        single_file: true,
        trace_ids: false,
        ..Default::default()
    };
    let res = migrate_xml("rover.xmi", OMG_XMI_FIXTURE, &opts).expect("single file");
    assert_eq!(res.files.len(), 1);
    let only = res.files.values().next().unwrap();
    assert!(!only.contains("@MigrationSource"));
    assert_eq!(
        res.report.summary.validation_errors, 0,
        "{:?}",
        res.report.diagnostics
    );

    let mut existing = BTreeMap::new();
    existing.insert(
        "structure.sysml".to_string(),
        "package Structure {\n    part def ExistingPart;\n}\n".to_string(),
    );

    let mut generated = BTreeMap::new();
    generated.insert(
        "structure.sysml".to_string(),
        "package Structure {\n    part def MigratedPart;\n}\n".to_string(),
    );

    let renamed = plan_workspace_merge(&existing, &generated, CollisionStrategy::Rename);
    assert!(renamed.files_to_write.contains_key("structure_2.sysml"));
    assert!(renamed.files_to_write["structure_2.sysml"].contains("package Structure_2"));
    assert_eq!(renamed.collisions.len(), 1);

    let merged = plan_workspace_merge(&existing, &generated, CollisionStrategy::Merge);
    assert!(merged.files_to_write["structure.sysml"].contains("ExistingPart"));
    assert!(merged.files_to_write["structure.sysml"].contains("MigratedPart"));

    let skipped = plan_workspace_merge(&existing, &generated, CollisionStrategy::Skip);
    assert!(skipped.files_to_write.is_empty());
    assert_eq!(skipped.skipped_files, vec!["structure.sysml".to_string()]);
}

#[test]
fn sysml_extension_accepts_xmi_and_explains_textual_sysml_v2() {
    let res = migrate_xml(
        "legacy_v1.sysml",
        OMG_XMI_FIXTURE,
        &MigrateOptions::default(),
    )
    .expect("XMI saved with .sysml extension should migrate");
    assert_eq!(res.report.summary.validation_errors, 0);

    let err = migrate_xml(
        "already_v2.sysml",
        "package AlreadyV2 {\n    part def Vehicle;\n}\n",
        &MigrateOptions::default(),
    )
    .expect_err("textual SysML v2 should fail cleanly with guidance");
    assert!(
        err.to_string().contains("Import .sysml"),
        "unexpected error: {err}"
    );
}
