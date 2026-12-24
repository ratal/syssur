use crate::{
    migrate_bytes, migrate_bytes_with_notation, migrate_xml, plan_workspace_merge,
    CollisionStrategy, MigrateError, MigrateOptions, MigrationVerdict, SourceDialect,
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

#[test]
fn mapping_subset_manifest_is_machine_readable_and_bounded() {
    let manifest = crate::mapping_subset_manifest();
    assert_eq!(manifest.schema_version, 1);
    for required in [
        "uml:Association",
        "uml:AssociationClass",
        "uml:InformationItem",
        "uml:Constraint.expression",
        "uml:Constraint.textual",
        "sysml:DeriveReqt",
        "sysml:Trace",
        "sysml:Verify.embedded",
        "sysml:Verify.dependency",
        "sysml:Allocate",
        "sysml:Allocate.dependency",
    ] {
        let rule = manifest
            .rules
            .get(required)
            .unwrap_or_else(|| panic!("missing required mapping rule {required}"));
        assert!(!rule.source_kind.is_empty());
        assert!(rule.target_kind.is_some() || !rule.dependencies.is_empty());
    }
    assert_eq!(
        manifest.rules["uml:Constraint.textual"].support_level,
        crate::MappingSupportLevel::Nonnormative
    );
    assert_eq!(
        manifest.rules["uml:Element.unclassified"].support_level,
        crate::MappingSupportLevel::Unavailable
    );
}

#[test]
fn malformed_input_is_reported_as_typed_failure() {
    let err = migrate_bytes("broken.xmi", b"\xff\xfe", &MigrateOptions::default())
        .expect_err("invalid UTF-8 must fail");
    assert!(matches!(err, MigrateError::Utf8Error { .. }));

    let err = migrate_bytes_with_notation(
        "model.uml",
        PAPYRUS_UML_FIXTURE.as_bytes(),
        Some("<broken"),
        &MigrateOptions::default(),
    )
    .expect_err("malformed notation must fail");
    assert!(matches!(err, MigrateError::NotationError { .. }));
}

#[test]
fn report_exhaustively_accounts_for_loaded_elements_and_strict_failure() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
         xmlns:uml="http://www.omg.org/spec/UML/20131001">
  <uml:Model xmi:id="model" name="AuditModel">
    <ownedComment xmi:type="uml:Comment" xmi:id="comment" body="Migration note"/>
    <packagedElement xmi:type="uml:Artifact" xmi:id="unsupported" name="ExternalArtifact"/>
  </uml:Model>
</xmi:XMI>"#;

    let preview = migrate_xml("audit.xmi", xml, &MigrateOptions::default())
        .expect("non-strict migration is a preview");
    assert_eq!(preview.report.summary.total_source_elements, 3);
    assert_eq!(
        preview.report.summary.mapped
            + preview.report.summary.approximated
            + preview.report.summary.unmapped
            + preview.report.summary.skipped,
        3
    );
    for id in ["model", "comment", "unsupported"] {
        assert_eq!(
            preview
                .report
                .entries
                .iter()
                .filter(|entry| entry.xmi_id == id)
                .count(),
            1,
            "source id {id} must have exactly one disposition"
        );
    }
    assert_eq!(
        preview
            .report
            .entries
            .iter()
            .find(|entry| entry.xmi_id == "comment")
            .expect("comment entry")
            .verdict,
        MigrationVerdict::Approximated
    );
    assert!(!preview.report.is_strict_acceptable());

    let strict = MigrateOptions {
        strict: true,
        ..Default::default()
    };
    assert!(matches!(
        migrate_xml("audit.xmi", xml, &strict),
        Err(MigrateError::StrictFailure {
            unmapped: 1,
            errors: 0
        })
    ));
}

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

