use super::*;

#[derive(Clone, Debug)]
pub(crate) enum RdfObject {
    Iri(String),
    Literal(String),
    Bool(bool),
}

#[derive(Clone, Debug)]
pub(crate) struct RdfResource {
    pub(crate) uuid: Option<String>,
    pub(crate) iri: String,
    pub(crate) types: Vec<String>,
    pub(crate) label: Option<String>,
    pub(crate) qualified_name: Option<String>,
    pub(crate) predicates: BTreeMap<String, Vec<RdfObject>>,
}

impl RdfResource {
    pub(crate) fn new(iri: String, primary_type: &str) -> Self {
        Self {
            uuid: None,
            iri,
            types: vec![primary_type.to_string()],
            label: None,
            qualified_name: None,
            predicates: BTreeMap::new(),
        }
    }

    pub(crate) fn add_type(&mut self, ty: &str) {
        if !self.types.iter().any(|t| t == ty) {
            self.types.push(ty.to_string());
        }
    }

    pub(crate) fn add_obj(&mut self, pred: &str, obj: RdfObject) {
        let entry = self.predicates.entry(pred.to_string()).or_default();
        let dup = entry.iter().any(|existing| match (existing, &obj) {
            (RdfObject::Iri(a), RdfObject::Iri(b)) => a == b,
            (RdfObject::Literal(a), RdfObject::Literal(b)) => a == b,
            (RdfObject::Bool(a), RdfObject::Bool(b)) => a == b,
            _ => false,
        });
        if !dup {
            entry.push(obj);
        }
    }
}

pub(crate) struct RdfProjector<'a> {
    pub(crate) graph: &'a DefinitionGraph,
    pub(crate) base_iri: Option<String>,
    pub(crate) resources: BTreeMap<String, RdfResource>,
    pub(crate) short_index: BTreeMap<String, Vec<ElementId>>,
}
