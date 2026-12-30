//! What every tag of a template is to the lines around it.

use std::collections::HashMap;
use std::ops::Range;

use crate::template::reindent::RegionKind;
use crate::twig::syntax::{Tag, TagKind, tag_at, tags, trim_end, word_at};

/// What a tag is to the lines around it. The tags it goes with are named
/// by their index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// Nothing: an output, a comment, or a tag without a body.
    Plain,
    /// It opens a body, which this tag closes.
    Opens(usize),
    /// It closes the body that this tag opens.
    Closes(usize),
    /// `else` and its relatives: it ends one part of a body and starts the
    /// next.  One of the parts is sure to be rendered when it is
    /// `exhaustive`.
    Splits { exhaustive: bool },
    /// `case` and `default`.
    Case,
    /// It opens a body that is kept or moved whole, which this tag closes.
    Keeps(RegionKind, usize),
    /// `{{ form_start(…) }}`, which writes a `<form>` tag.
    StartsForm,
    /// `{{ form_end(…) }}`, which writes the `</form>`.
    EndsForm,
    /// A comment that asks for the template to be left alone, up to and
    /// including this tag, or for good.
    Ignores(Option<usize>),
}

/// The tags of a template, in order, each with its role.
pub(super) struct TemplateTags {
    tags: Vec<(Tag, Role)>,
    content_end: usize,
}

impl TemplateTags {
    /// Read the tags of `content`. `None` for a template that is not to be
    /// formatted: a tag in it never ends, so what follows cannot be told
    /// from it, or a comment asks for the whole of it to be left alone.
    pub(super) fn read(content: &str) -> Option<Self> {
        let tags: Vec<Tag> = tags(content).collect();
        if tags.iter().any(|tag| !tag.closed) {
            return None;
        }
        let mut roles = vec![Role::Plain; tags.len()];
        pair_up(content, &tags, &mut roles);
        split_bodies(content, &tags, &mut roles);
        find_ignored(content, &tags, &mut roles)?;
        find_forms(content, &tags, &mut roles);
        Some(Self {
            tags: tags.into_iter().zip(roles).collect(),
            content_end: content.len(),
        })
    }

    pub(super) fn all(&self) -> impl Iterator<Item = &Tag> {
        self.tags.iter().map(|(tag, _)| tag)
    }

    pub(super) fn get(&self, index: usize) -> (Tag, Role) {
        self.tags[index]
    }

    /// The text of `content` before, between and after the tags.
    pub(super) fn texts<'a>(&self, content: &'a str) -> impl Iterator<Item = &'a str> {
        let mut from = 0;
        self.all()
            .map(|tag| (tag.start, tag.end))
            .chain(std::iter::once((content.len(), content.len())))
            .map(move |(start, end)| {
                let text = &content[from..start];
                from = end;
                text
            })
    }

    /// The index of the tag that starts at `at`.
    pub(super) fn index_at(&self, at: usize) -> Option<usize> {
        self.tags
            .binary_search_by_key(&at, |(tag, _)| tag.start)
            .ok()
    }

    /// The indexes of the tags that start in `stretch`.
    pub(super) fn indexes_in(&self, stretch: Range<usize>) -> Range<usize> {
        let index_of = |at: usize| self.tags.partition_point(|(tag, _)| tag.start < at);
        index_of(stretch.start)..index_of(stretch.end)
    }

    /// Where the stretch a comment asks to be left alone ends, when `last`
    /// is the last tag of it.
    pub(super) fn ignored_until(&self, last: Option<usize>) -> usize {
        last.map_or(self.content_end, |last| self.tags[last].0.end)
    }

    /// The stretches of the template that comments ask to be left alone.
    pub(super) fn ignored(&self) -> impl Iterator<Item = Range<usize>> {
        self.tags.iter().filter_map(|(tag, role)| match role {
            Role::Ignores(last) => Some(tag.start..self.ignored_until(*last)),
            _ => None,
        })
    }
}

/// The name and the arguments of a `{% … %}` tag.
fn head<'a>(content: &'a str, tag: &Tag) -> Option<(&'a str, &'a str)> {
    if tag.kind != TagKind::Block {
        return None;
    }
    let body = tag.body();
    let (name, name_end) = tag_at(content, body.start, body.end)?;
    let end = trim_end(content.as_bytes(), name_end, body.end);
    Some((name, content[name_end..end].trim()))
}

/// Pair every `end…` tag with the tag it closes: the nearest one before it
/// of that name that can have a body.  That is how a tag an extension adds
/// is known to have one.
fn pair_up(content: &str, tags: &[Tag], roles: &mut [Role]) {
    // The tags that may have a body, innermost last, and how many there are
    // of each name.
    let mut open: Vec<(&str, usize)> = Vec::new();
    let mut waiting: HashMap<&str, usize> = HashMap::new();
    for (index, tag) in tags.iter().enumerate() {
        let Some((name, arguments)) = head(content, tag) else {
            continue;
        };
        let Some(closed) = name.strip_prefix("end").filter(|name| !name.is_empty()) else {
            if takes_body(name, arguments) {
                open.push((name, index));
                *waiting.entry(name).or_default() += 1;
            }
            continue;
        };
        if waiting.get(closed).is_none_or(|count| *count == 0) {
            continue;
        }
        while let Some((name, opener)) = open.pop() {
            if let Some(count) = waiting.get_mut(name) {
                *count -= 1;
            }
            if name != closed {
                // Nothing closes it, so it has no body.
                continue;
            }
            let body = &content[tags[opener].end..tag.start];
            let arguments = head(content, &tags[opener]).map_or("", |(_, arguments)| arguments);
            match kept_body(name, arguments, body) {
                Some(kind) => roles[opener] = Role::Keeps(kind, index),
                None => {
                    roles[opener] = Role::Opens(index);
                    roles[index] = Role::Closes(opener);
                }
            }
            break;
        }
    }
}

