//! Twig template names, from the templates a Symfony project holds to the
//! controllers, emails, and other templates that name them.
use crate::common::{definition_lines, message_text, reference_lines};

use crate::common::{
    completion_labels, create_psr4_workspace, find_action, get_code_actions_in_range,
    offset_position, open_document, position_in, uri_for,
};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "symfony/framework-bundle": "^7.3" },
    "autoload": { "psr-4": {
        "App\\": "src/",
        "Symfony\\Bundle\\FrameworkBundle\\": "stubs/framework-bundle/",
        "Symfony\\Bridge\\Twig\\": "stubs/twig-bridge/",
        "Twig\\": "stubs/twig/"
    } }
}"#;

/// Just enough of the framework for the type engine to tell what renders a
/// template from any other receiver.
const STUBS: &[(&str, &str)] = &[
    (
        "stubs/framework-bundle/Controller/AbstractController.php",
        "<?php\nnamespace Symfony\\Bundle\\FrameworkBundle\\Controller;\nabstract class AbstractController {\n    protected function render(string $view, array $parameters = []): object {}\n    protected function renderView(string $view, array $parameters = []): string {}\n}\n",
    ),
    (
        "stubs/twig-bridge/Attribute/Template.php",
        "<?php\nnamespace Symfony\\Bridge\\Twig\\Attribute;\n#[\\Attribute]\nclass Template {\n    public function __construct(public string $template, public ?array $vars = null) {}\n}\n",
    ),
    (
        "stubs/twig-bridge/Mime/TemplatedEmail.php",
        "<?php\nnamespace Symfony\\Bridge\\Twig\\Mime;\nclass TemplatedEmail {\n    public function htmlTemplate(?string $template): static {}\n    public function textTemplate(?string $template): static {}\n}\n",
    ),
    (
        "stubs/twig/Environment.php",
        "<?php\nnamespace Twig;\nclass Environment {\n    public function render($name, array $context = []): string {}\n}\n",
    ),
];

const BASE_TWIG: &str = "<main>{% block body %}{% endblock %}</main>\n";
const CARD_TWIG: &str = "<article>Card</article>\n";
const PAGE_TWIG: &str = "{% extends 'base.html.twig' %}
{% block body %}
  {% include 'partials/card.html.twig' %}
{% endblock %}
";

const CONTROLLER_PHP: &str = r#"<?php
namespace App\Controller;

use Symfony\Bridge\Twig\Attribute\Template;
use Symfony\Bridge\Twig\Mime\TemplatedEmail;
use Symfony\Bundle\FrameworkBundle\Controller\AbstractController;
use Twig\Environment;

final class PageController extends AbstractController
{
    public function show(Environment $twig, \ArrayObject $other): object
    {
        $twig->render('partials/card.html.twig');
        $other->offsetGet('page.html.twig');
        (new TemplatedEmail())->htmlTemplate('partials/card.html.twig');
        return $this->render('page.html.twig');
    }

    #[Template('page.html.twig')]
    public function attribute(): array
    {
        return [];
    }
}
"#;

/// A workspace holding the stubs and `files`, every one of them open.
async fn workspace(files: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let all: Vec<(&str, &str)> = STUBS.iter().chain(files).copied().collect();
    let (backend, dir) = create_psr4_workspace(COMPOSER, &all);
    for (path, content) in files {
        let language = if path.ends_with(".php") {
            "php"
        } else {
            "twig"
        };
        open_document(&backend, &uri_for(&dir, path), language, content).await;
    }
    (backend, dir)
}

fn page_workspace() -> [(&'static str, &'static str); 4] {
    [
        ("templates/base.html.twig", BASE_TWIG),
        ("templates/partials/card.html.twig", CARD_TWIG),
        ("templates/page.html.twig", PAGE_TWIG),
        ("src/Controller/PageController.php", CONTROLLER_PHP),
    ]
}

