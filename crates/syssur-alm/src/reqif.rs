use crate::codebeamer::normalize_cb_description;
use crate::config::TrackerMapping;
use crate::connector::AlmConnector;
use crate::model::{
    AlmError, AlmItemKind, AlmProviderKind, AlmRecord, AlmTraceKind, AlmTraceRef, AlmTrackerInfo,
};
use std::collections::BTreeMap;

/// Parses OMG ReqIF 1.2 XML (`.reqif`) or zipped `.reqifz` archives into canonical `AlmRecord`s.
pub fn parse_reqif_bytes(bytes: &[u8], filename: &str) -> Result<Vec<AlmRecord>, AlmError> {
    let xml_text = if filename.to_ascii_lowercase().ends_with(".reqifz")
        || bytes.starts_with(&[0x50, 0x4b, 0x03, 0x04])
    {
        let entries = syssur_lang::interchange::read_zip(bytes)
            .map_err(|e| AlmError::Parse(format!("Invalid .reqifz archive: {e}")))?;
        let (_, payload) = entries
            .into_iter()
            .find(|(name, _)| name.to_ascii_lowercase().ends_with(".reqif"))
            .ok_or_else(|| AlmError::Parse("No .reqif XML entry found inside .reqifz".into()))?;
        String::from_utf8(payload)
            .map_err(|e| AlmError::Parse(format!("ReqIF XML is not valid UTF-8: {e}")))?
    } else {
        std::str::from_utf8(bytes)
            .map_err(|e| AlmError::Parse(format!("ReqIF XML is not valid UTF-8: {e}")))?
            .to_string()
    };

    let doc = roxmltree::Document::parse(&xml_text)
        .map_err(|e| AlmError::Parse(format!("Malformed ReqIF XML: {e}")))?;

    // Map attribute-definition ID -> name
    let mut attr_defs: BTreeMap<String, String> = BTreeMap::new();
    for node in doc.descendants() {
        let tag = node.tag_name().name();
        if tag.starts_with("ATTRIBUTE-DEFINITION-") {
            if let (Some(id), Some(long_name)) =
                (node.attribute("IDENTIFIER"), node.attribute("LONG-NAME"))
            {
                attr_defs.insert(id.to_string(), long_name.to_string());
            }
        }
    }

    // Parse parent hierarchy from SPEC-HIERARCHY elements: child object ID -> parent object ID
    let mut parent_map: BTreeMap<String, String> = BTreeMap::new();
    fn walk_hierarchy(
        node: roxmltree::Node<'_, '_>,
        parent_obj_id: Option<&str>,
        parent_map: &mut BTreeMap<String, String>,
    ) {
        for child in node.children().filter(|c| c.is_element()) {
            if child.tag_name().name() == "SPEC-HIERARCHY" {
                let obj_ref = child
                    .children()
                    .find(|n| n.tag_name().name() == "OBJECT")
                    .and_then(|o| {
                        o.children()
                            .find(|r| r.tag_name().name() == "SPEC-OBJECT-REF")
                    })
                    .and_then(|r| r.text())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let (Some(oid), Some(pid)) = (obj_ref, parent_obj_id) {
                    parent_map.insert(oid.to_string(), pid.to_string());
                }
                walk_hierarchy(child, obj_ref.or(parent_obj_id), parent_map);
            } else {
                walk_hierarchy(child, parent_obj_id, parent_map);
            }
        }
    }
    for spec_h in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "SPECIFICATION")
    {
        walk_hierarchy(spec_h, None, &mut parent_map);
    }

    // Parse SPEC-RELATIONS -> traces keyed by source SPEC-OBJECT IDENTIFIER
    let mut traces_by_src: BTreeMap<String, Vec<AlmTraceRef>> = BTreeMap::new();
    for rel in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "SPEC-RELATION")
    {
        let src = rel
            .children()
            .find(|n| n.tag_name().name() == "SOURCE")
            .and_then(|s| {
                s.children()
                    .find(|r| r.tag_name().name() == "SPEC-OBJECT-REF")
            })
            .and_then(|r| r.text())
            .map(str::trim);
        let dst = rel
            .children()
            .find(|n| n.tag_name().name() == "TARGET")
            .and_then(|t| {
                t.children()
                    .find(|r| r.tag_name().name() == "SPEC-OBJECT-REF")
            })
            .and_then(|r| r.text())
            .map(str::trim);
        if let (Some(s), Some(d)) = (src, dst) {
            let kind_str = rel
                .attribute("LONG-NAME")
                .unwrap_or("")
                .to_ascii_lowercase();
            let kind = if kind_str.contains("verify") {
                AlmTraceKind::Verify
            } else if kind_str.contains("derive") {
                AlmTraceKind::Derive
            } else if kind_str.contains("refine") {
                AlmTraceKind::Refine
            } else {
                AlmTraceKind::Satisfy
            };
            traces_by_src
                .entry(s.to_string())
                .or_default()
                .push(AlmTraceRef {
                    kind,
                    target_external_id: Some(d.to_string()),
                    target_name: d.to_string(),
                });
        }
    }

    let mut records = Vec::new();
    for obj in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "SPEC-OBJECT")
    {
        let ext_id = obj
            .attribute("IDENTIFIER")
            .unwrap_or_default()
            .trim()
            .to_string();
        if ext_id.is_empty() {
            continue;
        }
        let mut key: Option<String> = None;
        let mut title = obj
            .attribute("LONG-NAME")
            .unwrap_or(&ext_id)
            .trim()
            .to_string();
        let mut description = String::new();
        let mut require_constraints = Vec::new();
        let mut assume_constraints = Vec::new();
        let mut constraint_expr: Option<String> = None;
        let mut item_kind = AlmItemKind::Requirement;
        let mut status: Option<String> = None;

        if let Some(values_node) = obj.children().find(|n| n.tag_name().name() == "VALUES") {
            for av in values_node.children().filter(|n| n.is_element()) {
                let attr_name = av
                    .children()
                    .find(|c| c.tag_name().name() == "DEFINITION")
                    .and_then(|d| {
                        d.children()
                            .find(|r| r.tag_name().name().starts_with("ATTRIBUTE-DEFINITION-"))
                    })
                    .and_then(|r| r.text())
                    .and_then(|def_id| attr_defs.get(def_id.trim()))
                    .map(|s| s.as_str())
                    .unwrap_or("");
                let val_text = extract_attr_value_text(av);
                let clean = normalize_cb_description(&val_text);
                match attr_name {
                    "ReqIF.ForeignID" | "SysmlShortId" => {
                        if !clean.is_empty() {
                            key = Some(clean);
                        }
                    }
                    "ReqIF.Name" | "ReqIF.ChapterName" => {
                        if !clean.is_empty() {
                            title = clean;
                        }
                    }
                    "ReqIF.Text" => {
                        description = clean;
                    }
                    "RequireConstraint" | "SysmlRequireConstraint" => {
                        for l in clean.lines().map(str::trim).filter(|l| !l.is_empty()) {
                            require_constraints.push(l.to_string());
                        }
                    }
                    "AssumeConstraint" | "SysmlAssumeConstraint" => {
                        for l in clean.lines().map(str::trim).filter(|l| !l.is_empty()) {
                            assume_constraints.push(l.to_string());
                        }
                    }
                    "ConstraintExpression" | "SysmlConstraintExpr" => {
                        if !clean.is_empty() {
                            constraint_expr = Some(clean);
                            item_kind = AlmItemKind::Constraint;
                        }
                    }
                    "ItemKind" => {
                        if clean.eq_ignore_ascii_case("constraint") {
                            item_kind = AlmItemKind::Constraint;
                        }
                    }
                    "Status" | "ReqIF.Status" if !clean.is_empty() => {
                        status = Some(clean);
                    }
                    _ => {}
                }
            }
        }

        let traces = traces_by_src.remove(&ext_id).unwrap_or_default();
        let parent_external_id = parent_map.get(&ext_id).cloned();
        let modified_at = obj.attribute("LAST-CHANGE").map(str::to_string);
        records.push(AlmRecord {
            external_id: ext_id,
            tracker_id: "reqif".to_string(),
            key,
            kind: item_kind,
            title,
            description,
            require_constraints,
            assume_constraints,
            constraint_expr,
            status,
            priority: None,
            parent_external_id,
            version: modified_at.clone(),
            modified_at,
            url: None,
            traces,
            extra_fields: BTreeMap::new(),
        });
    }

    Ok(records)
}

