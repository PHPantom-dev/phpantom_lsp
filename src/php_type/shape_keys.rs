//! Array keys as PHP stores them, and the keys a shape entry is recorded
//! under.

use std::borrow::Cow;

use super::*;

/// Whether PHP stores this string as an integer array key.
///
/// Only canonical decimal spellings are coerced: `"8"` and `"-8"` become
/// integer keys, while `"+8"`, `"08"`, decimal fractions, and values outside
/// the platform integer range remain strings.
pub(crate) fn is_decimal_int_array_key(content: &str) -> bool {
    is_canonical_int_key(content)
}

/// Whether `isset($string[$key])` can hold for this string key: PHP only
/// sets a string's integer offsets, and accepts any integer-numeric
/// spelling of one (`"1"`, `"01"`, `" 1"`, `"+1"`), but not a fraction
/// (`"1.0"`), a trailing non-digit (`"1x"`), or a word.
pub(crate) fn may_be_set_string_offset(key: &str) -> bool {
    let trimmed = key.trim_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let digits = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Whether reading `$string[$key]` can yield a character.  A key that does
/// not begin with an integer names no offset at all: the read throws, and
/// under `??` it falls back to the default.  A leading-numeric one (`"1x"`)
/// still reads the character at that integer, with a warning.
pub(crate) fn may_read_string_offset(key: &str) -> bool {
    let trimmed = key.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let digits = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
    digits.bytes().next().is_some_and(|b| b.is_ascii_digit())
}

/// The integer key a `[]` append writes to a shape holding `entries`, as
/// far as the entries say.
///
/// Positional entries take the next free index in order, an explicit
/// integer key raises the cursor past itself, and string keys leave it
/// alone. Returns `None` when an optional integer-keyed entry leaves the
/// next index unknowable. An `unset()` can leave the index past every
/// entry; [`PhpType::next_free_index`] knows that one too.
pub(crate) fn next_append_index(entries: &[ShapeEntry]) -> Option<i64> {
    let mut next: i64 = 0;
    for entry in entries {
        let index = match entry.key.as_deref() {
            None => Some(next),
            Some(key) => canonical_int_key(key),
        };
        let Some(index) = index else { continue };
        if entry.optional {
            return None;
        }
        next = next.max(index.checked_add(1)?);
    }
    Some(next)
}

/// The shape key an entry written under `Foo::class` is recorded with: the
/// constant's spelling, which is how a docblock writes the same key and
/// which keeps it a `class-string<Foo>` when the keys are read back.
pub(crate) fn class_name_shape_key(class: &str) -> String {
    format!("{class}::class")
}

/// The two sides of the last `::` in `text`.
///
/// Every key of every shape compared is asked, and hardly any holds a
/// colon at all, so that is ruled out before searching for the pair.
fn split_at_member(text: &str) -> Option<(&str, &str)> {
    memchr::memchr(b':', text.as_bytes())?;
    text.rsplit_once("::")
}

/// The class a shape key spelled `Foo::class` is the name of.
pub(crate) fn class_name_key(key: &str) -> Option<&str> {
    let (class, constant) = split_at_member(key)?;
    (constant.eq_ignore_ascii_case("class") && is_class_name_spelling(class)).then_some(class)
}

/// Whether `text` is spelled like a class name, qualified or not.
fn is_class_name_spelling(text: &str) -> bool {
    let text = text.strip_prefix('\\').unwrap_or(text);
    !text.is_empty()
        && text.split('\\').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || !c.is_ascii())
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii())
        })
}

/// The class a shape key spelled `Foo::CONSTANT` reads its constant from,
/// and the constant's name.
pub(crate) fn class_constant_key(key: &str) -> Option<(&str, &str)> {
    let (class, constant) = split_at_member(key)?;
    (is_class_name_spelling(class) && is_class_name_spelling(constant) && !constant.contains('\\'))
        .then_some((class, constant))
}

/// The class and the member a type spelled `Foo::BAR`, `Foo::BAR_*` or
/// `Foo::class` names.  The member may carry `*` wildcards, which a shape
/// key never does.
pub(crate) fn class_member_reference(text: &str) -> Option<(&str, &str)> {
    // Asked of every named type, nearly none of which hold a `:`.
    let member_at = memchr::memrchr(b':', text.as_bytes())? + 1;
    let class = text[..member_at].strip_suffix("::")?;
    class_member_reference_parts(class, &text[member_at..])
}

