use std::collections::BTreeMap;
use syssur_lang::SysmlEngine;
use syssur_model::{ElementId, SysmlElementKind};

#[test]
fn extracts_connection_definition_owned_part_ends_as_members() {
    let mut files = BTreeMap::new();
    files.insert(
        "connections.sysml".to_string(),
        r#"
package Connections {
    part def TireBead;
    part def TireMountingRim;
    connection def PressureSeat {
        end [1] part bead : TireBead;
        end [1] part mountingRim : TireMountingRim;
    }
}
"#
        .to_string(),
    );

    let graph = SysmlEngine::parse_workspace(&files).graph;
    let pressure_seat = &graph.generic_elements[&ElementId::new("Connections::PressureSeat")];

    assert_eq!(pressure_seat.kind, SysmlElementKind::Connection);
    assert!(pressure_seat.is_def);
    for end in ["bead", "mountingRim"] {
        assert!(
            pressure_seat
                .members
                .iter()
                .any(|member| member.starts_with("end ") && member.contains(end)),
            "missing owned {end} end in {:?}",
            pressure_seat.members
        );
    }
}