#[tokio::test]
async fn template_names_go_to_their_files() {
    let (backend, dir) = workspace(&page_workspace()).await;
    let controller = uri_for(&dir, "src/Controller/PageController.php");
    let page = uri_for(&dir, "templates/page.html.twig");
    let card = uri_for(&dir, "templates/partials/card.html.twig");
    let base = uri_for(&dir, "templates/base.html.twig");

    for (uri, content, needle, expected) in [
        (&controller, CONTROLLER_PHP, "render('page", &page),
        (&controller, CONTROLLER_PHP, "Template('page", &page),
        (&controller, CONTROLLER_PHP, "render('partials", &card),
        (&controller, CONTROLLER_PHP, "htmlTemplate('partials", &card),
        (&page, PAGE_TWIG, "extends 'base", &base),
        (&page, PAGE_TWIG, "include 'partials", &card),
    ] {
        let inside = needle.find('\'').unwrap() + 2;
        let found = definition_lines(&backend, uri, position_in(content, needle, inside)).await;
        assert_eq!(found, vec![(expected.clone(), 0)], "for {needle}");
    }

    // `offsetGet()` on something that renders nothing names nothing.
    let found = definition_lines(
        &backend,
        &controller,
        position_in(CONTROLLER_PHP, "offsetGet('page", 12),
    )
    .await;
    assert!(found.is_empty(), "{found:?}");
}

#[tokio::test]
async fn references_reach_php_and_twig() {
    let (backend, dir) = workspace(&page_workspace()).await;
    let controller = uri_for(&dir, "src/Controller/PageController.php");
    let page = uri_for(&dir, "templates/page.html.twig");
    let card = uri_for(&dir, "templates/partials/card.html.twig");

    let found = reference_lines(&backend, &page, position_in(PAGE_TWIG, "'partials/card", 3)).await;
    let mut expected = vec![
        (card.clone(), 0),
        (controller.clone(), 12),
        (controller.clone(), 14),
        (page.clone(), 2),
    ];
    expected.sort();
    assert_eq!(found, expected);
}

#[tokio::test]
async fn a_bundle_override_is_named_by_the_bundle_namespace() {
    let consumer = "{% include '@Acme/widget.html.twig' %}\n";
    let (backend, dir) = workspace(&[
        (
            "templates/bundles/AcmeBundle/widget.html.twig",
            "<div>Widget</div>\n",
        ),
        ("templates/consumer.html.twig", consumer),
    ])
    .await;
    let found = definition_lines(
        &backend,
        &uri_for(&dir, "templates/consumer.html.twig"),
        position_in(consumer, "@Acme", 3),
    )
    .await;
    assert_eq!(
        found,
        vec![(
            uri_for(&dir, "templates/bundles/AcmeBundle/widget.html.twig"),
            0
        )]
    );
}

/// Two installed bundles: one laid out the modern way, with its templates
/// beside its `src/`, and one that keeps them under `Resources/views/`.
const BUNDLES: &[(&str, &str)] = &[
    (
        "vendor/composer/installed.json",
        r#"{ "packages": [ {
    "name": "acme/shop-bundle",
    "install-path": "../acme/shop-bundle",
    "autoload": { "psr-4": { "Acme\\ShopBundle\\": "src/" } }
}, {
    "name": "acme/legacy-bundle",
    "install-path": "../acme/legacy-bundle",
    "autoload": { "psr-4": { "Acme\\LegacyBundle\\": "" } }
} ] }"#,
    ),
    (
        "vendor/acme/shop-bundle/src/AcmeShopBundle.php",
        "<?php\nnamespace Acme\\ShopBundle;\nfinal class AcmeShopBundle {}\n",
    ),
    (
        "vendor/acme/shop-bundle/templates/layout.html.twig",
        "<main>{% block body %}{% endblock %}</main>\n",
    ),
    (
        "vendor/acme/shop-bundle/templates/cart/show.html.twig",
        "<div>Cart</div>\n",
    ),
    (
        "vendor/acme/legacy-bundle/LegacyBundle.php",
        "<?php\nnamespace Acme\\LegacyBundle;\nfinal class LegacyBundle {}\n",
    ),
    (
        "vendor/acme/legacy-bundle/Resources/views/panel.html.twig",
        "<aside>Panel</aside>\n",
    ),
];