#[test]
fn state_machine_regions_entry_do_exit_transitions_and_parallel_validate_cleanly() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
         xmlns:uml="http://www.omg.org/spec/UML/20131001">
  <uml:Model xmi:id="m1" name="SmModel">
    <packagedElement xmi:type="uml:Signal" xmi:id="sig_start" name="StartCmd"/>
    <packagedElement xmi:type="uml:SignalEvent" xmi:id="ev_start" name="StartEv" signal="sig_start"/>
    <packagedElement xmi:type="uml:StateMachine" xmi:id="sm1" name="DriveModes">
      <region xmi:type="uml:Region" xmi:id="r1" name="Main">
        <subvertex xmi:type="uml:Pseudostate" xmi:id="ps_init" kind="initial"/>
        <subvertex xmi:type="uml:State" xmi:id="st_idle" name="Idle">
          <entry xmi:type="uml:OpaqueBehavior" xmi:id="b_e" name="resetMotors"/>
          <doActivity xmi:type="uml:OpaqueBehavior" xmi:id="b_d" name="monitorBus"/>
          <exit xmi:type="uml:OpaqueBehavior" xmi:id="b_x" name="armInverter"/>
        </subvertex>
        <subvertex xmi:type="uml:Pseudostate" xmi:id="ps_choice" name="CheckSpeed" kind="choice"/>
        <subvertex xmi:type="uml:State" xmi:id="st_drive" name="Driving"/>
        <subvertex xmi:type="uml:FinalState" xmi:id="st_final" name="Done"/>
        <transition xmi:type="uml:Transition" xmi:id="t_init" source="ps_init" target="st_idle"/>
        <transition xmi:type="uml:Transition" xmi:id="t_go" name="engage" source="st_idle" target="ps_choice">
          <trigger xmi:type="uml:Trigger" xmi:id="tr1" event="ev_start"/>
          <guard xmi:type="uml:Constraint" xmi:id="g1">
            <specification xmi:type="uml:OpaqueExpression" xmi:id="gs1">
              <body>batterySoc &gt; 20</body>
            </specification>
          </guard>
          <effect xmi:type="uml:OpaqueBehavior" xmi:id="ef1" name="enableTorque"/>
        </transition>
        <transition xmi:type="uml:Transition" xmi:id="t_c1" source="ps_choice" target="st_drive"/>
        <transition xmi:type="uml:Transition" xmi:id="t_stop" name="shutdown" source="st_drive" target="st_final">
          <trigger xmi:type="uml:Trigger" xmi:id="tr2" name="StopSignal"/>
        </transition>
      </region>
    </packagedElement>
    <packagedElement xmi:type="uml:StateMachine" xmi:id="sm_par" name="DualChannel">
      <region xmi:type="uml:Region" xmi:id="rp1" name="PowerCh">
        <subvertex xmi:type="uml:State" xmi:id="p_off" name="Off"/>
        <subvertex xmi:type="uml:State" xmi:id="p_on" name="On"/>
        <transition xmi:type="uml:Transition" xmi:id="tp1" source="p_off" target="p_on"/>
      </region>
      <region xmi:type="uml:Region" xmi:id="rp2" name="CommsCh">
        <subvertex xmi:type="uml:State" xmi:id="c_disc" name="Disconnected"/>
        <subvertex xmi:type="uml:State" xmi:id="c_conn" name="Connected"/>
        <transition xmi:type="uml:Transition" xmi:id="tc1" source="c_disc" target="c_conn"/>
      </region>
    </packagedElement>
  </uml:Model>
</xmi:XMI>"#;

    let res = migrate_xml("sm.xmi", xml, &MigrateOptions::default()).expect("migrate SM");
    let src = res.files.values().next().expect("sysml output");
    assert_eq!(
        res.report.summary.validation_errors, 0,
        "errors in:\n{src}\ndiags={:?}",
        res.validation_diagnostics
    );
    assert_eq!(
        res.report.summary.validation_warnings, 0,
        "warnings in:\n{src}\ndiags={:?}",
        res.validation_diagnostics
    );
    assert!(src.contains("state def DriveModes"), "got:\n{src}");
    assert!(src.contains("entry; then Idle;"), "got:\n{src}");
    assert!(src.contains("entry action resetMotors;"), "got:\n{src}");
    assert!(src.contains("do action monitorBus;"), "got:\n{src}");
    assert!(src.contains("exit action armInverter;"), "got:\n{src}");
    assert!(src.contains("transition engage first Idle accept SmModel::StartCmd if batterySoc > 20 do action enableTorque then CheckSpeed;"), "got:\n{src}");
    assert!(
        src.contains("item def StopSignal;"),
        "auto-synthesized signal missing:\n{src}"
    );
    assert!(
        src.contains("then done;"),
        "FinalState should map to done:\n{src}"
    );
    assert!(
        src.contains("state def DualChannel parallel"),
        "parallel regions missing:\n{src}"
    );

    let parsed = syssur_lang::SysmlEngine::parse_workspace(&res.files).graph;
    assert!(
        parsed
            .states
            .get(&syssur_model::ElementId::new("SmModel::DualChannel"))
            .is_some_and(|s| s.is_parallel),
        "expected parallel flag on DualChannel"
    );
    assert!(
        parsed
            .transitions
            .iter()
            .any(|t| t.source == "Idle" && t.target == "CheckSpeed"),
        "expected Idle -> CheckSpeed transition, got {:?}",
        parsed.transitions
    );
}

