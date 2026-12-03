//! The text side of removing a parameter: which arguments a call stops
//! passing, how an item leaves a comma-separated list, and which docblock
//! lines document the parameter.
//!
//! Everything here works on spans and source text the caller read out of
//! the parsed file, so it can be tested without a backend.

/// A parameter of a declaration, as written.
#[derive(Debug, Clone)]
pub(crate) struct Param {
    /// The name without its `$`.
    pub(crate) name: String,
    /// The bytes of the whole parameter, attributes and default included.
    pub(crate) span: (usize, usize),
    pub(crate) variadic: bool,
    pub(crate) promoted: bool,
}

/// An argument of a call, as written.
#[derive(Debug, Clone)]
pub(crate) struct Arg {
    /// The whole argument: a named argument's label, an unpacked one's `...`.
    pub(crate) span: (usize, usize),
    /// The label of a named argument.
    pub(crate) name: Option<String>,
    pub(crate) unpack: bool,
    /// Whether dropping the argument could change what the call does.
    pub(crate) has_side_effects: bool,
}

/// A byte-range replacement in one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ByteEdit {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) text: String,
}

/// Why a call's arguments cannot be matched to the parameter.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unmappable;

/// The indices of the arguments in `args` that pass the parameter at
/// `index` of `params`: its positional argument (every one from there on,
/// for a variadic parameter) or the named argument that names it.
pub(crate) fn removed_arguments(
    args: &[Arg],
    params: &[Param],
    index: usize,
) -> Result<Vec<usize>, Unmappable> {
    let positional = args.iter().take_while(|arg| arg.name.is_none()).count();
    if args[positional..].iter().any(|arg| arg.name.is_none()) {
        return Err(Unmappable);
    }
    // An unpacked argument fills an unknown number of positions, so the
    // ones from it on cannot be told apart.
    if args[..positional]
        .iter()
        .position(|arg| arg.unpack)
        .is_some_and(|spread| spread <= index)
    {
        return Err(Unmappable);
    }
    let param = &params[index];
    let mut removed = Vec::new();
    if index < positional {
        if param.variadic {
            removed.extend(index..positional);
        } else {
            removed.push(index);
        }
    }
    removed.extend(
        args.iter()
            .enumerate()
            .skip(positional)
            .filter(|(_, arg)| arg.name.as_deref() == Some(param.name.as_str()))
            .map(|(i, _)| i),
    );
    Ok(removed)
}

/// The edits that delete the items at `remove` (ascending indices into
/// `spans`) from a comma-separated list, each with the separator that goes
/// with it.  `interior` is the bytes between the list's parentheses, which
/// are emptied when every item goes.
pub(crate) fn remove_items(
    spans: &[(usize, usize)],
    remove: &[usize],
    interior: (usize, usize),
) -> Vec<ByteEdit> {
    let delete = |start: usize, end: usize| ByteEdit {
        start,
        end,
        text: String::new(),
    };
    if remove.is_empty() {
        return Vec::new();
    }
    if remove.len() == spans.len() {
        return vec![delete(interior.0, interior.1)];
    }
    let mut edits = Vec::new();
    let mut i = 0;
    while i < remove.len() {
        // A run of adjacent items goes in one edit.
        let first = remove[i];
        let mut last = first;
        while i + 1 < remove.len() && remove[i + 1] == last + 1 {
            i += 1;
            last = remove[i];
        }
        i += 1;
        if last + 1 < spans.len() {
            // Up to the next item, taking the separator after the run.
            edits.push(delete(spans[first].0, spans[last + 1].0));
        } else {
            // The run ends the list: take the separator before it, and leave
            // a trailing comma where it was.
            edits.push(delete(spans[first - 1].1, spans[last].1));
        }
    }
    edits
}

/// The lines of a docblock's `text` (indices into its lines) that hold the
/// `@param` tag of `name`, with the description lines that continue it.
pub(crate) fn param_tag_lines(text: &str, name: &str) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let body = |line: &str| -> String {
        let trimmed = line.trim();
        let trimmed = trimmed.strip_prefix("/**").unwrap_or(trimmed);
        trimmed.trim_start_matches('*').trim().to_string()
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let content = body(lines[i]);
        // A one-line docblock (`/** @param int $a */`) has no line of its
        // own to drop.
        let own_line = !lines[i].contains("/**") && !lines[i].contains("*/");
        if own_line
            && content.starts_with("@param")
            && tag_param_name(&content).as_deref() == Some(name)
        {
            out.push(i);
            i += 1;
            while i < lines.len() {
                let next = body(lines[i]);
                if next.is_empty() || next.starts_with('@') || lines[i].contains("*/") {
                    break;
                }
                out.push(i);
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

/// The parameter a `@param` tag's text names, without its `$`.
fn tag_param_name(tag: &str) -> Option<String> {
    let dollar = tag.find('$')?;
    let name: String = tag[dollar + 1..]
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || !c.is_ascii())
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Whether `body` reads the variable `$name` (or might, through
/// `compact()` or `get_defined_vars()`).
pub(crate) fn body_uses_variable(body: &str, name: &str) -> bool {
    let needle = format!("${name}");
    let bytes = body.as_bytes();
    let mut from = 0;
    while let Some(found) = body[from..].find(&needle) {
        let end = from + found + needle.len();
        if !bytes
            .get(end)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b >= 0x80)
        {
            return true;
        }
        from = end;
    }
    let lower = body.to_ascii_lowercase();
    lower.contains("compact(") || lower.contains("get_defined_vars(")
}

/// Whether `body` reads its arguments by position, which removing a
/// parameter would silently shift.
pub(crate) fn body_reads_arguments(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.contains("func_get_arg") || lower.contains("func_num_args")
}

#[cfg(test)]
#[path = "rewrite_tests.rs"]
mod tests;
