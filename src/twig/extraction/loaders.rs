//! The Twig loaders a project declares of its own: a class that implements
//! Twig's loader interface or extends one of its loaders.  Such a loader can
//! serve any template name, so no name can be told missing.

use crate::symbol_map::extraction::prelude::*;

/// The interface every Twig loader implements.
const TWIG_LOADER_INTERFACE: &str = "Twig\\Loader\\LoaderInterface";

/// Note that `class` is a Twig loader of the project's own.
pub(crate) fn note_twig_loader_class(class: &Class<'_>, ctx: &mut ExtractionCtx<'_>) {
    if !ctx.symfony && !ctx.twig {
        return;
    }
    fn resolved<'s>(ident: &Identifier<'s>, ctx: &ExtractionCtx<'s>) -> &'s str {
        let written = bytes_to_str(ident.value());
        ctx.resolved_name_at(ident.span().start.offset)
            .unwrap_or(written)
            .trim_start_matches('\\')
    }
    let in_loader_namespace = class
        .extends
        .as_ref()
        .and_then(|extends| extends.types.first())
        .is_some_and(|parent| {
            resolved(parent, ctx)
                .get(.."Twig\\Loader\\".len())
                .is_some_and(|namespace| namespace.eq_ignore_ascii_case("Twig\\Loader\\"))
        });
    let implements_loader = class.implements.as_ref().is_some_and(|implements| {
        implements
            .types
            .iter()
            .any(|ident| resolved(ident, ctx).eq_ignore_ascii_case(TWIG_LOADER_INTERFACE))
    });
    if in_loader_namespace || implements_loader {
        ctx.declares_twig_loader = true;
    }
}
