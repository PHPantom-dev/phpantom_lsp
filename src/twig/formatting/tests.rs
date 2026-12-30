//! What the built-in formatter writes, and what a project's `mago.toml`
//! changes about it.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::config::FormattingConfig;
use crate::formatting::FormattingStrategy;
use crate::template::TemplateFormatOptions as Options;

use super::{format_template, format_twig_content};

const PAGE: &str = "page.html.twig";

/// Format `input`, which is not to be left alone, as the template `name`.
fn format_as(name: &str, input: &str, options: &Options) -> String {
    format_template(input, Path::new(name), options, None)
        .unwrap_or_else(|| panic!("not formatted:\n{input}"))
}

/// Format `input` and check it against `expected`, then check what holds
/// for every template: the result is formatted, and nothing but spaces and
/// tabs changed on any line.
fn check(input: &str, expected: &str) {
    check_as(PAGE, input, expected, &Options::default());
}

fn check_as(name: &str, input: &str, expected: &str, options: &Options) {
    let actual = format_as(name, input, options);
    assert_eq!(
        actual, expected,
        "\n--- input ---\n{input}\n--- actual ---\n{actual}"
    );
    assert_eq!(
        format_as(name, &actual, options),
        actual,
        "formatting is not idempotent"
    );
    let visible = |text: &str| -> Vec<String> {
        text.split('\n')
            .map(|line| line.replace([' ', '\t'], ""))
            .collect()
    };
    assert_eq!(visible(input), visible(&actual));
}

/// Check that `expected` is what comes out of it without its indentation.
fn check_layout(expected: &str) {
    check_layout_with(expected, &Options::default());
}

fn check_layout_with(expected: &str, options: &Options) {
    let flat: Vec<&str> = expected.split('\n').map(str::trim_start).collect();
    check_as(PAGE, &flat.join("\n"), expected, options);
}

/// Check that nothing about `input` changes.
fn check_kept(input: &str) {
    check(input, input);
}

fn is_left_alone(name: &str, input: &str) -> bool {
    format_template(input, Path::new(name), &Options::default(), None).is_none()
}

// ── Indentation ─────────────────────────────────────────────────

#[test]
fn elements_and_blocks_indent_what_is_in_them() {
    check_layout(
        r#"{% extends 'base.html.twig' %}

{% block body %}
    <div>
        {% for post in posts %}
            <h2>{{ post.title }}</h2>
            {% if post.tags is empty %}
                <p>No tags</p>
            {% elseif post.isPublic %}
                {{ include('post/_tags.html.twig') }}
            {% else %}
                <p>Hidden</p>
            {% endif %}
        {% else %}
            <p>No posts</p>
        {% endfor %}
    </div>
{% endblock %}
"#,
    );
    check_layout(
        r#"{% embed 'card.html.twig' with {wide: true} %}
    {% block title %}
        {% apply upper %}
            <b>Title</b>
        {% endapply %}
    {% endblock title %}
{% endembed %}
{% macro input(name) %}
    <input name="{{ name }}">
{% endmacro %}
"#,
    );
}

#[test]
fn a_tag_without_a_body_indents_nothing() {
    check_layout(
        r#"{% block title 'Home' %}
{% set total = 1 %}
{% include 'menu.html.twig' %}
{% trans 'Home' %}
{% set intro %}
    <p>Hello</p>
{% endset %}
<p>After</p>
"#,
    );
}

#[test]
fn a_tag_of_an_extension_has_a_body_when_its_end_tag_is_there() {
    check_layout(
        r#"{% acme_box 'wide' %}
    {% acme_hit 'page' %}
    <p>In a box</p>
{% endacme_box %}
{% acme_hit 'page' %}
<p>After</p>
"#,
    );
    // An end tag that closes nothing closes nothing.
    check_layout("<div>\n    {% endacme_box %}\n    <p>x</p>\n</div>\n");
}

