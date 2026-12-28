use crate::scanner::{find_body_span, find_header_index, BodySpan};
use crate::transforms::{change_element_kind_edit, toggle_def_usage_edit};
use crate::*;

#[test]
fn command_inserts_part_usage_and_undo_restores_exact_source() {
    let initial = "package P {\n    part def Rover {\n    }\n}\n";
    let cmd = SyssurCommand::CreatePartUsage {
        file: "rover.sysml".into(),
        owner_def: "Rover".into(),
        name: "sensor".into(),
        type_def: "Lidar".into(),
    };
    let edit = plan_text_edit(&cmd, initial).unwrap();
    let updated = apply_text_edit(initial, &edit);
    assert!(updated.contains("part sensor : Lidar;"));

    let mut history = CommandHistory::default();
    history.record(HistoryEntry::single(
        cmd.summary(),
        "rover.sysml",
        initial.into(),
        updated.clone(),
    ));
    assert_eq!(history.undo().unwrap().before, initial);
    assert_eq!(history.redo().unwrap().after, updated);
}

#[test]
fn supports_action_flow_views_guards_and_quoted_names() {
    let initial =
        "package 'System Behavior' {\n    action 'Visitor Story' {\n        action 'Step One';\n    }\n}\n";
    let add_decide = SyssurCommand::CreateControlNode {
        file: "b.sysml".into(),
        owner_action: "Visitor Story".into(),
        kind: "decide".into(),
        name: "decide1".into(),
    };
    let s1 = apply_text_edit(initial, &plan_text_edit(&add_decide, initial).unwrap());
    assert!(s1.contains("decide decide1;"));

    let add_succ = SyssurCommand::CreateSuccession {
        file: "b.sysml".into(),
        owner_action: "Visitor Story".into(),
        source: "decide1".into(),
        target: "Step One".into(),
        guard: Some("timeElapsed == false".into()),
    };
    let s2 = apply_text_edit(&s1, &plan_text_edit(&add_succ, &s1).unwrap());
    assert!(s2.contains("first decide1 if timeElapsed == false then 'Step One';"));

    let upd_guard = SyssurCommand::UpdateSuccessionGuard {
        file: "b.sysml".into(),
        source: "decide1".into(),
        target: "Step One".into(),
        new_guard: "time <= 5".into(),
    };
    let s3 = apply_text_edit(&s2, &plan_text_edit(&upd_guard, &s2).unwrap());
    assert!(s3.contains("first decide1 if time <= 5 then 'Step One';"));

    let add_view = SyssurCommand::CreateView {
        file: "b.sysml".into(),
        package: "System Behavior".into(),
        name: "Visitor Arrival".into(),
        view_kind: "ActionFlowView".into(),
        expose: vec!["'System Behavior'::**".into()],
    };
    let s4 = apply_text_edit(&s3, &plan_text_edit(&add_view, &s3).unwrap());
    assert!(s4.contains("view 'Visitor Arrival' : ActionFlowView"));

    let rename = SyssurCommand::RenameElement {
        file: "b.sysml".into(),
        old_name: "Step One".into(),
        new_name: "Walk up to door".into(),
    };
    let s5 = apply_text_edit(&s4, &plan_text_edit(&rename, &s4).unwrap());
    assert!(s5.contains("'Walk up to door'"));
    assert!(!s5.contains("'Step One'"));
}

#[test]
fn expands_semicolon_part_when_updating_doc_or_inserting_child() {
    let initial =
        "package 'System Structure' {\n    part 'Doorbell System' {\n        part Chime;\n    }\n}\n";
    let doc_cmd = SyssurCommand::UpdateElementDoc {
        file: "s.sysml".into(),
        element_name: "Chime".into(),
        new_doc: "Produces chime tones".into(),
    };
    let s1 = apply_text_edit(initial, &plan_text_edit(&doc_cmd, initial).unwrap());
    assert!(s1.contains("part Chime {\n"));
    assert!(s1.contains("doc /* Produces chime tones */"));
}

#[test]
fn deletes_nested_package_and_elements_and_transforms_clause7_constructs() {
    let initial = r#"package PkgA {
    part def Rover {
        port pwr : PowerPort;
    }
    part rover1 : Rover;
}