/// Find the tags that split the body of a block, which belong to the
/// innermost one that is open.
fn split_bodies(content: &str, tags: &[Tag], roles: &mut [Role]) {
    let mut open: Vec<&str> = Vec::new();
    for (index, tag) in tags.iter().enumerate() {
        match roles[index] {
            Role::Opens(_) => open.push(head(content, tag).map_or("", |(name, _)| name)),
            Role::Closes(_) => {
                open.pop();
            }
            Role::Plain => {
                let (Some(block), Some((name, _))) = (open.last(), head(content, tag)) else {
                    continue;
                };
                if name.starts_with("else") {
                    // The `else` of a `for` is for when there is nothing to
                    // loop over, so what the loop leaves open says nothing.
                    let exhaustive = name == "else" && matches!(*block, "if" | "guard");
                    roles[index] = Role::Splits { exhaustive };
                } else if *block == "switch" && matches!(name, "case" | "default") {
                    roles[index] = Role::Case;
                }
            }
            _ => {}
        }
    }
}

/// Whether the tag `name` written with `arguments` has a body when an
/// `end…` tag is there for it.
fn takes_body(name: &str, arguments: &str) -> bool {
    match name {
        // `{% set total = 1 %}`
        "set" => !arguments.contains('='),
        // `{% block title 'Home' %}`
        "block" => word_at(arguments.as_bytes(), 0, arguments.len()) == Some(arguments.len()),
        // `{% trans 'Home' %}`
        "trans" => !arguments.starts_with(['\'', '"']),
        _ => true,
    }
}

/// How the body of the tag `name` is kept or moved whole, for one whose
/// lines are not laid out one by one.
fn kept_body(name: &str, arguments: &str, body: &str) -> Option<RegionKind> {
    match name {
        "verbatim" | "raw" => Some(RegionKind::PreserveBody),
        // The text is the key its translation is looked up by, without the
        // whitespace around it but with all of that between its lines.
        "trans" => {
            let lines = body.lines().filter(|line| !line.trim().is_empty()).count();
            (lines > 1).then_some(RegionKind::PreserveBody)
        }
        "markdown" | "css" | "js" | "script" | "style" => Some(RegionKind::IndentPreserve),
        "apply" | "filter" if arguments.contains("markdown") => Some(RegionKind::IndentPreserve),
        _ => None,
    }
}

/// What a comment asks Mago's Twig formatter to leave alone.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Marker {
    /// `@mago-format-ignore`: the whole template.
    File,
    /// `@mago-format-ignore-start`: everything up to the end marker.
    Start,
    /// `@mago-format-ignore-end`
    End,
    /// `@mago-format-ignore-next`: the next tag, with its body.
    Next,
}

/// The marker in `comment`, spelled the way Mago reads it.
fn marker(comment: &str) -> Option<Marker> {
    comment
        .match_indices("@mago-format")
        .filter_map(|(at, _)| {
            let spelled = &comment[at..];
            let suffix = spelled
                .strip_prefix("@mago-format-ignore")
                .or_else(|| spelled.strip_prefix("@mago-formatter-ignore"))?;
            let suffix_end = suffix
                .find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_'))
                .unwrap_or(suffix.len());
            match &suffix[..suffix_end] {
                "" => Some(Marker::File),
                "-start" => Some(Marker::Start),
                "-end" => Some(Marker::End),
                "-next" => Some(Marker::Next),
                _ => None,
            }
        })
        .min()
}

/// Find the comments that ask for a part of the template to be left alone.
/// `None` when one asks for all of it.
fn find_ignored(content: &str, tags: &[Tag], roles: &mut [Role]) -> Option<()> {
    let mut started: Option<usize> = None;
    for index in 0..tags.len() {
        let tag = &tags[index];
        if tag.kind != TagKind::Comment {
            continue;
        }
        match marker(&content[tag.body()]) {
            None => {}
            Some(Marker::File) => return None,
            Some(Marker::Start) => {
                if started.is_none() {
                    started = Some(index);
                    roles[index] = Role::Ignores(None);
                }
            }
            Some(Marker::End) => {
                if let Some(start) = started.take() {
                    roles[start] = Role::Ignores(Some(index));
                }
            }
            Some(Marker::Next) => {
                let next =
                    (index + 1..tags.len()).find(|next| tags[*next].kind != TagKind::Comment);
                let last = next.and_then(|next| match roles[next] {
                    Role::Opens(closer) | Role::Keeps(_, closer) => Some(closer),
                    Role::Plain => Some(next),
                    _ => None,
                });
                if last.is_some() {
                    roles[index] = Role::Ignores(last);
                }
            }
        }
    }
    Some(())
}

/// Find the outputs that write the tags of a `<form>`, as Symfony's form
/// functions do.
fn find_forms(content: &str, tags: &[Tag], roles: &mut [Role]) {
    for (tag, role) in tags.iter().zip(roles) {
        if tag.kind != TagKind::Print || *role != Role::Plain {
            continue;
        }
        let code = &content[tag.code(content)];
        if code.starts_with("form_start(") && !code.contains("form_end(") {
            *role = Role::StartsForm;
        } else if code.starts_with("form_end(") {
            *role = Role::EndsForm;
        }
    }
}
