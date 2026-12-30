use phpantom_lsp::semantic_export::{
    ByteRange, CallKind, DeclarationKind, ExportBatch, ExportDiagnosticKind, ExportDocument,
    OccurrenceKind, SemanticExportError, SemanticExporter, SourceDocument,
};

fn source(uri: &str, text: &str) -> SourceDocument {
    SourceDocument {
        uri: uri.to_string(),
        source: text.to_string(),
    }
}

fn document<'a>(batch: &'a ExportBatch, suffix: &str) -> &'a ExportDocument {
    batch
        .documents
        .iter()
        .find(|document| document.uri.ends_with(suffix))
        .unwrap()
}

#[test]
fn resolves_across_documents_and_keeps_owned_results() {
    let batch = SemanticExporter::new("/workspace")
        .export([
            source(
                "file:///workspace/use.php",
                "<?php namespace App; $user = new User(); $user->name();",
            ),
            source(
                "file:///workspace/User.php",
                "<?php namespace App; class User { public function name(): string {} }",
            ),
        ])
        .unwrap();

    let use_document = document(&batch, "/use.php");
    assert!(
        use_document
            .occurrences
            .iter()
            .any(|occurrence| occurrence.resolved_symbol.as_deref() == Some("App\\User::name"))
    );
    assert!(use_document.diagnostics.is_empty());
}

#[test]
fn inherited_members_resolve_to_the_class_that_declares_them() {
    let batch = SemanticExporter::new("/workspace")
        .export([
            source(
                "file:///workspace/Base.php",
                "<?php namespace App; class Base { public function shared(): void {} }",
            ),
            source(
                "file:///workspace/Child.php",
                "<?php namespace App; class Child extends Base {}",
            ),
            source(
                "file:///workspace/use.php",
                "<?php namespace App; (new Child())->shared();",
            ),
        ])
        .unwrap();

    let use_document = document(&batch, "/use.php");
    assert!(
        use_document
            .calls
            .iter()
            .any(|call| call.resolved_symbol.as_deref() == Some("App\\Base::shared"))
    );
    assert!(use_document.diagnostics.is_empty());
}

#[test]
fn a_call_in_an_anonymous_class_resolves_to_the_method_it_runs() {
    let batch = SemanticExporter::new("/workspace")
        .export([
            source(
                "file:///workspace/Base.php",
                "<?php namespace App; class Base { public function shared(): void {} }",
            ),
            source(
                "file:///workspace/use.php",
                "<?php namespace App; new class extends Base { function own(): void { $this->shared(); $this->own(); } };",
            ),
        ])
        .unwrap();

    let targets: Vec<_> = document(&batch, "/use.php")
        .calls
        .iter()
        .filter_map(|call| call.resolved_symbol.as_deref())
        .collect();
    assert!(targets.contains(&"App\\Base::shared"), "{targets:?}");
    assert!(
        targets
            .iter()
            .any(|target| target.contains("__anonymous@") && target.ends_with("::own")),
        "{targets:?}"
    );
}

#[test]
fn a_trait_member_wins_over_the_same_name_in_a_parent() {
    let batch = SemanticExporter::new("/workspace")
        .export([
            source(
                "file:///workspace/Base.php",
                "<?php namespace App; class Base { public function run(): void {} }",
            ),
            source(
                "file:///workspace/Runner.php",
                "<?php namespace App; trait Runner { public function run(): void {} }",
            ),
            source(
                "file:///workspace/Child.php",
                "<?php namespace App; class Child extends Base { use Runner; }",
            ),
            source(
                "file:///workspace/use.php",
                "<?php namespace App; (new Child())->run();",
            ),
        ])
        .unwrap();

    assert!(
        document(&batch, "/use.php")
            .calls
            .iter()
            .any(|call| call.resolved_symbol.as_deref() == Some("App\\Runner::run"))
    );
}

#[test]
fn malformed_document_is_reported_without_stopping_the_batch() {
    let batch = SemanticExporter::new("/workspace")
        .export([
            source("file:///workspace/broken.php", "<?php class Broken {"),
            source("file:///workspace/good.php", "<?php class Good {}"),
        ])
        .unwrap();

    assert_eq!(batch.documents.len(), 2);
    assert!(
        batch.documents[0]
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.kind == ExportDiagnosticKind::ParseError)
    );
    assert!(
        batch.documents[1]
            .declarations
            .iter()
            .any(|declaration| declaration.symbol == "Good")
    );
}

