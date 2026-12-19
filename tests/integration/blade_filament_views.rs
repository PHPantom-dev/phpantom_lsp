//! A Filament page or widget never writes its own `render()`: the one it
//! inherits renders the view its `$view` property names.  That property's
//! default is therefore a view name, and the class is the backing class of
//! the view it names.

#[cfg(test)]
mod tests {
    use crate::common::{
        LIVEWIRE_COMPONENT_STUB, blade_undefined_variables, completion_response,
        create_psr4_workspace, goto_definition_at, markup_hover_at, open_blade_template,
        open_document, open_php_at, response_labels,
    };
    use tower_lsp_server::LanguageServer;
    use tower_lsp_server::gen_lsp_types::*;

    const COMPOSER: &str = r#"{
        "require": { "laravel/framework": "^11.0" },
        "autoload": { "psr-4": {
            "App\\": "app/",
            "Filament\\": "stubs/Filament/",
            "Illuminate\\": "stubs/Illuminate/",
            "Livewire\\": "stubs/Livewire/"
        } }
    }"#;

    const BASE_PAGE_STUB: &str = "<?php\nnamespace Filament\\Pages;\n\
        use Livewire\\Component;\n\
        abstract class BasePage extends Component {\n\
        \x20   protected string $view;\n\
        \x20   public function render() { return view($this->getView()); }\n\
        \x20   public function getView(): string { return $this->view; }\n\
        }\n";

    const PAGE_STUB: &str = "<?php\nnamespace Filament\\Pages;\n\
        abstract class Page extends BasePage {}\n";

    /// Filament 3's widget, whose `$view` is static.
    const WIDGET_STUB: &str = "<?php\nnamespace Filament\\Widgets;\n\
        use Livewire\\Component;\n\
        abstract class Widget extends Component {\n\
        \x20   protected static string $view;\n\
        \x20   public function render() { return view(static::$view); }\n\
        }\n";

    const SETTINGS_PAGE: &str = "<?php\nnamespace App\\Filament\\Pages;\n\
        use Filament\\Pages\\Page;\n\
        class Settings extends Page {\n\
        \x20   protected string $view = 'filament.pages.settings';\n\
        \x20   public string $siteName = '';\n\
        \x20   public function save(): void {}\n\
        }\n";

    const SETTINGS_VIEW: &str = "{{ $siteName }} {{ $this->save() }}\n";

    fn workspace(files: &[(&str, &str)]) -> (phpantom_lsp::Backend, tempfile::TempDir) {
        let mut all = vec![
            ("stubs/Livewire/Component.php", LIVEWIRE_COMPONENT_STUB),
            ("stubs/Filament/Pages/BasePage.php", BASE_PAGE_STUB),
            ("stubs/Filament/Pages/Page.php", PAGE_STUB),
            ("stubs/Filament/Widgets/Widget.php", WIDGET_STUB),
        ];
        all.extend_from_slice(files);
        create_psr4_workspace(COMPOSER, &all)
    }

    async fn open_class(
        backend: &phpantom_lsp::Backend,
        dir: &tempfile::TempDir,
        relative: &str,
    ) -> Uri {
        let source = std::fs::read_to_string(dir.path().join(relative)).unwrap();
        open_php_at(backend, dir, relative, &source).await
    }

    /// The page's public properties are the view's variables, and `$this`
    /// is the page.
    #[tokio::test]
    async fn a_page_backs_the_view_its_view_property_names() {
        let (backend, dir) = workspace(&[
            ("app/Filament/Pages/Settings.php", SETTINGS_PAGE),
            (
                "resources/views/filament/pages/settings.blade.php",
                SETTINGS_VIEW,
            ),
        ]);
        open_class(&backend, &dir, "app/Filament/Pages/Settings.php").await;
        let uri = open_blade_template(
            &backend,
            "resources/views/filament/pages/settings.blade.php",
        )
        .await;

        let undefined = blade_undefined_variables(&backend, &uri);
        assert!(
            undefined.is_empty(),
            "the page backs its view: {undefined:?}"
        );
        let hover = markup_hover_at(&backend, &uri, 0, 26).await;
        assert!(hover.contains("save"), "$this is the page, got: {hover}");
    }

    /// Filament 3 declares `$view` static, and a widget renders it the same
    /// way a page does.
    #[tokio::test]
    async fn a_widget_with_a_static_view_property_backs_its_view() {
        let widget = "<?php\nnamespace App\\Filament\\Widgets;\n\
            use Filament\\Widgets\\Widget;\n\
            class Stats extends Widget {\n\
            \x20   protected static string $view = 'filament.widgets.stats';\n\
            \x20   public int $orders = 0;\n\
            }\n";
        let (backend, dir) = workspace(&[
            ("app/Filament/Widgets/Stats.php", widget),
            (
                "resources/views/filament/widgets/stats.blade.php",
                "{{ $orders }}\n",
            ),
        ]);
        open_class(&backend, &dir, "app/Filament/Widgets/Stats.php").await;
        let uri =
            open_blade_template(&backend, "resources/views/filament/widgets/stats.blade.php").await;

        let undefined = blade_undefined_variables(&backend, &uri);
        assert!(
            undefined.is_empty(),
            "the widget backs its view: {undefined:?}"
        );
    }

    /// A `$view` property means nothing on a class whose `render()` does
    /// not read it.
    #[tokio::test]
    async fn a_view_property_elsewhere_backs_nothing() {
        let component = "<?php\nnamespace App\\Livewire;\n\
            use Livewire\\Component;\n\
            class Settings extends Component {\n\
            \x20   protected string $view = 'filament.pages.settings';\n\
            \x20   public string $siteName = '';\n\
            }\n";
        let (backend, dir) = workspace(&[
            ("app/Livewire/Settings.php", component),
            (
                "resources/views/filament/pages/settings.blade.php",
                "{{ $siteName }}\n",
            ),
        ]);
        open_class(&backend, &dir, "app/Livewire/Settings.php").await;
        let uri = open_blade_template(
            &backend,
            "resources/views/filament/pages/settings.blade.php",
        )
        .await;

        let undefined = blade_undefined_variables(&backend, &uri);
        assert!(
            undefined
                .iter()
                .any(|message| message.contains("$siteName")),
            "a plain Livewire component's $view backs nothing: {undefined:?}"
        );

        let target = goto_definition_at(
            &backend,
            &Uri::from_file_path(dir.path().join("app/Livewire/Settings.php")).unwrap(),
            4,
            35,
        )
        .await;
        assert!(
            !format!("{target:?}").contains(".blade.php"),
            "a plain class's $view names no template, got {target:?}"
        );
    }

    /// The property's default is a view name: it reaches the template and
    /// is reported when no template has that name.
    #[tokio::test]
    async fn the_view_property_default_is_a_view_name() {
        let missing = "<?php\nnamespace App\\Filament\\Pages;\n\
            use Filament\\Pages\\Page;\n\
            class Missing extends Page {\n\
            \x20   protected string $view = 'filament.pages.missing';\n\
            }\n";
        let (backend, dir) = workspace(&[
            ("app/Filament/Pages/Settings.php", SETTINGS_PAGE),
            ("app/Filament/Pages/Missing.php", missing),
            (
                "resources/views/filament/pages/settings.blade.php",
                SETTINGS_VIEW,
            ),
        ]);
        backend.initialized(InitializedParams {}).await;
        let uri = open_class(&backend, &dir, "app/Filament/Pages/Settings.php").await;

        let target = goto_definition_at(&backend, &uri, 4, 35).await;
        assert!(
            format!("{target:?}").contains("filament/pages/settings.blade.php"),
            "the $view default reaches the template, got {target:?}"
        );

        let path = dir.path().join("app/Filament/Pages/Missing.php");
        let text = std::fs::read_to_string(&path).unwrap();
        let missing_uri = Uri::from_file_path(&path).unwrap();
        open_document(&backend, &missing_uri, "php", &text).await;
        let mut diags = Vec::new();
        backend.collect_slow_diagnostics(missing_uri.as_str(), &text, &mut diags);
        assert!(
            diags.iter().any(|d| matches!(
                &d.code,
                Some(Code::String(code)) if code == "invalid_laravel_view"
            )),
            "an unknown view name is reported, got {diags:?}"
        );
    }

    /// Completion inside the default offers view names.
    #[tokio::test]
    async fn the_view_property_default_completes_view_names() {
        let editing = "<?php\nnamespace App\\Filament\\Pages;\n\
            use Filament\\Pages\\Page;\n\
            class Editing extends Page {\n\
            \x20   protected string $view = 'filament.pages.';\n\
            }\n";
        let (backend, dir) = workspace(&[
            ("app/Filament/Pages/Editing.php", editing),
            (
                "resources/views/filament/pages/settings.blade.php",
                SETTINGS_VIEW,
            ),
        ]);
        backend.initialized(InitializedParams {}).await;
        let uri = open_class(&backend, &dir, "app/Filament/Pages/Editing.php").await;

        let labels = response_labels(completion_response(&backend, &uri, 4, 45, None).await);
        assert!(
            labels
                .iter()
                .any(|label| label == "filament.pages.settings"),
            "expected the view name, got {labels:?}"
        );
    }
}
