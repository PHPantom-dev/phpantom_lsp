//! Call records and the member-target resolution they share with
//! occurrence export.

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::inheritance::ancestry::find_declaring_ancestor;
use crate::symbol_map::{DocblockMemberRef, SymbolMap};
use crate::types::{ClassInfo, FileContext};

use super::ranges::{argument_expression_range, function_fqn};
use super::{ByteRange, CallKind, ExportCall, MemberTargetMemo, OccurrenceKind};

/// The calls `map` records, whose offsets index `source`.
pub(super) fn export_calls(
    backend: &Backend,
    source: &str,
    context: &FileContext,
    map: &SymbolMap,
    member_targets: &mut MemberTargetMemo,
) -> Vec<ExportCall> {
    map.call_sites
        .iter()
        .map(|call| {
            let (kind, resolved_symbol) = resolve_call(
                backend,
                context,
                source,
                call.call_expression,
                call.args_start,
                member_targets,
            );
            let arguments = call
                .arg_offsets
                .iter()
                .enumerate()
                .filter_map(|(index, start)| {
                    let end = call
                        .comma_offsets
                        .get(index)
                        .copied()
                        .unwrap_or(call.args_end);
                    let is_named = call
                        .named_arg_indices
                        .binary_search(&(index as u32))
                        .is_ok();
                    argument_expression_range(source, *start, end, is_named)
                })
                .collect();
            ExportCall {
                kind,
                expression: call.call_expression.to_string(),
                resolved_symbol,
                arguments_range: ByteRange {
                    start: call.args_start,
                    end: call.args_end,
                },
                arguments,
            }
        })
        .collect()
}

fn resolve_call(
    backend: &Backend,
    context: &FileContext,
    source: &str,
    expression: &str,
    offset: u32,
    member_targets: &mut MemberTargetMemo,
) -> (CallKind, Option<String>) {
    if let Some(class_name) = expression.strip_prefix("new ") {
        let loader = backend.class_loader_with(
            &context.classes,
            context.use_map_at(offset),
            context.namespace_at(offset),
        );
        return (
            CallKind::Constructor,
            loader(class_name).map(|class| class.fqn().to_string()),
        );
    }
    // `($this->handler)` invokes the value the property holds and
    // `$this->make()` the value the call returns, which name no function or
    // method, like `$handler` does.  A name never ends in a parenthesis,
    // while a receiver can open with one: `(new Foo)->run` is a method call.
    if expression.ends_with(')') {
        return (CallKind::Function, None);
    }
    if let Some((subject, method)) = expression.rsplit_once("->") {
        return (
            CallKind::Method,
            MemberTargetResolver {
                backend,
                context,
                source,
                memo: member_targets,
            }
            .resolve(
                subject,
                false,
                offset,
                method,
                OccurrenceKind::Method,
                DocblockMemberRef::No,
            ),
        );
    }
    if let Some((subject, method)) = expression.rsplit_once("::") {
        return (
            CallKind::StaticMethod,
            MemberTargetResolver {
                backend,
                context,
                source,
                memo: member_targets,
            }
            .resolve(
                subject,
                true,
                offset,
                method,
                OccurrenceKind::Method,
                DocblockMemberRef::No,
            ),
        );
    }
    let loader = backend.function_loader_with(
        context.resolved_names.as_deref(),
        context.use_map_at(offset),
        &context.symbol_imports_at(offset).functions,
        context.namespace_at(offset),
    );
    (
        CallKind::Function,
        loader(expression, offset).as_ref().map(function_fqn),
    )
}

pub(super) struct MemberTargetResolver<'a> {
    pub(super) backend: &'a Backend,
    pub(super) context: &'a FileContext,
    pub(super) source: &'a str,
    pub(super) memo: &'a mut MemberTargetMemo,
}