#[tokio::test]
async fn a_bundles_own_templates_are_named_by_its_namespace() {
    let controller = r#"<?php
namespace App\Controller;

use Symfony\Bundle\FrameworkBundle\Controller\AbstractController;

final class ShopController extends AbstractController
{
    public function show(): object
    {
        $this->render('@AcmeShop/cart/show.html.twig');
        $this->render('@AcmeShop/layout.html.twig');
        $this->render('@Legacy/panel.html.twig');
        return $this->render('@AcmeShop/');
    }
}
"#;
    let layout_override = "{% extends '@!AcmeShop/layout.html.twig' %}\n";
    let dir = tempfile::tempdir().unwrap();
    let files: Vec<(&str, &str)> = STUBS
        .iter()
        .chain(BUNDLES)
        .copied()
        .chain([
            ("composer.json", COMPOSER),
            ("templates/base.html.twig", BASE_TWIG),
            (
                "templates/bundles/AcmeShopBundle/layout.html.twig",
                layout_override,
            ),
            ("src/Controller/ShopController.php", controller),
        ])
        .collect();
    for (path, content) in &files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(&full, content).unwrap();
    }
    let backend = Backend::new_test();
    crate::common::initialize_with_options(&backend, dir.path(), None).await;
    let controller_uri = uri_for(&dir, "src/Controller/ShopController.php");
    open_document(&backend, &controller_uri, "php", controller).await;
    let override_uri = uri_for(&dir, "templates/bundles/AcmeShopBundle/layout.html.twig");
    open_document(&backend, &override_uri, "twig", layout_override).await;
    let installed = |path: &str| {
        Uri::from_file_path(dunce::canonicalize(dir.path().join(path)).unwrap()).unwrap()
    };

    for (uri, content, needle, expected) in [
        (
            &controller_uri,
            controller,
            "render('@AcmeShop/cart",
            installed("vendor/acme/shop-bundle/templates/cart/show.html.twig"),
        ),
        (
            &controller_uri,
            controller,
            "render('@Legacy",
            installed("vendor/acme/legacy-bundle/Resources/views/panel.html.twig"),
        ),
        // The application's override is what Twig loads by the name.
        (
            &controller_uri,
            controller,
            "render('@AcmeShop/layout",
            override_uri.clone(),
        ),
        // `@!` names the bundle's own template, past the override.
        (
            &override_uri,
            layout_override,
            "extends '@!AcmeShop",
            installed("vendor/acme/shop-bundle/templates/layout.html.twig"),
        ),
    ] {
        let inside = needle.find('\'').unwrap() + 3;
        let found = definition_lines(&backend, uri, position_in(content, needle, inside)).await;
        assert_eq!(found, vec![(expected, 0)], "for {needle}");
    }

    let labels = completion_labels(
        &backend,
        &controller_uri,
        position_in(controller, "render('@AcmeShop/')", 18),
    )
    .await;
    assert_eq!(
        labels,
        vec![
            "@AcmeShop/cart/show.html.twig".to_string(),
            "@AcmeShop/layout.html.twig".to_string(),
        ]
    );
}

#[tokio::test]
async fn template_names_complete_in_php_and_twig() {
    let consumer = r#"<?php
namespace App\Controller;

use Symfony\Bridge\Twig\Attribute\Template;
use Symfony\Bundle\FrameworkBundle\Controller\AbstractController;

final class ListController extends AbstractController
{
    #[Template('pa')]
    public function list(\ArrayObject $other): object
    {
        $other->offsetGet('pa');
        return $this->render('pa');
    }
}
"#;
    let twig = "{% include 'pa' %}\n";
    let (backend, dir) = workspace(&[
        ("templates/base.html.twig", BASE_TWIG),
        ("templates/partials/card.html.twig", CARD_TWIG),
        ("templates/page.html.twig", PAGE_TWIG),
        ("src/Controller/ListController.php", consumer),
        ("templates/list.html.twig", twig),
    ])
    .await;
    let consumer_uri = uri_for(&dir, "src/Controller/ListController.php");
    let twig_uri = uri_for(&dir, "templates/list.html.twig");
    let expected = vec![
        "page.html.twig".to_string(),
        "partials/card.html.twig".to_string(),
    ];

    for needle in ["render('pa'", "Template('pa'"] {
        let inside = needle.len() - 1;
        let labels = completion_labels(
            &backend,
            &consumer_uri,
            position_in(consumer, needle, inside),
        )
        .await;
        assert_eq!(labels, expected, "for {needle}");
    }

    let labels = completion_labels(
        &backend,
        &consumer_uri,
        position_in(consumer, "offsetGet('pa'", 13),
    )
    .await;
    assert!(
        !labels.contains(&"page.html.twig".to_string()),
        "{labels:?}"
    );

    let labels = completion_labels(&backend, &twig_uri, position_in(twig, "'pa'", 3)).await;
    assert_eq!(labels, expected);
}

