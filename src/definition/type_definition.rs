//! Go-to-type-definition resolution (`textDocument/typeDefinition`).
//!
//! "Go to Type Definition" jumps from a variable or expression to the
//! class/interface/trait/enum declaration of its resolved type, rather
//! than to the definition site (assignment, parameter, etc.).
//!
//! For example, if `$user` is typed as `User`, go-to-definition jumps
//! to the `$user = ...` assignment, while go-to-type-definition jumps
//! to the `class User { … }` declaration.
//!
//! The implementation reuses the existing variable type resolution and
//! subject resolution pipelines, then looks up each resolved class name
//! via [`resolve_class_reference`](super::resolve) to find its
//! definition location.

use crate::atom::atom;
use crate::class_lookup::{ResolvedClassLoader, SourceClassLoader, find_class_at_offset};
use std::sync::Arc;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::php_type::PhpType;
use crate::symbol_map::{DocblockMemberRef, SelfStaticParentKind, SymbolKind};
use crate::type_engine::call_resolution::{CalledMethod, method_run_by_call};
use crate::type_engine::resolver::{FileCtx, Loaders, ResolutionCtx};
use crate::type_engine::subject_expr::SubjectExpr;
use crate::type_engine::variable::closure_resolution::{
    property_read_type_at, static_property_read_type_at,
};
use crate::type_engine::variable::resolution::VarQuery;
use crate::types::*;

