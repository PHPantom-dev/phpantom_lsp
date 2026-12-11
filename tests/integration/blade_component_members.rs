//! What a component tag passes and fills: its attributes, its named slots,
//! the component `<x-dynamic-component>` names, and the directives and
//! includes written around it. Each is HTML (or a directive the
//! preprocessor lowers to a marker), so navigation, hover, completion and
//! the quick fix that declares a missing prop read the template's source.

#[cfg(test)]
mod tests {
    use crate::common::{
        ILLUMINATE_COMPONENT_STUB, code_actions_via_server, completion_response,
        create_psr4_workspace, goto_definition_at, hover_text_at, open_document, open_php,
        response_labels, split_cursor, workspace_uri,
    };
    use phpantom_lsp::Backend;
    use tower_lsp_server::LanguageServer;
    use tower_lsp_server::gen_lsp_types::*;

    const COMPOSER: &str = r#"{
        "require": { "laravel/framework": "^11.0" },
        "autoload": { "psr-4": { "App\\": "app/", "Illuminate\\": "stubs/Illuminate/" } }
    }"#;

    const PROVIDERS_PHP: &str =
        "<?php\nreturn [\n    App\\Providers\\AppServiceProvider::class,\n];\n";

    const PROVIDER: &str = r#"<?php
namespace App\Providers;

use Illuminate\Support\Facades\Blade;

class AppServiceProvider
{
    public function boot(): void
    {
        Blade::directive('datetime', function ($expression) {
            return "<?php echo ($expression); ?>";
        });

        Blade::if('admin', function () {
            return true;
        });
    }
}
"#;

    const CARD: &str = r#"<?php
namespace App\View\Components;

use Illuminate\View\Component;

class Card extends Component
{
    public function __construct(public string $title, public int $size = 32)
    {
    }

    public function render()
    {
        return view('cards.card');
    }
}
"#;

    const DIVIDER: &str = r#"<?php
namespace App\View\Components;

use Illuminate\View\Component;