const MISSING_PHP: &str = r#"<?php
namespace App\Controller;

use Symfony\Bundle\FrameworkBundle\Controller\AbstractController;

final class MissingController extends AbstractController
{
    public function show(): object
    {
        $this->renderView('page.html.twig');
        $this->renderView('@Vendor/external.html.twig');
        return $this->render('missing/page.html.twig');
    }
}
"#;

#[tokio::test]
async fn only_missing_project_templates_are_reported() {
    let (backend, dir) = workspace(&[
        ("templates/page.html.twig", PAGE_TWIG),
        ("src/Controller/MissingController.php", MISSING_PHP),
    ])
    .await;
    let uri = uri_for(&dir, "src/Controller/MissingController.php");

    let mut diagnostics = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), MISSING_PHP, &mut diagnostics);
    let reported: Vec<String> = diagnostics
        .iter()
        .filter(|diagnostic| {
            matches!(
                &diagnostic.code,
                Some(Code::String(code)) if code == "invalid_twig_template"
            )
        })
        .map(|diagnostic| message_text(&diagnostic.message).to_string())
        .collect();
    assert_eq!(
        reported,
        vec!["Unknown template 'missing/page.html.twig'".to_string()]
    );
}

/// The `invalid_twig_template` messages a slow-diagnostics pass reports
/// for the PHP `content`.
fn php_template_problems(backend: &Backend, uri: &Uri, content: &str) -> Vec<String> {
    let mut diagnostics = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), content, &mut diagnostics);
    diagnostics
        .iter()
        .filter(|diagnostic| {
            matches!(
                &diagnostic.code,
                Some(Code::String(code)) if code == "invalid_twig_template"
            )
        })
        .map(|diagnostic| message_text(&diagnostic.message).to_string())
        .collect()
}

#[tokio::test]
async fn a_template_rendered_where_it_may_be_missing_is_not_judged() {
    let guarded = r#"<?php
namespace App\Controller;

use Symfony\Bundle\FrameworkBundle\Controller\AbstractController;
use Twig\Error\LoaderError;

final class GuardedController extends AbstractController
{
    public function show(): object
    {
        try {
            return $this->render('optional/banner.html.twig');
        } catch (LoaderError) {
            return $this->render('missing/fallback.html.twig');
        }
    }
}
"#;
    let test = r#"<?php
namespace App\Tests;

use Twig\Environment;
use Twig\Loader\ArrayLoader;

final class TwigTest
{
    public function testRender(Environment $app): void
    {
        $twig = new Environment(new ArrayLoader(['inline.html.twig' => 'x']));
        $twig->render('inline.html.twig');
        $app->render('missing/app.html.twig');
    }
}
"#;
    let (backend, dir) = workspace(&[
        ("templates/page.html.twig", PAGE_TWIG),
        ("stubs/twig/Error/LoaderError.php", "<?php\nnamespace Twig\\Error;\nclass LoaderError extends \\Exception {}\n"),
        ("stubs/twig/Loader/ArrayLoader.php", "<?php\nnamespace Twig\\Loader;\nclass ArrayLoader {\n    public function __construct(array $templates = []) {}\n}\n"),
        ("src/Controller/GuardedController.php", guarded),
        ("src/Tests/TwigTest.php", test),
    ])
    .await;

    // The fallback is outside the `try`.
    let uri = uri_for(&dir, "src/Controller/GuardedController.php");
    assert_eq!(
        php_template_problems(&backend, &uri, guarded),
        vec!["Unknown template 'missing/fallback.html.twig'".to_string()]
    );
    // An environment the file builds has its own templates, but one handed
    // in is the application's.
    let uri = uri_for(&dir, "src/Tests/TwigTest.php");
    assert_eq!(
        php_template_problems(&backend, &uri, test),
        vec!["Unknown template 'missing/app.html.twig'".to_string()]
    );
}