impl Backend {
    /// Handle a "go to type definition" request.
    ///
    /// Returns a list of `Location`s pointing to the class declarations
    /// of the resolved type(s) for the symbol under the cursor. For
    /// union types, multiple locations are returned (one per class).
    /// Scalar types (`int`, `string`, `array`, etc.) are skipped since
    /// they have no user-navigable declaration.
    pub(crate) fn resolve_type_definition(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<Vec<Location>> {
        // Look up the symbol at the cursor position (retries one byte
        // earlier for end-of-token edge cases).
        let symbol = self.lookup_symbol_at_position(uri, content, position)?;
        let offset = symbol.start;

        let ctx = self.file_context_at(uri, offset);
        let current_class = find_class_at_offset(&ctx.classes, offset);
        let loaders = self.file_loaders(&ctx);
        let class_loader = loaders.class_loader_at(offset);
        let resolved_class_loader = loaders.resolved_class_loader();
        let function_loader = loaders.function_loader_at(offset);

        let resolved_types: Vec<PhpType> = match &symbol.kind {
            SymbolKind::Variable { name } | SymbolKind::CompactVariable { name } => {
                if name == "this" {
                    self.this_type_names(uri, content, offset, current_class)
                } else {
                    resolve_variable_type_names(
                        name,
                        content,
                        offset,
                        current_class,
                        &ctx,
                        resolved_class_loader,
                        class_loader,
                        Some(self),
                        &function_loader,
                    )
                    .into_iter()
                    .collect()
                }
            }

            SymbolKind::MemberAccess {
                subject_text,
                member_name,
                is_static,
                is_method_call,
                docblock_ref,
                ..
            } => {
                let access_kind = AccessKind::of_member_access(*is_static);

                let rctx = loaders.resolution_ctx_at(content, offset);

                let source = self.symbol_map_source(uri, content)?;
                let mut candidates = ResolvedType::into_arced_classes(
                    crate::type_engine::resolver::resolve_target_classes(
                        subject_text.as_str(source),
                        access_kind,
                        &rctx,
                    ),
                );

                match docblock_ref {
                    DocblockMemberRef::MockedMethod => {
                        candidates = crate::mock_methods::mocked_classes(
                            candidates,
                            *is_static,
                            &resolved_class_loader,
                        );
                    }
                    DocblockMemberRef::EntityField => {
                        candidates = crate::doctrine::managed_entity_classes(
                            candidates,
                            &resolved_class_loader,
                            &self.resolved_class_cache,
                        );
                    }
                    DocblockMemberRef::YiiAttribute => candidates.retain(|class| {
                        crate::yii::active_record::is_record(class, &resolved_class_loader)
                    }),
                    DocblockMemberRef::YiiProperty { form_model: true } => {
                        candidates = crate::yii::forms::form_model_classes(
                            candidates,
                            &resolved_class_loader,
                        );
                    }
                    DocblockMemberRef::FormCallback => {
                        candidates = crate::drupal::forms::form_callback_classes(
                            candidates,
                            &resolved_class_loader,
                        );
                    }
                    _ => {}
                }

                candidates =
                    crate::type_engine::variable::closure_resolution::with_private_member_owners_at(
                        candidates,
                        crate::inheritance::AccessedMember::of(
                            member_name,
                            *is_method_call,
                            *is_static,
                        ),
                        &rctx,
                    );

                // Resolve the member's return type / property type.
                self.resolve_member_type(
                    &candidates,
                    member_name,
                    *is_method_call,
                    *is_static,
                    &SubjectExpr::parse(subject_text.as_str(source)),
                    &rctx,
                )
                .into_iter()
                .collect()
            }

            SymbolKind::SelfStaticParent(ssp_kind) => match ssp_kind {
                SelfStaticParentKind::Self_ | SelfStaticParentKind::Static => current_class
                    .map(|cc| vec![PhpType::named(cc.fqn())])
                    .unwrap_or_default(),
                SelfStaticParentKind::This => {
                    self.this_type_names(uri, content, offset, current_class)
                }
                SelfStaticParentKind::Parent => current_class
                    .and_then(|cc| cc.parent_class.as_ref())
                    .map(|p| vec![PhpType::named(atom(p.as_ref()))])
                    .unwrap_or_default(),
            },

            SymbolKind::ClassReference {
                name,
                is_fqn,
                context,
            } => {
                // The type *is* the class itself, named as written.
                let discovered =
                    self.drupal_annotation_class_at(uri, name, *is_fqn, *context, symbol.start);
                let (name, is_fqn) = match &discovered {
                    Some(fqn) => (fqn.as_str(), true),
                    None => (name.as_str(), *is_fqn),
                };
                return self
                    .resolve_class_reference(uri, content, name, is_fqn, offset)
                    .map(|loc| vec![loc]);
            }

            SymbolKind::FunctionCall { name, .. } => self
                .resolve_function_return_type(name, &ctx, &function_loader, symbol.start)
                .into_iter()
                .collect(),

            SymbolKind::NamedArgument { .. } => {
                // The type a label's parameter accepts is the type definition
                // worth jumping to.
                self.named_argument_declaration(uri, content, &symbol)
                    .and_then(|declaration| declaration.parameter)
                    .and_then(|parameter| parameter.type_hint)
                    .map(|ty| vec![ty])
                    .unwrap_or_default()
            }

            SymbolKind::ClassDeclaration { .. }
            | SymbolKind::MemberDeclaration { .. }
            | SymbolKind::ConstantReference { .. }
            | SymbolKind::NamespaceDeclaration { .. }
            | SymbolKind::StringKey { .. }
            | SymbolKind::LaravelMacroString { .. }
            | SymbolKind::CommandOwnParam { .. }
            | SymbolKind::Keyword
            | SymbolKind::CastType
            | SymbolKind::ServiceArgument { .. }
            | SymbolKind::Comment => {
                // No meaningful type definition target for these.
                Vec::new()
            }
        };

        if resolved_types.is_empty() {
            return None;
        }

        let locations = self.resolve_types_to_locations(uri, content, &resolved_types, offset);

        if locations.is_empty() {
            None
        } else {
            Some(locations)
        }
    }

    /// Resolve the type of a member (method return type or property type)
    /// to a `PhpType`.
    ///
    /// Each candidate is the receiver as resolved at the access site, so a
    /// `Box<Payload>` receiver already has its template parameters
    /// substituted; the member is read from it before the merged class.
    fn resolve_member_type(
        &self,
        candidates: &[Arc<ClassInfo>],
        member_name: &str,
        is_method_call: bool,
        is_static: bool,
        receiver: &SubjectExpr,
        rctx: &ResolutionCtx<'_>,
    ) -> Option<PhpType> {
        let class_loader = rctx.file.class_loader;
        for target_class in candidates {
            let member_type = if is_method_call {
                let merged = crate::virtual_members::resolve_class_fully_cached(
                    target_class,
                    class_loader,
                    &self.resolved_class_cache,
                );
                // Code that cannot see the method calls a magic one instead.
                let called = method_run_by_call(&merged, member_name, is_static, receiver, rctx);
                match called {
                    CalledMethod::Named(name) | CalledMethod::Handler { handler: name, .. } => {
                        crate::inheritance::resolve_method_return_type(
                            target_class,
                            name,
                            class_loader,
                        )
                    }
                    CalledMethod::Virtual { .. } => called
                        .on(target_class)
                        .or_else(|| called.on(&merged))
                        .and_then(|method| method.return_type.clone()),
                }
                .map(|ty| ty.replace_self(&target_class.fqn()))
            } else if is_static {
                static_property_read_type_at(target_class, member_name, rctx)
            } else {
                property_read_type_at(target_class, member_name, rctx)
            };
            if let Some(resolved) = member_type
                && !resolved.top_level_class_names().is_empty()
            {
                return Some(resolved);
            }

            if !is_method_call {
                let merged = crate::virtual_members::resolve_class_fully_cached(
                    target_class,
                    class_loader,
                    &self.resolved_class_cache,
                );
                // Constants.
                if let Some(constant) = merged.constants.iter().find(|c| c.name == member_name) {
                    let default_type = PhpType::untyped();
                    let const_type = constant.type_hint.as_ref().unwrap_or(&default_type);

                    if !const_type.top_level_class_names().is_empty() {
                        return Some(const_type.clone());
                    }
                }
            }
        }

        None
    }

    /// Resolve a function call's return type to a `PhpType`.
    fn resolve_function_return_type(
        &self,
        name: &str,
        ctx: &FileContext,
        function_loader: &dyn Fn(&str, u32) -> Option<FunctionInfo>,
        offset: u32,
    ) -> Option<PhpType> {
        let fqn = ctx.resolve_name_at(name, offset);
        let candidates = [fqn, name.to_string()];

        for candidate in &candidates {
            if let Some(func) = function_loader(candidate, offset) {
                let default_type = PhpType::untyped();
                let ret_type = func.return_type.as_ref().unwrap_or(&default_type);

                if !ret_type.top_level_class_names().is_empty() {
                    return Some(ret_type.clone());
                }
            }
        }

        None
    }

    /// Look up each `PhpType` via the class resolution infrastructure
    /// and return definition locations.
    fn resolve_types_to_locations(
        &self,
        uri: &str,
        content: &str,
        types: &[PhpType],
        cursor_offset: u32,
    ) -> Vec<Location> {
        let mut locations = Vec::new();

        for php_type in types {
            for name in php_type.top_level_class_names() {
                if crate::php_type::is_scalar_name_pub(&name) {
                    continue;
                }

                // Every type here is resolved, so its names are FQNs.
                if let Some(loc) =
                    self.resolve_class_reference(uri, content, &name, true, cursor_offset)
                {
                    // Avoid duplicate locations.
                    if !locations
                        .iter()
                        .any(|l: &Location| l.uri == loc.uri && l.range.start == loc.range.start)
                    {
                        locations.push(loc);
                    }
                }
            }
        }

        locations
    }

    /// The classes `$this` is at `offset`: what a closure there is bound
    /// to, the enclosing class otherwise, and none inside a static method
    /// or closure, which has no `$this`.
    fn this_type_names(
        &self,
        uri: &str,
        content: &str,
        offset: u32,
        current_class: Option<&ClassInfo>,
    ) -> Vec<PhpType> {
        match self.resolve_closure_this_types(uri, content, offset) {
            Some(bound) => bound
                .iter()
                .filter_map(|rt| rt.class_info.as_ref())
                .map(|cls| PhpType::named(cls.fqn()))
                .collect(),
            None => current_class
                .map(|cc| vec![PhpType::named(cc.fqn())])
                .unwrap_or_default(),
        }
    }
}

/// Resolve a variable's type to a `PhpType`.
///
/// This is a free function to avoid clippy's too-many-arguments lint
/// on `&self` methods.
#[allow(clippy::too_many_arguments)]
fn resolve_variable_type_names(
    name: &str,
    content: &str,
    cursor_offset: u32,
    current_class: Option<&ClassInfo>,
    ctx: &FileContext,
    class_loader: &ResolvedClassLoader<'_>,
    source_class_loader: &SourceClassLoader<'_>,
    backend: Option<&Backend>,
    function_loader: &dyn Fn(&str, u32) -> Option<FunctionInfo>,
) -> Option<PhpType> {
    // Delegate to the unified pipeline.
    let resolved = crate::type_engine::variable::resolution::resolve_variable_php_type(VarQuery {
        loaders: Loaders::with_function(Some(function_loader)),
        ..VarQuery::new(
            name,
            FileCtx::new(content, &ctx.classes, class_loader, source_class_loader)
                .with_imports(Some(&ctx.use_map))
                .with_backend(backend)
                .with_uri(ctx.uri.as_deref()),
            current_class,
            cursor_offset,
        )
    });

    // Only return types that contain at least one class name (scalars
    // are not useful for go-to-type-definition).
    resolved.filter(|t| !t.top_level_class_names().is_empty())
}
