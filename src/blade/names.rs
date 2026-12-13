//! The names Blade templates and their lowering use: which files are
//! templates, and the classes and functions the preprocessor synthesizes.

/// Whether `name` is a function the lowering declared for itself rather
/// than one the template wrote: the wrapper holding the template body, or
/// one of the marker functions its directives compile to.
///
/// They have to resolve, or every marker call the lowering emits reads as
/// a call to a function that does not exist, but they are boilerplate no
/// file wrote: nothing should offer them as a symbol of the project.
pub fn is_synthetic_function(name: &str) -> bool {
    name == crate::template::WRAPPER_FUNCTION || super::markers::is_marker(name)
}

/// The variable a component tag binds its instance to, matching the name
/// Blade's own compiled output uses.
///
/// No caller assigns it and a template that renders a component may never
/// read it, so it is exempt from the unused-variable diagnostic the way
/// `$loop` is.
pub const COMPONENT_VAR: &str = "component";

/// What Laravel instantiates for a component tag that names a template
/// with no class of its own.
pub const ANONYMOUS_COMPONENT: &str = "Illuminate\\View\\AnonymousComponent";

/// Prefix of the class the preprocessor wraps a template's body in when
/// the template renders with a component instance bound to `$this`.
const SCOPE_CLASS_PREFIX: &str = "__blade_scope_";

/// The name of the synthesized subclass whose method holds the body of a
/// template rendered with `fqn` bound to `$this`.
///
/// Deriving the name from the bound class keeps two templates backed by
/// different classes from colliding in the project-wide class index; two
/// templates backed by the *same* class do collide, but they synthesize
/// the identical class, so nothing is lost.
pub fn scope_class_name(fqn: &str) -> String {
    format!(
        "{SCOPE_CLASS_PREFIX}{}",
        fqn.trim_matches('\\').replace('\\', "_")
    )
}

/// Whether a class name is one [`scope_class_name`] produced.
pub fn is_scope_class(name: &str) -> bool {
    name.starts_with(SCOPE_CLASS_PREFIX)
}

/// Prefix of the name the preprocessor gives the anonymous class a
/// single-file Livewire component carries in its template.
const VIEW_COMPONENT_PREFIX: &str = "__livewire_view_";

/// The name the anonymous class of a view-based component is known by
/// across the project, derived from the file it is written in: the
/// template of a single-file component, the PHP file of a multi-file one.
/// The template's body, the tags that render the component, and the
/// `wire:` attributes in its view can then all name the class.
///
/// The file's stem keeps the name readable where it surfaces (a hover on
/// `$this`); a hash of the whole path keeps two components with the same
/// file name in different directories apart in the project-wide class
/// index.
fn view_component_class_name(path: &str) -> String {
    let path = path.replace('\\', "/");
    let file = path.rsplit('/').next().unwrap_or(&path);
    let stem = file
        .strip_suffix(".blade.php")
        .or_else(|| file.strip_suffix(".php"))
        .unwrap_or(file);
    let stem = super::discovery::strip_zap(stem);
    // FNV-1a: stable across runs and platforms, unlike the std hasher.
    let mut hash: u32 = 0x811c_9dc5;
    for byte in path.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    let mut name = String::with_capacity(VIEW_COMPONENT_PREFIX.len() + stem.len() + 9);
    name.push_str(VIEW_COMPONENT_PREFIX);
    name.extend(
        stem.chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' }),
    );
    name.push_str(&format!("_{hash:08x}"));
    name
}

/// [`view_component_class_name`] for the template at `path`, spelled
/// canonically: the parsed template's URI and the path a `<livewire:…>`
/// tag resolves to can name the same file differently (a short 8.3 name
/// or another drive-letter case on Windows, a symlink), and both must
/// arrive at the same class.
pub(crate) fn view_component_class_name_for_path(path: &std::path::Path) -> String {
    view_component_class_name(&crate::util::canonical_path_for_comparison(path).to_string_lossy())
}

