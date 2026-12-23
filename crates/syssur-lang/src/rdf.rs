//! RDF / Turtle (`.ttl`), JSON-LD (`.jsonld`), and RDF/XML semantic graph projection.

use crate::interchange;
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    DefinitionGraph, ElementId, FeatureOrigin, PartUsage, RelationshipKind, SysmlElementKind,
};

const NS_RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const NS_RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const NS_XSD: &str = "http://www.w3.org/2001/XMLSchema#";
const NS_DCTERMS: &str = "http://purl.org/dc/terms/";
const NS_OSLC: &str = "http://open-services.net/ns/core#";
const NS_OSLC_RM: &str = "http://open-services.net/ns/rm#";
const NS_OSLC_AM: &str = "http://open-services.net/ns/am#";
const NS_OWL: &str = "http://www.w3.org/2002/07/owl#";
const NS_SYSML: &str = "https://www.omg.org/spec/SysML/2.0/";
const NS_SYSSUR: &str = "https://syssur.local/ns#";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RdfFormat {
    Turtle,
    JsonLd,
    RdfXml,
}

mod model;
mod project;
mod query;
mod serialize;

pub(super) use model::{RdfObject, RdfProjector, RdfResource};
pub(super) use serialize::{
    curie_to_full_iri, escape_xml, format_jsonld_doc, format_rdf_xml_doc, format_turtle_doc,
    serialize_resources, strip_outer_quotes, sysml_kind_to_class,
};

pub use query::{
    export_json_ld, export_oslc_compact_preview, export_rdf_turtle, export_rdf_xml,
    export_single_resource_rdf, list_projected_resource_iris, query_oslc_resources,
};