fn extract_attr_value_text(av: roxmltree::Node<'_, '_>) -> String {
    if let Some(s) = av.attribute("THE-VALUE") {
        return s.to_string();
    }
    if let Some(tv) = av.children().find(|c| c.tag_name().name() == "THE-VALUE") {
        let mut out = String::new();
        for desc in tv.descendants() {
            if desc.is_text() {
                if let Some(t) = desc.text() {
                    out.push_str(t);
                }
            } else if desc.is_element()
                && matches!(desc.tag_name().name(), "p" | "br" | "li" | "div")
                && !out.ends_with('\n')
            {
                out.push('\n');
            }
        }
        return out.trim().to_string();
    }
    String::new()
}

fn reqif_object_id(rec: &AlmRecord) -> String {
    let raw = if !rec.external_id.trim().is_empty() {
        rec.external_id.as_str()
    } else if let Some(ref k) = rec.key {
        k.as_str()
    } else if let Some(qn) = rec.extra_fields.get("sysml_qn") {
        qn.as_str()
    } else {
        rec.title.as_str()
    };
    let clean = sanitize_xml_id(raw);
    if clean.is_empty() {
        "alm_item".to_string()
    } else {
        clean
    }
}

/// Exports canonical `AlmRecord`s into OMG ReqIF 1.2 XML (`.reqif`) or zipped `.reqifz`.
pub fn export_reqif_bytes(
    records: &[AlmRecord],
    title: &str,
    as_reqifz: bool,
) -> Result<Vec<u8>, AlmError> {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(
        "<REQ-IF xmlns=\"http://www.omg.org/spec/ReqIF/20110401/reqif.xsd\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n",
    );
    xml.push_str(&format!(
        "  <THE-HEADER>\n    <REQ-IF-HEADER IDENTIFIER=\"syssur-header\">\n      \
         <CREATION-TIME>2026-01-01T00:00:00Z</CREATION-TIME>\n      \
         <REQ-IF-TOOL-ID>Syssur</REQ-IF-TOOL-ID>\n      \
         <REQ-IF-VERSION>1.0</REQ-IF-VERSION>\n      \
         <SOURCE-TOOL-ID>Syssur</SOURCE-TOOL-ID>\n      \
         <TITLE>{}</TITLE>\n    \
         </REQ-IF-HEADER>\n  </THE-HEADER>\n",
        escape_xml(title)
    ));
    xml.push_str("  <CORE-CONTENT>\n    <REQ-IF-CONTENT>\n");
    xml.push_str(
        "      <DATATYPES>\n        <DATATYPE-DEFINITION-STRING IDENTIFIER=\"dt-string\" LONG-NAME=\"String\" MAX-LENGTH=\"65535\"/>\n      </DATATYPES>\n",
    );
    xml.push_str(
        "      <SPEC-TYPES>\n\
         <SPEC-OBJECT-TYPE IDENTIFIER=\"type-alm\" LONG-NAME=\"AlmObject\">\n\
           <SPEC-ATTRIBUTES>\n\
             <ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"ad-foreign-id\" LONG-NAME=\"ReqIF.ForeignID\"><TYPE><DATATYPE-DEFINITION-STRING-REF>dt-string</DATATYPE-DEFINITION-STRING-REF></TYPE></ATTRIBUTE-DEFINITION-STRING>\n\
             <ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"ad-name\" LONG-NAME=\"ReqIF.Name\"><TYPE><DATATYPE-DEFINITION-STRING-REF>dt-string</DATATYPE-DEFINITION-STRING-REF></TYPE></ATTRIBUTE-DEFINITION-STRING>\n\
             <ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"ad-text\" LONG-NAME=\"ReqIF.Text\"><TYPE><DATATYPE-DEFINITION-STRING-REF>dt-string</DATATYPE-DEFINITION-STRING-REF></TYPE></ATTRIBUTE-DEFINITION-STRING>\n\
             <ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"ad-req-c\" LONG-NAME=\"RequireConstraint\"><TYPE><DATATYPE-DEFINITION-STRING-REF>dt-string</DATATYPE-DEFINITION-STRING-REF></TYPE></ATTRIBUTE-DEFINITION-STRING>\n\
             <ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"ad-asm-c\" LONG-NAME=\"AssumeConstraint\"><TYPE><DATATYPE-DEFINITION-STRING-REF>dt-string</DATATYPE-DEFINITION-STRING-REF></TYPE></ATTRIBUTE-DEFINITION-STRING>\n\
             <ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"ad-cexpr\" LONG-NAME=\"ConstraintExpression\"><TYPE><DATATYPE-DEFINITION-STRING-REF>dt-string</DATATYPE-DEFINITION-STRING-REF></TYPE></ATTRIBUTE-DEFINITION-STRING>\n\
             <ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"ad-kind\" LONG-NAME=\"ItemKind\"><TYPE><DATATYPE-DEFINITION-STRING-REF>dt-string</DATATYPE-DEFINITION-STRING-REF></TYPE></ATTRIBUTE-DEFINITION-STRING>\n\
             <ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"ad-status\" LONG-NAME=\"ReqIF.Status\"><TYPE><DATATYPE-DEFINITION-STRING-REF>dt-string</DATATYPE-DEFINITION-STRING-REF></TYPE></ATTRIBUTE-DEFINITION-STRING>\n\
           </SPEC-ATTRIBUTES>\n\
         </SPEC-OBJECT-TYPE>\n\
         <SPEC-RELATION-TYPE IDENTIFIER=\"type-rel\" LONG-NAME=\"TraceRelation\"/>\n\
         <SPECIFICATION-TYPE IDENTIFIER=\"type-spec\" LONG-NAME=\"SyssurSpec\"/>\n\
       </SPEC-TYPES>\n",
    );

    xml.push_str("      <SPEC-OBJECTS>\n");
    for rec in records {
        let oid = reqif_object_id(rec);
        let lc = rec.modified_at.as_deref().unwrap_or("2026-01-01T00:00:00Z");
        xml.push_str(&format!(
            "        <SPEC-OBJECT IDENTIFIER=\"{oid}\" LAST-CHANGE=\"{}\" LONG-NAME=\"{}\">\n\
                       <TYPE><SPEC-OBJECT-TYPE-REF>type-alm</SPEC-OBJECT-TYPE-REF></TYPE>\n\
                       <VALUES>\n",
            escape_xml(lc),
            escape_xml(&rec.title),
        ));
        let mut push_attr = |def_ref: &str, val: &str| {
            if !val.is_empty() {
                xml.push_str(&format!(
                    "            <ATTRIBUTE-VALUE-STRING THE-VALUE=\"{}\"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>{def_ref}</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING>\n",
                    escape_xml(val)
                ));
            }
        };
        if let Some(ref k) = rec.key {
            push_attr("ad-foreign-id", k);
        } else {
            push_attr("ad-foreign-id", &rec.external_id);
        }
        push_attr("ad-name", &rec.title);
        push_attr("ad-text", &rec.description);
        push_attr("ad-req-c", &rec.require_constraints.join("\n"));
        push_attr("ad-asm-c", &rec.assume_constraints.join("\n"));
        if let Some(ref expr) = rec.constraint_expr {
            push_attr("ad-cexpr", expr);
        }
        push_attr("ad-kind", rec.kind.display_name());
        if let Some(ref st) = rec.status {
            push_attr("ad-status", st);
        }
        xml.push_str("          </VALUES>\n        </SPEC-OBJECT>\n");
    }
    xml.push_str("      </SPEC-OBJECTS>\n");

    xml.push_str("      <SPEC-RELATIONS>\n");
    let mut rel_idx = 0usize;
    for rec in records {
        let src_oid = reqif_object_id(rec);
        for tr in &rec.traces {
            rel_idx += 1;
            let dst_oid =
                sanitize_xml_id(tr.target_external_id.as_deref().unwrap_or(&tr.target_name));
            let kind_lbl = format!("{:?}", tr.kind);
            xml.push_str(&format!(
                "        <SPEC-RELATION IDENTIFIER=\"rel-{rel_idx}\" LONG-NAME=\"{kind_lbl}\">\n\
                           <TYPE><SPEC-RELATION-TYPE-REF>type-rel</SPEC-RELATION-TYPE-REF></TYPE>\n\
                           <SOURCE><SPEC-OBJECT-REF>{src_oid}</SPEC-OBJECT-REF></SOURCE>\n\
                           <TARGET><SPEC-OBJECT-REF>{dst_oid}</SPEC-OBJECT-REF></TARGET>\n\
                         </SPEC-RELATION>\n"
            ));
        }
    }
    xml.push_str("      </SPEC-RELATIONS>\n");

    xml.push_str(
        "      <SPECIFICATIONS>\n        <SPECIFICATION IDENTIFIER=\"spec-1\" LONG-NAME=\"Syssur\">\n          <TYPE><SPECIFICATION-TYPE-REF>type-spec</SPECIFICATION-TYPE-REF></TYPE>\n          <CHILDREN>\n",
    );
    for (idx, rec) in records.iter().enumerate() {
        let oid = reqif_object_id(rec);
        xml.push_str(&format!(
            "            <SPEC-HIERARCHY IDENTIFIER=\"sh-{idx}\"><OBJECT><SPEC-OBJECT-REF>{oid}</SPEC-OBJECT-REF></OBJECT></SPEC-HIERARCHY>\n"
        ));
    }
    xml.push_str("          </CHILDREN>\n        </SPECIFICATION>\n      </SPECIFICATIONS>\n");
    xml.push_str("    </REQ-IF-CONTENT>\n  </CORE-CONTENT>\n</REQ-IF>\n");

    if as_reqifz {
        syssur_lang::interchange::write_zip(&[("export.reqif", xml.as_bytes())])
            .map_err(AlmError::Io)
    } else {
        Ok(xml.into_bytes())
    }
}

