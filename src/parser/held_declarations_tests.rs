use std::sync::Arc;

use crate::Backend;
use crate::resolution::DefineSearch;

const URI: &str = "file:///order.php";
const ORDER: &str = "<?php\nnamespace App;\nclass Order {}\n";

/// A backend with `texts` typed one after the other into an open file.
fn typed(texts: &[&str]) -> Backend {
    let backend = Backend::new_test();
    for text in texts {
        edit(&backend, text);
    }
    backend
}

fn edit(backend: &Backend, text: &str) {
    let buffer = Arc::new(text.to_string());
    let mut open = backend.open_files.write();
    open.insert(URI.to_string(), buffer);
    drop(open);
    backend.update_ast(URI, text);
}

fn knows(backend: &Backend, class: &str) -> bool {
    backend.find_or_load_class(class).is_some()
}

#[test]
fn a_class_stays_known_while_its_file_is_half_typed() {
    for broken in [
        "<?php\nnamespace App;\n/**\nclass Order {}\n",
        "<?php\nnamespace App;\n/*\nclass Order {}\n",
        "<?php\nnamespace App;\n#[\nclass Order {}\n",
        "<?php\nnamespace App;\n$a = 'x;\nclass Order {}\n",
        "<?php\nnamespace App;\n$a = \"x;\nclass Order {}\n",
        "<?php\nnamespace App;\n$a = <<<X\nclass Order {}\n",
        "<?php\nnamespace\nclass Order {}\n",
        "<?php\nnamespace ;\nclass Order {}\n",
        "<?php\nnamespace Ap\nclass Order {}\n",
        "<?php\nnamespace App\\Mo\nclass Order {}\n",
        "<?php\nnamespace App;\nclass {}\n",
        "<?php\nnamespace App;\nclass extends Base {}\n",
        "<?php\nnamespace App;\nclass Order\n",
        "<?php\nnamespace App;\nclass Order extends {}\n",
    ] {
        // Twice: what is held has to outlast the next keystroke too.
        let backend = typed(&[ORDER, broken, &format!("{broken} ")]);
        assert!(knows(&backend, "App\\Order"), "{broken:?}");
        let in_file = backend.shared_classes_for_uri(URI).unwrap();
        assert!(
            in_file.iter().all(|class| class.fqn() != "App\\Order"),
            "{broken:?}"
        );

        edit(&backend, &ORDER.replace("Order", "Invoice"));
        assert!(!knows(&backend, "App\\Order"), "renamed after {broken:?}");
        assert!(knows(&backend, "App\\Invoice"), "{broken:?}");
        assert!(backend.symbols.held_classes.read().is_empty());
    }
}

#[test]
fn a_class_given_up_in_a_broken_file_is_not_held() {
    let two = "<?php\nnamespace App;\nclass Order {}\nclass Cart { function f() {} }\n";
    let broken = |text: &str| text.replace("f() {}", "f() { $a-> }");
    for (what, text) in [
        ("renamed", broken(two).replace("Order", "Invoice")),
        ("deleted", broken(two).replace("class Order {}\n", "")),
        ("moved", broken(two).replace("App;", "Shop;")),
        (
            "replaced by an anonymous one",
            broken(two).replace("class Order {}", "$a = new class {};"),
        ),
    ] {
        let backend = typed(&[two, &text]);
        assert!(!knows(&backend, "App\\Order"), "{what}");
    }
}

/// The spelling of a name is not its identity.
#[test]
fn a_class_respelled_in_a_broken_file_is_one_class() {
    let respelled = "<?php\nnamespace App;\nclass ORDER { function f() { $a-> } }\n";
    let backend = typed(&[ORDER, respelled]);
    assert!(backend.symbols.held_classes.read().is_empty());
    assert!(knows(&backend, "App\\ORDER"));
}

#[test]
fn functions_and_constants_stay_known_while_their_file_is_half_typed() {
    let text = "<?php\nfunction total() {}\nconst RATE = 1;\ndefine('TAX', 2);\n";
    let backend = typed(&[text]);
    let known = |backend: &Backend| {
        let constant = |name: &str| {
            backend
                .find_or_load_define(&[name], DefineSearch::Exhaustive, |_| ())
                .is_some()
        };
        [
            backend.find_or_load_function(&["total"]).is_some(),
            constant("RATE"),
            constant("TAX"),
        ]
    };
    assert_eq!(known(&backend), [true; 3]);

    let broken = text.replace("<?php\n", "<?php\n/**\n");
    edit(&backend, &broken);
    edit(&backend, &format!("{broken} "));
    assert_eq!(known(&backend), [true; 3]);
    let total = backend.find_or_load_function(&["total"]).unwrap();
    assert_eq!(total.name_offset as usize, broken.find("total").unwrap());

    edit(&backend, "<?php\n");
    assert_eq!(known(&backend), [false; 3]);
}

#[test]
fn a_held_class_is_found_where_the_text_has_it() {
    let backend = typed(&[ORDER, "<?php\nnamespace App;\n\n\n/**\nclass Order {}\n"]);
    let at = backend.class_declaration_location("App\\Order").unwrap();
    assert_eq!((at.range.start.line, at.range.start.character), (5, 0));
}