/// [`view_component_class_name`] for the template at `uri`.
pub(crate) fn view_component_class_name_for_uri(uri: &str) -> String {
    match crate::util::uri_to_path(uri) {
        Some(path) => view_component_class_name_for_path(&path),
        None => view_component_class_name(uri),
    }
}

/// Whether a class name is one [`view_component_class_name`] produced.
pub fn is_view_component_class(name: &str) -> bool {
    name.trim_start_matches('\\')
        .starts_with(VIEW_COMPONENT_PREFIX)
}

/// The name the class of the single-file component at `uri` is declared
/// under, when the template carries one.
pub(crate) fn template_component_class(uri: &str, content: &str) -> Option<String> {
    super::discovery::leading_class_block(content).then(|| view_component_class_name_for_uri(uri))
}

/// The PHP file holding the class of the Livewire 4 multi-file component
/// whose view is the template at `view`, when it is one: the two sit side
/// by side in a directory named after them (`⚡counter/counter.php` beside
/// `⚡counter/counter.blade.php`).
pub(crate) fn multi_file_component_php(view: &std::path::Path) -> Option<std::path::PathBuf> {
    let stem = view.file_name()?.to_str()?.strip_suffix(".blade.php")?;
    if !in_component_dir(view, stem) {
        return None;
    }
    let php = view.with_file_name(format!("{stem}.php"));
    php.is_file().then_some(php)
}

/// The view of the Livewire 4 multi-file component whose class the PHP
/// file at `php` holds, when it holds one (see [`multi_file_component_php`]).
pub(crate) fn multi_file_component_view(php: &std::path::Path) -> Option<std::path::PathBuf> {
    let file = php.file_name()?.to_str()?;
    if file.ends_with(".blade.php") {
        return None;
    }
    let stem = file.strip_suffix(".php")?;
    if !in_component_dir(php, stem) {
        return None;
    }
    let view = php.with_file_name(format!("{stem}.blade.php"));
    view.is_file().then_some(view)
}

/// Whether the file at `path` sits in the directory a multi-file component
/// named `stem` keeps its files in, Livewire's marker on it or not.
fn in_component_dir(path: &std::path::Path, stem: &str) -> bool {
    path.parent()
        .and_then(std::path::Path::file_name)
        .and_then(|dir| dir.to_str())
        .is_some_and(|dir| super::discovery::strip_zap(dir) == stem)
}

/// The contents of the plain string literal `text` starts with, as a
/// slice of `text` so a caller can derive its span.
///
/// A double-quoted literal that interpolates names nothing that can be
/// read statically, so it yields nothing.
pub(crate) fn plain_string_literal(text: &str) -> Option<&str> {
    let quote = text.chars().next().filter(|ch| *ch == '\'' || *ch == '"')?;
    let rest = &text[quote.len_utf8()..];
    let value = &rest[..rest.find(quote)?];
    if quote == '"' && value.contains(['$', '{']) {
        return None;
    }
    Some(value)
}

/// Check whether a URI refers to a Blade template file.
pub fn is_blade_file(uri: &str) -> bool {
    uri.ends_with(".blade.php")
}

/// How Laravel renders a Blade template, which decides what it gets in
/// scope beyond the data its caller passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TemplateKind {
    /// An ordinary view rendered through `view()` or `@include`.
    #[default]
    View,
    /// A component view, which additionally receives `$attributes` and
    /// `$slot`.
    Component,
}

/// Classify a Blade template from its path and source.
///
/// Either signal is conclusive on its own: the template sits in a
/// `components` directory (Laravel's anonymous-component convention, and
/// where a class-based component's default view lives), or it uses a
/// directive only a component can use.  The directive has to be a real one:
/// a `@props` inside a comment, `@verbatim`, or `@php` block is inert to
/// Blade and makes nothing a component.
pub fn template_kind(uri: &str, content: &str) -> TemplateKind {
    if uri.contains("/components/") || super::signature::declares_component_directive(content) {
        TemplateKind::Component
    } else {
        TemplateKind::View
    }
}