class Divider extends Component
{
    public function render()
    {
        return '';
    }
}
"#;

    const CARD_VIEW: &str = "<div>{{ $heading }}</div>\n<p>{{ $title }}</p>\n{{ $footer ?? '' }}\n";

    const BADGE_VIEW: &str =
        "@props(['status', 'tone' => 'info'])\n<span>{{ $status }} {{ $label }}</span>\n";

    const PAGE: &str = "resources/views/page.blade.php";

    /// A Laravel project with a class component (`<x-card>`), a class
    /// component without a constructor (`<x-divider>`), two anonymous ones
    /// (`<x-badge>`, `<x-plain>`), a menu whose item reads `@aware`, and a
    /// provider registering custom directives, with `page.blade.php`
    /// holding `template` (its `§` marking the cursor).
    async fn start(template: &str) -> (Backend, tempfile::TempDir, Uri, Position) {
        start_with(template, &[]).await
    }

    async fn start_with(
        template: &str,
        extra: &[(&str, &str)],
    ) -> (Backend, tempfile::TempDir, Uri, Position) {
        let (text, position) = split_cursor(template);
        let mut files = vec![
            (
                "stubs/Illuminate/View/Component.php",
                ILLUMINATE_COMPONENT_STUB,
            ),
            ("bootstrap/providers.php", PROVIDERS_PHP),
            ("app/Providers/AppServiceProvider.php", PROVIDER),
            ("app/View/Components/Card.php", CARD),
            ("app/View/Components/Divider.php", DIVIDER),
            ("resources/views/cards/card.blade.php", CARD_VIEW),
            ("resources/views/components/badge.blade.php", BADGE_VIEW),
            (
                "resources/views/components/plain.blade.php",
                "<div>{{ $slot }}</div>\n",
            ),
            (
                "resources/views/partials/sidebar.blade.php",
                "<aside></aside>\n",
            ),
            (PAGE, text.as_str()),
        ];
        files.extend_from_slice(extra);
        let (backend, dir) = create_psr4_workspace(COMPOSER, &files);
        backend.initialized(InitializedParams {}).await;
        // The view a class component renders is read from its `render()`,
        // which the index records once the file is parsed.
        open_php(
            &backend,
            &workspace_uri(&backend, "app/View/Components/Card.php"),
            CARD,
        )
        .await;
        let uri = workspace_uri(&backend, PAGE);
        open_document(&backend, &uri, "blade", &text).await;
        (backend, dir, uri, position)
    }

    /// Where go-to-definition lands: the file relative to the project
    /// root, and the line and character.
    async fn definition(
        backend: &Backend,
        dir: &tempfile::TempDir,
        uri: &Uri,
        position: Position,
    ) -> Option<(String, u32, u32)> {
        let location =
            match goto_definition_at(backend, uri, position.line, position.character).await? {
                DefinitionResponse::Definition(Definition::Location(location)) => location,
                DefinitionResponse::Definition(Definition::LocationList(locations)) => {
                    locations.into_iter().next()?
                }
                DefinitionResponse::DefinitionLinkList(links) => {
                    let link = links.into_iter().next()?;
                    Location {
                        uri: link.target_uri,
                        range: link.target_selection_range,
                    }
                }
            };
        let target = dunce::canonicalize(location.uri.to_file_path().unwrap()).unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let path = target
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        Some((
            path,
            location.range.start.line,
            location.range.start.character,
        ))
    }

    async fn labels(backend: &Backend, uri: &Uri, position: Position) -> Vec<String> {
        response_labels(
            completion_response(backend, uri, position.line, position.character, None).await,
        )
    }

    /// The titles of the quick fixes offered at `position`, with the
    /// file and text of each one's single edit.
    async fn fixes(
        backend: &Backend,
        dir: &tempfile::TempDir,
        uri: &Uri,
        position: Position,
    ) -> Vec<(String, String, TextEdit)> {
        let root = dunce::canonicalize(dir.path()).unwrap();
        code_actions_via_server(backend, uri, Range::new(position, position))
            .await
            .unwrap_or_default()
            .into_iter()
            .filter_map(|action| match action {
                CodeActionResponse::CodeAction(action) => Some(action),
                CodeActionResponse::Command(_) => None,
            })
            .filter(|action| action.title.starts_with("Add "))
            .map(|action| {
                let changes = action.edit.unwrap().changes.unwrap();
                let (target, edits) = changes.into_iter().next().unwrap();
                let path = dunce::canonicalize(target.to_file_path().unwrap()).unwrap();
                let path = path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                (action.title, path, edits.into_iter().next().unwrap())
            })
            .collect()
    }

    // ── Go-to-definition ────────────────────────────────────────────────

    #[tokio::test]
    async fn an_attribute_leads_to_the_constructor_parameter_it_fills() {
        let (backend, dir, uri, position) = start("<x-card ti§tle=\"Hi\" />\n").await;
        assert_eq!(
            definition(&backend, &dir, &uri, position).await,
            Some(("app/View/Components/Card.php".to_string(), 7, 46))
        );
    }

    #[tokio::test]
    async fn a_bound_attribute_leads_to_the_constructor_parameter_it_fills() {
        let (backend, dir, uri, position) = start("<x-card title=\"Hi\" :si§ze=\"2\" />\n").await;
        assert_eq!(
            definition(&backend, &dir, &uri, position).await,
            Some(("app/View/Components/Card.php".to_string(), 7, 65))
        );
    }

    #[tokio::test]
    async fn an_attribute_leads_to_the_props_entry_it_fills() {
        let (backend, dir, uri, position) = start("<x-badge to§ne=\"warn\" />\n").await;
        assert_eq!(
            definition(&backend, &dir, &uri, position).await,
            Some((
                "resources/views/components/badge.blade.php".to_string(),
                0,
                19
            ))
        );
    }

    /// A name the template reads without declaring is filled by the tag
    /// all the same, so the read is where it is declared.
    #[tokio::test]
    async fn an_implicit_prop_leads_to_where_the_template_reads_it() {
        let (backend, dir, uri, position) = start("<x-badge lab§el=\"New\" />\n").await;
        assert_eq!(
            definition(&backend, &dir, &uri, position).await,
            Some((
                "resources/views/components/badge.blade.php".to_string(),
                1,
                23
            ))
        );
    }

    #[tokio::test]
    async fn an_attribute_the_component_does_not_declare_leads_nowhere() {
        let (backend, dir, uri, position) = start("<x-card title=\"Hi\" cla§ss=\"a\" />\n").await;
        assert_eq!(definition(&backend, &dir, &uri, position).await, None);
    }

    #[tokio::test]
    async fn a_closing_tag_leads_to_the_component() {
        let (backend, dir, uri, position) =
            start("<x-card title=\"Hi\">\n</x-ca§rd>\n<x-badge status=\"a\">\n</x-badge>\n").await;
        assert_eq!(
            definition(&backend, &dir, &uri, position).await,
            Some(("app/View/Components/Card.php".to_string(), 5, 0))
        );
    }

    #[tokio::test]
    async fn a_named_slot_leads_to_where_the_components_view_reads_it() {
        let (backend, dir, uri, position) = start(
            "<x-card title=\"Hi\">\n    <x-slot:head§ing>Top</x-slot>\n    <x-slot name=\"foo§ter\">Bottom</x-slot>\n</x-card>\n"
                .replacen('§', "", 1)
                .as_str(),
        )
        .await;
        assert_eq!(
            definition(&backend, &dir, &uri, position).await,
            Some(("resources/views/cards/card.blade.php".to_string(), 2, 3))
        );

        let (backend, dir, uri, position) =
            start("<x-card title=\"Hi\">\n    <x-slot:head§ing>Top</x-slot>\n</x-card>\n").await;
        assert_eq!(
            definition(&backend, &dir, &uri, position).await,
            Some(("resources/views/cards/card.blade.php".to_string(), 0, 8))
        );
    }

    #[tokio::test]
    async fn a_dynamic_components_name_leads_to_the_component() {
        let (backend, dir, uri, position) =
            start("<x-dynamic-component component=\"bad§ge\" />\n").await;
        assert_eq!(
            definition(&backend, &dir, &uri, position).await,
            Some((
                "resources/views/components/badge.blade.php".to_string(),
                0,
                0
            ))
        );
    }

    #[tokio::test]
    async fn a_conditional_include_leads_to_the_view() {
        let (backend, dir, uri, position) =
            start("@includeWhen(true, 'partials.side§bar', [])\n").await;
        assert_eq!(
            definition(&backend, &dir, &uri, position)
                .await
                .map(|(path, _, _)| path),
            Some("resources/views/partials/sidebar.blade.php".to_string())
        );
    }

    #[tokio::test]
    async fn a_custom_directive_leads_to_its_registration() {
        let (backend, dir, uri, position) = start("@date§time($when)\n").await;
        assert_eq!(
            definition(&backend, &dir, &uri, position).await,
            Some(("app/Providers/AppServiceProvider.php".to_string(), 9, 26))
        );

        // Every member of a `Blade::if()` family leads to the one
        // registration Blade synthesized it from.
        let (backend, dir, uri, position) = start("@admin\nyes\n@enda§dmin\n").await;
        assert_eq!(
            definition(&backend, &dir, &uri, position).await,
            Some(("app/Providers/AppServiceProvider.php".to_string(), 13, 19))
        );
    }

    // ── Completion ─────────────────────────────────────────────────────

    #[tokio::test]
    async fn slot_names_complete_inside_the_component() {
        let (backend, _dir, uri, position) =
            start("<x-card title=\"Hi\">\n    <x-slot:§\n</x-card>\n").await;
        assert_eq!(
            labels(&backend, &uri, position).await,
            ["heading", "footer"]
        );

        let (backend, _dir, uri, position) =
            start("<x-card title=\"Hi\">\n    <x-slot name=\"§\"></x-slot>\n</x-card>\n").await;
        assert_eq!(
            labels(&backend, &uri, position).await,
            ["heading", "footer"]
        );

        // A tag in the body offers them alongside the components.
        let (backend, _dir, uri, position) =
            start("<x-card title=\"Hi\">\n    <x-§\n</x-card>\n").await;
        let offered = labels(&backend, &uri, position).await;
        assert!(
            offered.contains(&"slot:heading".to_string()) && offered.contains(&"badge".to_string()),
            "{offered:?}"
        );

        // After the component closes, it has no slots to offer.
        let (backend, _dir, uri, position) =
            start("<x-card title=\"Hi\">\n</x-card>\n<x-slot:§\n").await;
        assert!(labels(&backend, &uri, position).await.is_empty());
    }

    #[tokio::test]
    async fn a_dynamic_components_name_completes() {
        let (backend, _dir, uri, position) =
            start("<x-dynamic-component component=\"§\" />\n").await;
        let offered = labels(&backend, &uri, position).await;
        for name in ["badge", "card", "plain"] {
            assert!(offered.contains(&name.to_string()), "{name}: {offered:?}");
        }
    }

    #[tokio::test]
    async fn aware_completes_the_props_of_the_enclosing_components() {
        let item = "resources/views/components/menu/item.blade.php";
        let source = "@aware(['§'])\n<li>{{ $slot }}</li>\n";
        let (text, position) = split_cursor(source);
        let (backend, _dir, _, _) = start_with(
            "<x-badge status=\"a\">\n    <x-menu.item>Home</x-menu.item>\n</x-badge>\n§",
            &[(item, text.as_str())],
        )
        .await;
        let uri = workspace_uri(&backend, item);
        open_document(&backend, &uri, "blade", &text).await;
        assert_eq!(
            labels(&backend, &uri, position).await,
            ["status", "tone", "label"]
        );

        // Not the entries already listed, nor inside a default.
        let (text, position) = split_cursor("@aware(['tone' => 'x', '§'])\n");
        open_document(&backend, &uri, "blade", &text).await;
        assert_eq!(labels(&backend, &uri, position).await, ["status", "label"]);
        let (text, position) = split_cursor("@aware(['tone' => '§'])\n");
        open_document(&backend, &uri, "blade", &text).await;
        assert!(labels(&backend, &uri, position).await.is_empty());
    }

    // ── Hover ──────────────────────────────────────────────────────────

    #[tokio::test]
    async fn a_component_tag_hovers_with_its_class_view_and_props() {
        let (backend, _dir, uri, position) = start("<x-ca§rd title=\"Hi\" />\n").await;
        let text = hover_text_at(&backend, &uri, position.line, position.character)
            .await
            .expect("a hover");
        assert!(text.starts_with("**Component** `<x-card>`"), "{text}");
        assert!(
            text.contains("Class `\\App\\View\\Components\\Card`"),
            "{text}"
        );
        assert!(
            text.contains("resources/views/cards/card.blade.php"),
            "{text}"
        );
        assert!(text.contains("Props: `title`, `size`"), "{text}");
    }

    #[tokio::test]
    async fn an_attribute_hovers_with_what_it_fills() {
        let (backend, _dir, uri, position) = start("<x-card ti§tle=\"Hi\" />\n").await;
        let text = hover_text_at(&backend, &uri, position.line, position.character)
            .await
            .expect("a hover");
        assert!(text.starts_with("**Attribute** `title`"), "{text}");
        assert!(
            text.contains("Parameter `$title` of `\\App\\View\\Components\\Card::__construct()`"),
            "{text}"
        );

        let (backend, _dir, uri, position) = start("<x-badge to§ne=\"warn\" />\n").await;
        let text = hover_text_at(&backend, &uri, position.line, position.character)
            .await
            .expect("a hover");
        assert!(text.contains("`= 'info'`"), "{text}");
        assert!(text.contains("`@props` of `components.badge`"), "{text}");
    }

    // ── Quick fixes ────────────────────────────────────────────────────

    #[tokio::test]
    async fn an_undeclared_attribute_is_added_to_the_props() {
        let (backend, dir, uri, position) = start("<x-badge status=\"a\" si§ze=\"lg\" />\n").await;
        let found = fixes(&backend, &dir, &uri, position).await;
        assert_eq!(found.len(), 1, "{found:?}");
        let (title, path, edit) = &found[0];
        assert_eq!(title, "Add 'size' to the @props of <x-badge>");
        assert_eq!(path, "resources/views/components/badge.blade.php");
        assert_eq!(edit.new_text, ", 'size'");
        assert_eq!(
            edit.range,
            Range::new(Position::new(0, 34), Position::new(0, 34))
        );

        // A template with no `@props` gets one.
        let (backend, dir, uri, position) = start("<x-plain font-si§ze=\"lg\" />\n").await;
        let found = fixes(&backend, &dir, &uri, position).await;
        assert_eq!(found[0].0, "Add 'fontSize' to the @props of <x-plain>");
        assert_eq!(found[0].2.new_text, "@props(['fontSize'])\n\n");

        // Not for a declared prop, nor for an attribute meant for the HTML.
        for template in [
            "<x-badge sta§tus=\"a\" />\n",
            "<x-badge cla§ss=\"a\" />\n",
            "<x-badge wire:mo§del=\"a\" />\n",
        ] {
            let (backend, dir, uri, position) = start(template).await;
            assert!(
                fixes(&backend, &dir, &uri, position).await.is_empty(),
                "{template}"
            );
        }
    }

    #[tokio::test]
    async fn an_undeclared_attribute_becomes_a_constructor_parameter() {
        // After an optional parameter, the new one is optional too.
        let (backend, dir, uri, position) =
            start("<x-card title=\"Hi\" sub§title=\"x\" />\n").await;
        let found = fixes(&backend, &dir, &uri, position).await;
        assert_eq!(found.len(), 1, "{found:?}");
        let (title, path, edit) = &found[0];
        assert_eq!(title, "Add constructor parameter '$subtitle' to <x-card>");
        assert_eq!(path, "app/View/Components/Card.php");
        assert_eq!(edit.new_text, ", public ?string $subtitle = null");
        assert_eq!(
            edit.range,
            Range::new(Position::new(7, 75), Position::new(7, 75))
        );

        // A bound attribute's value is whatever its expression is.
        let (backend, dir, uri, position) = start("<x-card title=\"Hi\" :ite§ms=\"[]\" />\n").await;
        let found = fixes(&backend, &dir, &uri, position).await;
        assert_eq!(found[0].2.new_text, ", public mixed $items = null");

        // A class with no constructor gets one, before its first method.
        let (backend, dir, uri, position) = start("<x-divider lab§el=\"x\" />\n").await;
        let found = fixes(&backend, &dir, &uri, position).await;
        assert_eq!(found[0].1, "app/View/Components/Divider.php");
        assert_eq!(
            found[0].2.new_text,
            "    public function __construct(public string $label)\n    {\n    }\n\n"
        );
        assert_eq!(found[0].2.range.start, Position::new(7, 0));

        let (backend, dir, uri, position) = start("<x-card ti§tle=\"Hi\" />\n").await;
        assert!(fixes(&backend, &dir, &uri, position).await.is_empty());
    }
}