#[test]
fn batch_and_streaming_outputs_are_identical_and_sorted() {
    let exporter = SemanticExporter::new("/workspace");
    let sources = vec![
        source("file:///workspace/z.php", "<?php function zed() {}"),
        source("file:///workspace/a.php", "<?php function alpha() {}"),
    ];
    let batch = exporter.export(sources.clone()).unwrap();
    let mut streamed = Vec::new();
    exporter
        .export_stream(sources, |document| streamed.push(document))
        .unwrap();

    assert_eq!(batch.documents, streamed);
    assert_eq!(batch.documents[0].uri, "file:///workspace/a.php");
}

#[test]
fn repeated_exports_are_deterministic() {
    let exporter = SemanticExporter::new("/workspace");
    let sources = vec![
        source(
            "file:///workspace/a.php",
            "<?php namespace App; class A { public function go(): void {} }",
        ),
        source(
            "file:///workspace/b.php",
            "<?php namespace App; (new A())->go();",
        ),
    ];

    assert_eq!(
        exporter.export(sources.clone()).unwrap(),
        exporter.export(sources).unwrap()
    );
}

#[test]
fn duplicate_uris_are_rejected_before_streaming() {
    let exporter = SemanticExporter::new("/workspace");
    let sources = [
        source("file:///workspace/a.php", "<?php class First {}"),
        source("file:///workspace/a.php", "<?php class Second {}"),
    ];
    let mut streamed = Vec::new();

    let error = exporter
        .export_stream(sources, |document| streamed.push(document))
        .unwrap_err();

    assert_eq!(
        error,
        SemanticExportError::DuplicateUri("file:///workspace/a.php".to_string())
    );
    assert!(streamed.is_empty());
}

#[test]
fn named_argument_ranges_cover_only_expressions() {
    let source_text = "<?php function use_it($first, $second) {} $value = 1; use_it(first: $value, second: 'x:y');";
    let batch = SemanticExporter::new("/workspace")
        .export([source("file:///workspace/calls.php", source_text)])
        .unwrap();
    let call = batch.documents[0]
        .calls
        .iter()
        .find(|call| call.expression == "use_it")
        .unwrap();
    let argument_texts: Vec<_> = call
        .arguments
        .iter()
        .map(|range| &source_text[range.start as usize..range.end as usize])
        .collect();

    assert_eq!(argument_texts, ["$value", "'x:y'"]);
}

#[test]
fn duplicate_global_constants_are_exported_from_each_document() {
    let batch = SemanticExporter::new("/workspace")
        .export([
            source(
                "file:///workspace/a.php",
                "<?php namespace App; const SHARED = 1;",
            ),
            source("file:///workspace/b.php", "<?php define('SHARED', 2);"),
        ])
        .unwrap();

    assert!(batch.documents[0].declarations.iter().any(|declaration| {
        declaration.kind == DeclarationKind::Constant
            && declaration.name == "SHARED"
            && declaration.symbol == "App\\SHARED"
    }));
    assert!(batch.documents[1].declarations.iter().any(|declaration| {
        declaration.kind == DeclarationKind::Constant
            && declaration.name == "SHARED"
            && declaration.symbol == "SHARED"
    }));
}

#[test]
fn define_inside_namespace_stays_global() {
    let batch = SemanticExporter::new("/workspace")
        .export([source(
            "file:///workspace/constants.php",
            "<?php namespace App; define('GLOBAL_NAME', 1);",
        )])
        .unwrap();

    assert!(batch.documents[0].declarations.iter().any(|declaration| {
        declaration.kind == DeclarationKind::Constant && declaration.symbol == "GLOBAL_NAME"
    }));
    assert!(batch.documents[0].occurrences.iter().any(|occurrence| {
        occurrence.kind == OccurrenceKind::Constant
            && occurrence.is_definition
            && occurrence.resolved_symbol.as_deref() == Some("GLOBAL_NAME")
    }));
}