/// The bound class and the member of a `static::NAME` reference bound over
/// a class, `static(Foo)::NAME`: the constant read on whichever class the
/// receiver is at runtime, `Foo` or one of its subclasses.
pub(crate) fn late_static_member_reference(text: &str) -> Option<(&str, &str)> {
    let (bound, member) = text.strip_prefix("static(")?.split_once(")::")?;
    class_member_reference_parts(bound, member)
}

fn class_member_reference_parts<'a>(class: &'a str, member: &'a str) -> Option<(&'a str, &'a str)> {
    let is_member_spelling = !member.is_empty()
        && member
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '*' || !c.is_ascii())
        && !member.starts_with(|c: char| c.is_ascii_digit());
    (is_class_name_spelling(class) && is_member_spelling).then_some((class, member))
}

/// The spelling of a `static::NAME` reference bound over `class`, read back
/// by [`late_static_member_reference`].
pub(crate) fn late_static_member_text(class: &str, member: &str) -> String {
    format!("static({class})::{member}")
}

/// The runtime array key each shape entry occupies, in order.
///
/// A positional entry takes the next free integer index, mirroring the
/// literal or the sequence of appends it was tracked from, and an explicit
/// integer key moves that cursor past itself. Returns `None` once an entry
/// that may be absent leaves a later positional entry's index in doubt,
/// since pairing two shapes up is only decidable when both sides' keys are.
pub(crate) fn runtime_shape_keys(entries: &[ShapeEntry]) -> Option<Vec<String>> {
    let keys = runtime_shape_key_spellings(entries)?;
    Some(keys.into_iter().map(Cow::into_owned).collect())
}

/// [`runtime_shape_keys`], borrowing every key the entries spell out.
pub(crate) fn runtime_shape_key_spellings(entries: &[ShapeEntry]) -> Option<Vec<Cow<'_, str>>> {
    let mut keys = Vec::with_capacity(entries.len());
    each_runtime_key(entries, |key| {
        keys.push(match key {
            RuntimeKey::Position(index) => Cow::Owned(index.to_string()),
            RuntimeKey::Spelled(key) => Cow::Borrowed(key),
        });
    })?;
    Some(keys)
}

/// The runtime array key of one shape entry.
enum RuntimeKey<'a> {
    /// The index a positional entry's place counts out.
    Position(i64),
    /// The key the entry spells out.
    Spelled(&'a str),
}

/// Visit the key of each entry, in order, as [`runtime_shape_keys`] has
/// them. `None` where that is, once the entries before were visited.
fn each_runtime_key<'a>(
    entries: &'a [ShapeEntry],
    mut visit: impl FnMut(RuntimeKey<'a>),
) -> Option<()> {
    let mut next: i64 = 0;
    let mut shifted = false;
    for entry in entries {
        match entry.key.as_deref() {
            None => {
                if shifted {
                    return None;
                }
                visit(RuntimeKey::Position(next));
                next = next.checked_add(1)?;
                shifted |= entry.optional;
            }
            Some(key) => {
                if let Some(index) = canonical_int_key(key) {
                    next = next.max(index.checked_add(1)?);
                    shifted |= entry.optional;
                }
                visit(RuntimeKey::Spelled(key));
            }
        }
    }
    Some(())
}

/// Whether one of the [`runtime_shape_keys`] of `entries` is the index
/// `slot`, or `None` when those are not known.
pub(crate) fn shape_lists_index(entries: &[ShapeEntry], slot: usize) -> Option<bool> {
    let index = i64::try_from(slot).ok();
    let mut listed = false;
    each_runtime_key(entries, |key| {
        listed |= match key {
            RuntimeKey::Position(position) => Some(position) == index,
            RuntimeKey::Spelled(key) => match index {
                Some(_) => canonical_int_key(key) == index,
                None => key == slot.to_string(),
            },
        };
    })?;
    Some(listed)
}