impl MemberTargetResolver<'_> {
    /// The one declaration the access resolves to, when it resolves to
    /// exactly one.
    pub(super) fn resolve(
        &mut self,
        subject: &str,
        is_static: bool,
        offset: u32,
        member_name: &str,
        kind: OccurrenceKind,
        docblock_ref: DocblockMemberRef,
    ) -> Option<String> {
        let mut targets =
            self.resolve_all(subject, is_static, offset, member_name, kind, docblock_ref);
        (targets.len() == 1).then(|| targets.swap_remove(0))
    }

    /// Every declaration the access resolves to, sorted: one per class the
    /// receiver can be that has the member, with classes that inherit it
    /// from the same declaration counted once.
    pub(super) fn resolve_all(
        &mut self,
        subject: &str,
        is_static: bool,
        offset: u32,
        member_name: &str,
        kind: OccurrenceKind,
        docblock_ref: DocblockMemberRef,
    ) -> Vec<String> {
        let receiver = crate::references::AccessReceiver {
            subject_text: subject,
            is_static,
            docblock_ref,
            member: crate::inheritance::AccessedMember::of(
                member_name,
                kind == OccurrenceKind::Method,
                is_static,
            ),
        };
        let owners = self
            .backend
            .member_receiver_fqns(receiver, self.context, offset, self.source);
        let mut targets: Vec<String> = owners
            .into_iter()
            .filter_map(|owner| self.resolve_on(owner, member_name, kind))
            .collect();
        targets.sort_unstable();
        targets.dedup();
        targets
    }

    fn resolve_on(
        &mut self,
        owner: String,
        member_name: &str,
        kind: OccurrenceKind,
    ) -> Option<String> {
        let key = (owner, member_name.to_string(), kind);
        let declaring_owner = match self.memo.get(&key) {
            Some(declaring_owner) => declaring_owner.clone(),
            None => {
                let declaring_owner = resolve_declaring_member_owner(
                    self.backend,
                    self.context,
                    &key.0,
                    member_name,
                    kind,
                );
                self.memo.insert(key.clone(), declaring_owner.clone());
                declaring_owner
            }
        };
        if let Some(declaring_owner) = declaring_owner {
            return Some(format!("{declaring_owner}::{member_name}"));
        }

        let owner = key.0;
        let loader = self.backend.resolved_class_loader(self.context);
        let class = loader(Fqn::new(&owner))
            .or_else(|| self.backend.find_or_load_receiver_class(&owner))?;
        let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
            &class,
            &loader,
            Some(&self.backend.resolved_class_cache),
        );
        member_exists(&resolved, member_name, kind).then(|| format!("{owner}::{member_name}"))
    }
}

/// The class that actually declares `member_name`, so an occurrence on a
/// subclass resolves to the prototype rather than to the receiver.
///
/// The walk is the shared one every other feature uses, so the precedence
/// it applies (own members, then traits, then the parent chain, then
/// interfaces) stays in step with go-to-definition and hover.
fn resolve_declaring_member_owner(
    backend: &Backend,
    context: &FileContext,
    owner: &str,
    member_name: &str,
    kind: OccurrenceKind,
) -> Option<String> {
    let class_loader = backend.resolved_class_loader(context);
    let class =
        class_loader(Fqn::new(owner)).or_else(|| backend.find_or_load_receiver_class(owner))?;
    let declares = |candidate: &ClassInfo| member_exists(candidate, member_name, kind);
    if declares(&class) {
        return Some(class.fqn().to_string());
    }
    find_declaring_ancestor(&class, &class_loader, &declares)
        .map(|(_, declaring)| declaring.fqn().to_string())
}

fn member_exists(class: &ClassInfo, member_name: &str, kind: OccurrenceKind) -> bool {
    match kind {
        OccurrenceKind::Method => class
            .methods
            .iter()
            .any(|member| member.name.eq_ignore_ascii_case(member_name)),
        OccurrenceKind::Property => class
            .properties
            .iter()
            .any(|member| member.name.as_str() == member_name),
        OccurrenceKind::Constant => class
            .constants
            .iter()
            .any(|member| member.name.as_str() == member_name),
        _ => false,
    }
}

pub(super) fn member_occurrence_kind(
    source: &str,
    range: ByteRange,
    is_static: bool,
    is_method_call: bool,
) -> OccurrenceKind {
    if is_method_call {
        OccurrenceKind::Method
    } else if is_static
        && source
            .get(range.start as usize..range.end as usize)
            .is_some_and(|text| !text.starts_with('$'))
    {
        OccurrenceKind::Constant
    } else {
        OccurrenceKind::Property
    }
}

pub(super) fn declared_member_kind(
    class: &ClassInfo,
    name: &str,
    is_static: bool,
) -> OccurrenceKind {
    if class
        .methods
        .iter()
        .any(|member| member.name.eq_ignore_ascii_case(name))
    {
        OccurrenceKind::Method
    } else if class
        .properties
        .iter()
        .any(|member| member.name.as_str() == name)
    {
        OccurrenceKind::Property
    } else if is_static {
        OccurrenceKind::Constant
    } else {
        OccurrenceKind::Property
    }
}

pub(super) fn declared_constant_symbol(
    source: &str,
    context: &FileContext,
    range: ByteRange,
    name: &str,
) -> String {
    let is_define_string = source
        .as_bytes()
        .get(range.end as usize)
        .is_some_and(|byte| matches!(byte, b'\'' | b'"'));
    if is_define_string {
        name.trim_start_matches('\\').to_string()
    } else {
        context.resolve_name_at(name, range.start)
    }
}
