//! The items offered for a key of a route's parameters array, once a
//! framework has recognised the call and found the route's paths.

use tower_lsp_server::gen_lsp_types::*;

use crate::text_position::{offset_to_position, position_to_offset};

/// Complete the array key whose text starts at `key_start` with the
/// parameters of `paths`, which `parameters` reads in the framework's
/// placeholder syntax.
///
/// A parameter several paths declare is offered once, with the first of
/// them as its detail.  `None` when no parameter matches what is typed.
pub(crate) fn route_parameter_completion(
    content: &str,
    key_start: usize,
    position: Position,
    paths: &[String],
    parameters: impl for<'p> Fn(&'p str) -> Vec<&'p str>,
) -> Option<CompletionResponse> {
    let cursor = position_to_offset(content, position) as usize;
    let prefix = content.get(key_start..cursor)?.as_bytes();
    let range = Range {
        start: offset_to_position(content, key_start),
        end: position,
    };
    let mut items: Vec<CompletionItem> = Vec::new();
    for path in paths {
        for name in parameters(path) {
            let matches = name
                .as_bytes()
                .get(..prefix.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix));
            if !matches || items.iter().any(|item| item.label == name) {
                continue;
            }
            items.push(CompletionItem {
                label: name.to_string(),
                kind: Some(CompletionItemKind::Field),
                detail: Some(path.clone()),
                sort_text: Some(format!("{:05}", items.len())),
                filter_text: Some(name.to_string()),
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text: name.to_string(),
                })),
                ..Default::default()
            });
        }
    }
    (!items.is_empty()).then_some(CompletionResponse::CompletionItemList(items))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn complete(content: &str, paths: &[&str]) -> Vec<CompletionItem> {
        let paths: Vec<String> = paths.iter().map(|path| path.to_string()).collect();
        let key_start = content.rfind('\'').unwrap() + 1;
        let response = route_parameter_completion(
            content,
            key_start,
            offset_to_position(content, content.len()),
            &paths,
            |path| path.split('/').filter(|part| !part.is_empty()).collect(),
        );
        match response {
            Some(CompletionResponse::CompletionItemList(items)) => items,
            None => Vec::new(),
            other => panic!("unexpected response {other:?}"),
        }
    }

    #[test]
    fn parameters_keep_path_order_and_are_offered_once() {
        let items = complete("['", &["/year/slug", "/slug/page"]);
        let offered: Vec<_> = items
            .iter()
            .map(|item| {
                (
                    item.label.as_str(),
                    item.detail.as_deref().unwrap(),
                    item.sort_text.as_deref().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            offered,
            [
                ("year", "/year/slug", "00000"),
                ("slug", "/year/slug", "00001"),
                ("page", "/slug/page", "00002"),
            ]
        );
    }

    #[test]
    fn the_typed_prefix_filters_in_any_case_and_is_replaced() {
        let items = complete("['é' => 1, 'SL", &["/year/slug"]);
        assert_eq!(items.len(), 1);
        let Some(CompletionItemTextEdit::TextEdit(edit)) = &items[0].text_edit else {
            panic!("expected a text edit");
        };
        assert_eq!(edit.new_text, "slug");
        assert_eq!(
            edit.range,
            Range::new(Position::new(0, 12), Position::new(0, 14))
        );
        assert!(complete("['x", &["/year/slug"]).is_empty());
    }
}