#[test]
fn a_case_is_one_level_inside_its_switch() {
    check_layout(
        r#"{% switch entry.type %}
    {# The first #}
    {% case 'news' %}
        <p>News</p>
    {% default %}
        <p>Other</p>
{% endswitch %}
"#,
    );
}

#[test]
fn what_a_block_opens_or_closes_stays_in_the_block() {
    check_layout(
        r#"<main>
    {% if wrap %}
        <div>
    {% endif %}
    <p>Text</p>
    {% if wrap %}
        </div>
    {% endif %}
    <p>After</p>
</main>
"#,
    );
    // Whichever branch runs opens the element, so what closes it is told
    // apart from the end of the one around it.
    check_layout(
        r#"<div>
    {% if wide %}
        <div class="wide">
    {% else %}
        <div>
    {% endif %}
    <p>Text</p>
    </div>
    <p>After</p>
</div>
"#,
    );
}

#[test]
fn a_line_opens_one_level_however_much_it_opens() {
    check_layout(
        r#"{% block body %}<div>
    <ul><li>
        {% if a %}{% if b %}
            One
        {% endif %}{% endif %}
    </li></ul>
</div>{% endblock %}
"#,
    );
}

#[test]
fn an_element_ends_where_the_next_one_implies_it() {
    check_layout(
        r#"<ul>
    <li>One
    <li>
        Two
    <li>Three
</ul>
<table>
    <tr>
        <td>A
        <td>B
    <tr>
        <td>C
</table>
<p>After</p>
"#,
    );
}

#[test]
fn a_document_is_indented_from_its_root() {
    check_layout(
        r#"<!DOCTYPE html>
<html lang="{{ app.locale }}">
    <head>
        <meta charset="utf-8">
        <title>{% block title %}{% endblock %}</title>
    </head>
    <body>
        {% block body %}{% endblock %}
    </body>
</html>
"#,
    );
}

#[test]
fn an_attribute_list_is_indented_with_the_tags_in_it() {
    check_layout(
        r#"<a
    href="{{ path('home') }}"
    {% if active %}
        class="active"
    {% endif %}
    title="{{ a > b ? 'More' : "Less" }}"
>
    Home
</a>
<input class="{% if a %}a{% endif %}"
    name="b">
<p>After</p>
"#,
    );
}

#[test]
fn an_element_can_have_a_name_the_template_computes() {
    check_layout(
        r#"<{{ tag|default('h2') }} class="title">
    <b>{{ title }}</b>
</{{ tag }}>
<p>After</p>
"#,
    );
}

/// `form_start()` writes a `<form>` and `form_end()` the `</form>`.
#[test]
fn the_form_functions_of_symfony_indent_the_form() {
    check_layout(
        r#"{{ form_start(form, {attr: {novalidate: true}}) }}
    {{ form_errors(form) }}
    <div>
        {{ form_row(form.name) }}
    </div>
{{ form_end(form) }}
<p>After</p>
"#,
    );
    // The end tag may be written out.
    check_layout("{{ form_start(form) }}\n    {{ form_rest(form) }}\n</form>\n<p>After</p>\n");
    check_layout("{{ form_start(form) ~ form_end(form) }}\n<p>After</p>\n");
    check_layout("{# {{ form_start(form) }} #}\n<p>After</p>\n");
}

#[test]
fn some_elements_and_bodies_are_kept() {
    check(
        r#"<div>
<pre>
  kept
    {{ x }}
</pre>
<textarea>
 a
</textarea>
{% verbatim %}
  {{x}}
{% if %}
{% endverbatim %}
<p>After</p>
</div>
"#,
        r#"<div>
    <pre>
  kept
    {{ x }}
</pre>
    <textarea>
 a
</textarea>
    {% verbatim %}
  {{x}}
{% if %}
    {% endverbatim %}
    <p>After</p>
</div>
"#,
    );
}

/// A translation is looked up by the text it is for, line breaks and
/// indentation included, except for what is around it.
#[test]
fn a_text_to_translate_is_kept_when_its_lines_are_part_of_it() {
    check(
        r#"<div>
{% trans %}
  Hello
    {{ name }}
{% endtrans %}
{% trans with {'%name%': name} %}
Hello %name%
{% endtrans %}
</div>
"#,
        r#"<div>
    {% trans %}
  Hello
    {{ name }}
    {% endtrans %}
    {% trans with {'%name%': name} %}
        Hello %name%
    {% endtrans %}
</div>
"#,
    );
}

#[test]
fn scripts_styles_and_markdown_move_as_a_unit() {
    check(
        r#"<div>
<script>
  if (a) {
    b({{ c|json_encode }});
  }
</script>
<style>
p {
  color: red;
}
</style>
{% apply markdown_to_html %}
  # Title

      code
{% endapply %}
</div>
"#,
        r#"<div>
    <script>
        if (a) {
          b({{ c|json_encode }});
        }
    </script>
    <style>
        p {
          color: red;
        }
    </style>
    {% apply markdown_to_html %}
        # Title

            code
    {% endapply %}
</div>
"#,
    );
}

/// A line is only written at the level of what it closes when that is the
/// first thing on it.
#[test]
fn a_block_can_end_after_the_element_it_starts_in() {
    check_layout(
        r#"<div>
    <script>{% if a %}</script>
        <p>x</p>
        <script>{% endif %}</script>
    <p>After</p>
</div>
"#,
    );
}

#[test]
fn a_tag_or_comment_over_several_lines_moves_with_its_first_line() {
    check(
        r#"<div>
{#
   Note
     more
#}
        <!--
          Note
        -->
{{ include('a.html.twig', {
    title: 'A',
}) }}
{% if a
    and b %}
<p>x</p>
{% endif %}
</div>
"#,
        r#"<div>
    {#
       Note
         more
    #}
    <!--
      Note
    -->
    {{ include('a.html.twig', {
        title: 'A',
    }) }}
    {% if a
        and b %}
        <p>x</p>
    {% endif %}
</div>
"#,
    );
}

/// The whitespace in a string is part of what it says.
#[test]
fn the_lines_of_a_string_are_kept() {
    check(
        "<div>\n{{ 'a\n  b'|nl2br }}\n<p>x</p>\n</div>\n",
        "<div>\n    {{ 'a\n  b'|nl2br }}\n    <p>x</p>\n</div>\n",
    );
}

#[test]
fn the_editor_says_what_a_level_is() {
    check_layout_with(
        "<ul>\n  {% for a in b %}\n    <li>{{ a }}</li>\n  {% endfor %}\n</ul>\n",
        &Options::with_indent("  ".to_string()),
    );
    check_layout_with(
        "<ul>\n\t{% for a in b %}\n\t\t<li>{{ a }}</li>\n\t{% endfor %}\n</ul>\n",
        &Options::with_indent("\t".to_string()),
    );
}

#[test]
fn line_endings_and_blank_lines_are_kept() {
    check(
        "<div>\r\n<p>{{x}}</p>\r\n\r\n\r\n{% if a %}\r\n<b>y</b>\r\n{% endif %}\r\n</div>\r\n",
        "<div>\r\n    <p>{{ x }}</p>\r\n\r\n\r\n    {% if a %}\r\n        <b>y</b>\r\n    {% endif %}\r\n</div>\r\n",
    );
    assert_eq!(format_as(PAGE, "", &Options::default()), "");
}

// ── Spacing ─────────────────────────────────────────────────────

#[test]
fn tags_are_spaced_the_way_the_coding_standards_ask_for() {
    for (input, expected) in [
        ("{{x}}", "{{ x }}"),
        ("{{   x   }}", "{{ x }}"),
        ("{{-x-}}", "{{- x -}}"),
        ("{{~  x  ~}}", "{{~ x ~}}"),
        ("{%if a%}b{%endif%}", "{% if a %}b{% endif %}"),
        ("{#x#}", "{# x #}"),
        ("{{ x | upper }}", "{{ x|upper }}"),
        ("{{ x|slice( 0,2 ) }}", "{{ x|slice(0, 2) }}"),
        ("{{ a . b [ 0 ] }}", "{{ a.b[0] }}"),
        ("{{ a?b:c }}", "{{ a ? b : c }}"),
        ("{{ a~b }}", "{{ a ~ b }}"),
        ("{{ a+b*c==d }}", "{{ a + b * c == d }}"),
        ("{{ 1 .. 3 }}", "{{ 1..3 }}"),
        ("{{ {a:1,'b':2} }}", "{{ {a: 1, 'b': 2} }}"),
        ("{{ [ 1,2 ] }}", "{{ [1, 2] }}"),
        ("{% set a=1 %}", "{% set a = 1 %}"),
        (
            "{% for a,b in c %}{% endfor %}",
            "{% for a, b in c %}{% endfor %}",
        ),
        ("{{ x is not  empty }}", "{{ x is not empty }}"),
        // The text of a string is not code, and neither is what is around
        // the tags.
        (
            "a|b {{ 'a  |  b'|raw }} {a:1}",
            "a|b {{ 'a  |  b'|raw }} {a:1}",
        ),
        // Nobody knows how a tag of an extension reads its arguments.
        ("{%acme_hit  a , b%}", "{% acme_hit  a , b %}"),
    ] {
        check(input, expected);
    }
}

#[test]
fn the_lines_of_a_tag_are_neither_joined_nor_broken() {
    check(
        r#"{{ include('a.html.twig',{
    title:'A',
    items : [ 1,2 ]
}) }}
"#,
        r#"{{ include('a.html.twig', {
    title: 'A',
    items: [1, 2]
}) }}
"#,
    );
    check_kept("{% if\n    a\n%}\n{% endif %}\n");
    let long = "a".repeat(300);
    check_kept(&format!("{{{{ f({long}, {long}) }}}}\n"));
}