#[tokio::test]
async fn a_project_twig_loader_leaves_template_names_unjudged() {
    let loader = r#"<?php
namespace App\Twig;

final class DatabaseLoader implements \Twig\Loader\LoaderInterface
{
}
"#;
    let (backend, dir) = workspace(&[
        ("templates/page.html.twig", PAGE_TWIG),
        ("src/Controller/MissingController.php", MISSING_PHP),
        ("src/Twig/DatabaseLoader.php", loader),
    ])
    .await;
    let uri = uri_for(&dir, "src/Controller/MissingController.php");
    assert!(php_template_problems(&backend, &uri, MISSING_PHP).is_empty());

    // A service tagged as a loader is one too.
    let services = "services:\n    app.db_loader:\n        class: App\\Twig\\Db\n        tags: ['twig.loader']\n";
    let (backend, dir) = workspace(&[
        ("templates/page.html.twig", PAGE_TWIG),
        ("src/Controller/MissingController.php", MISSING_PHP),
        ("config/services.yaml", services),
    ])
    .await;
    let uri = uri_for(&dir, "src/Controller/MissingController.php");
    assert!(php_template_problems(&backend, &uri, MISSING_PHP).is_empty());
}

#[tokio::test]
async fn a_missing_template_can_be_created() {
    let (backend, dir) = workspace(&[
        ("templates/page.html.twig", PAGE_TWIG),
        ("src/Controller/MissingController.php", MISSING_PHP),
    ])
    .await;
    let uri = uri_for(&dir, "src/Controller/MissingController.php");
    let line = position_in(MISSING_PHP, "missing/page", 0).line;

    let actions = get_code_actions_in_range(
        &backend,
        uri.as_str(),
        MISSING_PHP,
        Range::new(Position::new(line, 0), Position::new(line, 200)),
    );
    let action = find_action(&actions, "Create missing template 'missing/page.html.twig'")
        .expect("should offer to create the template");
    let Some(ops) = action
        .edit
        .as_ref()
        .and_then(|edit| edit.document_changes.as_ref())
    else {
        panic!("expected resource operations");
    };
    match &ops[0] {
        DocumentChange::CreateFile(create) => assert_eq!(
            create.uri.to_file_path().unwrap(),
            dir.path().join("templates/missing/page.html.twig")
        ),
        _ => panic!("expected a CreateFile operation"),
    }

    // A template that exists, and a bundle's, are not offered.
    for needle in ["'page.html.twig'", "@Vendor"] {
        let line = position_in(MISSING_PHP, needle, 0).line;
        let actions = get_code_actions_in_range(
            &backend,
            uri.as_str(),
            MISSING_PHP,
            Range::new(Position::new(line, 0), Position::new(line, 200)),
        );
        assert!(
            find_action(&actions, "Create missing template").is_none(),
            "for {needle}"
        );
    }
}

const BROKEN_TWIG: &str = "{% extends 'base.html.twig' %}
{% block body %}
  {% include 'partials/crad.html.twig' %}
  {% include 'partials/optional.html.twig' ignore missing %}
  {% include '@Vendor/external.html.twig' %}
{% endblock %}
";

/// The `invalid_twig_template` messages reported in the template at
/// `uri`, with the line each is on.
fn template_problems(backend: &Backend, uri: &Uri, content: &str) -> Vec<(String, u32)> {
    let mut diagnostics = Vec::new();
    backend.collect_template_diagnostics(uri.as_str(), content, &mut diagnostics);
    diagnostics
        .iter()
        .filter(|diagnostic| {
            matches!(
                &diagnostic.code,
                Some(Code::String(code)) if code == "invalid_twig_template"
            )
        })
        .map(|diagnostic| {
            (
                message_text(&diagnostic.message).to_string(),
                diagnostic.range.start.line,
            )
        })
        .collect()
}