/// An unqualified constant in a namespace names the namespace's own
/// constant when there is one and the global constant otherwise.
#[test]
fn constant_reads_export_the_constant_that_resolved() {
    let batch = SemanticExporter::new("/workspace")
        .export([
            source(
                "file:///workspace/constants.php",
                "<?php define('GLOBAL_ONLY', 1); define('SHADOWED', 2);",
            ),
            source(
                "file:///workspace/app.php",
                "<?php namespace App; const SHADOWED = 3; echo GLOBAL_ONLY, SHADOWED, PHP_EOL;",
            ),
        ])
        .unwrap();

    let reads: Vec<(&str, Option<&str>)> = document(&batch, "/app.php")
        .occurrences
        .iter()
        .filter(|occurrence| {
            occurrence.kind == OccurrenceKind::Constant && !occurrence.is_definition
        })
        .map(|occurrence| {
            (
                occurrence.name.as_str(),
                occurrence.resolved_symbol.as_deref(),
            )
        })
        .collect();

    assert_eq!(
        reads,
        [
            ("GLOBAL_ONLY", Some("GLOBAL_ONLY")),
            ("SHADOWED", Some("App\\SHADOWED")),
            ("PHP_EOL", Some("PHP_EOL")),
        ]
    );
}

/// A constant written as a docblock type is an occurrence of the constant,
/// not a class that could not be found.
#[test]
fn a_constant_in_a_docblock_type_is_a_constant_occurrence() {
    let batch = SemanticExporter::new("/workspace")
        .export([source(
            "file:///workspace/app.php",
            "<?php namespace App; const UP = 1; /** @param UP|\\SORT_ASC|MISSING $a */ function f($a) {}",
        )])
        .unwrap();
    let document = &batch.documents[0];

    let reads: Vec<Option<&str>> = document
        .occurrences
        .iter()
        .filter(|occurrence| {
            occurrence.kind == OccurrenceKind::Constant && !occurrence.is_definition
        })
        .map(|occurrence| occurrence.resolved_symbol.as_deref())
        .collect();
    assert_eq!(reads, [Some("App\\UP"), Some("SORT_ASC")]);

    let messages: Vec<&str> = document
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.message.as_str())
        .collect();
    assert_eq!(messages, ["unresolved class-like symbol `MISSING`"]);
}

/// A label that fills a promoted constructor parameter is an occurrence of
/// the property that parameter declares, in an attribute as in a `new`.
#[test]
fn a_label_is_an_occurrence_of_the_property_it_fills() {
    let batch = SemanticExporter::new("/workspace")
        .export([source(
            "file:///workspace/labels.php",
            "<?php\n#[\\Attribute]\nclass Field { public function __construct(public string $name = '', string $other = '') {} }\n#[Field(name: 'a', other: 'b')]\nclass Page {}\n$page = new Field(name: 'c', other: 'd');\n",
        )])
        .unwrap();

    let properties: Vec<(String, Option<String>)> = batch.documents[0]
        .occurrences
        .iter()
        .filter(|occurrence| {
            occurrence.kind == OccurrenceKind::Property && !occurrence.is_definition
        })
        .map(|occurrence| (occurrence.name.clone(), occurrence.resolved_symbol.clone()))
        .collect();

    let fills_promoted = properties
        .iter()
        .filter(|(name, symbol)| {
            name == "name"
                && symbol
                    .as_deref()
                    .is_some_and(|s| s.ends_with("Field::name"))
        })
        .count();
    assert_eq!(
        fills_promoted, 2,
        "one for the attribute's label and one for the `new` label: {properties:?}"
    );
    assert!(
        !properties.iter().any(|(name, _)| name == "other"),
        "a label filling a plain parameter names no property: {properties:?}"
    );
}

/// A template's parse error is reported against the template's own text,
/// not the virtual PHP it lowers to.
#[test]
fn template_parse_error_points_into_the_template() {
    let template = "<p>Grüße ✓</p>\n@php\n$total = ;\n@endphp\n";
    let batch = SemanticExporter::new("/workspace")
        .export([source("file:///workspace/broken.blade.php", template)])
        .unwrap();

    let errors: Vec<_> = batch.documents[0]
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.kind == ExportDiagnosticKind::ParseError)
        .collect();
    assert!(!errors.is_empty());
    // Parsing fails at or after the broken statement, possibly on the
    // brace the lowering closes the template's wrapper with, which maps to
    // the template's end.
    let statement = template.find("$total").unwrap();
    for error in errors {
        assert!(
            statement <= error.range.start as usize && error.range.end as usize <= template.len(),
            "{error:?}"
        );
    }
}

