use super::*;
use crate::atom::atom;
use crate::php_type::PhpType;

#[test]
fn eloquent_query_names_do_not_treat_a_relations_parent_as_its_target() {
    let model = Arc::new(ClassInfo {
        name: atom("Order"),
        parent_class: Some(atom(ELOQUENT_MODEL_FQN)),
        ..Default::default()
    });
    let relation = Arc::new(ClassInfo {
        name: atom(ELOQUENT_RELATION_FQN),
        ..Default::default()
    });
    let loader = |name: Fqn<'_>| {
        [&model, &relation]
            .into_iter()
            .find(|c| c.fqn() == name.as_str())
            .cloned()
    };
    let receiver = ResolvedType::from_both_arc(
        PhpType::generic(
            ELOQUENT_RELATION_FQN,
            vec![PhpType::mixed(), PhpType::named(model.fqn())],
        ),
        Arc::clone(&relation),
    );
    assert!(query_model(&receiver, "where", &loader).is_none());
}

#[test]
fn eloquent_query_names_skip_calls_outside_the_edited_region() {
    let backend = Backend::new_test();
    let uri = crate::util::path_to_uri(&std::env::temp_dir().join("query_region.php"));
    let source = "<?php Post::with('missing');";
    backend.update_ast(&uri, source);
    let pass = FileDiagnosticContext::gather(&backend, &uri);
    let _region = crate::diagnostics::incremental::region::restrict_to(vec![(0, 5)]);
    let mut diagnostics = Vec::new();
    backend.collect_eloquent_query_diagnostics(&pass, &uri, source, &mut diagnostics);
    assert!(diagnostics.is_empty());
}

#[test]
fn eloquent_query_names_distinguish_a_fresh_chain_from_a_supplied_builder() {
    let content = r"<?php
        Post::query()->where('a', 1);
        Post::query()->orderBy('a')->where('b', 1);
        Post::query()?->orderBy('a')?->where('c', 1);
        $supplied->where('d', 1);
        Post::customScope()->where('e', 1);
        Post::query()->{$scope}()->where('f', 1);";
    let mut rooted = Vec::new();
    with_parsed_program(content, "query origins", |program, _| {
        visit_method_calls(program, |object, method, _, _| {
            if method == "where" {
                rooted.push(model_rooted(object));
            }
        });
    });
    assert_eq!(rooted, [true, true, true, false, false, false]);
}