#[test]
fn activity_control_nodes_flows_pins_swimlanes_and_operations_validate_cleanly() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
         xmlns:uml="http://www.omg.org/spec/UML/20131001"
         xmlns:sysml="http://www.omg.org/spec/SysML/20181001/SysML">
  <uml:Model xmi:id="m_act" name="ActModel">
    <packagedElement xmi:type="uml:Class" xmi:id="blk_ecu" name="BrakeEcu">
      <ownedOperation xmi:type="uml:Operation" xmi:id="op_calc" name="computePressure">
        <ownedParameter xmi:type="uml:Parameter" xmi:id="op_p1" name="pedal" direction="in">
          <type href="http://www.omg.org/spec/UML/20131001/PrimitiveTypes.xmi#Real"/>
        </ownedParameter>
        <ownedParameter xmi:type="uml:Parameter" xmi:id="op_ret" name="bar" direction="return">
          <type href="http://www.omg.org/spec/UML/20131001/PrimitiveTypes.xmi#Real"/>
        </ownedParameter>
      </ownedOperation>
    </packagedElement>
    <packagedElement xmi:type="uml:Activity" xmi:id="act_sub" name="SenseObstacle"/>
    <packagedElement xmi:type="uml:Activity" xmi:id="act_main" name="EmergencyBrake">
      <ownedParameter xmi:type="uml:Parameter" xmi:id="ap_in" name="ttc" direction="in">
        <type href="http://www.omg.org/spec/UML/20131001/PrimitiveTypes.xmi#Real"/>
      </ownedParameter>
      <node xmi:type="uml:InitialNode" xmi:id="n_init"/>
      <node xmi:type="uml:CallBehaviorAction" xmi:id="n_sense" name="sense" behavior="act_sub">
        <result xmi:type="uml:OutputPin" xmi:id="pin_dist" name="distance">
          <type href="http://www.omg.org/spec/UML/20131001/PrimitiveTypes.xmi#Real"/>
        </result>
      </node>
      <node xmi:type="uml:DecisionNode" xmi:id="n_dec" name="isCritical"/>
      <node xmi:type="uml:ForkNode" xmi:id="n_fork" name="splitActuators"/>
      <node xmi:type="uml:OpaqueAction" xmi:id="n_clamp" name="clampBrakes">
        <body>applyMaxDecel()</body>
        <argument xmi:type="uml:InputPin" xmi:id="pin_in" name="targetDist">
          <type href="http://www.omg.org/spec/UML/20131001/PrimitiveTypes.xmi#Real"/>
        </argument>
      </node>
      <node xmi:type="uml:OpaqueAction" xmi:id="n_warn" name="soundChime"/>
      <node xmi:type="uml:JoinNode" xmi:id="n_join" name="syncActuators"/>
      <node xmi:type="uml:MergeNode" xmi:id="n_merge" name="rejoin"/>
      <node xmi:type="uml:ActivityFinalNode" xmi:id="n_done"/>
      <group xmi:type="uml:ActivityPartition" xmi:id="part_ecu" name="BrakeEcuLane" node="n_sense n_clamp"/>
      <edge xmi:type="uml:ControlFlow" xmi:id="cf1" source="n_init" target="n_sense"/>
      <edge xmi:type="uml:ControlFlow" xmi:id="cf2" source="n_sense" target="n_dec"/>
      <edge xmi:type="uml:ControlFlow" xmi:id="cf3" source="n_dec" target="n_fork">
        <guard xmi:type="uml:OpaqueExpression" xmi:id="cg3"><body>ttc &lt; 1.5</body></guard>
      </edge>
      <edge xmi:type="uml:ControlFlow" xmi:id="cf4" source="n_dec" target="n_merge">
        <guard xmi:type="uml:OpaqueExpression" xmi:id="cg4"><body>ttc &gt;= 1.5</body></guard>
      </edge>
      <edge xmi:type="uml:ControlFlow" xmi:id="cf5" source="n_fork" target="n_clamp"/>
      <edge xmi:type="uml:ControlFlow" xmi:id="cf6" source="n_fork" target="n_warn"/>
      <edge xmi:type="uml:ControlFlow" xmi:id="cf7" source="n_clamp" target="n_join"/>
      <edge xmi:type="uml:ControlFlow" xmi:id="cf8" source="n_warn" target="n_join"/>
      <edge xmi:type="uml:ControlFlow" xmi:id="cf9" source="n_join" target="n_merge"/>
      <edge xmi:type="uml:ControlFlow" xmi:id="cf10" source="n_merge" target="n_done"/>
      <edge xmi:type="uml:ObjectFlow" xmi:id="of1" source="pin_dist" target="pin_in"/>
    </packagedElement>
  </uml:Model>
  <sysml:Block xmi:id="st_b1" base_Class="blk_ecu"/>
</xmi:XMI>"#;

    let res = migrate_xml("act.xmi", xml, &MigrateOptions::default()).expect("migrate Activity");
    let src = res.files.values().next().expect("sysml output");
    assert_eq!(
        res.report.summary.validation_errors, 0,
        "errors in:\n{src}\ndiags={:?}",
        res.validation_diagnostics
    );
    assert_eq!(
        res.report.summary.validation_warnings, 0,
        "warnings in:\n{src}\ndiags={:?}",
        res.validation_diagnostics
    );
    assert!(
        src.contains("action computePressure"),
        "operation missing:\n{src}"
    );
    assert!(
        src.contains("in pedal : ScalarValues::Real;"),
        "op in param missing:\n{src}"
    );
    assert!(
        src.contains("return bar : ScalarValues::Real;"),
        "op return param missing:\n{src}"
    );
    assert!(src.contains("first start;"), "got:\n{src}");
    assert!(src.contains("decide isCritical;"), "got:\n{src}");
    assert!(src.contains("fork splitActuators;"), "got:\n{src}");
    assert!(src.contains("join syncActuators;"), "got:\n{src}");
    assert!(src.contains("merge rejoin;"), "got:\n{src}");
    assert!(
        src.contains("first isCritical if ttc < 1.5 then splitActuators;"),
        "got:\n{src}"
    );
    assert!(
        src.contains("flow from sense.distance to clampBrakes.targetDist;"),
        "object flow missing:\n{src}"
    );
    assert!(
        src.contains("Swimlane partition BrakeEcuLane"),
        "partition missing:\n{src}"
    );
}