#[tokio::test]
async fn missing_templates_a_template_names_are_reported() {
    let (backend, dir) = workspace(&[
        ("templates/base.html.twig", BASE_TWIG),
        ("templates/partials/card.html.twig", CARD_TWIG),
        ("templates/broken.html.twig", BROKEN_TWIG),
    ])
    .await;
    let uri = uri_for(&dir, "templates/broken.html.twig");

    assert_eq!(
        template_problems(&backend, &uri, BROKEN_TWIG),
        vec![("Unknown template 'partials/crad.html.twig'".to_string(), 2)]
    );

    // A template that names only what exists has nothing to report.
    let page = uri_for(&dir, "templates/base.html.twig");
    assert!(template_problems(&backend, &page, BASE_TWIG).is_empty());
}

#[tokio::test]
async fn a_missing_template_a_template_names_can_be_fixed() {
    let (backend, dir) = workspace(&[
        ("templates/base.html.twig", BASE_TWIG),
        ("templates/partials/card.html.twig", CARD_TWIG),
        ("templates/broken.html.twig", BROKEN_TWIG),
    ])
    .await;
    let uri = uri_for(&dir, "templates/broken.html.twig");
    let at = position_in(BROKEN_TWIG, "partials/crad", 0);

    let actions = get_code_actions_in_range(
        &backend,
        uri.as_str(),
        BROKEN_TWIG,
        Range::new(Position::new(at.line, 0), Position::new(at.line, 200)),
    );
    let change = find_action(&actions, "Change to 'partials/card.html.twig'")
        .expect("should offer the close name");
    let edits = change
        .edit
        .as_ref()
        .and_then(|edit| edit.changes.as_ref())
        .and_then(|changes| changes.get(&uri))
        .expect("an edit to the template");
    assert_eq!(edits[0].new_text, "partials/card.html.twig");
    assert_eq!(edits[0].range.start, at);

    let create = find_action(
        &actions,
        "Create missing template 'partials/crad.html.twig'",
    )
    .expect("should offer to create the template");
    let Some(ops) = create
        .edit
        .as_ref()
        .and_then(|edit| edit.document_changes.as_ref())
    else {
        panic!("expected resource operations");
    };
    match &ops[0] {
        DocumentChange::CreateFile(create) => assert_eq!(
            create.uri.to_file_path().unwrap(),
            dir.path().join("templates/partials/crad.html.twig")
        ),
        _ => panic!("expected a CreateFile operation"),
    }
}

#[tokio::test]
async fn a_close_template_name_is_offered() {
    const TYPO_PHP: &str = "<?php\nnamespace App\\Controller;\n\nuse Symfony\\Bundle\\FrameworkBundle\\Controller\\AbstractController;\n\nfinal class TypoController extends AbstractController\n{\n    public function show(): object\n    {\n        return $this->render('blog/shw.html.twig');\n    }\n}\n";
    let (backend, dir) = workspace(&[
        ("templates/page.html.twig", PAGE_TWIG),
        ("templates/blog/show.html.twig", CARD_TWIG),
        ("src/Controller/TypoController.php", TYPO_PHP),
    ])
    .await;
    let uri = uri_for(&dir, "src/Controller/TypoController.php");
    let at = position_in(TYPO_PHP, "blog/shw", 0);

    let actions = get_code_actions_in_range(
        &backend,
        uri.as_str(),
        TYPO_PHP,
        Range::new(Position::new(at.line, 0), Position::new(at.line, 200)),
    );
    let change = find_action(&actions, "Change to 'blog/show.html.twig'")
        .expect("should offer the close name");
    let edits = change
        .edit
        .as_ref()
        .and_then(|edit| edit.changes.as_ref())
        .and_then(|changes| changes.get(&uri))
        .expect("an edit to the controller");
    assert_eq!(edits[0].new_text, "blog/show.html.twig");
    assert_eq!(edits[0].range.start, at);
}

