use super::*;

mod behavior;
mod generic;
mod part;
mod port;

pub(super) struct DefinitionContext<'a> {
    pub(super) file: &'a str,
    pub(super) scope: Option<&'a ElementId>,
    pub(super) def: &'a Definition,
    pub(super) span: Span,
    pub(super) id: ElementId,
    pub(super) name: String,
    pub(super) graph: &'a mut DefinitionGraph,
}

pub(crate) fn extract_definition(
    file: &str,
    scope: Option<&ElementId>,
    vis: Option<Visibility>,
    def: &Definition,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let Some(name_node) = def.id.name.as_ref().or(def.id.short_name.as_ref()) else {
        return;
    };
    let name = name_node.value.clone();
    let def_id = match scope {
        Some(parent) => parent.child(&name),
        None => ElementId::new(&name),
    };
    graph
        .element_modifiers
        .insert(def_id.clone(), def_modifiers(vis, def));
    extract_prefix_metadata(&def.prefix.metadata, &def_id, &span, graph);

    let kind = def.kind;
    let context = DefinitionContext {
        file,
        scope,
        def,
        span,
        id: def_id,
        name,
        graph,
    };
    match kind {
        DefKind::Part => part::extract_part(context),
        DefKind::Port => port::extract_port(context),
        DefKind::Requirement => behavior::extract_requirement(context),
        DefKind::Action => behavior::extract_action(context),
        DefKind::State => behavior::extract_state(context),
        DefKind::View => generic::extract_view(context),
        DefKind::Extended => generic::extract_extended(context),
        other_kind => generic::extract_generic(context, other_kind),
    }
}
