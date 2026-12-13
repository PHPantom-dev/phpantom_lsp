//! Completion inside a Twig template: the template, block, filter,
//! function, and variable names it reads, and the route names and
//! translation keys a Symfony or Drupal project's templates read.

use tower_lsp_server::gen_lsp_types::{CompletionItem, CompletionResponse, Position};

use crate::Backend;
use crate::symbol_map::StringKeyKind;

impl Backend {
    /// Complete the name at `cursor` in the template `uri`.
    pub(crate) fn twig_template_completion(
        &self,
        uri: &str,
        content: &str,
        cursor: usize,
        position: Position,
    ) -> Option<CompletionResponse> {
        let is_symfony = self.is_symfony_project();
        let (kind, prefix_start) = {
            // Template names are Twig's, and route names and translation
            // keys Symfony's; Drupal's Twig reads route names too.
            if !self.is_twig_project() {
                if !self.is_drupal_project() {
                    return None;
                }
                if let Some(start) =
                    crate::drupal::libraries::twig_library_name_start(content, cursor)
                {
                    return self.symfony_key_response(
                        uri,
                        StringKeyKind::DrupalLibrary,
                        content,
                        start,
                        cursor,
                        position,
                    );
                }
                let start = crate::symfony::routes::drupal_twig_route_name_start(content, cursor)?;
                return self.symfony_key_response(
                    uri,
                    StringKeyKind::DrupalRoute,
                    content,
                    start,
                    cursor,
                    position,
                );
            }
            if is_symfony
                && let Some((start, domain)) =
                    crate::symfony::translations::twig_translation_completion(content, cursor)
            {
                let messages = self.symfony_translation_messages(&domain);
                return self.symfony_names_response(
                    StringKeyKind::SymfonyTranslation,
                    messages,
                    content,
                    start,
                    cursor,
                    position,
                );
            }
            if let Some((start, is_tag)) = super::blocks::block_name_start(content, cursor) {
                let names = self.twig_block_name_candidates(uri, content, cursor, is_tag);
                return self.symfony_names_response(
                    StringKeyKind::TwigBlock,
                    names,
                    content,
                    start,
                    cursor,
                    position,
                );
            }
            if let Some(response) = self.twig_attribute_completion(uri, content, cursor, position) {
                return Some(response);
            }
            if let Some(start) = super::templates::twig_template_name_start(content, cursor) {
                (StringKeyKind::TwigTemplate, start)
            } else if let Some(start) = self
                .is_drupal_project()
                .then(|| crate::drupal::libraries::twig_library_name_start(content, cursor))
                .flatten()
            {
                (StringKeyKind::DrupalLibrary, start)
            } else if let Some(start) = self
                .is_in_drupal_web_root(uri)
                .then(|| crate::symfony::routes::drupal_twig_route_name_start(content, cursor))
                .flatten()
            {
                // The templates in a Drupal web root name Drupal's routes,
                // also when the site requires Symfony's container.
                (StringKeyKind::DrupalRoute, start)
            } else if let Some(start) = is_symfony
                .then(|| crate::symfony::routes::twig_route_name_start(content, cursor))
                .flatten()
            {
                (StringKeyKind::SymfonyRoute, start)
            } else if let Some(start) = self
                .is_drupal_project()
                .then(|| crate::symfony::routes::drupal_twig_route_name_start(content, cursor))
                .flatten()
            {
                (StringKeyKind::DrupalRoute, start)
            } else {
                let (start, kind) = super::callables::callable_name_start(content, cursor)?;
                let names = self.twig_callable_names(kind);
                if kind == StringKeyKind::TwigFilter {
                    return self
                        .symfony_names_response(kind, names, content, start, cursor, position);
                }
                // Where an expression starts, a variable is as likely as a
                // function, and comes first.
                let variables = self.twig_variable_names(uri, content, cursor);
                let responses = [
                    self.symfony_names_response(
                        StringKeyKind::TwigVariable,
                        variables,
                        content,
                        start,
                        cursor,
                        position,
                    ),
                    self.symfony_names_response(kind, names, content, start, cursor, position),
                ];
                let items: Vec<CompletionItem> = responses
                    .into_iter()
                    .flatten()
                    .flat_map(|response| match response {
                        CompletionResponse::CompletionItemList(items) => items,
                        CompletionResponse::CompletionList(list) => list.items,
                    })
                    .enumerate()
                    .map(|(index, item)| CompletionItem {
                        sort_text: Some(format!("{index:05}")),
                        ..item
                    })
                    .collect();
                return (!items.is_empty())
                    .then_some(CompletionResponse::CompletionItemList(items));
            }
        };
        self.symfony_key_response(uri, kind, content, prefix_start, cursor, position)
    }
}
