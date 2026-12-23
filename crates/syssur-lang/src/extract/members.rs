use super::*;

mod annotations;
mod generic;
mod namespace;
mod summary;

pub(super) struct MemberContext<'a> {
    pub(super) file: &'a str,
    pub(super) scope: Option<&'a ElementId>,
    pub(super) graph: &'a mut DefinitionGraph,
}

pub(crate) fn extract_members(
    file: &str,
    scope: Option<&ElementId>,
    enclosing_part_def: Option<&ElementId>,
    members: &[Member],
    graph: &mut DefinitionGraph,
) {
    let mut context = MemberContext { file, scope, graph };
    for member in members {
        let span = Span::new(file, member.span.start as usize, member.span.end as usize);
        match &member.kind {
            MemberKind::Package(_) => {
                namespace::extract_package(&mut context, &member.kind, span);
            }
            MemberKind::Definition(def) => {
                extract_definition(file, scope, member.visibility, def, span, context.graph);
            }
            MemberKind::Usage(usage) => {
                if let Some(parent_def_id) = enclosing_part_def {
                    attach_usage_to_part_def(
                        file,
                        scope,
                        parent_def_id,
                        usage,
                        span,
                        context.graph,
                    );
                } else {
                    extract_top_level_usage(
                        file,
                        scope,
                        member.visibility,
                        usage,
                        span,
                        context.graph,
                    );
                }
            }
            MemberKind::Dependency(_) => {
                namespace::extract_dependency(&mut context, &member.kind, span);
            }
            MemberKind::Comment(_) => {
                annotations::extract_comment(&mut context, &member.kind, span);
            }
            MemberKind::Alias(_) => {
                annotations::extract_alias(&mut context, &member.kind, span);
            }
            MemberKind::Filter(_) => {
                annotations::extract_filter(&mut context, &member.kind, span);
            }
            MemberKind::TextualRep(_) => {
                annotations::extract_textual_rep(&mut context, &member.kind, span);
            }
            MemberKind::RequirementVerification(usage) => {
                extract_verify_usage(scope, usage, span, context.graph);
            }
            MemberKind::Import(_)
            | MemberKind::Doc(_)
            | MemberKind::InitialNode(_)
            | MemberKind::Subject(_)
            | MemberKind::Actor(_)
            | MemberKind::Stakeholder(_)
            | MemberKind::Objective(_)
            | MemberKind::RequirementConstraint { .. }
            | MemberKind::FramedConcern(_)
            | MemberKind::StateSubaction { .. }
            | MemberKind::Expose(_)
            | MemberKind::Render(_)
            | MemberKind::Return(_)
            | MemberKind::Result(_)
            | MemberKind::Relationship(_)
            | MemberKind::MultiplicityDecl(_) => {}
        }
    }
}

pub(crate) use generic::extract_generic_body_members;
pub(crate) use summary::extract_element_body_summary;
