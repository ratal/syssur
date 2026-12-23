use super::*;
use serde_json::{json, Map, Value};

pub(crate) fn strip_outer_quotes(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        t[1..t.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\")
    } else {
        t.to_string()
    }
}

pub(crate) fn sysml_kind_to_class(kind: SysmlElementKind, is_def: bool) -> &'static str {
    match (kind, is_def) {
        (SysmlElementKind::Attribute, true) => "sysml:AttributeDefinition",
        (SysmlElementKind::Attribute, false) => "sysml:AttributeUsage",
        (SysmlElementKind::Enum, true) => "sysml:EnumerationDefinition",
        (SysmlElementKind::Enum, false) => "sysml:EnumerationUsage",
        (SysmlElementKind::Item, true) => "sysml:ItemDefinition",
        (SysmlElementKind::Item, false) => "sysml:ItemUsage",
        (SysmlElementKind::Occurrence, true) => "sysml:OccurrenceDefinition",
        (SysmlElementKind::Occurrence, false) => "sysml:OccurrenceUsage",
        (SysmlElementKind::Constraint | SysmlElementKind::AssertConstraint, true) => {
            "sysml:ConstraintDefinition"
        }
        (SysmlElementKind::Constraint | SysmlElementKind::AssertConstraint, false) => {
            "sysml:ConstraintUsage"
        }
        (SysmlElementKind::Calc, true) => "sysml:CalculationDefinition",
        (SysmlElementKind::Calc, false) => "sysml:CalculationUsage",
        (SysmlElementKind::UseCase, true) => "sysml:UseCaseDefinition",
        (SysmlElementKind::UseCase, false) => "sysml:UseCaseUsage",
        (SysmlElementKind::AnalysisCase, true) => "sysml:AnalysisCaseDefinition",
        (SysmlElementKind::AnalysisCase, false) => "sysml:AnalysisCaseUsage",
        (SysmlElementKind::VerificationCase, true) => "sysml:VerificationCaseDefinition",
        (SysmlElementKind::VerificationCase, false) => "sysml:VerificationCaseUsage",
        (SysmlElementKind::Concern, true) => "sysml:ConcernDefinition",
        (SysmlElementKind::Concern, false) => "sysml:ConcernUsage",
        (SysmlElementKind::Viewpoint, true) => "sysml:ViewpointDefinition",
        (SysmlElementKind::Viewpoint, false) => "sysml:ViewpointUsage",
        (SysmlElementKind::Metadata, true) => "sysml:MetadataDefinition",
        (SysmlElementKind::Metadata, false) => "sysml:MetadataUsage",
        (SysmlElementKind::Comment, _) => "sysml:Comment",
        (SysmlElementKind::Alias, _) => "sysml:Alias",
        _ if is_def => "sysml:Definition",
        _ => "sysml:Usage",
    }
}

fn escape_turtle_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn format_turtle_obj(obj: &RdfObject) -> String {
    match obj {
        RdfObject::Iri(iri) => format!("<{iri}>"),
        RdfObject::Literal(s) => format!("\"{}\"", escape_turtle_string(s)),
        RdfObject::Bool(b) => format!("\"{b}\"^^xsd:boolean"),
    }
}

pub(crate) fn format_turtle_doc(resources: &[RdfResource]) -> String {
    let mut ttl = String::new();
    ttl.push_str(&format!("@prefix rdf: <{NS_RDF}> .\n"));
    ttl.push_str(&format!("@prefix rdfs: <{NS_RDFS}> .\n"));
    ttl.push_str(&format!("@prefix xsd: <{NS_XSD}> .\n"));
    ttl.push_str(&format!("@prefix dcterms: <{NS_DCTERMS}> .\n"));
    ttl.push_str(&format!("@prefix owl: <{NS_OWL}> .\n"));
    ttl.push_str(&format!("@prefix oslc: <{NS_OSLC}> .\n"));
    ttl.push_str(&format!("@prefix oslc_rm: <{NS_OSLC_RM}> .\n"));
    ttl.push_str(&format!("@prefix oslc_am: <{NS_OSLC_AM}> .\n"));
    ttl.push_str(&format!("@prefix sysml: <{NS_SYSML}> .\n"));
    ttl.push_str(&format!("@prefix syssur: <{NS_SYSSUR}> .\n\n"));

    for res in resources {
        let mut stmts: Vec<(String, String)> = Vec::new();
        if !res.types.is_empty() {
            stmts.push(("a".to_string(), res.types.join(", ")));
        }
        if let Some(ref lbl) = res.label {
            stmts.push((
                "rdfs:label".to_string(),
                format!("\"{}\"", escape_turtle_string(lbl)),
            ));
        }
        if let Some(ref qn) = res.qualified_name {
            stmts.push((
                "sysml:qualifiedName".to_string(),
                format!("\"{}\"", escape_turtle_string(qn)),
            ));
        }
        let mut seen_preds: BTreeSet<&str> = BTreeSet::new();
        for (pred, objs) in &res.predicates {
            if objs.is_empty() || !seen_preds.insert(pred.as_str()) {
                continue;
            }
            let rendered: Vec<String> = objs.iter().map(format_turtle_obj).collect();
            stmts.push((pred.clone(), rendered.join(", ")));
        }

        if stmts.is_empty() {
            continue;
        }
        ttl.push_str(&format!("<{}>\n", res.iri));
        for (idx, (pred, val)) in stmts.iter().enumerate() {
            let term = if idx + 1 == stmts.len() { " ." } else { " ;" };
            ttl.push_str(&format!("    {pred} {val}{term}\n"));
        }
        ttl.push('\n');
    }

    ttl
}

