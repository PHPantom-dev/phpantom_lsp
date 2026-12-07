use super::*;

fn param(name: &str, variadic: bool) -> Param {
    Param {
        name: name.to_string(),
        span: (0, 0),
        variadic,
        promoted: false,
    }
}

/// The arguments of a call written as `text`, positional or `name: value`,
/// with their spans in `text`.
fn args(text: &str) -> Vec<Arg> {
    let mut out = Vec::new();
    let mut start = 0;
    for piece in text.split(',') {
        let end = start + piece.len();
        let s = start + (piece.len() - piece.trim_start().len());
        let e = end - (piece.len() - piece.trim_end().len());
        if s < e {
            let arg = &text[s..e];
            let name = arg
                .split_once(": ")
                .map(|(name, _)| name.to_string())
                .filter(|name| name.chars().all(|c| c.is_alphanumeric() || c == '_'));
            out.push(Arg {
                span: (s, e),
                name,
                unpack: arg.starts_with("..."),
                has_side_effects: false,
            });
        }
        start = end + 1;
    }
    out
}

fn apply(content: &str, edits: &[ByteEdit]) -> String {
    let mut out = content.to_string();
    for edit in edits.iter().rev() {
        out.replace_range(edit.start..edit.end, &edit.text);
    }
    out
}

/// `list` with the parameter at `index` of `params` taken out of it.
fn without(list: &str, params: &[Param], index: usize) -> Result<String, Unmappable> {
    let args = args(list);
    let removed = removed_arguments(&args, params, index)?;
    let spans: Vec<(usize, usize)> = args.iter().map(|arg| arg.span).collect();
    Ok(apply(
        list,
        &remove_items(&spans, &removed, (0, list.len())),
    ))
}

#[test]
fn the_argument_goes_positional_or_named() {
    let params = [param("a", false), param("b", false), param("c", false)];
    assert_eq!(without("1, 2, 3", &params, 1).unwrap(), "1, 3");
    assert_eq!(without("1, 2, 3", &params, 2).unwrap(), "1, 2");
    assert_eq!(without("1, b: 2, c: 3", &params, 1).unwrap(), "1, c: 3");
    assert_eq!(without("1", &params, 1).unwrap(), "1");
    assert_eq!(without("1", &params, 0).unwrap(), "");
}

#[test]
fn a_variadic_parameter_takes_every_argument_it_collects() {
    let params = [param("level", false), param("messages", true)];
    assert_eq!(without("'info', 'a', 'b'", &params, 1).unwrap(), "'info'");
}

#[test]
fn an_unpacked_argument_hides_the_positions_after_it() {
    let params = [param("a", false), param("b", false)];
    assert_eq!(without("...$all", &params, 1), Err(Unmappable));
    assert_eq!(without("1, ...$rest", &params, 1), Err(Unmappable));
    assert_eq!(without("1, ...$rest", &params, 0).unwrap(), "...$rest");
}

#[test]
fn removing_keeps_the_list_layout() {
    let content = "f(\n    'warn',\n    'c',\n);";
    let spans = [(7, 13), (19, 22)];
    assert_eq!(
        apply(content, &remove_items(&spans, &[0], (2, 24))),
        "f(\n    'c',\n);"
    );
    assert_eq!(
        apply(content, &remove_items(&spans, &[1], (2, 24))),
        "f(\n    'warn',\n);"
    );
    assert_eq!(
        apply(content, &remove_items(&spans, &[0, 1], (2, 24))),
        "f();"
    );
}

#[test]
fn the_param_tag_and_its_description_go() {
    let doc = "/**\n * Sums.\n *\n * @param int $a the first\n *   continued\n * @param int $b\n * @return int\n */";
    assert_eq!(param_tag_lines(doc, "a"), [3, 4]);
    assert_eq!(param_tag_lines(doc, "b"), [5]);
    assert!(param_tag_lines(doc, "c").is_empty());
    // A one-line docblock has no line of its own to drop.
    assert!(param_tag_lines("/** @param int $a */", "a").is_empty());
}

#[test]
fn variable_uses_are_whole_names() {
    assert!(body_uses_variable("{ return $a + 1; }", "a"));
    assert!(!body_uses_variable("{ return $ab + 1; }", "a"));
    assert!(body_uses_variable("{ return compact('x'); }", "a"));
    assert!(body_reads_arguments("{ return func_get_args(); }"));
}