#[test]
fn interaction_sequence_combined_fragment_and_use_cases_validate_cleanly() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
         xmlns:uml="http://www.omg.org/spec/UML/20131001"
         xmlns:sysml="http://www.omg.org/spec/SysML/20181001/SysML">
  <uml:Model xmi:id="m_seq" name="SeqModel">
    <packagedElement xmi:type="uml:Class" xmi:id="c_driver" name="DriverUnit"/>
    <packagedElement xmi:type="uml:Class" xmi:id="c_ctrl" name="Controller"/>
    <packagedElement xmi:type="uml:Signal" xmi:id="s_req" name="BrakeReq"/>
    <packagedElement xmi:type="uml:Interaction" xmi:id="int1" name="BrakeHandshake">
      <lifeline xmi:type="uml:Lifeline" xmi:id="ll1" name="driver" represents="c_driver"/>
      <lifeline xmi:type="uml:Lifeline" xmi:id="ll2" name="controller" represents="c_ctrl"/>
      <fragment xmi:type="uml:MessageOccurrenceSpecification" xmi:id="mos1" name="reqOut" covered="ll1"/>
      <fragment xmi:type="uml:MessageOccurrenceSpecification" xmi:id="mos2" name="reqIn" covered="ll2"/>
      <fragment xmi:type="uml:CombinedFragment" xmi:id="cf_alt" interactionOperator="alt">
        <operand xmi:type="uml:InteractionOperand" xmi:id="op_ok">
          <guard xmi:type="uml:InteractionConstraint" xmi:id="ig1">
            <specification xmi:type="uml:OpaqueExpression" xmi:id="igs1"><body>pressureOk</body></specification>
          </guard>
          <fragment xmi:type="uml:MessageOccurrenceSpecification" xmi:id="mos3" name="ackOut" covered="ll2"/>
          <fragment xmi:type="uml:MessageOccurrenceSpecification" xmi:id="mos4" name="ackIn" covered="ll1"/>
        </operand>
      </fragment>
      <message xmi:type="uml:Message" xmi:id="msg1" name="requestBrake" messageSort="synchCall" sendEvent="mos1" receiveEvent="mos2" signal="s_req"/>
      <message xmi:type="uml:Message" xmi:id="msg2" name="ackBrake" messageSort="reply" sendEvent="mos3" receiveEvent="mos4"/>
    </packagedElement>
    <packagedElement xmi:type="uml:Actor" xmi:id="act_user" name="Driver"/>
    <packagedElement xmi:type="uml:UseCase" xmi:id="uc_auth" name="AuthenticateDriver"/>
    <packagedElement xmi:type="uml:UseCase" xmi:id="uc_drive" name="DriveVehicle">
      <include xmi:type="uml:Include" xmi:id="inc1" addition="uc_auth"/>
    </packagedElement>
    <packagedElement xmi:type="uml:UseCase" xmi:id="uc_assist" name="LaneAssist">
      <extend xmi:type="uml:Extend" xmi:id="ext1" extendedCase="uc_drive"/>
    </packagedElement>
    <packagedElement xmi:type="uml:Association" xmi:id="a_uc">
      <ownedEnd xmi:type="uml:Property" xmi:id="ae1" type="act_user"/>
      <ownedEnd xmi:type="uml:Property" xmi:id="ae2" type="uc_drive"/>
    </packagedElement>
  </uml:Model>
  <sysml:Block xmi:id="sb1" base_Class="c_driver"/>
  <sysml:Block xmi:id="sb2" base_Class="c_ctrl"/>
</xmi:XMI>"#;

    let res = migrate_xml("seq.xmi", xml, &MigrateOptions::default()).expect("migrate Interaction");
    let src = res.files.values().next().expect("sysml output");
    assert_eq!(
        res.report.summary.validation_errors, 0,
        "errors in:\n{src}\ndiags={:?}",
        res.validation_diagnostics
    );
    assert_eq!(
        res.report.summary.unmapped, 0,
        "expected 0 unmapped elements"
    );
    assert!(src.contains("occurrence def BrakeHandshake"), "got:\n{src}");
    assert!(
        src.contains("CombinedFragment (alt): [pressureOk]"),
        "got:\n{src}"
    );
    assert!(
        src.contains(
            "message requestBrake of SeqModel::BrakeReq from driver.reqOut to controller.reqIn;"
        ),
        "got:\n{src}"
    );
    assert!(
        src.contains("message ackBrake from controller.ackOut to driver.ackIn;"),
        "got:\n{src}"
    );
    assert!(src.contains("use case def DriveVehicle"), "got:\n{src}");
    assert!(src.contains("actor driver;"), "actor missing:\n{src}");
    assert!(
        src.contains("include use case AuthenticateDriver : SeqModel::AuthenticateDriver;"),
        "include missing:\n{src}"
    );
    assert!(
        src.contains("extends use case SeqModel::DriveVehicle"),
        "extend missing:\n{src}"
    );

    let parsed = syssur_lang::SysmlEngine::parse_workspace(&res.files).graph;
    let seq = parsed
        .sequences
        .get(&syssur_model::ElementId::new("SeqModel::BrakeHandshake"))
        .expect("BrakeHandshake must be recognized by SequenceView parser");
    assert_eq!(seq.lifelines.len(), 2);
    assert_eq!(seq.messages.len(), 2);
}

