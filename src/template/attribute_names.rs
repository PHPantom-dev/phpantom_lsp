//! The two spellings of a component attribute's name: the kebab-case one a
//! tag writes (`hair-analysis`) and the camelCase variable the component
//! binds it to (`$hairAnalysis`).  Blade and Tempest components follow the
//! same convention, which is also how a component class's name becomes the
//! tag that reaches it.

/// Convert a kebab-case attribute name to the camelCase variable name
/// Blade exposes it as (`Illuminate\Support\Str::camel`). A PHP variable
/// name cannot contain a hyphen, so only the camelCase form of a
/// hyphenated attribute is ever accessible inside the template.
pub(crate) fn camel_case_attr_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut upper_next = false;
    for ch in name.chars() {
        if ch == '-' || ch == '_' {
            upper_next = true;
            continue;
        }
        if upper_next {
            out.extend(ch.to_uppercase());
            upper_next = false;
        } else {
            out.push(ch);
        }
    }
    out
}

/// Convert a camelCase name to the kebab-case attribute (or tag-name)
/// segment it is written as, matching `Illuminate\Support\Str::kebab`: a
/// delimiter goes before every capital that isn't the first character, and
/// existing separators are kept.
///
/// The inverse of [`camel_case_attr_name`] for the names Blade round-trips
/// (`hairAnalysis` ↔ `hair-analysis`), and the transform that turns a
/// component class's name into the tag that reaches it.
pub(crate) fn kebab_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (i, ch) in name.char_indices() {
        if ch.is_uppercase() && i > 0 {
            out.push('-');
        }
        out.extend(ch.to_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kebab_matches_laravels_own_spelling() {
        assert_eq!(kebab_case("DatePicker"), "date-picker");
        assert_eq!(kebab_case("Alert"), "alert");
        assert_eq!(kebab_case("HTMLPurifier"), "h-t-m-l-purifier");
        assert_eq!(kebab_case("Create_Refund"), "create_-refund");
    }
}