#[test]
fn an_inline_comment_ends_where_its_line_does() {
    check(
        "{{\n    a # don't\n    |upper # b\n}}\n",
        "{{\n    a # don't\n    |upper # b\n}}\n",
    );
}

/// An extension can add an operator, and a template may be half written.
#[test]
fn a_tag_that_cannot_be_read_does_not_stop_the_lines_from_being_laid_out() {
    check(
        "<div>\n{{a b|c}}\n{{d}}\n</div>\n",
        "<div>\n    {{a b|c}}\n    {{d}}\n</div>\n",
    );
}

#[test]
fn a_template_with_a_tag_that_never_ends_is_left_alone() {
    assert!(is_left_alone(PAGE, "<div>\n<p>{{ x</p>\n</div>\n"));
    assert!(is_left_alone(PAGE, "<div>\n{# x\n<p>{{x}}</p>\n</div>\n"));
}

#[test]
fn a_half_written_template_is_formatted_or_left_alone() {
    for input in [
        "<div",
        "<div class=\"unterminated",
        "<div class=\"{{ a }}",
        "<div {% if a %}",
        "{% if a %}\n<p>",
        "{% endif %}{% else %}{% case 1 %}</div>",
        "{% if a %}{% for b in c %}{% endif %}\n<p>",
        "{{}}{%%}{##}",
        "{{-}}{%-%}{{--}}{%~~%}",
        "{% verbatim %}\n<p>",
        "{% endverbatim %}",
        "<script>\nvar x;",
        "<pre>\n  x",
        "<{{ tag }}",
        "</{{ tag }}>",
        "<!--",
        "<\n</\n<//>",
        "{{ {a: {b: [(1)]}} }}\n",
        "{{ 'přehled' }}\n<p>ž</p>",
    ] {
        let options = Options::default();
        let Some(once) = format_template(input, Path::new(PAGE), &options, None) else {
            continue;
        };
        assert_eq!(format_as(PAGE, &once, &options), once, "{input:?}");
        assert_eq!(
            once.replace([' ', '\t'], ""),
            input.replace([' ', '\t'], ""),
        );
    }
}