#[test]
fn cameo_papyrus_and_ea_diagrams_emit_views_sysml_with_v2_layout_and_toggles() {
    // 1. Cameo .mdzip with BDD diagram
    let cameo_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
         xmlns:uml="http://www.omg.org/spec/UML/20131001"
         xmlns:SysML="http://www.omg.org/spec/SysML/20181001/SysML">
  <uml:Model xmi:id="cm_root" name="CameoSys">
    <packagedElement xmi:type="uml:Class" xmi:id="cm_a" name="Battery"/>
    <packagedElement xmi:type="uml:Class" xmi:id="cm_b" name="Inverter"/>
    <xmi:Extension extender="MagicDraw UML 2022x">
      <modelExtension>
        <ownedDiagram xmi:id="diag_bdd" name="PowerArchitecture" type="SysML Block Definition Diagram" ownerOfDiagram="cm_root">
          <mdOwnedViews>
            <mdElement elementClass="ClassView" xmi:id="v_a" geometry="100, 150, 220, 90">
              <elementID xmi:idref="cm_a"/>
            </mdElement>
            <mdElement elementClass="ClassView" xmi:id="v_b" geometry="420, 210, 200, 80">
              <elementID xmi:idref="cm_b"/>
            </mdElement>
          </mdOwnedViews>
        </ownedDiagram>
        <ownedDiagram xmi:id="diag_empty" name="EmptyDiagram" type="SysML Block Definition Diagram" ownerOfDiagram="cm_root">
          <mdOwnedViews/>
        </ownedDiagram>
      </modelExtension>
    </xmi:Extension>
  </uml:Model>
  <SysML:Block xmi:id="sb_a" base_Class="cm_a"/>
  <SysML:Block xmi:id="sb_b" base_Class="cm_b"/>
</xmi:XMI>"#;

    let mdzip = syssur_lang::interchange::write_zip(&[(
        "com.nomagic.magicdraw.uml_model.model",
        cameo_xml.as_bytes(),
    )])
    .expect("build mdzip");
    let res_cameo =
        migrate_bytes("power.mdzip", &mdzip, &MigrateOptions::default()).expect("migrate mdzip");
    assert_eq!(
        res_cameo.report.summary.validation_errors, 0,
        "{:?}",
        res_cameo.validation_diagnostics
    );
    let views = res_cameo
        .files
        .get("views.sysml")
        .expect("views.sysml generated");
    assert!(
        views.contains("view PowerArchitecture : GeneralView"),
        "got:\n{views}"
    );
    assert!(
        views.contains("@DiagramLayout { data = \"v2;"),
        "expected v2 layout:\n{views}"
    );
    // Verify parsed @DiagramLayout v2 has normalized origin (0,0) for Battery and (320,60) for Inverter
    let parsed_cameo = syssur_lang::SysmlEngine::parse_workspace(&res_cameo.files).graph;
    let dsl = parsed_cameo.views[&syssur_model::ElementId::new("CameoSysViews::PowerArchitecture")]
        .layout_data
        .as_deref()
        .expect("layout_data extracted");
    let ov = syssur_layout::LayoutOverrides::parse_dsl(dsl).expect("valid v2 DSL");
    assert_eq!(
        ov.node_positions["CameoSys::Battery"],
        syssur_layout::Point2 { x: 0.0, y: 0.0 }
    );
    assert_eq!(
        ov.node_positions["CameoSys::Inverter"],
        syssur_layout::Point2 { x: 320.0, y: 60.0 }
    );
    assert_eq!(ov.node_sizes["CameoSys::Battery"], (220.0, 90.0));
    let empty_layout = res_cameo
        .report
        .entries
        .iter()
        .find(|entry| entry.xmi_id == "diag_empty")
        .expect("empty diagram report entry");
    assert_eq!(empty_layout.verdict, MigrationVerdict::Approximated);
    assert!(empty_layout
        .note
        .contains("without absolute layout metadata"));

    // Toggle tests: include_layouts=false keeps views.sysml without @DiagramLayout; include_diagrams=false omits views.sysml
    let no_layouts = migrate_bytes(
        "power.mdzip",
        &mdzip,
        &MigrateOptions {
            include_layouts: false,
            ..Default::default()
        },
    )
    .expect("no_layouts");
    assert!(no_layouts.files.contains_key("views.sysml"));
    assert!(!no_layouts.files["views.sysml"].contains("@DiagramLayout"));
    assert!(
        no_layouts
            .report
            .entries
            .iter()
            .any(|entry| entry.xmi_id == "diag_bdd"
                && entry.verdict == MigrationVerdict::Approximated)
    );

    let no_diagrams = migrate_bytes(
        "power.mdzip",
        &mdzip,
        &MigrateOptions {
            include_diagrams: false,
            ..Default::default()
        },
    )
    .expect("no_diagrams");
    assert!(!no_diagrams.files.contains_key("views.sysml"));
    assert_eq!(
        no_diagrams
            .report
            .entries
            .iter()
            .filter(|entry| entry.xmi_id == "diag_bdd")
            .map(|entry| entry.verdict)
            .collect::<Vec<_>>(),
        vec![MigrationVerdict::Skipped]
    );
    assert_eq!(
        no_diagrams.report.summary.total_source_elements,
        no_diagrams.report.summary.mapped
            + no_diagrams.report.summary.approximated
            + no_diagrams.report.summary.unmapped
            + no_diagrams.report.summary.skipped
    );

    // 2. Papyrus .zip bundle (.uml + .notation)
    let papyrus_uml = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
         xmlns:uml="http://www.eclipse.org/uml2/5.0.0/UML"
         xmlns:Blocks="http://www.eclipse.org/papyrus/sysml/1.6/SysML/Blocks">
  <uml:Model xmi:id="_pm" name="PapyrusModel">
    <packagedElement xmi:type="uml:Class" xmi:id="_p1" name="Sensor"/>
    <packagedElement xmi:type="uml:Class" xmi:id="_p2" name="Actuator"/>
  </uml:Model>
  <Blocks:Block xmi:id="_b1" base_Class="_p1"/>
  <Blocks:Block xmi:id="_b2" base_Class="_p2"/>
</xmi:XMI>"#;
    let papyrus_notation = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/XMI" xmlns:notation="http://www.eclipse.org/gmf/runtime/1.0.3/notation">
  <notation:Diagram xmi:id="_d1" type="BlockDefinition" name="SystemBDD">
    <element href="model.uml#_pm"/>
    <children xmi:id="_c1" type="Class_Shape">
      <element href="model.uml#_p1"/>
      <layoutConstraint x="50" y="80" width="180" height="75"/>
    </children>
    <children xmi:id="_c2" type="Class_Shape">
      <element href="model.uml#_p2"/>
      <layoutConstraint x="310" y="80" width="180" height="75"/>
    </children>
  </notation:Diagram>
</xmi:XMI>"#;
    let papyrus_zip = syssur_lang::interchange::write_zip(&[
        ("model.uml", papyrus_uml.as_bytes()),
        ("model.notation", papyrus_notation.as_bytes()),
    ])
    .expect("build papyrus zip");
    let res_pap = migrate_bytes(
        "papyrus_bundle.zip",
        &papyrus_zip,
        &MigrateOptions::default(),
    )
    .expect("migrate papyrus zip");
    assert_eq!(res_pap.detected_dialect, SourceDialect::Papyrus);
    assert_eq!(
        res_pap.report.summary.validation_errors, 0,
        "{:?}",
        res_pap.validation_diagnostics
    );
    let pviews = res_pap
        .files
        .get("views.sysml")
        .expect("Papyrus views.sysml");
    assert!(
        pviews.contains("view SystemBDD : GeneralView"),
        "got:\n{pviews}"
    );
    assert!(
        pviews.contains("n:PapyrusModel::Sensor@0,0[180x75]"),
        "got:\n{pviews}"
    );
    assert!(
        pviews.contains("n:PapyrusModel::Actuator@260,0[180x75]"),
        "got:\n{pviews}"
    );

    // 3. Enterprise Architect XMI with <xmi:Extension><diagrams> + single_file mode
    let ea_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://schema.omg.org/spec/XMI/2.1"
         xmlns:uml="http://schema.omg.org/spec/UML/2.1">
  <uml:Model xmi:id="EA_M" name="EaModel">
    <packagedElement xmi:type="uml:Class" xmi:id="EA_C1" name="Radar"/>
    <packagedElement xmi:type="uml:Class" xmi:id="EA_C2" name="Fusion"/>
  </uml:Model>
  <xmi:Extension extender="Enterprise Architect" extenderID="6.5">
    <elements>
      <element xmi:idref="EA_C1"><properties stereotype="block"/></element>
      <element xmi:idref="EA_C2"><properties stereotype="block"/></element>
    </elements>
    <diagrams>
      <diagram xmi:id="EA_D1">
        <model package="EA_M" owner="EA_M"/>
        <properties name="AdasOverview" type="Logical"/>
        <style2 value="MDGDgm=SysML1.4::BlockDefinition;"/>
        <elements>
          <element geometry="Left=60;Top=40;Right=220;Bottom=120;" subject="EA_C1"/>
          <element geometry="Left=300;Top=140;Right=480;Bottom=230;" subject="EA_C2"/>
        </elements>
      </diagram>
    </diagrams>
  </xmi:Extension>
</xmi:XMI>"#;
    let res_ea = migrate_xml(
        "ea.xmi",
        ea_xml,
        &MigrateOptions {
            single_file: true,
            ..Default::default()
        },
    )
    .expect("migrate EA single_file");
    assert_eq!(res_ea.detected_dialect, SourceDialect::EnterpriseArchitect);
    assert_eq!(res_ea.files.len(), 1);
    assert_eq!(
        res_ea.report.summary.validation_errors, 0,
        "{:?}",
        res_ea.validation_diagnostics
    );
    let ea_src = res_ea.files.values().next().unwrap();
    assert!(ea_src.contains("package EaModelViews"), "got:\n{ea_src}");
    assert!(
        ea_src.contains("view AdasOverview : GeneralView"),
        "got:\n{ea_src}"
    );
    assert!(
        ea_src.contains("n:EaModel::Radar@0,0[160x80]"),
        "got:\n{ea_src}"
    );
    assert!(
        ea_src.contains("n:EaModel::Fusion@240,100[180x90]"),
        "got:\n{ea_src}"
    );
}