/// A Twig template or a YAML file belongs to another extension: PHPantom
/// answers there for the names it reads and formats the template, and leaves
/// highlighting, outline, folding, and the rest to that extension.
#[tokio::test]
async fn resource_documents_answer_only_for_the_names_they_hold() {
    const SERVICES_YAML: &str =
        "services:\n    app.mailer:\n        class: App\\Controller\\PageController\n";
    let (backend, dir) = workspace(&page_workspace()).await;
    let services = uri_for(&dir, "config/services.yaml");
    open_document(&backend, &services, "yaml", SERVICES_YAML).await;
    let page = uri_for(&dir, "templates/page.html.twig");
    let controller = uri_for(&dir, "src/Controller/PageController.php");

    // What the server owns there still answers.
    let found =
        definition_lines(&backend, &page, position_in(PAGE_TWIG, "extends 'base", 10)).await;
    assert_eq!(found, vec![(uri_for(&dir, "templates/base.html.twig"), 0)]);

    for (uri, content, is_formatted) in
        [(&page, PAGE_TWIG, true), (&services, SERVICES_YAML, false)]
    {
        let document = TextDocumentIdentifier { uri: uri.clone() };
        let at = TextDocumentPositionParams {
            text_document: document.clone(),
            position: Position::new(1, 3),
        };
        let whole = Range::new(Position::new(0, 0), offset_position(content, content.len()));
        let options = FormattingOptions {
            tab_size: 4,
            insert_spaces: true,
            ..FormattingOptions::default()
        };

        let semantic_tokens = backend
            .semantic_tokens_full(SemanticTokensParams {
                text_document: document.clone(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .unwrap();
        assert!(semantic_tokens.is_none(), "semantic tokens in {uri:?}");

        let formatting = backend
            .formatting(DocumentFormattingParams {
                text_document: document.clone(),
                options,
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .unwrap();
        assert_eq!(formatting.is_some(), is_formatted, "formatting in {uri:?}");

        let range_formatting = backend
            .range_formatting(DocumentRangeFormattingParams {
                text_document: document.clone(),
                range: whole,
                options,
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .unwrap();
        assert_eq!(
            range_formatting.is_some(),
            is_formatted,
            "range formatting in {uri:?}"
        );

        let folding = backend
            .folding_range(FoldingRangeParams {
                text_document: document.clone(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .unwrap();
        assert!(folding.is_none(), "folding in {uri:?}");

        let symbols = backend
            .document_symbol(DocumentSymbolParams {
                text_document: document.clone(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .unwrap();
        assert!(symbols.is_none(), "document symbols in {uri:?}");

        let hints = backend
            .inlay_hint(InlayHintParams {
                text_document: document.clone(),
                range: whole,
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .unwrap();
        assert!(hints.is_none(), "inlay hints in {uri:?}");

        let lenses = backend
            .code_lens(CodeLensParams {
                text_document: document.clone(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .unwrap();
        assert!(lenses.is_none(), "code lenses in {uri:?}");

        let links = backend
            .document_link(DocumentLinkParams {
                text_document: document.clone(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .unwrap();
        assert!(links.is_none(), "document links in {uri:?}");

        let selection = backend
            .selection_range(SelectionRangeParams {
                text_document: document.clone(),
                positions: vec![at.position],
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .unwrap();
        assert!(selection.is_none(), "selection ranges in {uri:?}");

        let signature = backend
            .signature_help(SignatureHelpParams {
                text_document_position_params: at.clone(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                context: None,
            })
            .await
            .unwrap();
        assert!(signature.is_none(), "signature help in {uri:?}");

        let highlights = backend
            .document_highlight(DocumentHighlightParams {
                text_document_position_params: at.clone(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .unwrap();
        assert!(highlights.is_none(), "highlights in {uri:?}");

        let actions = backend
            .code_action(CodeActionParams {
                text_document: document,
                range: whole,
                context: CodeActionContext::default(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .unwrap();
        assert!(actions.is_none(), "code actions in {uri:?}: {actions:?}");
    }

    // A PHP file is still highlighted and folded.
    let php = TextDocumentIdentifier {
        uri: controller.clone(),
    };
    let semantic_tokens = backend
        .semantic_tokens_full(SemanticTokensParams {
            text_document: php.clone(),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap();
    assert!(semantic_tokens.is_some());
    let folding = backend
        .folding_range(FoldingRangeParams {
            text_document: php,
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap();
    assert!(folding.is_some());
}