/// The Symfony example project's templates, which are real ones rather than
/// cases written for the formatter.
#[test]
fn formatting_is_idempotent_over_the_example_templates() {
    let mut count = 0;
    let mut pending =
        vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/symfony/templates")];
    while let Some(path) = pending.pop() {
        if path.is_dir() {
            let entries = std::fs::read_dir(&path).unwrap();
            pending.extend(entries.map(|entry| entry.unwrap().path()));
        } else if crate::twig::is_twig_path(&path) {
            count += 1;
            let source = std::fs::read_to_string(&path).unwrap();
            let name = path.to_string_lossy();
            let formatted = format_as(&name, &source, &Options::default());
            check_as(&name, &source, &formatted, &Options::default());
        }
    }
    assert!(count > 3, "only {count} templates found");
}

// ── What a template asks for ────────────────────────────────────

#[test]
fn a_comment_can_ask_for_a_part_to_be_left_alone() {
    check(
        r#"<div>
{# @mago-format-ignore-start #}
<p>{{x}}</p>
  <b>{{y}}</b>
  {# @mago-format-ignore-end #}
<p>{{z}}</p>
</div>
"#,
        r#"<div>
    {# @mago-format-ignore-start #}
<p>{{x}}</p>
  <b>{{y}}</b>
  {# @mago-format-ignore-end #}
    <p>{{ z }}</p>
</div>
"#,
    );
    // One tag, with its body.
    check(
        r#"<div>
{# @mago-format-ignore-next #}
{%if a%}
<p>{{x}}</p>
{%endif%}
<p>{{y}}</p>
</div>
"#,
        r#"<div>
    {# @mago-format-ignore-next #}
{%if a%}
<p>{{x}}</p>
{%endif%}
    <p>{{ y }}</p>
</div>
"#,
    );
    // Without an end marker, the rest of the template.
    check(
        "<div>\n<p>{{x}}</p>\n{# @mago-format-ignore-start #}\n<p>{{y}}</p>\n</div>\n",
        "<div>\n    <p>{{ x }}</p>\n    {# @mago-format-ignore-start #}\n<p>{{y}}</p>\n</div>\n",
    );
}

#[test]
fn a_block_can_start_in_the_part_that_is_left_alone() {
    check(
        r#"{# @mago-format-ignore-next #}
{{x}}
{# @mago-format-ignore-start #}
{%if a%}
{# @mago-format-ignore-end #}
<p>x</p>
{% endif %}
<p>After</p>
"#,
        r#"{# @mago-format-ignore-next #}
{{x}}
{# @mago-format-ignore-start #}
{%if a%}
{# @mago-format-ignore-end #}
    <p>x</p>
{% endif %}
<p>After</p>
"#,
    );
}

#[test]
fn a_comment_can_ask_for_the_whole_template_to_be_left_alone() {
    let template = "<div>\n<p>{{x}}</p>\n</div>\n";
    assert!(!is_left_alone(PAGE, template));
    for marker in ["@mago-format-ignore", "@mago-formatter-ignore"] {
        assert!(is_left_alone(
            PAGE,
            &format!("{template}{{# {marker} #}}\n")
        ));
        assert!(!is_left_alone(PAGE, &format!("{template}{marker}\n")));
    }
}

// ── Templates of something else ─────────────────────────────────

/// The indentation of a template that writes no markup comes out with the
/// rest of it.
#[test]
fn only_a_template_that_writes_markup_is_indented() {
    let input = "{%if a%}\n<p>{{x}}</p>\n{%endif%}\n";
    let indented = "{% if a %}\n    <p>{{ x }}</p>\n{% endif %}\n";
    let spaced = "{% if a %}\n<p>{{ x }}</p>\n{% endif %}\n";
    for (name, expected) in [
        ("page.html.twig", indented),
        ("PAGE.HTML.TWIG", indented),
        ("icon.svg.twig", indented),
        // The name does not say, but the first thing it writes does.
        ("page.twig", indented),
        ("page.html", indented),
        ("mail.txt.twig", spaced),
        ("feed.xml.twig", spaced),
        ("readme.md.twig", spaced),
    ] {
        check_as(name, input, expected, &Options::default());
    }

    for (name, input) in [
        ("config.yaml.twig", "a:\n{% if b %}\n  c: 1\n{% endif %}\n"),
        (
            "Entity.php.twig",
            "<?php\n{% if b %}\nclass A {}\n{% endif %}\n",
        ),
        (
            "mail.twig",
            "Hello {{ name }},\n{% if b %}\n<b>x</b>\n{% endif %}\n",
        ),
    ] {
        check_as(name, input, input, &Options::default());
    }
}

#[test]
fn a_template_of_only_tags_is_indented() {
    check_as(
        "macros.twig",
        "{% macro a() %}\n{% if b %}\n{{c}}\n{% endif %}\n{% endmacro %}\n",
        "{% macro a() %}\n    {% if b %}\n        {{ c }}\n    {% endif %}\n{% endmacro %}\n",
        &Options::default(),
    );
}

// ── Settings ────────────────────────────────────────────────────

/// Format `input`, a page, in a project with this `mago.toml`.
fn format_with_mago_toml(
    toml: &str,
    input: &str,
    options: &Options,
) -> Result<Option<String>, String> {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("mago.toml");
    std::fs::write(&config, toml).unwrap();
    format_twig_content(
        &FormattingStrategy::BuiltIn(Some(config)),
        input,
        &dir.path().join(PAGE),
        Some(dir.path()),
        &FormattingConfig::default(),
        options,
        &AtomicBool::new(false),
    )
}

/// A project that has Mago format its templates gets what Mago writes: tags
/// that do not fit are broken, and ones that do are joined.
#[test]
fn a_project_that_formats_twig_with_mago_gets_its_tags_from_it() {
    let input = r#"<div>
{{ include('card.html.twig',{title:'A title',text:'A text'}) }}
{{ f(
    a
) }}
</div>
"#;
    let format = |toml: &str| {
        format_with_mago_toml(toml, input, &Options::default())
            .unwrap()
            .unwrap()
    };
    let formatted = format("[twig.formatter]\nprint-width = 40\n");
    assert!(formatted.contains("\n    {{ f(a) }}\n"), "{formatted}");
    assert!(
        !formatted.contains("title: 'A title', text: 'A text'"),
        "{formatted}"
    );
    // Without that table it is the PHP formatter that is set up.
    assert_eq!(
        format("[formatter]\nprint-width = 40\n"),
        r#"<div>
    {{ include('card.html.twig', {title: 'A title', text: 'A text'}) }}
    {{ f(
        a
    ) }}
</div>
"#
    );
}

/// The lines of a template and those of its tags are indented alike where
/// the project says by how much.
#[test]
fn the_indentation_a_project_has_mago_use_is_that_of_the_lines_too() {
    let input = "<div>\n{{ f('a long argument', 'and one more') }}\n</div>\n";
    let format = |indentation: &str| {
        let toml = format!("[twig.formatter]\nprint-width = 30\n{indentation}");
        format_with_mago_toml(&toml, input, &Options::with_indent("   ".to_string()))
            .unwrap()
            .unwrap()
    };
    assert_eq!(
        format("tab-width = 2\n"),
        r#"<div>
  {{
    f(
      'a long argument',
      'and one more'
    )
  }}
</div>
"#
    );
    assert_eq!(
        format("use-tabs = true\n").replace('\t', "->"),
        r#"<div>
->{{
->->f(
->->->'a long argument',
->->->'and one more'
->->)
->}}
</div>
"#
    );
    // Where it does not, the lines are indented the way the editor asks for
    // and the tags the way Mago does unasked.
    assert_eq!(
        format(""),
        r#"<div>
   {{
       f(
           'a long argument',
           'and one more'
       )
   }}
</div>
"#
    );
}

#[test]
fn a_mago_toml_that_cannot_be_read_is_an_error() {
    let error = format_with_mago_toml(
        "[twig.formatter]\nprint-width = 'wide'\n",
        "{{x}}\n",
        &Options::default(),
    );
    assert!(
        error
            .as_ref()
            .is_err_and(|error| error.contains("mago.toml")),
        "{error:?}"
    );
}

#[test]
fn a_formatted_template_and_a_disabled_formatter_change_nothing() {
    let format = |strategy: &FormattingStrategy, input: &str| {
        format_twig_content(
            strategy,
            input,
            Path::new(PAGE),
            None,
            &FormattingConfig::default(),
            &Options::default(),
            &AtomicBool::new(false),
        )
    };
    let builtin = FormattingStrategy::BuiltIn(None);
    assert_eq!(format(&builtin, "<p>{{ x }}</p>\n"), Ok(None));
    assert_eq!(
        format(&builtin, "<p>{{x}}</p>\n"),
        Ok(Some("<p>{{ x }}</p>\n".to_string()))
    );
    assert_eq!(
        format(&FormattingStrategy::Disabled, "<p>{{x}}</p>\n"),
        Ok(None)
    );
}
