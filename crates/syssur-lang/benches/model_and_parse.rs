use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use std::collections::BTreeMap;
use std::hint::black_box;
use syssur_lang::lint::LintOptions;
use syssur_lang::SysmlEngine;
use syssur_model::{
    DefinitionGraph, ElementId, PartDef, RelationshipKind, SemanticElement, SemanticRelationship,
    Span,
};

fn part(id: &str, name: &str) -> PartDef {
    PartDef {
        id: ElementId::new(id),
        name: name.to_string(),
        specializes: Vec::new(),
        ports: Vec::new(),
        parts: Vec::new(),
        attributes: Vec::new(),
        attribute_usages: Vec::new(),
        owned_features: Vec::new(),
        doc: None,
        span: Span::new("bench.sysml", 0, 1),
    }
}

fn graph_with_elements(count: usize) -> DefinitionGraph {
    let mut graph = DefinitionGraph::default();
    for i in 0..count {
        let id = format!("Bench::Type{i:05}");
        graph
            .part_defs
            .insert(ElementId::new(&id), part(&id, &format!("Type{i:05}")));
        if let Some(owner) = (i % 25 == 0).then(|| ElementId::new(format!("Bench::Owner{}", i % 7)))
        {
            let element = SemanticElement {
                id: ElementId::new(format!("Bench::item{i:05}")),
                metaclass: if i % 3 == 0 {
                    "RequirementUsage"
                } else {
                    "PartUsage"
                }
                .to_string(),
                name: Some(format!("item{i:05}")),
                short_name: Some(format!("item{i:05}")),
                owner: Some(owner),
                is_def: false,
                doc: None,
                type_refs: Vec::new(),
                specializes: Vec::new(),
                subsets: Vec::new(),
                redefines: Vec::new(),
                references: Vec::new(),
                span: Span::new("bench.sysml", i * 2, i * 2 + 1),
            };
            graph.semantic.elements.insert(element.id.clone(), element);
        }
    }
    graph.semantic.relationships = (0..count)
        .step_by(8)
        .map(|i| SemanticRelationship {
            id: ElementId::new(format!("Bench::rel{i:05}")),
            metaclass: "FeatureTyping".to_string(),
            kind: RelationshipKind::FeatureTyping,
            name: None,
            owner: Some(ElementId::new(format!("Bench::Owner{}", i % 7))),
            source: format!("Bench::item{i:05}"),
            target: format!("Bench::Type{i:05}"),
            span: Span::new("bench.sysml", i * 2, i * 2 + 1),
        })
        .collect();
    graph
}

fn workspace_with_elements(count: usize) -> BTreeMap<String, String> {
    let mut source = String::from("package Bench {\n");
    for i in 0..count {
        source.push_str(&format!(
            "    part def Type{i:05} {{ attribute value{i:05} : ScalarValues::Integer = {i}; }}\n\
             part item{i:05} : Type{i:05};\n"
        ));
    }
    source.push_str("}\n");
    BTreeMap::from([("bench.sysml".to_string(), source)])
}

fn graph_queries(c: &mut Criterion) {
    let mut group = c.benchmark_group("model_queries");
    for count in [1_000_usize, 5_000, 10_000] {
        let graph = graph_with_elements(count);
        let index = graph.query_index();
        let target = ElementId::new(format!("Type{:05}", count - 1));
        group.throughput(Throughput::Elements(count as u64));
        group.bench_with_input(
            BenchmarkId::new("linear_short_name", count),
            &graph,
            |b, g| {
                b.iter(|| black_box(g.resolve_part_def(black_box(&target))));
            },
        );
        group.bench_with_input(
            BenchmarkId::new("indexed_short_name", count),
            &graph,
            |b, g| {
                b.iter(|| black_box(index.resolve_part_def(g, black_box(&target))));
            },
        );
        group.bench_with_input(BenchmarkId::new("build_index", count), &graph, |b, g| {
            b.iter(|| black_box(g.query_index()));
        });
    }
    group.finish();
}

fn semantic_queries(c: &mut Criterion) {
    let graph = graph_with_elements(25_000);
    let semantic_index = graph.semantic.index();
    let owner = ElementId::new("Bench::Owner0");
    let mut group = c.benchmark_group("semantic_queries");
    group.throughput(Throughput::Elements(graph.semantic.elements.len() as u64));
    group.bench_function("linear_children", |b| {
        b.iter(|| black_box(graph.semantic.children_of(black_box(&owner))));
    });
    group.bench_function("indexed_children", |b| {
        b.iter(|| black_box(semantic_index.children_of(black_box(&owner))));
    });
    group.bench_function("linear_metaclass", |b| {
        b.iter(|| black_box(graph.semantic.elements_by_metaclass(black_box("PartUsage"))));
    });
    group.bench_function("indexed_metaclass", |b| {
        b.iter(|| black_box(semantic_index.elements_by_metaclass(black_box("PartUsage"))));
    });
    group.finish();
}

fn workspace_parse(c: &mut Criterion) {
    let lint = LintOptions {
        enabled: false,
        config_json: None,
    };
    let mut group = c.benchmark_group("workspace_parse_graph");
    group.sample_size(10);
    for count in [20_usize, 100, 300] {
        let files = workspace_with_elements(count);
        group.throughput(Throughput::Elements(count as u64));
        group.bench_with_input(BenchmarkId::from_parameter(count), &files, |b, files| {
            b.iter(|| {
                black_box(SysmlEngine::parse_workspace_graph_with_options(
                    black_box(files),
                    &BTreeMap::new(),
                    &lint,
                ))
            });
        });
    }
    group.finish();
}

criterion_group!(benches, graph_queries, semantic_queries, workspace_parse);
criterion_main!(benches);
