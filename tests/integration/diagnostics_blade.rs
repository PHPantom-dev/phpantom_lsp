//! A template's block directives have to pair up: `@foreach` closes with
//! `@endforeach`, and a block the template opens it also closes. Blade maps
//! each directive to PHP on its own, so neither mistake is reported against
//! the template without this check.

#[cfg(test)]
mod tests {
    use crate::common::message_text;
    use crate::common::{
        LARAVEL_APP_COMPOSER, blade_undefined_variables, create_psr4_workspace, open_document,
        open_initialized_blade_template,
    };
    use tower_lsp_server::LanguageServer;
    use tower_lsp_server::gen_lsp_types::*;

    /// The directive-balance diagnostics for one template, as
    /// `(code, message, line)` in report order.
    async fn balance_diagnostics(template: &str) -> Vec<(String, String, u32)> {
        let relative = "resources/views/page.blade.php";
        let (backend, dir) = create_psr4_workspace(LARAVEL_APP_COMPOSER, &[(relative, template)]);
        backend.initialized(InitializedParams {}).await;

        let path = dir.path().join(relative);
        let uri = Uri::from_file_path(&path).unwrap();
        open_document(&backend, &uri, "blade", template).await;

        let effective = backend
            .blade_virtual_php(uri.as_str())
            .unwrap_or_else(|| template.to_string());
        let mut diags = Vec::new();
        backend.collect_slow_diagnostics(uri.as_str(), &effective, &mut diags);
        diags
            .into_iter()
            .filter_map(|d| match &d.code {
                Some(Code::String(code))
                    if code.ends_with("_blade_directive") || code.starts_with("unclosed_blade") =>
                {
                    Some((
                        code.clone(),
                        message_text(&d.message).to_string(),
                        d.range.start.line,
                    ))
                }
                _ => None,
            })
            .collect()
    }

    /// The directive that closes a loop is not the one that closes a
    /// conditional, however happily Blade compiles both.
    #[tokio::test]
    async fn a_loop_closed_by_endif_is_reported() {
        let reported = balance_diagnostics(
            "<ul>\n\
             @foreach ($rows as $row)\n\
             <li>{{ $row }}</li>\n\
             @endif\n\
             </ul>\n",
        )
        .await;

        assert_eq!(reported.len(), 1, "one mismatch, one report: {reported:?}");
        assert_eq!(reported[0].0, "mismatched_blade_directive");
        assert!(
            reported[0].1.contains("@endforeach") && reported[0].1.contains("@endif"),
            "the report names both directives: {}",
            reported[0].1
        );
        assert_eq!(reported[0].2, 3, "reported on the closing directive");
    }

    /// A block the template opens and never closes renders only part of
    /// itself.
    #[tokio::test]
    async fn a_block_left_open_at_end_of_file_is_reported() {
        let reported = balance_diagnostics(
            "@if ($user->isAdmin())\n\
             <p>admin</p>\n",
        )
        .await;

        assert_eq!(reported.len(), 1, "one unclosed block: {reported:?}");
        assert_eq!(reported[0].0, "unclosed_blade_directive");
        assert!(
            reported[0].1.contains("@endif"),
            "the report names the directive that is missing: {}",
            reported[0].1
        );
        assert_eq!(reported[0].2, 0, "reported on the opening directive");
    }

    /// A closing directive with nothing open to close is its own mistake.
    #[tokio::test]
    async fn a_closing_directive_with_no_block_is_reported() {
        let reported = balance_diagnostics("<p>hello</p>\n@endforeach\n").await;

        assert_eq!(reported.len(), 1, "one stray closer: {reported:?}");
        assert_eq!(reported[0].0, "unexpected_blade_directive");
        assert_eq!(reported[0].2, 1);
    }

    /// Correctly paired directives, including the ones whose meaning
    /// depends on their argument list, report nothing.
    #[tokio::test]
    async fn paired_directives_are_not_reported() {
        let reported = balance_diagnostics(
            "@extends('layouts.app')\n\
             @section('title', 'Home')\n\
             @section('body')\n\
             @forelse ($rows as $row)\n\
             @if ($row)\n\
             <li>{{ $row }}</li>\n\
             @endif\n\
             @empty\n\
             <li>none</li>\n\
             @endforelse\n\
             @php\n\
             $total = 0;\n\
             @endphp\n\
             {{-- @endsection --}}\n\
             @verbatim\n\
             @endsection\n\
             @endverbatim\n\
             @endsection\n\
             @push('scripts')\n\
             <script></script>\n\
             @endpush\n",
        )
        .await;

        assert!(reported.is_empty(), "nothing is unbalanced: {reported:?}");
    }