/// Spell `entries` by position when every one is there and they hold the
/// keys `0, 1, …` in order.
///
/// An entry that may be absent spells out its key, since a positional entry
/// after it would no longer sit at the index its position counts. Once a
/// write or a narrowing proves the entry is there after all, the shape is
/// the plain `array{A, B}` it reads as, and spelling it so keeps it equal to
/// that shape.
pub(crate) fn spell_sequential_keys_by_position(entries: &mut [ShapeEntry]) {
    if entries.iter().all(|entry| entry.key.is_none()) || entries.iter().any(|entry| entry.optional)
    {
        return;
    }
    // A positional entry past keys that run `0, 1, …` sits at its own index.
    let sequential = entries.iter().enumerate().all(|(index, entry)| {
        entry
            .key
            .as_deref()
            .is_none_or(|key| canonical_int_key(key) == i64::try_from(index).ok())
    });
    if sequential {
        for entry in entries {
            entry.key = None;
        }
    }
}

/// The type of the array key a runtime shape key stands for: the integer or
/// string literal it spells.
///
/// A class-constant key is stored as its spelling, which says nothing about
/// the key it evaluates to: `Foo::class` is the class's name, and any other
/// constant is only known to be some `array-key`.
pub(crate) fn shape_key_type(key: &str) -> PhpType {
    if is_canonical_int_key(key) {
        PhpType::literal_int(key)
    } else if let Some(class) = class_name_key(key) {
        PhpType::class_string(Some(PhpType::named(atom(class))))
    } else if class_constant_key(key).is_some() {
        PhpType::named(atom("array-key"))
    } else {
        PhpType::literal_string_value(key)
    }
}

/// The exact key a runtime shape key stands for: the integer or string
/// literal it spells, or the class name a `Foo::class` key names.
///
/// `None` for any other class-constant key, whose value is not read here.
pub(crate) fn shape_key_literal(key: &str) -> Option<PhpType> {
    if is_canonical_int_key(key) {
        Some(PhpType::literal_int(key))
    } else if let Some(class) = class_name_key(key) {
        Some(PhpType::class_name_literal(atom(class)))
    } else if class_constant_key(key).is_some() {
        None
    } else {
        Some(PhpType::literal_string_value(key))
    }
}

/// Whether a shape key is only known by its spelling: a class constant
/// other than `Foo::class`, whose value is not read here.
pub(crate) fn is_opaque_shape_key(key: &str) -> bool {
    class_name_key(key).is_none() && class_constant_key(key).is_some()
}

/// Whether an array with `keys`, in that order, may be one a shape with
/// `wider_keys` holds as far as the order goes: the keys both list come in
/// the same order in each. `ordered` says whether `keys` are known to come
/// in their order at all; when not, two keys the wider shape lists may
/// come either way round, which a wider shape that knows its order rules
/// out.
pub(crate) fn keys_keep_order(
    keys: &[Cow<'_, str>],
    ordered: bool,
    wider_keys: &KeyPositions<'_>,
) -> bool {
    let mut last = None;
    let mut shared = 0;
    for key in keys {
        let expected = last.map_or(0, |last| last + 1);
        if let Some(index) = wider_keys.find(key, expected) {
            if last.is_some_and(|last| index < last) {
                return false;
            }
            last = Some(index);
            shared += 1;
        }
    }
    ordered || shared < 2
}

/// Where each of a shape's keys sits, for comparing it against another
/// shape key by key.
///
/// Two shapes compared are usually listed in the same order, one perhaps
/// with a few more keys, so the key at the same position is tried first.
/// Past that, a shape long enough for a scan per key to add up gets a map
/// the first time the guess misses.
pub(crate) struct KeyPositions<'a> {
    keys: &'a [Cow<'a, str>],
    by_key: std::cell::OnceCell<FxMap<&'a str, usize>>,
}

impl<'a> KeyPositions<'a> {
    const MAP_FROM_LEN: usize = 16;

    pub(crate) fn new(keys: &'a [Cow<'a, str>]) -> Self {
        KeyPositions {
            keys,
            by_key: std::cell::OnceCell::new(),
        }
    }

    /// The position of `key`, which is most likely `hint`.
    pub(crate) fn find(&self, key: &str, hint: usize) -> Option<usize> {
        if self.keys.get(hint).is_some_and(|k| k == key) {
            return Some(hint);
        }
        if self.keys.len() < Self::MAP_FROM_LEN {
            return self.keys.iter().position(|k| k == key);
        }
        self.by_key
            .get_or_init(|| {
                self.keys
                    .iter()
                    .enumerate()
                    .map(|(at, key)| (&**key, at))
                    .collect()
            })
            .get(key)
            .copied()
    }
}