fn sanitize_xml_id(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub struct ReqIfConnector {
    pub records: Vec<AlmRecord>,
    pub source_name: String,
    #[cfg(not(target_arch = "wasm32"))]
    pub file_path: Option<std::path::PathBuf>,
}

impl ReqIfConnector {
    pub fn from_bytes(bytes: &[u8], filename: &str) -> Result<Self, AlmError> {
        let records = parse_reqif_bytes(bytes, filename)?;
        Ok(Self {
            records,
            source_name: filename.to_string(),
            #[cfg(not(target_arch = "wasm32"))]
            file_path: None,
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_path(path: &std::path::Path) -> Result<Self, AlmError> {
        let bytes = if path.exists() {
            std::fs::read(path).map_err(|e| {
                AlmError::Io(format!("Failed to read ReqIF {}: {e}", path.display()))
            })?
        } else {
            return Ok(Self {
                records: Vec::new(),
                source_name: path.display().to_string(),
                file_path: Some(path.to_path_buf()),
            });
        };
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("import.reqif");
        let records = parse_reqif_bytes(&bytes, fname)?;
        Ok(Self {
            records,
            source_name: path.display().to_string(),
            file_path: Some(path.to_path_buf()),
        })
    }
}

impl AlmConnector for ReqIfConnector {
    fn provider_kind(&self) -> AlmProviderKind {
        AlmProviderKind::ReqIf
    }

    fn test_connection(&self) -> Result<String, AlmError> {
        Ok(format!(
            "ReqIF ready ({}, {} items)",
            self.source_name,
            self.records.len()
        ))
    }

    fn list_trackers(&self) -> Result<Vec<AlmTrackerInfo>, AlmError> {
        Ok(vec![
            AlmTrackerInfo {
                id: "reqif-requirements".to_string(),
                name: "ReqIF Requirements".to_string(),
                key: Some("REQ".to_string()),
                item_kind_hint: AlmItemKind::Requirement,
            },
            AlmTrackerInfo {
                id: "reqif-constraints".to_string(),
                name: "ReqIF Constraints".to_string(),
                key: Some("CST".to_string()),
                item_kind_hint: AlmItemKind::Constraint,
            },
        ])
    }

    fn fetch_items(&self, mapping: &TrackerMapping) -> Result<Vec<AlmRecord>, AlmError> {
        Ok(self
            .records
            .iter()
            .filter(|r| r.kind == mapping.item_kind)
            .cloned()
            .collect())
    }

    fn create_item(
        &self,
        _mapping: &TrackerMapping,
        record: &AlmRecord,
    ) -> Result<AlmRecord, AlmError> {
        let mut created = record.clone();
        if created.external_id.trim().is_empty() {
            created.external_id = created
                .key
                .clone()
                .unwrap_or_else(|| sanitize_xml_id(&created.title));
        }
        Ok(created)
    }

    fn update_item(
        &self,
        _mapping: &TrackerMapping,
        record: &AlmRecord,
    ) -> Result<AlmRecord, AlmError> {
        Ok(record.clone())
    }
}