#[test]
fn part_2b_subset_preserves_constraints_associations_items_and_relationship_semantics() {
    use sysmlv2_syntax::ast::{DefKind, Member, MemberKind, UsageKind};
    use syssur_model::RelationshipKind;

    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
         xmlns:uml="http://www.omg.org/spec/UML/20131001"
         xmlns:sysml="http://www.omg.org/spec/SysML/20181001/SysML">
  <uml:Model xmi:id="model" name="SubsetModel">
    <packagedElement xmi:type="uml:Class" xmi:id="a" name="Logical">
      <ownedAttribute xmi:type="uml:Property" xmi:id="logical_item" name="logicalItem"/>
    </packagedElement>
    <packagedElement xmi:type="uml:Class" xmi:id="b" name="Physical">
      <ownedAttribute xmi:type="uml:Property" xmi:id="physical_item" name="physicalItem"/>
    </packagedElement>
    <ownedAttribute xmi:type="uml:Property" xmi:id="mass" name="mass">
      <type href="http://www.omg.org/spec/UML/20161101/PrimitiveTypes.xmi#Real"/>
    </ownedAttribute>
    <packagedElement xmi:type="uml:Class" xmi:id="original" name="OriginalRequirement"/>
    <packagedElement xmi:type="uml:Class" xmi:id="derived" name="DerivedRequirement"/>
    <packagedElement xmi:type="uml:Association" xmi:id="assoc" name="LogicalPhysicalLink">
      <ownedEnd xmi:type="uml:Property" xmi:id="assoc_a" name="logical" type="a">
        <lowerValue xmi:type="uml:LiteralInteger" value="1"/>
        <upperValue xmi:type="uml:LiteralUnlimitedNatural" value="1"/>
      </ownedEnd>
      <ownedEnd xmi:type="uml:Property" xmi:id="assoc_b" name="physical" type="b">
        <lowerValue xmi:type="uml:LiteralInteger" value="0"/>
        <upperValue xmi:type="uml:LiteralUnlimitedNatural" value="-1"/>
      </ownedEnd>
    </packagedElement>
    <packagedElement xmi:type="uml:AssociationClass" xmi:id="assoc_class" name="TrackedLink">
      <ownedEnd xmi:type="uml:Property" xmi:id="tracked_a" name="source" type="a"/>
      <ownedEnd xmi:type="uml:Property" xmi:id="tracked_b" name="target" type="b"/>
      <ownedAttribute xmi:type="uml:Property" xmi:id="tracking_label" name="trackingLabel">
        <type href="http://www.omg.org/spec/UML/20161101/PrimitiveTypes.xmi#String"/>
      </ownedAttribute>
    </packagedElement>
    <packagedElement xmi:type="uml:InformationItem" xmi:id="packet" name="TelemetryPacket" represented="a"/>
    <ownedRule xmi:type="uml:Constraint" xmi:id="valid_constraint" name="PositiveMass">
      <specification xmi:type="uml:OpaqueExpression" xmi:id="valid_expr">
        <body>mass &gt; 0</body>
      </specification>
    </ownedRule>
    <ownedRule xmi:type="uml:Constraint" xmi:id="text_constraint" name="LegacyExpression">
      <specification xmi:type="uml:OpaqueExpression" xmi:id="text_expr">
        <body>items-&gt;forAll(x | x.ready)</body>
      </specification>
    </ownedRule>
    <packagedElement xmi:type="uml:Abstraction" xmi:id="derive" name="DerivePayload" client="derived" supplier="original"/>
    <packagedElement xmi:type="uml:Abstraction" xmi:id="trace" name="TracePayload" client="a" supplier="original"/>
    <packagedElement xmi:type="uml:Abstraction" xmi:id="verify" name="VerifyPayload" client="a" supplier="original"/>
    <packagedElement xmi:type="uml:Abstraction" xmi:id="allocate" name="AllocateLogical" client="logical_item" supplier="physical_item"/>
  </uml:Model>
  <sysml:Block xmi:id="st_a" base_Class="a"/>
  <sysml:Block xmi:id="st_b" base_Class="b"/>
  <sysml:Requirement xmi:id="st_original" base_Class="original" text="Original"/>
  <sysml:Requirement xmi:id="st_derived" base_Class="derived" text="Derived"/>
  <sysml:DeriveReqt xmi:id="st_derive" base_Abstraction="derive"/>
  <sysml:Trace xmi:id="st_trace" base_Abstraction="trace"/>
  <sysml:Verify xmi:id="st_verify" base_Abstraction="verify"/>
  <sysml:Allocate xmi:id="st_allocate" base_Abstraction="allocate"/>
</xmi:XMI>"#;

    let result = migrate_xml("subset.xmi", xml, &MigrateOptions::default())
        .expect("Part 2b subset should migrate");
    assert_eq!(
        result.report.summary.validation_errors, 0,
        "{:?}",
        result.report.diagnostics
    );

    for (xmi_id, rule) in [
        ("assoc", "uml:Association"),
        ("assoc_class", "uml:AssociationClass"),
        ("packet", "uml:InformationItem"),
        ("valid_constraint", "uml:Constraint.expression"),
        ("text_constraint", "uml:Constraint.textual"),
        ("derive", "sysml:DeriveReqt"),
        ("trace", "sysml:Trace"),
        ("verify", "sysml:Verify.dependency"),
        ("allocate", "sysml:Allocate"),
    ] {
        let entry = result
            .report
            .entries
            .iter()
            .find(|entry| entry.xmi_id == xmi_id)
            .unwrap_or_else(|| panic!("missing report entry for {xmi_id}"));
        assert_eq!(entry.mapping_rule, rule);
    }

    let strict = migrate_xml(
        "subset.xmi",
        xml,
        &MigrateOptions {
            strict: true,
            ..Default::default()
        },
    );
    assert!(
        matches!(
            strict,
            Err(MigrateError::StrictFailure {
                unmapped: 0,
                errors: 0
            })
        ),
        "strict mode must reject explicitly nonnormative entries"
    );
    assert!(
        result.report.is_apply_acceptable(),
        "validated non-strict migration should remain applyable with explicit limitations"
    );

    let parsed = syssur_lang::SysmlEngine::parse_workspace(&result.files);
    assert!(parsed.graph.connections.iter().any(|edge| {
        edge.is_definition
            && edge.name.as_deref() == Some("LogicalPhysicalLink")
            && edge.source_path == "Logical"
            && edge.target_path == "Physical"
            && edge.end_labels.as_ref().is_some_and(|labels| {
                labels.source_role.as_deref() == Some("logical")
                    && labels.source_multiplicity.as_deref() == Some("1")
                    && labels.target_role.as_deref() == Some("physical")
                    && labels.target_multiplicity.as_deref() == Some("0..*")
            })
    }));
    assert!(parsed.graph.connections.iter().any(|edge| {
        edge.kind == RelationshipKind::Derivation
            && edge.source_path.ends_with("OriginalRequirement")
            && edge.target_path.ends_with("DerivedRequirement")
    }));
    assert!(parsed
        .graph
        .connections
        .iter()
        .any(|edge| edge.kind == RelationshipKind::Allocate));
    assert!(parsed.graph.connections.iter().any(|edge| {
        edge.kind == RelationshipKind::Dependency
            && edge
                .name
                .as_deref()
                .is_some_and(|name| name == "TracePayload")
    }));
    assert!(parsed
        .graph
        .generic_elements
        .values()
        .any(|element| element.name == "TelemetryPacket"
            && element.kind == syssur_model::SysmlElementKind::Item));
    assert!(parsed.graph.generic_elements.values().any(|element| {
        element.name == "PositiveMass"
            && element
                .result_expr
                .as_deref()
                .is_some_and(|expr| expr == "mass > 0")
    }));

    fn package_members<'a>(members: &'a [Member]) -> Option<&'a [Member]> {
        members.iter().find_map(|member| match &member.kind {
            MemberKind::Package(package) => package.body.as_deref(),
            _ => None,
        })
    }

    let ast = parsed
        .parsed_units
        .values()
        .find(|unit| {
            package_members(&unit.members).is_some_and(|members| {
                members.iter().any(|member| {
                    matches!(&member.kind, MemberKind::Definition(def)
                        if def.kind == DefKind::Connection
                            && def.id.name.as_ref().is_some_and(|name| name.value == "LogicalPhysicalLink"))
                })
            })
        })
        .expect("generated AST with association definition");
    let members = package_members(&ast.members).expect("package body");
    let association = members
        .iter()
        .find_map(|member| match &member.kind {
            MemberKind::Definition(def)
                if def
                    .id
                    .name
                    .as_ref()
                    .is_some_and(|name| name.value == "LogicalPhysicalLink") =>
            {
                Some(def)
            }
            _ => None,
        })
        .expect("association AST");
    let end_count = association
        .body
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter(|member| matches!(&member.kind, MemberKind::Usage(usage) if usage.prefix.is_end))
        .count();
    assert_eq!(end_count, 2, "association must retain both typed ends");
    let association_class = members
        .iter()
        .find_map(|member| match &member.kind {
            MemberKind::Definition(def)
                if def
                    .id
                    .name
                    .as_ref()
                    .is_some_and(|name| name.value == "TrackedLink") =>
            {
                Some(def)
            }
            _ => None,
        })
        .expect("association-class AST");
    let association_class_body = association_class.body.as_deref().unwrap_or_default();
    assert_eq!(
        association_class_body
            .iter()
            .filter(|member| {
                matches!(&member.kind, MemberKind::Usage(usage) if usage.prefix.is_end)
            })
            .count(),
        2,
        "AssociationClass owned attributes must not be promoted to association ends"
    );
    assert!(association_class_body.iter().any(|member| {
        matches!(&member.kind, MemberKind::Usage(usage)
            if usage.kind == UsageKind::Attribute
                && usage.declaration.id.name.as_ref().is_some_and(|name| name.value == "trackingLabel"))
    }));
    assert!(members.iter().any(|member| {
        matches!(&member.kind, MemberKind::Usage(usage)
            if usage.kind == UsageKind::Connection
                && usage.prefix.metadata.iter().any(|meta| meta.to_display_string().ends_with("derivation")))
    }));
    let textual_constraint = members
        .iter()
        .find_map(|member| match &member.kind {
            MemberKind::Usage(usage)
                if usage.kind == UsageKind::AssertConstraint
                    && usage
                        .declaration
                        .id
                        .name
                        .as_ref()
                        .is_some_and(|name| name.value == "LegacyExpression") =>
            {
                usage.body.as_deref()
            }
            _ => None,
        })
        .expect("textual constraint AST");
    assert!(
        textual_constraint
            .iter()
            .any(|member| matches!(member.kind, MemberKind::TextualRep(_))),
        "unsupported OCL-like expression must be preserved as a textual AST member"
    );
    assert!(!result.files.values().any(|source| {
        source.contains("assert constraint LegacyExpression { doc /* items->forAll")
            && source.contains("true")
    }));
}