package PkgB {
    state def Modes {
        state Off;
        state On;
    }
}
"#;
    // 1. Delete whole PkgA cleanly
    let del_pkg = SyssurCommand::DeleteElement {
        file: "m.sysml".into(),
        kind_hint: Some("package".into()),
        name: "PkgA".into(),
    };
    let after_del = apply_text_edit(initial, &plan_text_edit(&del_pkg, initial).unwrap());
    assert!(!after_del.contains("PkgA"));
    assert!(after_del.contains("package PkgB"));

    // 2. Toggle modifier `abstract` and Def<->Usage on `Rover`
    let mod_cmd = SyssurCommand::ToggleModifier {
        file: "m.sysml".into(),
        element_name: "Rover".into(),
        modifier: "abstract".into(),
    };
    let s1 = apply_text_edit(initial, &plan_text_edit(&mod_cmd, initial).unwrap());
    assert!(s1.contains("abstract part def Rover"));

    let conj_cmd = SyssurCommand::TogglePortConjugation {
        file: "m.sysml".into(),
        owner_name: None,
        port_name: "pwr".into(),
    };
    let s2 = apply_text_edit(&s1, &plan_text_edit(&conj_cmd, &s1).unwrap());
    assert!(s2.contains("port pwr : ~PowerPort;"));

    let def_use = SyssurCommand::ToggleDefUsage {
        file: "m.sysml".into(),
        element_name: "Modes".into(),
    };
    let s3 = apply_text_edit(&s2, &plan_text_edit(&def_use, &s2).unwrap());
    assert!(s3.contains("state Modes {"));

    let kind_cmd = SyssurCommand::ChangeElementKind {
        file: "m.sysml".into(),
        element_name: "rover1".into(),
        new_keyword: "item".into(),
    };
    let s4 = apply_text_edit(&s3, &plan_text_edit(&kind_cmd, &s3).unwrap());
    assert!(s4.contains("item rover1 : Rover;"));

    let mv_cmd = SyssurCommand::MoveElementToPackage {
        file: "m.sysml".into(),
        element_name: "rover1".into(),
        target_package: "PkgB".into(),
    };
    let s5 = apply_text_edit(&s4, &plan_text_edit(&mv_cmd, &s4).unwrap());
    let b_idx = s5.find("package PkgB").unwrap();
    assert!(s5[b_idx..].contains("item rover1 : Rover;"));
}

#[test]
fn creates_updates_and_deletes_block_attributes_and_specializes() {
    let initial = r#"package P {
    part def BaseVehicle {
        attribute weight : Real = 100.0;
    }
    part def Rover {
        attribute mass : Real = 25.0;
    }
    part unitA : Rover;
}
"#;
    // 1. Add attribute to Rover
    let add_cmd = SyssurCommand::CreateAttribute {
        file: "p.sysml".into(),
        owner_name: "Rover".into(),
        name: "maxSpeed".into(),
        type_name: Some("Real".into()),
        value_expr: Some("5.5".into()),
    };
    let s1 = apply_text_edit(initial, &plan_text_edit(&add_cmd, initial).unwrap());
    assert!(s1.contains("attribute maxSpeed : Real = 5.5;"));

    // 2. Update owned attribute on Rover
    let upd_cmd = SyssurCommand::UpdateAttribute {
        file: "p.sysml".into(),
        owner_name: "Rover".into(),
        old_name: "mass".into(),
        new_name: "dryMass".into(),
        type_name: Some("Real".into()),
        value_expr: Some("30.0".into()),
    };
    let s2 = apply_text_edit(&s1, &plan_text_edit(&upd_cmd, &s1).unwrap());
    assert!(s2.contains("attribute dryMass : Real = 30.0;"));
    assert!(!s2.contains("attribute mass"));

    // 3. Override inherited attribute locally on semicolon part usage `unitA`
    let redef_cmd = SyssurCommand::UpdateAttribute {
        file: "p.sysml".into(),
        owner_name: "unitA".into(),
        old_name: "maxSpeed".into(),
        new_name: "maxSpeed".into(),
        type_name: Some("Real".into()),
        value_expr: Some("8.0".into()),
    };
    let s3 = apply_text_edit(&s2, &plan_text_edit(&redef_cmd, &s2).unwrap());
    assert!(s3.contains("part unitA : Rover {"));
    assert!(s3.contains("attribute redefines maxSpeed : Real = 8.0;"));

    // 4. Specialize BaseVehicle from Rover
    let spec_cmd = SyssurCommand::UpdatePartDefSpecializes {
        file: "p.sysml".into(),
        def_name: "Rover".into(),
        specializes: "BaseVehicle".into(),
    };
    let s4 = apply_text_edit(&s3, &plan_text_edit(&spec_cmd, &s3).unwrap());
    assert!(s4.contains("part def Rover :> BaseVehicle {"));

    // 5. Delete attribute from Rover
    let del_cmd = SyssurCommand::DeleteAttribute {
        file: "p.sysml".into(),
        owner_name: "Rover".into(),
        attr_name: "dryMass".into(),
    };
    let s5 = apply_text_edit(&s4, &plan_text_edit(&del_cmd, &s4).unwrap());
    assert!(!s5.contains("dryMass"));
    assert!(s5.contains("attribute maxSpeed : Real = 5.5;"));
}

