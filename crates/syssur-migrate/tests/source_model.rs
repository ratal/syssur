use syssur_migrate::v1_ir::{V1Kind, V1Value};
use syssur_migrate::{loader, MigrateError, MigrateOptions};

#[test]
fn source_model_preserves_generic_metaclasses_and_owned_values() {
    let xml = r#"
        <xmi:XMI
            xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
            xmlns:uml="http://www.omg.org/spec/UML/20161101">
            <uml:Model xmi:type="uml:Model" xmi:id="model" name="GenericModel">
                <packagedElement xmi:type="uml:Package" xmi:id="pkg" name="Pkg">
                    <packagedElement
                        xmi:type="uml:ReadLinkObjectEndQualifierAction"
                        xmi:id="action"
                        name="ReadQualifier"
                        qualifier="literal">
                        <object xmi:type="uml:InputPin" xmi:id="pin" name="object"/>
                        <end xmi:idref="property"/>
                    </packagedElement>
                    <packagedElement xmi:type="uml:Property" xmi:id="property" name="p"/>
                </packagedElement>
            </uml:Model>
        </xmi:XMI>
    "#;
    let model = loader::load_v1_xml("generic.xmi", xml, &MigrateOptions::default(), false)
        .expect("generic UML4SysML model should load");

    assert!(model.validate().is_empty(), "{:?}", model.validate());
    assert_eq!(
        model.metaclasses().get("ReadLinkObjectEndQualifierAction"),
        Some(&1)
    );
    let action = model.get("action").expect("generic action");
    assert_eq!(action.kind, V1Kind::Other);
    assert_eq!(action.xml_tag, "packagedElement");
    assert_eq!(
        action.attributes.get("qualifier").map(String::as_str),
        Some("literal")
    );
    assert!(matches!(
        action.properties.get("object").and_then(|values| values.first()),
        Some(V1Value::Owned(id)) if id == "pin"
    ));
    assert!(matches!(
        action.properties.get("end").and_then(|values| values.first()),
        Some(V1Value::Reference { target, external: false }) if target == "property"
    ));
}

#[test]
fn source_model_rejects_duplicate_ids_and_reports_dangling_references() {
    let duplicate = r#"
        <uml:Model
            xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
            xmlns:uml="http://www.omg.org/spec/UML/20161101"
            xmi:type="uml:Model" xmi:id="same">
            <packagedElement xmi:type="uml:Class" xmi:id="same" name="Duplicate"/>
        </uml:Model>
    "#;
    assert!(matches!(
        loader::load_v1_xml(
            "duplicate.xmi",
            duplicate,
            &MigrateOptions::default(),
            false
        ),
        Err(MigrateError::XmlError { .. })
    ));

    let dangling = r#"
        <uml:Model
            xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
            xmlns:uml="http://www.omg.org/spec/UML/20161101"
            xmi:type="uml:Model" xmi:id="model">
            <packagedElement xmi:type="uml:OpaqueAction" xmi:id="action">
                <input xmi:idref="missing"/>
            </packagedElement>
        </uml:Model>
    "#;
    let model = loader::load_v1_xml("dangling.xmi", dangling, &MigrateOptions::default(), false)
        .expect("loader should preserve and report a dangling source reference");
    assert!(model
        .validate()
        .iter()
        .any(|issue| issue.code == "dangling-reference"));
    assert!(matches!(
        loader::load_v1_xml(
            "dangling.xmi",
            dangling,
            &MigrateOptions {
                strict: true,
                ..Default::default()
            },
            false
        ),
        Err(MigrateError::SourceValidationError { issue_count, .. }) if issue_count > 0
    ));
}

#[test]
fn source_model_rejects_non_reciprocal_ownership() {
    let xml = r#"
        <uml:Model
            xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
            xmlns:uml="http://www.omg.org/spec/UML/20161101"
            xmi:type="uml:Model" xmi:id="model">
            <packagedElement xmi:type="uml:Package" xmi:id="pkg" name="Pkg">
                <packagedElement xmi:type="uml:Class" xmi:id="class" name="Class"/>
            </packagedElement>
        </uml:Model>
    "#;
    let mut model = loader::load_v1_xml("ownership.xmi", xml, &MigrateOptions::default(), false)
        .expect("source model");
    model
        .elements
        .get_mut("pkg")
        .expect("package")
        .children_ids
        .clear();
    let issues = model.validate();
    assert!(
        issues
            .iter()
            .any(|issue| issue.code == "ownership-not-reciprocal"
                && issue.element_id.as_deref() == Some("class"))
    );
}
