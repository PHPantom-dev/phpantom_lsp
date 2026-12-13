//! What a file's symbol map records for Yii, read during the extraction walk.

use std::path::Path;

use crate::symbol_map::extraction::prelude::*;
use crate::yii::sites::{
    FileFacts, YiiDefinitionBody, YiiDefinitionSite, YiiQueryName, YiiQuerySite, YiiRelationSite,
};

mod active_record;
mod definitions;
mod forms;
mod queries;
mod routes;
mod translations;
mod views;

pub(crate) use active_record::*;
pub(crate) use definitions::*;
pub(crate) use forms::*;
pub(crate) use queries::*;
pub(crate) use routes::*;
pub(crate) use translations::*;
pub(crate) use views::*;

/// What the extraction walk keeps for Yii while it reads a file.
pub(crate) struct ExtractionState<'a> {
    /// The directory of the file, when the project is a Yii application.
    /// Gates the render calls recorded as naming a view, and is what a
    /// path built from `__DIR__` evaluates against.
    pub(crate) dir: Option<&'a Path>,
    /// What a view name in the code being extracted is relative to.
    pub(crate) view_scope: YiiViewScope,
    /// The category the translators of the class being extracted look
    /// message IDs up in when a call names none.
    pub(crate) category: YiiCategory,
    /// Whether the file names anything from Yii's router, checked once
    /// lazily.
    pub(crate) names_router: Option<bool>,
    /// The byte ranges of the `Route` and `Group` chains read, whose inner
    /// calls the walk reaches afterwards (some more than once) and must not
    /// read again.
    pub(crate) read_chains: Vec<(u32, u32)>,
    pub(crate) definitions: Vec<YiiDefinitionSite>,
    pub(crate) definition_bodies: Vec<YiiDefinitionBody>,
    pub(crate) relations: Vec<YiiRelationSite>,
    pub(crate) queries: Vec<YiiQuerySite>,
    pub(crate) query_names: Vec<YiiQueryName>,
    /// The tables the queries held in each variable have named so far.
    pub(crate) query_vars: Vec<YiiQueryVar>,
    pub(crate) sets_unread_view_parameters: bool,
}

impl<'a> ExtractionState<'a> {
    /// The state a file starts in.  `dir` is the file's directory when the
    /// project is a Yii application.
    pub(crate) fn new(dir: Option<&'a Path>) -> Self {
        Self {
            dir,
            view_scope: YiiViewScope::Template,
            category: YiiCategory::Default,
            names_router: None,
            read_chains: Vec::new(),
            definitions: Vec::new(),
            definition_bodies: Vec::new(),
            relations: Vec::new(),
            queries: Vec::new(),
            query_names: Vec::new(),
            query_vars: Vec::new(),
            sets_unread_view_parameters: false,
        }
    }

    /// What the file's symbol map records.
    pub(crate) fn finish(self) -> FileFacts {
        FileFacts {
            definitions: self.definitions,
            definition_bodies: self.definition_bodies,
            relations: self.relations,
            queries: self.queries,
            query_names: self.query_names,
            sets_unread_view_parameters: self.sets_unread_view_parameters,
        }
    }
}

/// The scope the walk was in outside the class-like it entered.
pub(crate) struct ClassScope {
    view_scope: YiiViewScope,
    category: YiiCategory,
}

/// Enter a class-like declaration spanning `span` with `members`.  `class`
/// is the declaration when it is a class, whose renderer may be given a
/// view path; a trait or an enum gives none.
pub(crate) fn enter_class_like<'m>(
    class: Option<&Class<'_>>,
    span: mago_span::Span,
    members: impl Iterator<Item = &'m ClassLikeMember<'m>>,
    ctx: &mut ExtractionCtx<'_>,
) -> ClassScope {
    let view_scope = match class {
        Some(class) => yii_class_scope(class, ctx),
        None => YiiViewScope::Class(None),
    };
    let view_scope = std::mem::replace(&mut ctx.yii_state.view_scope, view_scope);
    let category = yii_class_category(span, members, ctx);
    let category = std::mem::replace(&mut ctx.yii_state.category, category);
    ClassScope {
        view_scope,
        category,
    }
}

/// Leave the class-like [`enter_class_like`] entered.
pub(crate) fn leave_class_like(scope: ClassScope, ctx: &mut ExtractionCtx<'_>) {
    ctx.yii_state.view_scope = scope.view_scope;
    ctx.yii_state.category = scope.category;
}
