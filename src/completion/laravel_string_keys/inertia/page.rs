//! Read only the Vue setup macro or the default component's first parameter.
//! The AST and its arena live for one completion request.

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_parser::Parser;
use oxc_span::SourceType;
use std::collections::HashMap;

/// The matching keys declared by the page component, in completion order.
pub(super) fn prop_names(source: &str, extension: &str, prefix: &str) -> Vec<String> {
    let (source, syntax) = match extension {
        "vue" => match setup_script(source) {
            Some(script) => script,
            None => return Vec::new(),
        },
        "tsx" | "jsx" => (source, SourceType::tsx()),
        "ts" | "js" => (source, SourceType::ts()),
        _ => return Vec::new(),
    };
    let arena = Allocator::default();
    let program = Parser::new(&arena, source, syntax).parse().program;
    let mut props = Props {
        body: &program.body,
        names: Vec::new(),
        prefix,
    };
    if extension == "vue" {
        for stmt in &program.body {
            match stmt {
                Statement::ExpressionStatement(statement) => props.vue_macro(&statement.expression),
                Statement::VariableDeclaration(vars) => {
                    for init in vars.declarations.iter().filter_map(|var| var.init.as_ref()) {
                        props.vue_macro(init);
                    }
                }
                _ => {}
            }
        }
    } else if let Some(export) = program.body.iter().find_map(|stmt| match stmt {
        Statement::ExportDefaultDeclaration(export) => Some(&export.declaration),
        _ => None,
    }) {
        match export {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                props.parameter(&function.params)
            }
            ExportDefaultDeclarationKind::Identifier(id) => props.named_component(&id.name),
            _ => props.component_expression(export.as_expression()),
        }
    }
    props.names.sort_unstable();
    props.names.dedup();
    props.names
}

fn setup_script(mut source: &str) -> Option<(&str, SourceType)> {
    use crate::blade::component_tags::{lex_tag_attributes, tag_name_end};

    let mut template_depth = 0usize;
    while let Some((_, tail)) = source.split_once('<') {
        source = tail;
        if let Some(comment) = tail.strip_prefix("!--") {
            source = comment.split_once("-->")?.1;
            continue;
        }
        let closing = tail.starts_with('/');
        let start = usize::from(closing);
        let end = tag_name_end(tail.as_bytes(), start);
        if end == start {
            continue;
        }
        let name = &tail[start..end];
        let tag = lex_tag_attributes(tail, end);
        source = &tail[tag.end..];
        match name {
            "template" if closing => template_depth = template_depth.saturating_sub(1),
            "template" if !tag.self_closing => template_depth += 1,
            "script" if !closing && !tag.self_closing => {
                let (script, rest) = source.split_once("</script>")?;
                if template_depth == 0
                    && tag
                        .attributes
                        .iter()
                        .any(|attr| !attr.bound && &tail[attr.name.clone()] == "setup")
                {
                    let jsx = tag.attributes.iter().any(|attr| {
                        &tail[attr.name.clone()] == "lang"
                            && attr
                                .value
                                .as_ref()
                                .is_some_and(|value| matches!(&tail[value.clone()], "jsx" | "tsx"))
                    });
                    return Some((
                        script,
                        if jsx {
                            SourceType::tsx()
                        } else {
                            SourceType::ts()
                        },
                    ));
                }
                source = rest;
            }
            "style" if !closing && !tag.self_closing => source = source.split_once("</style>")?.1,
            _ => {}
        }
    }
    None
}

struct Props<'a> {
    body: &'a [Statement<'a>],
    names: Vec<String>,
    prefix: &'a str,
}

impl<'a> Props<'a> {
    fn add(&mut self, key: &str) {
        if key
            .as_bytes()
            .get(..self.prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(self.prefix.as_bytes()))
        {
            self.names.push(key.to_owned());
        }
    }

    fn property(&mut self, key: &PropertyKey<'_>, computed: bool) {
        if !computed
            && let Some(name) = key.static_name()
            && let Some(name) = name.as_str()
        {
            self.add(name);
        }
    }

