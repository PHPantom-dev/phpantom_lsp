use crate::blade::TemplateKind;
use crate::blade::source_map::BladeSourceMap;

/// The variables Blade puts in a component view's scope on top of the data
/// its caller passes: (name without `$`, docblock type, initialiser).
///
/// No caller passes these — Blade injects them when it renders the
/// component — so no signature or `@props` list can be expected to declare
/// them.
const COMPONENT_VARS: [(&str, &str, &str); 3] = [
    (
        "attributes",
        "\\Illuminate\\View\\ComponentAttributeBag",
        "new \\Illuminate\\View\\ComponentAttributeBag()",
    ),
    (
        "slot",
        "\\Illuminate\\View\\ComponentSlot",
        "new \\Illuminate\\View\\ComponentSlot()",
    ),
    ("componentName", "string", "''"),
];

/// A type string that is safe to place inside a one-line `/** @var … */`
/// docblock, or `mixed` when it is not.
///
/// Inferred types are rendered from expressions in caller files, so they
/// can carry arbitrary text: a literal-string type keeps its source form,
/// and PHP allows a real line break inside a quoted string. A line break
/// would add a prologue line the source map has to account for, and a
/// `*/` would close the docblock early and spill the rest into code.
/// Neither is worth reproducing faithfully, so such a type degrades to
/// `mixed` and the variable is still declared.
fn docblock_safe_type(type_string: &str) -> &str {
    let usable = !type_string.trim().is_empty()
        && !type_string.contains(['\n', '\r'])
        && !type_string.contains("*/");
    if usable { type_string } else { "mixed" }
}

/// Whether `name` (without the `$`) is something PHP can bind as a
/// variable.
///
/// A component tag's attributes become the template's variables, but an
/// attribute name is HTML, not PHP: `wire:model.live`, `@click` and
/// `x-on:keydown` are all legal there.  Blade hands the data to
/// `extract()`, which silently skips any key that is not a valid variable
/// name, so those attributes are reachable only through `$attributes`.
/// Declaring one anyway would emit `$wire:model.live = null;` into the
/// prologue and break the whole template with a syntax error.
fn is_php_variable_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_' || !first.is_ascii())
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || !ch.is_ascii())
}

/// What [`emit`] leaves for the caller to place.
pub(super) struct Prologue {
    /// The offset in the prologue where the hoisted `@use` imports are
    /// spliced in once the whole template has been scanned.
    pub uses_insert_at: usize,
    /// The opening of the function (or method) the template body is
    /// wrapped in, when it was not emitted at the end of the prologue.
    pub deferred_wrapper: Option<String>,
}