/// A template's records sit at offsets of the virtual PHP it lowers to,
/// which point past the end of its own text or into a multibyte character
/// there.  Every range exported for it, and for a plain file with the same
/// characters, names the declaration in the text supplied.
#[test]
fn declaration_ranges_name_the_declaration_in_the_supplied_text() {
    let template = "<p>Grüße, ünïcödé ✓</p>\n@php\ndefine('GREETING', 'hi');\n@endphp\n";
    let plain = "<?php\n// Grüße ✓\ndefine('GREETING', 'hi');\nfunction greet(): string { return ''; }\nclass Greeter { public function hello(): void {} }\n";
    let batch = SemanticExporter::new("/workspace")
        .export([
            source("file:///workspace/greeting.blade.php", template),
            source("file:///workspace/greeting.php", plain),
        ])
        .unwrap();

    for (suffix, text) in [(".blade.php", template), ("/greeting.php", plain)] {
        for declaration in &document(&batch, suffix).declarations {
            let range = declaration.range.start as usize..declaration.range.end as usize;
            assert_eq!(
                text.get(range.clone()),
                Some(declaration.name.as_str()),
                "{suffix}: {declaration:?}"
            );
        }
    }
    let blade = document(&batch, ".blade.php");
    let greeting = template.find("GREETING").unwrap() as u32;
    let declarations: Vec<_> = blade
        .declarations
        .iter()
        .map(|declaration| (declaration.name.as_str(), declaration.range))
        .collect();
    assert_eq!(
        declarations,
        [(
            "GREETING",
            ByteRange {
                start: greeting,
                end: greeting + "GREETING".len() as u32,
            }
        )]
    );
    // The `define()` call is the template's; the calls its lowering
    // generates are not exported.
    let calls: Vec<_> = blade
        .calls
        .iter()
        .map(|call| {
            let range = call.arguments_range;
            (
                call.expression.as_str(),
                &template[range.start as usize..range.end as usize],
            )
        })
        .collect();
    assert_eq!(calls, [("define", "'GREETING', 'hi'")]);
    for occurrence in &blade.occurrences {
        let range = occurrence.range.start as usize..occurrence.range.end as usize;
        assert!(
            template
                .get(range)
                .is_some_and(|text| text.contains(occurrence.name.as_str())),
            "{occurrence:?}"
        );
    }
    let names: Vec<_> = document(&batch, "/greeting.php")
        .declarations
        .iter()
        .map(|declaration| declaration.name.as_str())
        .collect();
    assert!(
        ["GREETING", "greet", "Greeter", "hello"]
            .iter()
            .all(|name| names.contains(name)),
        "{names:?}"
    );
}

#[test]
fn a_union_receiver_lists_each_declaration_it_reaches() {
    let batch = SemanticExporter::new("/workspace")
        .export([
            source(
                "file:///workspace/classes.php",
                "<?php namespace App;
                class Base { public function shared(): void {} }
                class Left extends Base { public function own(): void {} }
                class Right extends Base { public function own(): void {} }",
            ),
            source(
                "file:///workspace/use.php",
                "<?php namespace App; function f(Left|Right $side): void { $side->shared(); $side->own(); }",
            ),
        ])
        .unwrap();

    let use_document = document(&batch, "/use.php");
    let occurrence = |name: &str| {
        use_document
            .occurrences
            .iter()
            .find(|occurrence| occurrence.name == name)
            .unwrap()
    };
    // Both classes inherit the one declaration, so it is the target.
    let shared = occurrence("shared");
    assert_eq!(shared.resolved_symbol.as_deref(), Some("App\\Base::shared"));
    assert!(shared.candidate_symbols.is_empty());
    // Each class declares its own, so there is no single target.
    let own = occurrence("own");
    assert_eq!(own.resolved_symbol, None);
    assert_eq!(own.candidate_symbols, ["App\\Left::own", "App\\Right::own"]);
    assert!(use_document.diagnostics.is_empty());
}