pub(crate) fn format_jsonld_doc(resources: &[RdfResource]) -> String {
    let mut nodes = Vec::with_capacity(resources.len());

    for res in resources {
        let mut map = Map::new();
        map.insert("@id".to_string(), Value::String(res.iri.clone()));
        if res.types.len() == 1 {
            map.insert("@type".to_string(), Value::String(res.types[0].clone()));
        } else if !res.types.is_empty() {
            map.insert(
                "@type".to_string(),
                Value::Array(res.types.iter().cloned().map(Value::String).collect()),
            );
        }
        if let Some(ref lbl) = res.label {
            map.insert("rdfs:label".to_string(), Value::String(lbl.clone()));
        }
        if let Some(ref qn) = res.qualified_name {
            map.insert("sysml:qualifiedName".to_string(), Value::String(qn.clone()));
        }
        for (pred, objs) in &res.predicates {
            if objs.is_empty() {
                continue;
            }
            let vals: Vec<Value> = objs
                .iter()
                .map(|o| match o {
                    RdfObject::Iri(iri) => json!({ "@id": iri }),
                    RdfObject::Literal(s) => Value::String(s.clone()),
                    RdfObject::Bool(b) => Value::Bool(*b),
                })
                .collect();
            if vals.len() == 1 {
                map.insert(pred.clone(), vals.into_iter().next().unwrap());
            } else {
                map.insert(pred.clone(), Value::Array(vals));
            }
        }
        nodes.push(Value::Object(map));
    }

    let doc = json!({
        "@context": {
            "rdf": NS_RDF,
            "rdfs": NS_RDFS,
            "xsd": NS_XSD,
            "dcterms": NS_DCTERMS,
            "owl": NS_OWL,
            "oslc": NS_OSLC,
            "oslc_rm": NS_OSLC_RM,
            "oslc_am": NS_OSLC_AM,
            "sysml": NS_SYSML,
            "syssur": NS_SYSSUR
        },
        "@graph": nodes
    });
    serde_json::to_string_pretty(&doc).expect("serializing a serde_json::Value cannot fail")
}

pub(crate) fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn curie_to_full_iri(curie: &str) -> String {
    if curie.starts_with("http://") || curie.starts_with("https://") || curie.starts_with("urn:") {
        return curie.to_string();
    }
    if let Some((pfx, local)) = curie.split_once(':') {
        let ns = match pfx {
            "rdf" => NS_RDF,
            "rdfs" => NS_RDFS,
            "xsd" => NS_XSD,
            "dcterms" => NS_DCTERMS,
            "owl" => NS_OWL,
            "oslc" => NS_OSLC,
            "oslc_rm" => NS_OSLC_RM,
            "oslc_am" => NS_OSLC_AM,
            "sysml" => NS_SYSML,
            "syssur" => NS_SYSSUR,
            _ => "",
        };
        if !ns.is_empty() {
            return format!("{ns}{local}");
        }
    }
    curie.to_string()
}

pub(crate) fn format_rdf_xml_doc(resources: &[RdfResource]) -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(&format!(
        "<rdf:RDF\n  xmlns:rdf=\"{NS_RDF}\"\n  xmlns:rdfs=\"{NS_RDFS}\"\n  xmlns:xsd=\"{NS_XSD}\"\n  xmlns:dcterms=\"{NS_DCTERMS}\"\n  xmlns:owl=\"{NS_OWL}\"\n  xmlns:oslc=\"{NS_OSLC}\"\n  xmlns:oslc_rm=\"{NS_OSLC_RM}\"\n  xmlns:oslc_am=\"{NS_OSLC_AM}\"\n  xmlns:sysml=\"{NS_SYSML}\"\n  xmlns:syssur=\"{NS_SYSSUR}\">\n"
    ));

    for res in resources {
        xml.push_str(&format!(
            "  <rdf:Description rdf:about=\"{}\">\n",
            escape_xml(&res.iri)
        ));
        for ty in &res.types {
            let full = curie_to_full_iri(ty);
            xml.push_str(&format!(
                "    <rdf:type rdf:resource=\"{}\"/>\n",
                escape_xml(&full)
            ));
        }
        if let Some(ref lbl) = res.label {
            xml.push_str(&format!(
                "    <rdfs:label>{}</rdfs:label>\n",
                escape_xml(lbl)
            ));
        }
        if let Some(ref qn) = res.qualified_name {
            xml.push_str(&format!(
                "    <sysml:qualifiedName>{}</sysml:qualifiedName>\n",
                escape_xml(qn)
            ));
        }
        for (pred, objs) in &res.predicates {
            for obj in objs {
                match obj {
                    RdfObject::Iri(iri) => {
                        xml.push_str(&format!(
                            "    <{pred} rdf:resource=\"{}\"/>\n",
                            escape_xml(iri)
                        ));
                    }
                    RdfObject::Literal(val) => {
                        xml.push_str(&format!("    <{pred}>{}</{pred}>\n", escape_xml(val)));
                    }
                    RdfObject::Bool(b) => {
                        xml.push_str(&format!(
                            "    <{pred} rdf:datatype=\"{NS_XSD}boolean\">{b}</{pred}>\n"
                        ));
                    }
                }
            }
        }
        xml.push_str("  </rdf:Description>\n");
    }

    xml.push_str("</rdf:RDF>\n");
    xml
}

pub(crate) fn serialize_resources(resources: &[RdfResource], format: RdfFormat) -> String {
    match format {
        RdfFormat::Turtle => format_turtle_doc(resources),
        RdfFormat::JsonLd => format_jsonld_doc(resources),
        RdfFormat::RdfXml => format_rdf_xml_doc(resources),
    }
}