/// Emit the top-level prologue the template body is wrapped in.
///
/// With `defer_wrapper`, the opening of the wrapper is handed back instead
/// of ending the prologue, for a template whose first lines are top-level
/// PHP of their own (a single-file component's class).
///
/// See [`super::preprocess_with_vars`] for the priority chain the
/// declarations follow.
pub(super) fn emit(
    content: &str,
    injected_vars: &[(String, String)],
    kind: TemplateKind,
    this_class: Option<&str>,
    defer_wrapper: bool,
    virtual_php: &mut String,
    source_map: &mut BladeSourceMap,
) -> Prologue {
    let signature = crate::blade::signature::extract(content);
    // (name without `$`, the PHP that declares it), in priority order.
    let mut declared: Vec<(String, String)> = Vec::new();
    let mut declare = |name: &str, decl: String| {
        if !is_php_variable_name(name)
            || signature.declares(name)
            || declared.iter().any(|(existing, _)| existing == name)
        {
            return;
        }
        declared.push((name.to_string(), decl));
    };

    // `@props`/`@aware` entries. A literal default types its prop by the
    // literal's general type, since a caller may pass any other string for
    // a `'info'` default. Any other default is passed through a marker that
    // returns its argument's type, so whatever the type engine resolves it to
    // types the prop, and a default it cannot resolve leaves the prop `mixed`
    // rather than untyped. An entry without one is
    // a *required* prop, whose value the caller supplies, so it is declared
    // `mixed` rather than being invented as `null`. A `null` default says
    // the same thing, that the caller supplies the value, and typing the
    // prop `null` would make every use of it a type error.
    let entries = crate::blade::signature::extract_props(content)
        .into_iter()
        .chain(crate::blade::signature::extract_aware(content))
        .flatten();
    for entry in entries {
        let default = entry
            .default
            .as_deref()
            .filter(|default| !default.trim().eq_ignore_ascii_case("null"));
        let decl = match (default, entry.literal_type) {
            (Some(default), Some(type_name)) => format!(
                "/** @var {type_name} ${name} */\n${name} = {default};\n",
                name = entry.name
            ),
            (Some(default), None) => format!(
                "${} = {}({});\n",
                entry.name,
                crate::blade::markers::PROP_DEFAULT,
                default
            ),
            (None, _) => format!(
                "/** @var mixed ${name} */\n${name} = null;\n",
                name = entry.name
            ),
        };
        declare(&entry.name, decl);
    }

    if kind == TemplateKind::Component {
        for &(name, type_name, init) in &COMPONENT_VARS {
            declare(
                name,
                format!("/** @var {type_name} ${name} */\n${name} = {init};\n"),
            );
        }
    }

    for (name, type_string) in injected_vars {
        let type_string = docblock_safe_type(type_string);
        declare(
            name,
            format!("/** @var {type_string} ${name} */\n${name} = null;\n"),
        );
    }

    // ── Prologue ──
    // The marker functions the lowering calls are declared once for the
    // whole project, as a stub (see `blade::with_marker_stubs`), rather
    // than by every template that calls them.
    virtual_php.push_str("<?php\n");
    // Where hoisted `@use` imports are spliced in once the whole
    // template has been scanned: still in the prologue, so they precede
    // every name they import (name resolution runs in source order and
    // an import written after a use of the name does not apply to it).
    let uses_insert_at = virtual_php.len();
    virtual_php.push_str("/** @var \\Illuminate\\Support\\ViewErrorBag $errors */\n");
    virtual_php.push_str("$errors = new \\Illuminate\\Support\\ViewErrorBag();\n");
    virtual_php.push_str("/** @var \\Illuminate\\View\\Factory $__env */\n");
    virtual_php.push_str("$__env = new \\Illuminate\\View\\Factory();\n");
    // Laravel's own `ViewServiceProvider` shares the application with every
    // view, so no project provider registers it.
    virtual_php.push_str("/** @var \\Illuminate\\Foundation\\Application $app */\n");
    virtual_php.push_str("$app = new \\Illuminate\\Foundation\\Application();\n");
    for (_, decl) in &declared {
        virtual_php.push_str(decl);
    }

    let wrapper = wrapper_opener(this_class, declared.iter().map(|(name, _)| name.as_str()));
    let deferred_wrapper = if defer_wrapper {
        Some(wrapper)
    } else {
        virtual_php.push_str(&wrapper);
        virtual_php.push('\n');
        None
    };
    // Derive the prologue height from what was actually emitted rather
    // than assuming a line count per injected variable.  Every Blade
    // position is offset by this number, so a type string that carried
    // an unexpected line break would shift the whole file.
    source_map.prologue_lines = virtual_php.matches('\n').count() as u32;

    Prologue {
        uses_insert_at,
        deferred_wrapper,
    }
}

/// The opening of the function the template body is wrapped in, on one
/// line and without a line break.
///
/// Wrapping the body in a function makes the diagnostic collectors (which
/// only analyse function/method bodies) treat the Blade content as
/// analysable code.  The closing brace is appended after the main loop.
/// `$errors`/`$__env`/`$app` (and every `declared` variable) are assigned
/// in the outer scope, so they are pulled in with `global`; otherwise
/// every use of them inside the wrapped function is a false-positive
/// "undefined variable".
///
/// A template that renders with a component instance bound gets a method
/// of a subclass of that component instead, so `$this` resolves off the
/// component the way it does in any other method body.  The subclass is
/// abstract: it exists only to carry the body, and a concrete one would be
/// reported for every method its parent leaves abstract.
fn wrapper_opener<'a>(this_class: Option<&str>, declared: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    if let Some(fqn) = this_class {
        out.push_str("abstract class ");
        out.push_str(&crate::blade::scope_class_name(fqn));
        out.push_str(" extends \\");
        out.push_str(fqn.trim_matches('\\'));
        out.push_str(" { public ");
    }
    out.push_str("function ");
    out.push_str(crate::template::WRAPPER_FUNCTION);
    out.push_str("() { global $errors, $__env, $app");
    for name in declared {
        out.push_str(", $");
        out.push_str(name);
    }
    out.push(';');
    out
}