#[test]
fn a_template_parameter_is_not_a_class_occurrence() {
    let batch = SemanticExporter::new("/workspace")
        .export([source(
            "file:///workspace/Box.php",
            "<?php namespace App;
            /** @template TItem */
            class Box {
                /** @param TItem $item */
                public function put($item): void {}
            }",
        )])
        .unwrap();

    let box_document = document(&batch, "/Box.php");
    assert!(
        box_document
            .occurrences
            .iter()
            .all(|occurrence| occurrence.name != "TItem"),
        "{:?}",
        box_document.occurrences
    );
    assert!(box_document.diagnostics.is_empty());
}

#[test]
fn phpunit_metadata_names_a_method() {
    let batch = SemanticExporter::new("/workspace")
        .export([
            source(
                "file:///workspace/Finder.php",
                "<?php namespace App; class Finder { public function find(): void {} }",
            ),
            source(
                "file:///workspace/FinderTest.php",
                "<?php namespace App;
                /**
                 * @coversDefaultClass \\App\\Finder
                 */
                class FinderTest {
                    /** @covers ::find */
                    public function testFind(): void {}
                }",
            ),
        ])
        .unwrap();

    let test_document = document(&batch, "/FinderTest.php");
    let find = test_document
        .occurrences
        .iter()
        .find(|occurrence| occurrence.name == "find")
        .unwrap();
    assert_eq!(find.kind, OccurrenceKind::Method);
    assert_eq!(find.resolved_symbol.as_deref(), Some("App\\Finder::find"));
    assert!(test_document.diagnostics.is_empty());
}

#[test]
fn a_pair_of_strings_naming_no_method_is_not_an_occurrence() {
    let batch = SemanticExporter::new("/workspace")
        .export([source(
            "file:///workspace/list.php",
            "<?php namespace App; $keywords = ['self', 'static']; $pair = ['PHPMD', 'PMD'];",
        )])
        .unwrap();

    let list_document = document(&batch, "/list.php");
    assert!(
        list_document
            .occurrences
            .iter()
            .all(|occurrence| occurrence.kind == OccurrenceKind::Variable),
        "{:?}",
        list_document.occurrences
    );
    assert!(list_document.diagnostics.is_empty());
}

#[test]
fn invoking_a_returned_value_names_no_function_or_method() {
    let batch = SemanticExporter::new("/workspace")
        .export([
            source(
                "file:///workspace/Base.php",
                "<?php namespace App; class Base { public function make(): \\Closure { return fn() => 1; } }",
            ),
            source(
                "file:///workspace/use.php",
                "<?php namespace App; function f(Base $b) { $b->make()(); (new Base())->make()(); }",
            ),
        ])
        .unwrap();

    let calls = &document(&batch, "/use.php").calls;
    for expression in ["$b->make()", "(new Base)->make()"] {
        let call = calls
            .iter()
            .find(|call| call.expression == expression)
            .unwrap_or_else(|| panic!("no call recorded for `{expression}`: {calls:?}"));
        assert_eq!(call.kind, CallKind::Function, "{expression}");
        assert_eq!(call.resolved_symbol, None, "{expression}");
    }
    assert!(calls.iter().any(|call| call.kind == CallKind::Method
        && call.resolved_symbol.as_deref() == Some("App\\Base::make")));
}

#[test]
fn a_comment_names_a_method_or_a_property() {
    let batch = SemanticExporter::new("/workspace")
        .export([source(
            "file:///workspace/see.php",
            "<?php
class Order { public int $total = 0; public function total(): int { return 0; } }
/**
 * @see Order::total()
 * @see Order::$total
 */
function show(): void {}
",
        )])
        .unwrap();

    let kinds: Vec<OccurrenceKind> = document(&batch, "/see.php")
        .occurrences
        .iter()
        .filter(|occurrence| occurrence.name == "total" && !occurrence.is_definition)
        .map(|occurrence| occurrence.kind)
        .collect();
    assert_eq!(kinds, [OccurrenceKind::Method, OccurrenceKind::Property]);
}