    /// The component-tag-balance diagnostics for one template, as
    /// `(code, message, line)` in report order.
    async fn tag_balance_diagnostics(template: &str) -> Vec<(String, String, u32)> {
        let relative = "resources/views/page.blade.php";
        let (backend, dir) = create_psr4_workspace(LARAVEL_APP_COMPOSER, &[(relative, template)]);
        backend.initialized(InitializedParams {}).await;

        let path = dir.path().join(relative);
        let uri = Uri::from_file_path(&path).unwrap();
        open_document(&backend, &uri, "blade", template).await;

        let effective = backend
            .blade_virtual_php(uri.as_str())
            .unwrap_or_else(|| template.to_string());
        let mut diags = Vec::new();
        backend.collect_slow_diagnostics(uri.as_str(), &effective, &mut diags);
        diags
            .into_iter()
            .filter_map(|d| match &d.code {
                Some(Code::String(code)) if code.ends_with("_blade_component_tag") => Some((
                    code.clone(),
                    message_text(&d.message).to_string(),
                    d.range.start.line,
                )),
                _ => None,
            })
            .collect()
    }

    /// A component tag closed by a different component's closing tag is a
    /// mismatched-tag diagnostic.
    #[tokio::test]
    async fn a_component_closed_by_another_components_tag_is_reported() {
        let reported = tag_balance_diagnostics(
            "<x-alert>\n\
             <p>hi</p>\n\
             </x-card>\n",
        )
        .await;

        assert_eq!(reported.len(), 1, "one mismatch, one report: {reported:?}");
        assert_eq!(reported[0].0, "mismatched_blade_component_tag");
        assert!(
            reported[0].1.contains("<x-alert>") && reported[0].1.contains("</x-card>"),
            "the report names both tags: {}",
            reported[0].1
        );
        assert_eq!(reported[0].2, 2, "reported on the closing tag");
    }

    /// A component tag nobody closes renders the rest of the template
    /// inside it.
    #[tokio::test]
    async fn a_component_tag_never_closed_is_reported() {
        let reported = tag_balance_diagnostics(
            "<x-alert>\n\
             <p>hi</p>\n",
        )
        .await;

        assert_eq!(reported.len(), 1, "one unclosed tag: {reported:?}");
        assert_eq!(reported[0].0, "unclosed_blade_component_tag");
        assert!(
            reported[0].1.contains("<x-alert>"),
            "the report names the tag that is missing a close: {}",
            reported[0].1
        );
        assert_eq!(reported[0].2, 0, "reported on the opening tag");
    }

    /// A closing tag with nothing open at all closes nothing.
    #[tokio::test]
    async fn a_component_closing_tag_with_no_open_tag_is_reported() {
        let reported = tag_balance_diagnostics("<p>hi</p>\n</x-alert>\n").await;

        assert_eq!(reported.len(), 1, "one stray closer: {reported:?}");
        assert_eq!(reported[0].0, "unexpected_blade_component_tag");
        assert_eq!(reported[0].2, 1);
    }

    /// Self-closing tags, and tags whose attributes contain a `>`, report
    /// nothing.
    #[tokio::test]
    async fn self_closing_and_bracket_bearing_component_tags_are_not_reported() {
        let reported = tag_balance_diagnostics(
            "<x-alert />\n\
             <x-card :items=\"$a > $b\">\n\
             <p>hi</p>\n\
             </x-card>\n",
        )
        .await;

        assert!(reported.is_empty(), "nothing is unbalanced: {reported:?}");
    }

    /// Properly nested and closed component tags, including a named
    /// inline slot whose closing tag never repeats the slot's own name,
    /// report nothing.
    #[tokio::test]
    async fn balanced_component_tags_are_not_reported() {
        let reported = tag_balance_diagnostics(
            "<x-card>\n\
             <x-slot:title>Title</x-slot>\n\
             <x-alert>\n\
             <p>hi</p>\n\
             </x-alert>\n\
             </x-card>\n\
             <livewire:counter></livewire:counter>\n",
        )
        .await;

        assert!(reported.is_empty(), "nothing is unbalanced: {reported:?}");
    }