    fn vue_macro(&mut self, expression: &'a Expression<'a>) {
        let Expression::CallExpression(outer) = expression else {
            return;
        };
        let call = if outer.callee.is_specific_id("withDefaults") {
            let Some(Argument::CallExpression(inner)) = outer.arguments.first() else {
                return;
            };
            inner
        } else {
            outer
        };
        if !call.callee.is_specific_id("defineProps") {
            return;
        }
        if let Some(ty) = call
            .type_arguments
            .as_ref()
            .and_then(|args| args.params.first())
        {
            self.properties_of(ty);
        } else {
            match call.arguments.first() {
                Some(Argument::ObjectExpression(object)) => {
                    for prop in &object.properties {
                        if let ObjectPropertyKind::ObjectProperty(prop) = prop {
                            self.property(&prop.key, prop.computed);
                        }
                    }
                }
                Some(Argument::ArrayExpression(array)) => {
                    for element in &array.elements {
                        if let ArrayExpressionElement::StringLiteral(key) = element
                            && let Some(key) = key.value.as_str()
                        {
                            self.add(key);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn component_expression(&mut self, expr: Option<&'a Expression<'a>>) {
        match expr {
            Some(Expression::ArrowFunctionExpression(arrow)) => self.parameter(&arrow.params),
            Some(Expression::FunctionExpression(function)) => self.parameter(&function.params),
            _ => {}
        }
    }

    fn named_component(&mut self, name: &str) {
        for stmt in self.body {
            match declaration(stmt) {
                Some(Declaration::FunctionDeclaration(function))
                    if function.id.as_ref().is_some_and(|id| id.name == name) =>
                {
                    self.parameter(&function.params)
                }
                Some(Declaration::VariableDeclaration(vars)) => {
                    for var in &vars.declarations {
                        if var.id.get_identifier_name().is_some_and(|id| id == name) {
                            self.component_expression(var.init.as_ref());
                            if let Some(annotation) = &var.type_annotation
                                && let TSType::TSTypeReference(reference) =
                                    &annotation.type_annotation
                                && is_component_type(&reference.type_name)
                                && let Some(ty) = reference
                                    .type_arguments
                                    .as_ref()
                                    .and_then(|args| args.params.first())
                            {
                                self.properties_of(ty);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn parameter(&mut self, parameters: &'a FormalParameters<'a>) {
        if let Some(annotation) = parameters
            .items
            .first()
            .and_then(|first| first.type_annotation.as_ref())
        {
            self.properties_of(&annotation.type_annotation);
        }
    }

    fn members(&mut self, members: &[TSSignature<'_>]) {
        for member in members {
            if let TSSignature::TSPropertySignature(prop) = member {
                self.property(&prop.key, prop.computed);
            }
        }
    }

    fn properties_of(&mut self, ty: &'a TSType<'a>) {
        // The worklist also handles cyclic and diamond-shaped local type declarations.
        let mut pending = vec![ty];
        let mut named = Vec::new();
        let body = self.body;
        let mut declarations = std::cell::LazyCell::new(|| {
            let mut types = HashMap::<_, Vec<_>>::new();
            for decl in body.iter().filter_map(declaration) {
                let name = match decl {
                    Declaration::TSInterfaceDeclaration(interface) => interface.id.name,
                    Declaration::TSTypeAliasDeclaration(alias) => alias.id.name,
                    _ => continue,
                };
                types.entry(name).or_default().push(decl);
            }
            types
        });
        loop {
            while let Some(ty) = pending.pop() {
                match ty {
                    TSType::TSTypeLiteral(literal) => self.members(&literal.members),
                    TSType::TSTypeReference(reference) => named.push(&reference.type_name),
                    TSType::TSIntersectionType(intersection) => pending.extend(&intersection.types),
                    TSType::TSParenthesizedType(paren) => pending.push(&paren.type_annotation),
                    _ => {}
                }
            }
            let Some(name) = named.pop() else { break };
            let TSTypeName::IdentifierReference(id) = name else {
                continue;
            };
            if let Some(group) = declarations.remove(&id.name) {
                for decl in group {
                    if let Declaration::TSInterfaceDeclaration(interface) = decl {
                        self.members(&interface.body.body);
                        named.extend(interface.extends.iter().map(|base| &base.type_name));
                    } else if let Declaration::TSTypeAliasDeclaration(alias) = decl {
                        pending.push(&alias.type_annotation);
                    }
                }
            }
        }
    }
}

fn declaration<'a>(stmt: &'a Statement<'a>) -> Option<&'a Declaration<'a>> {
    match stmt {
        Statement::ExportDeclaration(export) => Some(&export.declaration),
        _ => stmt.as_declaration(),
    }
}

fn is_component_type(name: &TSTypeName<'_>) -> bool {
    let name = match name {
        TSTypeName::IdentifierReference(id) => id.name,
        TSTypeName::QualifiedName(name) if matches!(&name.left, TSTypeName::IdentifierReference(id) if id.name == "React") => {
            name.right.name
        }
        _ => return false,
    };
    matches!(name.as_str(), "FC" | "FunctionComponent")
}

#[cfg(test)]
mod tests {
    use super::prop_names;

    #[test]
    fn inertia_vue_setup_macros() {
        for (source, want) in [
            (
                "<!-- <script setup>defineProps(['no'])</script> --><script>defineProps(['no'])</script><script lang='ts' setup>const p = withDefaults(defineProps<Props>(), {}); export type Props = (Shared & {size?: number}); interface Shared extends Parent { title: string }; interface Parent extends Shared { readonly user: { name: string } }</script>",
                vec!["size", "title", "user"],
            ),
            (
                "<script setup>const other = 2; const p = defineProps({ 'user-id': {type: String}, [dynamic]: Boolean, ...other });</script>",
                vec!["user-id"],
            ),
            (
                "<script setup>defineProps(['title', 'title', dynamic]);</script>",
                vec!["title"],
            ),
            (
                "<script setup>withDefaults(unrelated, {}); unrelated(); defineProps(options);</script>",
                vec![],
            ),
            (
                "<script setup lang='tsx'>const node = <p/>; defineProps<{message: string}>()</script>",
                vec!["message"],
            ),
            ("<template>{{ count < 2 }}</template>", vec![]),
            ("<script>defineProps(['fake'])</script>", vec![]),
            (
                "<style>.x::after {content:'<script setup>'}</style><template><div title='<script setup>'/><template><script setup>defineProps(['wrong'])</script></template></template><script setup>defineProps(['right'])</script>",
                vec!["right"],
            ),
        ] {
            assert_eq!(prop_names(source, "vue", ""), want);
        }
    }

    #[test]
    fn inertia_typescript_component_props() {
        for (extension, source, want) in [
            ("ts", "export interface Props { ignored: string }", vec![]),
            (
                "ts",
                "const helper = (p: {wrong: string}) => 1; const Page = (p: {right: string}) => 2; export default Page",
                vec!["right"],
            ),
            (
                "tsx",
                "const Page: React.FC<{title: string}> = () => <main/>; export default Page",
                vec!["title"],
            ),
            (
                "ts",
                "const Page: FunctionComponent<{user: string}> = () => null; export default Page",
                vec!["user"],
            ),
            (
                "tsx",
                "export default (props: {items: string[]}) => <main/>",
                vec!["items"],
            ),
            (
                "tsx",
                "export default function Page(props: {items: string[]}) { return null }",
                vec!["items"],
            ),
            (
                "ts",
                "export function Page(p: {items: string[]}) {}; export default Page",
                vec!["items"],
            ),
            (
                "ts",
                "const Page = function (p: {items: string[]}) {}; export default Page",
                vec!["items"],
            ),
            (
                "ts",
                "const Page: Other.FC<{}> = () => null; export default Page",
                vec![],
            ),
            (
                "ts",
                "interface Unused { no: string }; export default 42",
                vec![],
            ),
            (
                "ts",
                "export default function Page(p: string & Other.Props) {}",
                vec![],
            ),
            ("svelte", "export let title: string", vec![]),
        ] {
            assert_eq!(prop_names(source, extension, ""), want);
        }
        assert_eq!(
            prop_names(
                "export default (p: {UserId: number, title: string}) => null",
                "tsx",
                "user"
            ),
            ["UserId"]
        );
    }
}
