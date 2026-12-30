//! Which variables a stretch of code names.

use crate::atom::{Atom, AtomSet, atom};
use crate::text_scan::is_ident_byte;

/// The variables a stretch of code names, read off its text, or that it may
/// use any.
///
/// What is written in a comment or a string counts as well: the answer is
/// for ruling out that the code uses a variable, never for proving it does.
pub(crate) struct UsedVariables {
    /// `None` when the code can reach a variable without naming it.
    names: Option<AtomSet>,
}

impl UsedVariables {
    /// What reads or writes variables of the scope it runs in by a name the
    /// code need not spell with a `$`.
    const REACH_ANY: [&'static [u8]; 9] = [
        b"compact",
        b"eval",
        b"extract",
        b"get_defined_vars",
        b"include",
        b"include_once",
        b"parse_str",
        b"require",
        b"require_once",
    ];

    /// What code that may use any variable uses.
    pub(crate) fn any() -> Self {
        UsedVariables { names: None }
    }

    pub(crate) fn of(code: &str) -> Self {
        let bytes = code.as_bytes();
        let mut names = AtomSet::default();
        let mut at = 0;
        while at < bytes.len() {
            let dollar = bytes[at] == b'$';
            let start = at + usize::from(dollar);
            let end = bytes[start..]
                .iter()
                .position(|b| !is_ident_byte(*b))
                .map_or(bytes.len(), |len| start + len);
            if dollar {
                // `$$name`, `${expr}` and `$GLOBALS['name']`; a `$` in front of anything else
                // that is no name is text.
                if matches!(bytes.get(start), Some(b'$' | b'{')) || &bytes[start..end] == b"GLOBALS"
                {
                    return Self::any();
                }
                if end > start {
                    names.insert(atom(&code[at..end]));
                }
            } else if Self::REACH_ANY
                .iter()
                .any(|name| bytes[start..end].eq_ignore_ascii_case(name))
            {
                return Self::any();
            }
            at = end.max(at + 1);
        }
        UsedVariables { names: Some(names) }
    }

    /// Whether the code may read or write what the scope key `key` stands
    /// for.  Only a variable, or an offset of one, can be ruled out: a
    /// property or a call's result can change through any call.
    pub(crate) fn may_use(&self, key: &Atom) -> bool {
        let Some(names) = &self.names else {
            return true;
        };
        let key = key.as_str();
        if !key.starts_with('$') || key.contains("->") || key.contains("::") || key.contains('(') {
            return true;
        }
        key.match_indices('$').any(|(at, _)| {
            let end = key.as_bytes()[at + 1..]
                .iter()
                .position(|b| !is_ident_byte(*b))
                .map_or(key.len(), |len| at + 1 + len);
            names.contains(&atom(&key[at..end]))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uses(code: &str, key: &str) -> bool {
        UsedVariables::of(code).may_use(&atom(key))
    }

    #[test]
    fn a_variable_the_code_does_not_name_is_not_used() {
        let code = "while ($row = next($rows)) { echo \"$row[id] {$name}\"; }";
        for used in ["$row", "$rows", "$name", "$rows[\"a\"]", "$map[$name]"] {
            assert!(uses(code, used), "{used}");
        }
        for unused in ["$ro", "$names", "$other", "$other[\"a\"]"] {
            assert!(!uses(code, unused), "{unused}");
        }
        // A call may write any property, and return anything.
        for unknown in ["$other->name", "count($other)", "Foo::$bar"] {
            assert!(uses(code, unknown), "{unknown}");
        }
    }

    #[test]
    fn code_that_looks_variables_up_by_name_may_use_any() {
        for code in [
            "$$name = 1;",
            "$GLOBALS['name'] = 1;",
            "echo \"${name}\";",
            "Extract($row);",
            "compact('a');",
            "require 'part.php';",
        ] {
            assert!(uses(code, "$other"), "{code}");
        }
        assert!(!uses(
            "/* required */ includes('a.php'); 'US$ 5';",
            "$other"
        ));
    }
}