    /// A branch the template can never take reports nothing, while the
    /// same mistake in live code still does. The dead branch is found in
    /// the PHP the template lowers to, and has to be judged in the
    /// template's own lines like every diagnostic is.
    #[tokio::test]
    async fn a_branch_that_cannot_run_reports_nothing() {
        let template = "@php($user = null)\n\
                        @if (false)\n\
                        {{ $user->name }}\n\
                        @endif\n\
                        {{ $user->name }}\n";
        let relative = "resources/views/page.blade.php";
        let (backend, dir) = create_psr4_workspace(LARAVEL_APP_COMPOSER, &[(relative, template)]);
        backend.initialized(InitializedParams {}).await;

        let path = dir.path().join(relative);
        let uri = Uri::from_file_path(&path).unwrap();
        open_document(&backend, &uri, "blade", template).await;

        let effective = backend.blade_virtual_php(uri.as_str()).unwrap();
        let mut diags = Vec::new();
        backend.collect_slow_diagnostics(uri.as_str(), &effective, &mut diags);
        let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();

        assert!(
            !lines.contains(&2),
            "nothing reported inside the dead branch: {diags:?}"
        );
        assert!(
            lines.contains(&4),
            "the live access is still reported: {diags:?}"
        );
    }

    /// The variables one template reports as undefined, in report order.
    async fn undefined_variables(template: &str) -> Vec<String> {
        let relative = "resources/views/page.blade.php";
        let (backend, _dir) = create_psr4_workspace(LARAVEL_APP_COMPOSER, &[(relative, template)]);
        let uri = open_initialized_blade_template(&backend, relative).await;
        blade_undefined_variables(&backend, &uri)
    }

    /// A template is handed its variables, so checking for one is how it
    /// says that a caller may leave it out.
    #[tokio::test]
    async fn a_variable_the_template_checks_for_is_not_undefined() {
        for template in [
            "{{ $title ?? 'Home' }}",
            "{{ $user->name ?? $fallback['name'] ?? 'Guest' }}",
            "@foreach ($rows ?? [] as $row) {{ $row }} @endforeach",
            "@isset($note) {{ $note }} @endisset",
            "@if (isset($a, $b)) {{ $a }} {{ $b }} @endif",
            "@if (! empty($note) && $note !== 'x') {{ $note }} @endif",
            "@if ($open ?? false) {{ $open }} @endif",
            "@empty($rows) none @else {{ count($rows) }} @endempty",
            "@if (empty($a) || empty($b)) none @elseif ($a) {{ $b }} @endif",
            "@unless (empty($rows)) {{ count($rows) }} @endunless",
            "{{ isset($title) ? $title : 'Home' }}",
            "{{ empty($title) ? 'Home' : $title }}",
            "{{ ($title) ?? 'Home' }}",
            "{{ $user?->name() ?? 'Guest' }}",
            "@if ($title ?? '') {{ $title }} @endif",
            "@if (isset($title)) {{ (fn () => $title ?? 'Home')() }} @endif",
            "@if (isset($rows, $id) && $rows->contains(fn ($row) => $row === $id)) yes @endif",
            "@isset($id) {{ value(function ($row) use ($id) { return $row === $id; }) }} @endisset",
        ] {
            let undefined = undefined_variables(template).await;
            assert!(undefined.is_empty(), "{template}: {undefined:?}");
        }
    }

    /// The check covers what runs once it found the variable, and nothing
    /// else in the template.
    #[tokio::test]
    async fn a_variable_read_outside_its_check_is_undefined() {
        for template in [
            "{{ $title ?? 'Home' }} {{ $title }}",
            "@isset($note) yes @endisset {{ $note }}",
            "@isset($note) yes @else {{ $note }} @endisset",
            "@if (! empty($note) || request('all')) {{ $note }} @endif",
            "@if ($note ?? true) {{ $note }} @endif",
            "{{ isset($title) ? 'Home' : $title }}",
            "{{ 'Home' ?? $title }}",
            "{{ [1][$title] ?? 'Home' }}",
            "{{ $title->text() ?? 'Home' }}",
            "{{ trim($title) ?? 'Home' }}",
            "{{ $title::$text ?? 'Home' }}",
        ] {
            let undefined = undefined_variables(template).await;
            assert_eq!(undefined.len(), 1, "{template}: {undefined:?}");
        }
    }

    /// A caller's variables reach the template's own scope, not that of a
    /// closure in it or of the class a single-file component declares.
    #[tokio::test]
    async fn a_check_in_a_scope_of_its_own_does_not_make_a_variable_optional() {
        for template in [
            "{{ value(function () { return $title ?? 'Home'; }) }}",
            "{{ value(function () { return isset($title) ? $title : 'Home'; }) }}",
            "<?php new class extends Livewire\\Component {\n\
             public function text() { return $title ?? 'Home'; }\n\
             }; ?>\n<p>{{ $title ?? 'Home' }}</p>\n",
        ] {
            let undefined = undefined_variables(template).await;
            assert_eq!(undefined.len(), 1, "{template}: {undefined:?}");
        }
    }
}
