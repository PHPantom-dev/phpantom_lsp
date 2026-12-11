//! The `<?php … ?>` block a single-file Livewire component opens with.
//!
//! Livewire 4 and Volt cut the block out of the template, evaluate it to
//! get the component class, and render the rest of the template with that
//! class bound to `$this`.  The lowering mirrors that: the block stays at
//! the top level of the virtual PHP (where its `use` imports are legal),
//! its `new class` is declared as a named class, and the wrapper the
//! template body goes in opens where the block closes, as a method of a
//! subclass of that class.

use super::Mode;
use super::shared::Lowering;

enum State {
    /// The block's `<?php` is still ahead.
    Before,
    /// Inside the block.  `pending_class` is set between the `new` that
    /// starts the component's class and the `class` keyword after it.
    Open {
        pending_class: bool,
        named: bool,
    },
    Closed,
}

pub(super) struct ClassBlock<'a> {
    /// The name the class is declared under.
    name: &'a str,
    state: State,
}

impl<'a> ClassBlock<'a> {
    pub(super) fn new(name: &'a str) -> Self {
        Self {
            name,
            state: State::Before,
        }
    }

    /// The `<?php` the template opens with has been read.
    pub(super) fn open(&mut self) {
        if matches!(self.state, State::Before) {
            self.state = State::Open {
                pending_class: false,
                named: false,
            };
        }
    }

    pub(super) fn is_open(&self) -> bool {
        matches!(self.state, State::Open { .. })
    }

    /// The rewrite at the cursor inside the block, if there is one: the
    /// `new` and `class` of the component's class, and the `?>` that ends
    /// the block, which opens `wrapper` in its place.
    ///
    /// `previous` is the character before the cursor and `following` the
    /// lines after the current one, for seeing past attributes between
    /// `new` and `class`.
    pub(super) fn lower(
        &mut self,
        remaining: &[char],
        previous: Option<char>,
        following: &[&str],
        wrapper: &mut Option<String>,
    ) -> Option<Lowering> {
        let State::Open {
            pending_class,
            named,
        } = &mut self.state
        else {
            return None;
        };
        if remaining.starts_with(&['?', '>']) {
            self.state = State::Closed;
            return Some(Lowering {
                match_len: 2,
                replacement: wrapper.take().unwrap_or_default(),
                next_mode: Mode::Html,
            });
        }
        if *named || previous.is_some_and(|ch| is_word_char(ch) || ch == '$') {
            return None;
        }
        if !*pending_class && keyword_at(remaining, "new") {
            let mut after: String = remaining[3..].iter().collect();
            for line in following {
                after.push('\n');
                after.push_str(line);
                if line.contains("?>") {
                    break;
                }
            }
            if !crate::blade::discovery::class_follows_new(&after) {
                return None;
            }
            // `new #[Layout('app')] class` declares as
            // `#[Layout('app')] class Name`, attributes and all.
            *pending_class = true;
            return Some(Lowering {
                match_len: 3,
                replacement: String::new(),
                next_mode: Mode::RawPhp(false),
            });
        }
        if *pending_class && keyword_at(remaining, "class") {
            *pending_class = false;
            *named = true;
            return Some(Lowering {
                match_len: 5,
                replacement: format!("class {}", self.name),
                next_mode: Mode::RawPhp(false),
            });
        }
        None
    }
}

/// Whether `keyword` starts at the cursor as a whole word.
fn keyword_at(remaining: &[char], keyword: &str) -> bool {
    let len = keyword.chars().count();
    remaining.len() >= len
        && remaining.iter().zip(keyword.chars()).all(|(a, b)| *a == b)
        && !remaining.get(len).is_some_and(|ch| is_word_char(*ch))
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}