#[test]
fn delete_span_removes_connection_line_cleanly() {
    let initial = "package P {\n    part def Sys {\n        part a;\n        part b;\n        connect a.p to b.q;\n    }\n}\n";
    let stmt = "connect a.p to b.q;";
    let start = initial.find(stmt).unwrap();
    let end = start + stmt.len();
    let cmd = SyssurCommand::DeleteSpan {
        file: "p.sysml".into(),
        start,
        end,
        label: "Connection".into(),
    };
    let edited = apply_text_edit(initial, &plan_text_edit(&cmd, initial).unwrap());
    assert_eq!(
        edited,
        "package P {\n    part def Sys {\n        part a;\n        part b;\n    }\n}\n"
    );
}

#[test]
fn create_relationship_preserves_dotted_port_paths() {
    let initial =
        "package P {\n    part def Sys {\n        part battery;\n        part motor;\n    }\n}\n";
    let cmd = SyssurCommand::CreateRelationship {
        file: "p.sysml".into(),
        owner_scope: "Sys".into(),
        kind: "flow".into(),
        source: "battery.powerOut".into(),
        target: "motor.powerIn".into(),
        label: None,
        guard: None,
    };
    let edited = apply_text_edit(initial, &plan_text_edit(&cmd, initial).unwrap());
    assert!(
        edited.contains("flow from battery.powerOut to motor.powerIn;"),
        "expected unquoted dotted path, got:\n{edited}"
    );
}

#[test]
fn set_direction_cycles_in_out_inout_none_scoped_to_owner() {
    let initial = r#"package P {
    port def PowerPort;
    part def Source {
        port pwr : PowerPort;
    }
    part def Sink {
        port pwr : PowerPort;
    }
}
"#;
    let to_in = SyssurCommand::SetDirection {
        file: "p.sysml".into(),
        owner_name: Some("Sink".into()),
        element_name: "pwr".into(),
        direction: Some("in".into()),
    };
    let s1 = apply_text_edit(initial, &plan_text_edit(&to_in, initial).unwrap());
    let src_start = s1.find("part def Source").unwrap();
    let sink_start = s1.find("part def Sink").unwrap();
    assert!(s1[src_start..sink_start].contains("        port pwr : PowerPort;"));
    assert!(s1[sink_start..].contains("in port pwr : PowerPort;"));

    let to_out = SyssurCommand::SetDirection {
        file: "p.sysml".into(),
        owner_name: Some("Sink".into()),
        element_name: "pwr".into(),
        direction: Some("out".into()),
    };
    let s2 = apply_text_edit(&s1, &plan_text_edit(&to_out, &s1).unwrap());
    assert!(s2[sink_start..].contains("out port pwr : PowerPort;"));

    let to_inout = SyssurCommand::SetDirection {
        file: "p.sysml".into(),
        owner_name: Some("Sink".into()),
        element_name: "pwr".into(),
        direction: Some("inout".into()),
    };
    let s3 = apply_text_edit(&s2, &plan_text_edit(&to_inout, &s2).unwrap());
    assert!(s3[sink_start..].contains("inout port pwr : PowerPort;"));

    let to_none = SyssurCommand::SetDirection {
        file: "p.sysml".into(),
        owner_name: Some("Sink".into()),
        element_name: "pwr".into(),
        direction: None,
    };
    let s4 = apply_text_edit(&s3, &plan_text_edit(&to_none, &s3).unwrap());
    assert!(s4[sink_start..].contains("        port pwr : PowerPort;"));
}

#[test]
fn edits_view_type_expose_filter_rendering_and_viewpoints() {
    let initial = r#"package V {
    viewpoint vpSec;
    view def BaseV;
    view myView;
}
"#;
    let set_type = SyssurCommand::SetViewType {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        is_def: false,
        base_view: Some("BaseV".into()),
    };
    let s1 = apply_text_edit(initial, &plan_text_edit(&set_type, initial).unwrap());
    assert!(s1.contains("view myView : BaseV;"), "got:\n{s1}");

    let expose = SyssurCommand::ExposeInView {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        target_pattern: "V::*".into(),
    };
    let s2 = apply_text_edit(&s1, &plan_text_edit(&expose, &s1).unwrap());
    assert!(s2.contains("expose V::*;"), "got:\n{s2}");

    let add_filter = SyssurCommand::AddViewFilter {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        filter_expr: "@SysML::PartUsage".into(),
    };
    let s3 = apply_text_edit(&s2, &plan_text_edit(&add_filter, &s2).unwrap());
    assert!(s3.contains("filter @SysML::PartUsage;"), "got:\n{s3}");

    let set_render = SyssurCommand::SetViewRendering {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        rendering: Some("asElementDiagram".into()),
    };
    let s4 = apply_text_edit(&s3, &plan_text_edit(&set_render, &s3).unwrap());
    assert!(s4.contains("render asElementDiagram;"), "got:\n{s4}");

    let replace_render = SyssurCommand::SetViewRendering {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        rendering: Some("asTreeDiagram".into()),
    };
    let s5 = apply_text_edit(&s4, &plan_text_edit(&replace_render, &s4).unwrap());
    assert!(!s5.contains("asElementDiagram"), "got:\n{s5}");
    assert!(s5.contains("render asTreeDiagram;"), "got:\n{s5}");

    let add_vp = SyssurCommand::AddViewSatisfyViewpoint {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        viewpoint: "vpSec".into(),
    };
    let s6 = apply_text_edit(&s5, &plan_text_edit(&add_vp, &s5).unwrap());
    assert!(s6.contains("satisfy vpSec;"), "got:\n{s6}");

    let rm_expose = SyssurCommand::RemoveExposeInView {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        target_pattern: "V::*".into(),
    };
    let s7 = apply_text_edit(&s6, &plan_text_edit(&rm_expose, &s6).unwrap());
    assert!(!s7.contains("expose V::*;"), "got:\n{s7}");

    let rm_filter = SyssurCommand::RemoveViewFilter {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        filter_expr: "@SysML::PartUsage".into(),
    };
    let s8 = apply_text_edit(&s7, &plan_text_edit(&rm_filter, &s7).unwrap());
    assert!(!s8.contains("filter @SysML::PartUsage;"), "got:\n{s8}");

    let clear_render = SyssurCommand::SetViewRendering {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        rendering: None,
    };
    let s9 = apply_text_edit(&s8, &plan_text_edit(&clear_render, &s8).unwrap());
    assert!(!s9.contains("render asTreeDiagram;"), "got:\n{s9}");

    let rm_vp = SyssurCommand::RemoveViewSatisfyViewpoint {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        viewpoint: "vpSec".into(),
    };
    let s10 = apply_text_edit(&s9, &plan_text_edit(&rm_vp, &s9).unwrap());
    assert!(!s10.contains("satisfy vpSec;"), "got:\n{s10}");

    let clear_type = SyssurCommand::SetViewType {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        is_def: false,
        base_view: None,
    };
    let s11 = apply_text_edit(&s10, &plan_text_edit(&clear_type, &s10).unwrap());
    assert!(!s11.contains(": BaseV"), "got:\n{s11}");

    // SetViewLayout: insert into bodyless view, replace in-place, and clear
    let bodyless = "package V {\n    view myView : GeneralView;\n}\n";
    let set_lay1 = SyssurCommand::SetViewLayout {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        layout_data: Some("v2;dir=TB;n:V::A@10,20".into()),
    };
    let l1 = apply_text_edit(bodyless, &plan_text_edit(&set_lay1, bodyless).unwrap());
    assert!(
        l1.contains(r#"@DiagramLayout { data = "v2;dir=TB;n:V::A@10,20"; }"#),
        "got:\n{l1}"
    );

    let set_lay2 = SyssurCommand::SetViewLayout {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        layout_data: Some("v2;dir=LR;n:V::B@-5,12[180x80]".into()),
    };
    let l2 = apply_text_edit(&l1, &plan_text_edit(&set_lay2, &l1).unwrap());
    assert!(
        !l2.contains("V::A@10,20"),
        "old layout should be replaced:\n{l2}"
    );
    assert!(
        l2.contains(r#"@DiagramLayout { data = "v2;dir=LR;n:V::B@-5,12[180x80]"; }"#),
        "got:\n{l2}"
    );

    let clear_lay = SyssurCommand::SetViewLayout {
        file: "v.sysml".into(),
        view_name: "myView".into(),
        layout_data: None,
    };
    let l3 = apply_text_edit(&l2, &plan_text_edit(&clear_lay, &l2).unwrap());
    assert!(!l3.contains("@DiagramLayout"), "got:\n{l3}");
}

#[test]
fn scanner_body_span_handles_semicolon_nested_braces_and_unclosed() {
    let semi = "part Leaf;\npart After {}";
    let h_semi = find_header_index(semi, &["part"], "Leaf").unwrap();
    assert_eq!(find_body_span(semi, h_semi), BodySpan::Semicolon(9));

    let nested = "part Outer {\n    part Inner { attribute x; }\n}";
    let h_nested = find_header_index(nested, &["part"], "Outer").unwrap();
    assert_eq!(
        find_body_span(nested, h_nested),
        BodySpan::Braces {
            open: nested.find('{').unwrap(),
            close: nested.rfind('}').unwrap(),
        }
    );

    let unclosed = "part Broken {\n    part A;";
    let h_unclosed = find_header_index(unclosed, &["part"], "Broken").unwrap();
    assert_eq!(
        find_body_span(unclosed, h_unclosed),
        BodySpan::UnclosedBrace(unclosed.find('{').unwrap())
    );
}

#[test]
fn scanner_find_header_index_avoids_partial_identifier_and_handles_short_id_and_quoted() {
    let src = "package 'My Pkg' {\n    part def RoverExtended;\n    part def Rover;\n    requirement <'R1'> 'Safe Stop' {}\n}\n";
    let rover_idx = find_header_index(src, &["part def"], "Rover").unwrap();
    assert!(src[rover_idx..].starts_with("part def Rover;"));

    let req_idx = find_header_index(src, &["requirement def", "requirement"], "Safe Stop").unwrap();
    assert!(src[req_idx..].starts_with("requirement <'R1'> 'Safe Stop'"));

    let pkg_idx = find_header_index(src, &["package"], "My Pkg").unwrap();
    assert!(src[pkg_idx..].starts_with("package 'My Pkg'"));
}

#[test]
fn toggle_def_usage_and_change_element_kind_roundtrip() {
    let src = "package P {\n    part def Sensor {\n    }\n}\n";
    let to_usage = apply_text_edit(
        src,
        &toggle_def_usage_edit("p.sysml", src, "Sensor").unwrap(),
    );
    assert!(to_usage.contains("    part Sensor {\n"));

    let back_to_def = apply_text_edit(
        &to_usage,
        &toggle_def_usage_edit("p.sysml", &to_usage, "Sensor").unwrap(),
    );
    assert_eq!(back_to_def, src);

    let rekinded = apply_text_edit(
        src,
        &change_element_kind_edit("p.sysml", src, "Sensor", "item").unwrap(),
    );
    assert!(rekinded.contains("    item def Sensor {\n"));
}

fn pkg_span(text: &str, name: &str) -> (usize, usize) {
    let hdr = find_header_index(text, &["package"], name).unwrap();
    let end = match find_body_span(text, hdr) {
        BodySpan::Semicolon(s) => s + 1,
        BodySpan::Braces { close, .. } => close + 1,
        other => panic!("unexpected body span for {name}: {other:?}"),
    };
    (hdr, end)
}

#[test]
fn transfer_moves_and_copies_elements_and_subpackages_same_and_cross_file() {
    let same = "package PkgA {\n    package Sub {\n        part def Motor {\n            attribute mass : Real = 2.0;\n        }\n    }\n    part def Battery;\n}\n\npackage PkgB {\n}\n";

    // 1. Move nested element (Motor) from Sub into ancestor PkgA
    let motor_start = same.find("part def Motor").unwrap();
    let motor_end = match find_body_span(same, motor_start) {
        BodySpan::Braces { close, .. } => close + 1,
        _ => panic!(),
    };
    let deltas = plan_transfer_span_to_package(
        TransferMode::Move,
        "a.sysml",
        same,
        (motor_start, motor_end),
        "a.sysml",
        same,
        pkg_span(same, "PkgA"),
    )
    .unwrap();
    assert_eq!(deltas.len(), 1);
    let moved_up = &deltas[0].after;
    assert!(!moved_up[..moved_up.find("    part def Battery").unwrap()].contains("part def Motor"));
    assert!(moved_up
        .contains("\n    part def Motor {\n        attribute mass : Real = 2.0;\n    }\n}\n"));

    // 2. Move sub-package (Sub) from PkgA to PkgB
    let sub_span = pkg_span(same, "Sub");
    let move_sub = plan_transfer_span_to_package(
        TransferMode::Move,
        "a.sysml",
        same,
        sub_span,
        "a.sysml",
        same,
        pkg_span(same, "PkgB"),
    )
    .unwrap();
    let moved_sub_txt = &move_sub[0].after;
    let b_pos = moved_sub_txt.find("package PkgB").unwrap();
    assert!(!moved_sub_txt[..b_pos].contains("package Sub"));
    assert!(moved_sub_txt[b_pos..].contains("    package Sub {\n        part def Motor {"));

    // 3. Move PkgB -> PkgA (target BEFORE source), including single-line & semicolon packages
    let single_line = "package Src {\n    part def Radar;\n}\npackage Empty;\npackage OneLine {}\n";
    let radar_start = single_line.find("part def Radar").unwrap();
    let radar_end = radar_start + "part def Radar;".len();
    let to_semi = plan_transfer_span_to_package(
        TransferMode::Move,
        "s.sysml",
        single_line,
        (radar_start, radar_end),
        "s.sysml",
        single_line,
        pkg_span(single_line, "Empty"),
    )
    .unwrap();
    assert!(to_semi[0]
        .after
        .contains("package Empty {\n    part def Radar;\n}"));

    let copy_oneline = plan_transfer_span_to_package(
        TransferMode::Copy,
        "s.sysml",
        single_line,
        (radar_start, radar_end),
        "s.sysml",
        single_line,
        pkg_span(single_line, "OneLine"),
    )
    .unwrap();
    assert!(copy_oneline[0]
        .after
        .contains("package OneLine {\n    part def Radar;\n}"));
    // Original preserved on Copy
    assert!(
        copy_oneline[0].after[..copy_oneline[0].after.find("package Empty").unwrap()]
            .contains("part def Radar;")
    );

    // 4. Reject moving a package into itself or a descendant sub-package
    let self_err = plan_transfer_span_to_package(
        TransferMode::Move,
        "a.sysml",
        same,
        pkg_span(same, "PkgA"),
        "a.sysml",
        same,
        pkg_span(same, "Sub"),
    )
    .unwrap_err();
    assert!(matches!(self_err, CommandError::InvalidOperation(_)));

    // 5. Cross-file move & single-entry multi-file undo/redo
    let file_a =
        "package Power {\n    part def Cell {\n        attribute volts : Real = 3.7;\n    }\n}\n";
    let file_b = "package Chassis {\n}\n";
    let cell_start = file_a.find("part def Cell").unwrap();
    let cell_end = match find_body_span(file_a, cell_start) {
        BodySpan::Braces { close, .. } => close + 1,
        _ => panic!(),
    };
    let cross = plan_transfer_span_to_package(
        TransferMode::Move,
        "power.sysml",
        file_a,
        (cell_start, cell_end),
        "chassis.sysml",
        file_b,
        pkg_span(file_b, "Chassis"),
    )
    .unwrap();
    assert_eq!(cross.len(), 2);
    assert!(cross[0].file == "chassis.sysml" && cross[0].after.contains("    part def Cell {\n"));
    assert!(cross[1].file == "power.sysml" && !cross[1].after.contains("part def Cell"));

    let mut history = CommandHistory::default();
    let entry = HistoryEntry::from_deltas("move Cell -> Chassis", cross).unwrap();
    assert_eq!(entry.all_files().len(), 2);
    history.record(entry);
    let undone = history.undo().unwrap();
    assert_eq!(undone.all_files().len(), 2);
    assert!(history.redo().is_some());
}

#[test]
fn suggest_package_filename_and_extract_package_to_new_file() {
    assert_eq!(
        suggest_package_filename("PropulsionSystem", "vehicle.sysml"),
        "propulsion_system.sysml"
    );
    assert_eq!(
        suggest_package_filename("Power Train", "sub/vehicle.sysml"),
        "sub/power_train.sysml"
    );

    let src = "\
private import ScalarValues::*;

package System {
    private import SI::*;

    package Propulsion {
        part def Thruster {
            attribute thrustN : Real = 500.0;
        }
    }

    part thruster : Propulsion::Thruster;
}
";
    let sys_span = pkg_span(src, "System");
    let prop_span = pkg_span(src, "Propulsion");

    // 1. Sub-package extraction with import back-link + preserved imports
    let deltas = plan_extract_package_to_file(
        "model.sysml",
        src,
        "Propulsion",
        prop_span,
        Some(sys_span),
        "propulsion.sysml",
        SplitPackageOptions::default(),
    )
    .unwrap();
    assert_eq!(deltas.len(), 2);

    let created = &deltas[0];
    assert_eq!(created.file, "propulsion.sysml");
    assert!(!created.existed_before);
    assert!(created.exists_after);
    assert!(created.after.starts_with("package Propulsion {\n"));
    assert!(created.after.contains("private import ScalarValues::*;"));
    assert!(created.after.contains("private import SI::*;"));
    assert!(created
        .after
        .contains("    part def Thruster {\n        attribute thrustN : Real = 500.0;\n    }"));

    let updated_src = &deltas[1];
    assert_eq!(updated_src.file, "model.sysml");
    assert!(updated_src.existed_before && updated_src.exists_after);
    assert!(!updated_src.after.contains("package Propulsion"));
    assert!(updated_src
        .after
        .contains("    private import Propulsion::*;"));

    let hist = HistoryEntry::from_deltas("extract Propulsion", deltas).unwrap();
    let all_deltas = hist.all_deltas();
    assert_eq!(all_deltas.len(), 2);
    assert!(!all_deltas[0].existed_before && all_deltas[0].exists_after);
    assert!(all_deltas[1].existed_before && all_deltas[1].exists_after);

    // 2. Top-level semicolon package extraction expands braces for imports
    let top_src = "private import ScalarValues::*;\n\npackage EmptyPkg;\npackage Other {}\n";
    let top_deltas = plan_extract_package_to_file(
        "main.sysml",
        top_src,
        "EmptyPkg",
        pkg_span(top_src, "EmptyPkg"),
        None,
        "empty_pkg.sysml",
        SplitPackageOptions::default(),
    )
    .unwrap();
    assert!(top_deltas[0]
        .after
        .contains("package EmptyPkg {\n    private import ScalarValues::*;\n}"));
    assert!(!top_deltas[1].after.contains("EmptyPkg"));

    // 3. Rejects invalid filenames
    assert!(matches!(
        plan_extract_package_to_file(
            "main.sysml",
            top_src,
            "EmptyPkg",
            pkg_span(top_src, "EmptyPkg"),
            None,
            "main.sysml",
            SplitPackageOptions::default(),
        ),
        Err(CommandError::InvalidOperation(_))
    ));
    assert!(matches!(
        plan_extract_package_to_file(
            "main.sysml",
            top_src,
            "EmptyPkg",
            pkg_span(top_src, "EmptyPkg"),
            None,
            "../escape.sysml",
            SplitPackageOptions::default(),
        ),
        Err(CommandError::InvalidOperation(_))
    ));
}
