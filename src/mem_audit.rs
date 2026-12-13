//! Temporary deep-size audit of the long-lived symbol stores.
//!
//! Investigation tooling for the workspace-memory work: walks the
//! resolved-class cache and the persistent indexes with pointer
//! dedup (shared `Arc`s counted once) and attributes live heap bytes
//! to field-level categories, so representation changes can be ranked
//! by exactly how much they would reclaim.
//!
//! Gated behind the `PHPANTOM_MEM_AUDIT` environment variable in the
//! `analyze` pipeline. Not shipped behaviour; remove after the memory
//! investigation concludes.

// The helpers deliberately take `&Vec<_>` so they can read `capacity()`.
#![allow(clippy::ptr_arg)]

use std::collections::{HashMap, HashSet};
use std::mem::size_of;
use std::sync::Arc;

use crate::Backend;
use crate::atom::{Atom, AtomMap};
use crate::php_type::{
    CallableParam, CallableType, ConditionalType, GenericType, LiteralValue, PhpType, ShapeEntry,
    TypeKind,
};
use crate::types::{
    ClassInfo, ConstantInfo, DocProperty, DocblockMembers, FunctionInfo, LaravelMetadata,
    MethodExtras, MethodInfo, ParameterInfo, PropertyInfo, PropertySource, SeeRef, SharedVec,
    TraitAlias, TraitPrecedence, TypeAliasDef, TypeAssertion,
};

// ─── Counting global allocator ──────────────────────────────────────────────

/// Bytes currently live (sum of requested layout sizes).
static LIVE_BYTES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Allocations currently live.
static LIVE_ALLOCS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The allocator this build would use if the audit were not enabled, so
/// the numbers describe the allocator that actually ships.
#[cfg(all(feature = "mimalloc", target_os = "linux"))]
const INNER: mimalloc::MiMalloc = mimalloc::MiMalloc;
#[cfg(not(all(feature = "mimalloc", target_os = "linux")))]
const INNER: std::alloc::System = std::alloc::System;

/// Name of the delegated allocator, for labelling audit output.
pub(crate) const INNER_NAME: &str = if cfg!(all(feature = "mimalloc", target_os = "linux")) {
    "mimalloc"
} else {
    "system"
};

/// Passthrough allocator that tracks live bytes and live allocation
/// count, so the audit can separate "bytes we asked for" from "resident
/// pages the allocator holds". Delegates to [`INNER`].
pub(crate) struct CountingAlloc;

unsafe impl std::alloc::GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let p = unsafe { INNER.alloc(layout) };
        if !p.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), std::sync::atomic::Ordering::Relaxed);
            LIVE_ALLOCS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        unsafe { INNER.dealloc(ptr, layout) };
        LIVE_BYTES.fetch_sub(layout.size(), std::sync::atomic::Ordering::Relaxed);
        LIVE_ALLOCS.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: std::alloc::Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { INNER.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            LIVE_BYTES.fetch_add(new_size, std::sync::atomic::Ordering::Relaxed);
            LIVE_BYTES.fetch_sub(layout.size(), std::sync::atomic::Ordering::Relaxed);
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: std::alloc::Layout) -> *mut u8 {
        let p = unsafe { INNER.alloc_zeroed(layout) };
        if !p.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), std::sync::atomic::Ordering::Relaxed);
            LIVE_ALLOCS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        p
    }
}

/// Live bytes / allocations as seen by [`CountingAlloc`].
fn live_heap() -> (usize, usize) {
    (
        LIVE_BYTES.load(std::sync::atomic::Ordering::Relaxed),
        LIVE_ALLOCS.load(std::sync::atomic::Ordering::Relaxed),
    )
}

/// Arc control block (strong + weak counts).
const ARC: usize = 16;
/// Vec header stored inside an `Arc<Vec<T>>` allocation.
const VEC_HDR: usize = 24;
const PT: usize = size_of::<PhpType>();

#[derive(Default, Clone, Copy)]
struct Sz {
    bytes: usize,
    allocs: usize,
    /// Count of `PhpType`-sized slots inside heap allocations (`Vec`
    /// elements, `Box` targets, map buckets). Multiplying this by the
    /// size a shrunk `PhpType` would save gives the reclaim for the
    /// heap side; inline struct fields are counted separately.
    slots: usize,
}

impl Sz {
    fn add(&mut self, bytes: usize) {
        if bytes > 0 {
            self.bytes += bytes;
            self.allocs += 1;
        }
    }

    fn slot(&mut self, n: usize) {
        self.slots += n;
    }
}

impl std::ops::AddAssign for Sz {
    fn add_assign(&mut self, o: Sz) {
        self.bytes += o.bytes;
        self.allocs += o.allocs;
        self.slots += o.slots;
    }
}

fn mb(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// Approximate hashbrown table allocation for a map with `cap` usable
/// capacity and `(K, V)` buckets: buckets are the next power of two
/// holding cap at 7/8 load, one ctrl byte per bucket.
fn map_buckets<K, V>(cap: usize) -> Sz {
    let mut z = Sz::default();
    if cap > 0 {
        let buckets = ((cap * 8).div_ceil(7).max(4)).next_power_of_two();
        z.add(buckets * (size_of::<(K, V)>() + 1));
    }
    z
}

fn see(v: &[SeeRef]) -> Sz {
    let mut z = Sz::default();
    z.add(size_of_val(v));
    for x in v {
        z.add(x.text.capacity());
    }
    z
}

fn s(o: &Option<String>) -> Sz {
    let mut z = Sz::default();
    if let Some(x) = o {
        z.add(x.capacity());
    }
    z
}

fn vs(v: &[String]) -> Sz {
    let mut z = Sz::default();
    z.add(size_of_val(v));
    for x in v {
        z.add(x.capacity());
    }
    z
}

fn ty_vec(v: &[PhpType]) -> Sz {
    let mut z = Sz::default();
    z.add(v.len() * PT);
    z.slot(v.len());
    for t in v {
        z += ty(t);
    }
    z
}

/// Per-variant counts plus distinct nodes, to size up which variants carry
/// the interner's payload and how much sharing the workload actually gets.
#[derive(Default)]
struct TypeStats {
    variants: HashMap<&'static str, usize>,
    /// Interned nodes reached at least once, by address. Types are
    /// hash-consed, so this is exactly the distinct-form count.
    distinct: HashSet<usize>,
    total: usize,
}

thread_local! {
    static TYPE_STATS: std::cell::RefCell<TypeStats> =
        std::cell::RefCell::new(TypeStats::default());
}

fn variant_name(t: &PhpType) -> &'static str {
    match t.kind() {
        TypeKind::Named(_) => "Named",
        TypeKind::StaticType(..) => "StaticType",
        TypeKind::ThisType(..) => "ThisType",
        TypeKind::Nullable(_) => "Nullable",
        TypeKind::Union(_) => "Union",
        TypeKind::Intersection(_) => "Intersection",
        TypeKind::Generic(..) => "Generic",
        TypeKind::Array(_) => "Array",
        TypeKind::ArrayShape(..) => "ArrayShape",
        TypeKind::ObjectShape(_) => "ObjectShape",
        TypeKind::Callable(_) => "Callable",
        TypeKind::Conditional(_) => "Conditional",
        TypeKind::ClassString(_) => "ClassString",
        TypeKind::InterfaceString(_) => "InterfaceString",
        TypeKind::KeyOf(_) => "KeyOf",
        TypeKind::ValueOf(_) => "ValueOf",
        TypeKind::IntRange(..) => "IntRange",
        TypeKind::IndexAccess(..) => "IndexAccess",
        TypeKind::Literal(_) => "Literal",
        TypeKind::Raw(_) => "Raw",
        TypeKind::HasMethod(_) => "HasMethod",
        TypeKind::HasProperty(_) => "HasProperty",
        TypeKind::Benevolent(_) => "Benevolent",
        TypeKind::ListShape(_) => "ListShape",
        TypeKind::NonEmptyShape(_) => "NonEmptyShape",
        TypeKind::NextIndexShape(..) => "NextIndexShape",
        TypeKind::KeyedList(..) => "KeyedList",
        TypeKind::TemplateParam(..) => "TemplateParam",
        TypeKind::UnsealedShape(_) => "UnsealedShape",
        TypeKind::ClassNameLiteral(..) => "ClassNameLiteral",
        TypeKind::EnumCase(..) => "EnumCase",
        TypeKind::DqlBuilder(..) => "DqlBuilder",
        TypeKind::ExactClass(_) => "ExactClass",
        TypeKind::Subtracted(..) => "Subtracted",
        TypeKind::Recursive(_) => "Recursive",
        TypeKind::Recursion(_) => "Recursion",
    }
}

/// Record one *occurrence* of a type, returning whether this is the first
/// time the audit has reached its interned node.
fn record_type(t: &PhpType) -> bool {
    TYPE_STATS.with(|s| {
        let mut s = s.borrow_mut();
        s.total += 1;
        *s.variants.entry(variant_name(t)).or_default() += 1;
        s.distinct.insert(std::ptr::from_ref(t.kind()) as usize)
    })
}

/// Heap bytes hanging off one `PhpType` occurrence.
///
/// Types are interned, so an occurrence costs one pointer-sized slot in
/// whatever holds it, and the node itself is charged once no matter how
/// many members share it — the same pointer-dedup rule the audit already
/// applies to shared `Arc` members.
fn ty(t: &PhpType) -> Sz {
    let mut z = Sz::default();
    if !record_type(t) {
        return z;
    }

    // The node's own `Arc` allocation: control block plus the enum.
    z.add(ARC + size_of::<TypeKind>());

    match t.kind() {
        TypeKind::Named(_)
        | TypeKind::StaticType(..)
        | TypeKind::ThisType(..)
        | TypeKind::Recursion(_) => {}
        TypeKind::Recursive(recursive) => {
            z.add(size_of::<crate::php_type::RecursiveType>());
            z.slot(2);
            z += ty(&recursive.body);
        }
        TypeKind::Nullable(b)
        | TypeKind::Array(b)
        | TypeKind::KeyOf(b)
        | TypeKind::ValueOf(b)
        | TypeKind::Benevolent(b)
        | TypeKind::ListShape(b)
        | TypeKind::NonEmptyShape(b)
        | TypeKind::NextIndexShape(b, _)
        | TypeKind::TemplateParam(_, b)
        | TypeKind::EnumCase(b, _)
        | TypeKind::DqlBuilder(b, _)
        | TypeKind::ExactClass(b) => {
            z.slot(1);
            z += ty(b);
        }
        TypeKind::KeyedList(list, key) | TypeKind::Subtracted(list, key) => {
            z.slot(2);
            z += ty(list);
            z += ty(key);
        }
        TypeKind::ClassNameLiteral(class_string, literal) => {
            z.slot(2);
            z += ty(class_string);
            z += ty(literal);
        }
        TypeKind::UnsealedShape(u) => {
            z.add(size_of::<crate::php_type::UnsealedShape>());
            z.slot(4);
            z += ty(&u.shape);
            z += ty(&u.key);
            z += ty(&u.value);
        }
        TypeKind::Union(v) | TypeKind::Intersection(v) => z += ty_vec(v),
        TypeKind::Generic(g) => {
            z.add(size_of::<GenericType>());
            z += ty_vec(&g.args);
        }
        TypeKind::ArrayShape(v, _) | TypeKind::ObjectShape(v) => {
            z.add(v.len() * size_of::<ShapeEntry>());
            z.slot(v.len());
            for e in v {
                if let Some(k) = &e.key {
                    z.add(k.capacity());
                }
                z += ty(&e.value_type);
            }
        }
        TypeKind::Callable(c) => {
            z.add(size_of::<CallableType>());
            // The boxed payload always holds one `Option<PhpType>` slot,
            // whether or not a return type was written.
            z.slot(1);
            z.add(c.params.capacity() * size_of::<CallableParam>());
            z.slot(c.params.capacity());
            for p in &c.params {
                z += ty(&p.type_hint);
            }
            if let Some(b) = &c.return_type {
                z += ty(b);
            }
        }
        TypeKind::Conditional(c) => {
            z.add(size_of::<ConditionalType>());
            z.slot(3);
            for b in [&c.condition, &c.then_type, &c.else_type] {
                z += ty(b);
            }
        }
        TypeKind::ClassString(o) | TypeKind::InterfaceString(o) => {
            if let Some(b) = o {
                z.slot(1);
                z += ty(b);
            }
        }
        // Interned bounds: no per-node heap payload.
        TypeKind::IntRange(..) | TypeKind::HasMethod(_) | TypeKind::HasProperty(_) => {}
        TypeKind::IndexAccess(a, b) => {
            z.slot(2);
            z += ty(a);
            z += ty(b);
        }
        TypeKind::Literal(l) => {
            z.add(size_of::<LiteralValue>());
            match &**l {
                LiteralValue::Int(x) | LiteralValue::Float(x) | LiteralValue::String(x) => {
                    z.add(x.len())
                }
            }
        }
        TypeKind::Raw(x) => z.add(x.len()),
    }
    z
}

fn opt_ty(o: &Option<PhpType>) -> Sz {
    match o {
        Some(t) => ty(t),
        None => Sz::default(),
    }
}

fn atom_map_ty(m: &AtomMap<PhpType>) -> Sz {
    let mut z = map_buckets::<Atom, PhpType>(m.capacity());
    if m.capacity() > 0 {
        z.slot(((m.capacity() * 8).div_ceil(7).max(4)).next_power_of_two());
    }
    for v in m.values() {
        z += ty(v);
    }
    z
}

fn assertions(v: &Vec<TypeAssertion>) -> Sz {
    let mut z = Sz::default();
    z.add(v.capacity() * size_of::<TypeAssertion>());
    z.slot(v.capacity());
    for a in v {
        z.add(a.param_name.capacity());
        z += ty(&a.asserted_type);
    }
    z
}

fn generic_pairs(v: &Vec<(Atom, Vec<PhpType>)>) -> Sz {
    let mut z = Sz::default();
    z.add(v.capacity() * size_of::<(Atom, Vec<PhpType>)>());
    for (_, args) in v {
        z += ty_vec(args);
    }
    z
}

fn property_source(src: &PropertySource) -> Sz {
    let mut z = Sz::default();
    let col = |z: &mut Sz, c: &crate::types::DatabaseColumnSource| {
        z.add(c.connection.capacity());
        z.add(c.table.capacity());
        z.add(c.column.capacity());
        z.add(c.database_type.capacity());
        if let Some(d) = &c.default {
            z.add(d.capacity());
        }
        if let Some(g) = &c.generated_expression {
            z.add(g.capacity());
        }
        if let Some(g) = &c.generated_mode {
            z.add(g.capacity());
        }
    };
    match src {
        PropertySource::DeclaredDefault { value } => z.add(value.len()),
        PropertySource::DatabaseColumn {
            column,
            attribute_default,
            mutator,
        } => {
            col(&mut z, column);
            if let Some(a) = attribute_default {
                z.add(a.value.capacity());
            }
            if let Some(m) = mutator {
                z.add(m.capacity());
            }
        }
        PropertySource::Cast {
            cast,
            column,
            attribute_default,
            mutator,
        } => {
            z.add(cast.capacity());
            if let Some(c) = column {
                col(&mut z, c);
            }
            if let Some(a) = attribute_default {
                z.add(a.value.capacity());
            }
            if let Some(m) = mutator {
                z.add(m.capacity());
            }
        }
        PropertySource::Accessor {
            method,
            mutator,
            column,
        } => {
            z.add(method.capacity());
            if let Some(m) = mutator {
                z.add(m.capacity());
            }
            if let Some(c) = column {
                col(&mut z, c);
            }
        }
        PropertySource::AttributeDefault {
            default,
            column,
            mutator,
        } => {
            z.add(default.value.capacity());
            if let Some(c) = column {
                col(&mut z, c);
            }
            if let Some(m) = mutator {
                z.add(m.capacity());
            }
        }
        PropertySource::ComputedProperty { method, mutator } => {
            z.add(method.capacity());
            if let Some(m) = mutator {
                z.add(m.capacity());
            }
        }
        PropertySource::Relationship {
            method,
            kind,
            pivot_accessor: _,
            pivot_using,
            pivot_columns,
        } => {
            z.add(method.capacity());
            z.add(kind.capacity());
            if let Some(p) = pivot_using {
                z.add(p.capacity());
            }
            z += vs(pivot_columns);
        }
        PropertySource::RelationshipCount { relationship } => z.add(relationship.capacity()),
        PropertySource::Pivot
        | PropertySource::DocblockTag
        | PropertySource::PromotedParameter
        | PropertySource::DrupalField
        | PropertySource::DrupalItemProperty => {}
    }
    z
}

fn laravel_meta(l: &LaravelMetadata) -> Sz {
    let mut z = Sz::default();
    z.add(size_of::<LaravelMetadata>());
    z += opt_ty(&l.factory_model);
    z += opt_ty(&l.custom_factory);
    z += opt_ty(&l.custom_collection);
    z += opt_ty(&l.custom_builder);
    let cast_sources = l.cast_sources.as_deref();
    if cast_sources.is_some() {
        z.add(size_of::<crate::types::CastSources>());
    }
    for casts in std::iter::once(&l.casts_definitions).chain(
        cast_sources
            .into_iter()
            .flat_map(|c| [&c.property, &c.method]),
    ) {
        z.add(casts.capacity() * size_of::<(String, String)>());
        for (a, b) in casts {
            z.add(a.capacity());
            z.add(b.capacity());
        }
    }
    z += vs(&l.dates_definitions);
    z.add(l.attributes_definitions.capacity() * size_of::<(String, PhpType)>());
    for (a, t) in &l.attributes_definitions {
        z.add(a.capacity());
        z += ty(t);
    }
    z.add(l.attribute_defaults.capacity() * size_of::<(String, String)>());
    for (a, b) in &l.attribute_defaults {
        z.add(a.capacity());
        z.add(b.capacity());
    }
    z += vs(&l.column_names);
    z.add(l.column_sources.capacity() * size_of::<u16>());
    if let Some(ids) = &l.unique_ids {
        z += vs(ids);
    }
    for o in [
        &l.connection_name,
        &l.table_name,
        &l.primary_key,
        &l.key_type,
    ] {
        z += s(o);
    }
    if let Some(Some(x)) = &l.created_at_name {
        z.add(x.capacity());
    }
    if let Some(Some(x)) = &l.updated_at_name {
        z.add(x.capacity());
    }
    z += s(&l.deleted_at_name);
    z.add(l.config_related_models.capacity() * size_of::<(crate::atom::Atom, String)>());
    for (_, key) in &l.config_related_models {
        z.add(key.capacity());
    }
    z.add(l.belongs_to_many_pivots.capacity() * size_of::<crate::types::PivotRelation>());
    for p in &l.belongs_to_many_pivots {
        z.add(p.method.capacity());
        if let Some(u) = &p.using {
            z.add(u.capacity());
        }
        z += vs(&p.columns);
    }
    z
}

#[derive(Default)]
struct Audit {
    seen: HashSet<usize>,

    n_classes: usize,
    cls_struct: Sz,
    cls_slots: Sz,
    cls_index: Sz,
    cls_names: Sz,
    cls_generics: Sz,
    cls_aliases: Sz,
    cls_traits: Sz,
    cls_docs: Sz,
    cls_laravel: Sz,

    n_methods: usize,
    m_struct: Sz,
    m_types: Sz,
    m_tmpl: Sz,
    m_docs: Sz,

    n_props: usize,
    p_struct: Sz,
    p_types: Sz,
    p_docs: Sz,
    p_src: Sz,

    n_consts: usize,
    c_struct: Sz,
    c_types: Sz,
    c_docs: Sz,
    c_vals: Sz,

    n_paramvecs: usize,
    n_params: usize,
    par_vec: Sz,
    par_types: Sz,
    par_docs: Sz,
    par_defaults: Sz,

    // ── Reclaim simulation counters ─────────────────────────────────
    /// `Option<PhpType>` / `PhpType` fields sitting inline in counted
    /// struct allocations (4 per method, 3 per param, …).
    pt_inline_slots: usize,
    /// Methods whose six display-only docblock fields are all empty.
    m_no_docs: usize,
    /// Parameter vectors with zero parameters (each still its own
    /// `Arc<Vec>` allocation today).
    empty_param_vecs: usize,
    /// Parameters with no description and no default-value text.
    par_no_docs: usize,
    /// Properties / constants with no display-only docblock data.
    p_no_docs: usize,
    c_no_docs: usize,
}

impl Audit {
    fn mark(&mut self, p: usize) -> bool {
        self.seen.insert(p)
    }

    fn total(&self) -> usize {
        [
            self.cls_struct,
            self.cls_slots,
            self.cls_index,
            self.cls_names,
            self.cls_generics,
            self.cls_aliases,
            self.cls_traits,
            self.cls_docs,
            self.cls_laravel,
            self.m_struct,
            self.m_types,
            self.m_tmpl,
            self.m_docs,
            self.p_struct,
            self.p_types,
            self.p_docs,
            self.p_src,
            self.c_struct,
            self.c_types,
            self.c_docs,
            self.c_vals,
            self.par_vec,
            self.par_types,
            self.par_docs,
            self.par_defaults,
        ]
        .iter()
        .map(|z| z.bytes)
        .sum()
    }

    fn param_slice(&mut self, params: &[ParameterInfo]) {
        for p in params {
            self.n_params += 1;
            // type_hint, native_type_hint, closure_this_type, param_out_type
            self.pt_inline_slots += 4;
            if p.description.is_none() && p.default_value.is_none() {
                self.par_no_docs += 1;
            }
            self.par_types += opt_ty(&p.type_hint);
            self.par_types += opt_ty(&p.native_type_hint);
            self.par_types += opt_ty(&p.closure_this_type);
            self.par_types += opt_ty(&p.param_out_type);
            self.par_docs += s(&p.description);
            self.par_defaults += s(&p.default_value);
        }
    }

    fn params(&mut self, sv: &SharedVec<ParameterInfo>) {
        if !self.mark(sv.audit_ptr()) {
            return;
        }
        self.n_paramvecs += 1;
        if sv.is_empty() {
            self.empty_param_vecs += 1;
        }
        let mut z = Sz::default();
        z.add(ARC + VEC_HDR + sv.audit_capacity() * size_of::<ParameterInfo>());
        self.par_vec += z;
        self.param_slice(sv.as_slice());
    }

    fn method(&mut self, a: &Arc<MethodInfo>) {
        if !self.mark(Arc::as_ptr(a) as usize) {
            return;
        }
        self.n_methods += 1;
        let mut st = Sz::default();
        st.add(ARC + size_of::<MethodInfo>());
        if a.extras.is_some() {
            st.add(size_of::<MethodExtras>());
        }
        self.m_struct += st;
        let m: &MethodInfo = a;
        // return_type, native_return_type
        self.pt_inline_slots += 2;
        self.m_types += opt_ty(&m.return_type);
        self.m_types += opt_ty(&m.native_return_type);
        self.m_docs += s(&m.description);
        let Some(e) = m.extras.as_deref() else {
            if m.description.is_none() {
                self.m_no_docs += 1;
            }
            self.params(&m.parameters);
            return;
        };
        // conditional_return, if_this_is, self_out
        self.pt_inline_slots += 3;
        if m.description.is_none()
            && e.return_description.is_none()
            && e.links.is_empty()
            && e.see_refs.is_empty()
            && e.deprecation_message.is_none()
            && e.deprecated_replacement.is_none()
        {
            self.m_no_docs += 1;
        }
        self.m_types += opt_ty(&e.conditional_return);
        self.m_types += opt_ty(&e.if_this_is);
        self.m_types += opt_ty(&e.self_out);
        self.m_types += ty_vec(&e.throws);
        self.m_types += assertions(&e.type_assertions);
        let mut tp = Sz::default();
        tp.add(e.template_params.capacity() * size_of::<Atom>());
        tp.add(e.template_bindings.capacity() * size_of::<(Atom, Atom)>());
        self.m_tmpl += tp;
        self.m_tmpl += atom_map_ty(&e.template_param_bounds);
        if let Some(relations) = &e.record_relations {
            let mut rel = Sz::default();
            rel.add(relations.len() * size_of::<crate::types::RecordRelation>());
            self.m_struct += rel;
        }
        self.m_docs += s(&e.return_description);
        self.m_docs += vs(&e.links);
        self.m_docs += see(&e.see_refs);
        self.m_docs += s(&e.deprecation_message);
        self.m_docs += s(&e.deprecated_replacement);
        self.params(&m.parameters);
    }

    fn property(&mut self, a: &Arc<PropertyInfo>) {
        if !self.mark(Arc::as_ptr(a) as usize) {
            return;
        }
        self.n_props += 1;
        let mut st = Sz::default();
        st.add(ARC + size_of::<PropertyInfo>());
        self.p_struct += st;
        let p: &PropertyInfo = a;
        // type_hint, native_type_hint
        self.pt_inline_slots += 2;
        if p.description.is_none()
            && p.see_refs.is_empty()
            && p.deprecation_message.is_none()
            && p.deprecated_replacement.is_none()
        {
            self.p_no_docs += 1;
        }
        self.p_types += opt_ty(&p.type_hint);
        self.p_types += opt_ty(&p.native_type_hint);
        self.p_docs += s(&p.description);
        self.p_docs += see(&p.see_refs);
        self.p_docs += s(&p.deprecation_message);
        self.p_docs += s(&p.deprecated_replacement);
        if let Some(src) = &p.source {
            self.p_src += property_source(src);
        }
    }

    fn constant(&mut self, a: &Arc<ConstantInfo>) {
        if !self.mark(Arc::as_ptr(a) as usize) {
            return;
        }
        self.n_consts += 1;
        let mut st = Sz::default();
        st.add(ARC + size_of::<ConstantInfo>());
        self.c_struct += st;
        let c: &ConstantInfo = a;
        self.pt_inline_slots += 1;
        if c.description.is_none()
            && c.see_refs.is_empty()
            && c.deprecation_message.is_none()
            && c.deprecated_replacement.is_none()
        {
            self.c_no_docs += 1;
        }
        self.c_types += opt_ty(&c.type_hint);
        self.c_docs += s(&c.description);
        self.c_docs += see(&c.see_refs);
        self.c_docs += s(&c.deprecation_message);
        self.c_docs += s(&c.deprecated_replacement);
        self.c_vals += s(&c.enum_value);
        self.c_vals += s(&c.value);
    }

    fn class(&mut self, a: &Arc<ClassInfo>) {
        if !self.mark(Arc::as_ptr(a) as usize) {
            return;
        }
        self.n_classes += 1;
        let mut st = Sz::default();
        st.add(ARC + size_of::<ClassInfo>());
        self.cls_struct += st;
        let c: &ClassInfo = a;

        if self.mark(c.methods.audit_ptr()) {
            let mut z = Sz::default();
            z.add(ARC + VEC_HDR + c.methods.audit_capacity() * size_of::<Arc<MethodInfo>>());
            self.cls_slots += z;
        }
        if self.mark(c.properties.audit_ptr()) {
            let mut z = Sz::default();
            z.add(ARC + VEC_HDR + c.properties.audit_capacity() * size_of::<Arc<PropertyInfo>>());
            self.cls_slots += z;
        }
        if self.mark(c.constants.audit_ptr()) {
            let mut z = Sz::default();
            z.add(ARC + VEC_HDR + c.constants.audit_capacity() * size_of::<Arc<ConstantInfo>>());
            self.cls_slots += z;
        }
        let mut idx = Sz::default();
        idx.add(VEC_HDR + c.method_index.capacity() * size_of::<(Atom, u32)>());
        self.cls_index += idx;

        let mut names = Sz::default();
        names.add(c.interfaces.capacity() * size_of::<Atom>());
        names.add(c.used_traits.capacity() * size_of::<Atom>());
        names.add(c.mixins.capacity() * size_of::<Atom>());
        names.add(c.require_implements.capacity() * size_of::<Atom>());
        self.cls_names += names;

        self.cls_generics += generic_pairs(&c.mixin_generics);
        self.cls_generics += generic_pairs(&c.extends_generics);
        self.cls_generics += generic_pairs(&c.implements_generics);
        self.cls_generics += generic_pairs(&c.use_generics);
        let mut tp = Sz::default();
        tp.add(c.template_params.capacity() * size_of::<Atom>());
        self.cls_generics += tp;
        self.cls_generics += atom_map_ty(&c.template_param_bounds);
        self.cls_generics += atom_map_ty(&c.template_param_defaults);

        self.cls_aliases += map_buckets::<Atom, TypeAliasDef>(c.type_aliases.capacity());
        for v in c.type_aliases.values() {
            match v {
                TypeAliasDef::Local(t) => self.cls_aliases += ty(t),
                TypeAliasDef::Import {
                    source_class,
                    original_name,
                } => {
                    let mut z = Sz::default();
                    z.add(source_class.capacity());
                    z.add(original_name.capacity());
                    self.cls_aliases += z;
                }
            }
        }

        let mut tr = Sz::default();
        tr.add(c.trait_precedences.capacity() * size_of::<TraitPrecedence>());
        for p in &c.trait_precedences {
            tr.add(p.insteadof.capacity() * size_of::<Atom>());
        }
        tr.add(c.trait_aliases.capacity() * size_of::<TraitAlias>());
        self.cls_traits += tr;

        self.cls_docs += s(&c.class_docblock);
        self.cls_docs += s(&c.deprecation_message);
        self.cls_docs += s(&c.deprecated_replacement);
        self.cls_docs += vs(&c.links);
        self.cls_docs += see(&c.see_refs);

        // `@method` / `@property` tags parsed at extraction time.  The
        // methods are `Arc`-shared with every class that mixes them in, so
        // `self.method` de-duplicates them via the pointer set.
        if let Some(doc) = c.doc_members.as_ref()
            && self.mark(Arc::as_ptr(doc) as usize)
        {
            let mut z = Sz::default();
            z.add(ARC + size_of::<DocblockMembers>());
            z.add(VEC_HDR + doc.methods.capacity() * size_of::<Arc<MethodInfo>>());
            z.add(VEC_HDR + doc.properties.capacity() * size_of::<DocProperty>());
            self.cls_docs += z;
            for p in &doc.properties {
                self.cls_docs += opt_ty(&p.type_hint);
            }
            for m in &doc.methods {
                self.method(m);
            }
        }

        if let Some(l) = &c.laravel {
            self.cls_laravel += laravel_meta(l);
        }

        for m in c.methods.iter() {
            self.method(m);
        }
        for p in c.properties.iter() {
            self.property(p);
        }
        for k in c.constants.iter() {
            self.constant(k);
        }
    }

    fn function(&mut self, f: &FunctionInfo) {
        // FunctionInfo values are stored inline in their maps (no Arc),
        // so struct bytes are attributed at the map-bucket level; only
        // walk the heap hanging off the fields.
        self.m_types += opt_ty(&f.return_type);
        self.m_types += opt_ty(&f.native_return_type);
        self.m_types += opt_ty(&f.conditional_return);
        self.m_types += ty_vec(&f.throws);
        self.m_types += assertions(&f.type_assertions);
        let mut tp = Sz::default();
        tp.add(f.template_params.capacity() * size_of::<Atom>());
        tp.add(f.template_bindings.capacity() * size_of::<(Atom, Atom)>());
        self.m_tmpl += tp;
        self.m_tmpl += atom_map_ty(&f.template_param_bounds);
        self.m_docs += s(&f.description);
        self.m_docs += s(&f.return_description);
        self.m_docs += vs(&f.links);
        self.m_docs += see(&f.see_refs);
        self.m_docs += s(&f.deprecation_message);
        self.m_docs += s(&f.deprecated_replacement);
        self.m_docs += s(&f.namespace);
        self.params(&f.parameters);
        let mut ov = Sz::default();
        ov.add(f.overloads.capacity() * size_of::<Vec<ParameterInfo>>());
        for o in &f.overloads {
            ov.add(o.capacity() * size_of::<ParameterInfo>());
        }
        self.par_vec += ov;
        for o in &f.overloads {
            self.param_slice(o);
        }
    }

    fn print_members(&self, label: &str) {
        eprintln!("  [{label}]");
        eprintln!(
            "    classes: {} distinct | structs {:.1} MB | slot vecs {:.1} MB ({} allocs) | method_index {:.1} MB | name vecs {:.1} MB",
            self.n_classes,
            mb(self.cls_struct.bytes),
            mb(self.cls_slots.bytes),
            self.cls_slots.allocs,
            mb(self.cls_index.bytes),
            mb(self.cls_names.bytes),
        );
        eprintln!(
            "    class extras: generics {:.1} MB | aliases {:.1} MB | traits {:.1} MB | docs {:.1} MB | laravel {:.1} MB",
            mb(self.cls_generics.bytes),
            mb(self.cls_aliases.bytes),
            mb(self.cls_traits.bytes),
            mb(self.cls_docs.bytes),
            mb(self.cls_laravel.bytes),
        );
        eprintln!(
            "    methods: {} distinct | structs {:.1} MB | types {:.1} MB ({} allocs) | template {:.1} MB | docs {:.1} MB ({} allocs)",
            self.n_methods,
            mb(self.m_struct.bytes),
            mb(self.m_types.bytes),
            self.m_types.allocs,
            mb(self.m_tmpl.bytes),
            mb(self.m_docs.bytes),
            self.m_docs.allocs,
        );
        eprintln!(
            "    properties: {} distinct | structs {:.1} MB | types {:.1} MB | docs {:.1} MB | source {:.1} MB",
            self.n_props,
            mb(self.p_struct.bytes),
            mb(self.p_types.bytes),
            mb(self.p_docs.bytes),
            mb(self.p_src.bytes),
        );
        eprintln!(
            "    constants: {} distinct | structs {:.1} MB | types {:.1} MB | docs {:.1} MB | values {:.1} MB",
            self.n_consts,
            mb(self.c_struct.bytes),
            mb(self.c_types.bytes),
            mb(self.c_docs.bytes),
            mb(self.c_vals.bytes),
        );
        eprintln!(
            "    params: {} vecs, {} params | vec allocs {:.1} MB | types {:.1} MB ({} allocs) | docs {:.1} MB | defaults {:.1} MB",
            self.n_paramvecs,
            self.n_params,
            mb(self.par_vec.bytes),
            mb(self.par_types.bytes),
            self.par_types.allocs,
            mb(self.par_docs.bytes),
            mb(self.par_defaults.bytes),
        );
        eprintln!("    subtotal: {:.1} MB", mb(self.total()));
    }

    /// Turn the simulation counters into projected reclaim, so each
    /// candidate representation change can be ranked directly.
    fn print_reclaim(&self) {
        let heap_slots: usize = [
            self.m_types,
            self.p_types,
            self.c_types,
            self.par_types,
            self.m_tmpl,
            self.cls_generics,
            self.cls_aliases,
            self.cls_laravel,
        ]
        .iter()
        .map(|z| z.slots)
        .sum();
        let pt_total = heap_slots + self.pt_inline_slots;

        // Moving the six display-only docblock fields behind one
        // `Option<Box<…>>` frees their inline bytes on members that
        // carry no docs at all.
        let m_doc_fields = 4 * size_of::<Option<String>>() + 2 * size_of::<Vec<String>>();
        let p_doc_fields = 3 * size_of::<Option<String>>() + size_of::<Vec<String>>();
        let par_doc_fields = 2 * size_of::<Option<String>>();

        eprintln!("  [projected reclaim]");
        eprintln!(
            "    PhpType slots at {PT} B: {} ({} inline in structs + {} in heap allocs) → {:.1} MB",
            pt_total,
            self.pt_inline_slots,
            heap_slots,
            mb(pt_total * PT),
        );
        eprintln!(
            "    box docblock fields: {}/{} methods doc-free ({:.0}%) → {:.1} MB; {}/{} props → {:.1} MB; {}/{} params → {:.1} MB",
            self.m_no_docs,
            self.n_methods,
            100.0 * self.m_no_docs as f64 / self.n_methods.max(1) as f64,
            mb(self.m_no_docs * m_doc_fields),
            self.p_no_docs,
            self.n_props,
            mb(self.p_no_docs * p_doc_fields),
            self.par_no_docs,
            self.n_params,
            mb(self.par_no_docs * par_doc_fields),
        );
        eprintln!(
            "    share one empty SharedVec: {}/{} param vecs are empty → {:.1} MB",
            self.empty_param_vecs,
            self.n_paramvecs,
            mb(self.empty_param_vecs * (ARC + VEC_HDR)),
        );
    }
}

/// Bucket resident pages by mapping kind: file-backed (binary + libs),
/// glibc `[heap]`, `[stack]`, and anonymous (malloc arenas, mmap'd
/// allocations, thread stacks).
fn smaps_breakdown() -> (usize, usize, usize, usize) {
    let (mut file, mut heap, mut stack, mut anon) = (0usize, 0usize, 0usize, 0usize);
    let Ok(text) = std::fs::read_to_string("/proc/self/smaps") else {
        return (0, 0, 0, 0);
    };
    let mut current: u8 = 3; // 0=file 1=heap 2=stack 3=anon
    for line in text.lines() {
        let is_header = line
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_hexdigit())
            && line.contains('-')
            && line.split_whitespace().count() >= 5;
        if is_header {
            let path = line.split_whitespace().nth(5).unwrap_or("");
            current = if path == "[heap]" {
                1
            } else if path == "[stack]" {
                2
            } else if path.starts_with('/') {
                0
            } else {
                3
            };
        } else if let Some(rest) = line.strip_prefix("Rss:") {
            let kb: usize = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            match current {
                0 => file += kb * 1024,
                1 => heap += kb * 1024,
                2 => stack += kb * 1024,
                _ => anon += kb * 1024,
            }
        }
    }
    (file, heap, stack, anon)
}

fn read_proc_status() -> (usize, usize) {
    let mut rss = 0;
    let mut hwm = 0;
    if let Ok(text) = std::fs::read_to_string("/proc/self/status") {
        for line in text.lines() {
            let parse = |l: &str| {
                l.split_whitespace()
                    .nth(1)
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0)
                    * 1024
            };
            if line.starts_with("VmRSS:") {
                rss = parse(line);
            } else if line.starts_with("VmHWM:") {
                hwm = parse(line);
            }
        }
    }
    (rss, hwm)
}

/// Return free pages to the OS so the reported RSS approximates the
/// true live set rather than whatever the allocator is holding back.
///
/// Under mimalloc this is an explicit collect; under glibc's malloc it
/// is `malloc_trim`, which glibc otherwise only does opportunistically.
fn trim_heap() {
    #[cfg(all(feature = "mimalloc", target_os = "linux"))]
    unsafe {
        libmimalloc_sys::mi_collect(true);
    }
    #[cfg(all(
        target_env = "gnu",
        not(all(feature = "mimalloc", target_os = "linux"))
    ))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        unsafe {
            malloc_trim(0);
        }
    }
}

pub(crate) fn report(backend: &Backend, runner_content_bytes: usize) {
    eprintln!("\n══ PHPANTOM_MEM_AUDIT ══");
    eprintln!(
        "  build: target {} / {} libc, allocator {} — figures are only comparable across identical builds",
        std::env::consts::ARCH,
        if cfg!(target_env = "musl") {
            "musl"
        } else if cfg!(target_env = "gnu") {
            "gnu"
        } else {
            "native"
        },
        INNER_NAME,
    );
    eprintln!(
        "  sizeof: PhpType={PT} MethodInfo={} PropertyInfo={} ConstantInfo={} ParameterInfo={} FunctionInfo={} ClassInfo={} ShapeEntry={} TypeAssertion={}",
        size_of::<MethodInfo>(),
        size_of::<PropertyInfo>(),
        size_of::<ConstantInfo>(),
        size_of::<ParameterInfo>(),
        size_of::<FunctionInfo>(),
        size_of::<ClassInfo>(),
        size_of::<ShapeEntry>(),
        size_of::<TypeAssertion>(),
    );

    let mut a = Audit::default();

    // ── 1. Resolved-class cache ─────────────────────────────────────
    let mut cache_overhead = Sz::default();
    {
        let cache = backend.resolved_class_cache.read();
        let (map, fqn_keys, reverse_deps, substituted_bytes) = cache.audit_maps();
        cache_overhead += map_buckets::<(Atom, Vec<String>), Arc<ClassInfo>>(map.capacity());
        for (key, cls) in map {
            cache_overhead.add(key.1.capacity() * size_of::<String>());
            for g in &key.1 {
                cache_overhead.add(g.capacity());
            }
            a.class(cls);
        }
        cache_overhead += map_buckets::<String, HashSet<(Atom, Vec<String>)>>(fqn_keys.capacity());
        for (k, set) in fqn_keys {
            cache_overhead.add(k.capacity());
            cache_overhead += map_buckets::<(Atom, Vec<String>), ()>(set.capacity());
            for (_, gens) in set {
                cache_overhead.add(gens.capacity() * size_of::<String>());
                for g in gens {
                    cache_overhead.add(g.capacity());
                }
            }
        }
        cache_overhead +=
            map_buckets::<String, HashSet<(Atom, Vec<String>)>>(reverse_deps.capacity());
        for (k, set) in reverse_deps {
            cache_overhead.add(k.capacity());
            cache_overhead += map_buckets::<(Atom, Vec<String>), ()>(set.capacity());
            for (_, gens) in set {
                cache_overhead.add(gens.capacity() * size_of::<String>());
                for g in gens {
                    cache_overhead.add(g.capacity());
                }
            }
        }
        cache_overhead.add(substituted_bytes);
        eprintln!(
            "── resolved-class cache: {} entries, key+eviction+intern overhead {:.1} MB ({} allocs)",
            map.len(),
            mb(cache_overhead.bytes),
            cache_overhead.allocs,
        );
    }
    a.print_members("cache contents (deduped)");
    let cache_total = a.total() + cache_overhead.bytes;

    // ── 2. Unresolved class indexes (incremental over the cache) ────
    let before = a.total();
    let (n_cls, n_m) = (a.n_classes, a.n_methods);
    let mut idx_overhead = Sz::default();
    {
        let fqn_index = backend.symbols.fqn_class_index.read();
        idx_overhead.add(fqn_index.audit_heap(|_| 0));
        for (_, cls) in fqn_index.iter() {
            a.class(cls);
        }
    }
    {
        let uri_index = backend.symbols.uri_classes_index.read();
        idx_overhead += map_buckets::<String, Vec<Arc<ClassInfo>>>(uri_index.capacity());
        for (uri, classes) in uri_index.iter() {
            idx_overhead.add(uri.capacity());
            idx_overhead.add(classes.capacity() * size_of::<Arc<ClassInfo>>());
            for cls in classes {
                a.class(cls);
            }
        }
    }
    eprintln!(
        "── unresolved indexes: +{} classes, +{} methods over cache | index overhead {:.1} MB | incremental content {:.1} MB",
        a.n_classes - n_cls,
        a.n_methods - n_m,
        mb(idx_overhead.bytes),
        mb(a.total() - before),
    );

    // ── 3. Global functions and defines ────────────────────────────
    let before = a.total();
    let mut fn_overhead = Sz::default();
    let n_fns;
    {
        let funcs = backend.symbols.global_functions.read();
        n_fns = funcs.len();
        fn_overhead.add(funcs.audit_heap(|(uri, _)| uri.capacity()));
        for (_, (_, f)) in funcs.iter() {
            a.function(f);
        }
    }
    let mut def_overhead = Sz::default();
    {
        let defines = backend.symbols.global_defines.read();
        def_overhead += map_buckets::<String, crate::types::DefineInfo>(defines.capacity());
        for (k, d) in defines.iter() {
            def_overhead.add(k.capacity());
            def_overhead.add(d.file_uri.capacity());
            if let Some(v) = &d.value {
                def_overhead.add(v.capacity());
            }
        }
    }
    eprintln!(
        "── global functions: {} | map+uri overhead {:.1} MB | content {:.1} MB | defines overhead {:.1} MB",
        n_fns,
        mb(fn_overhead.bytes),
        mb(a.total() - before),
        mb(def_overhead.bytes),
    );

    // ── 4. Name/URI side indexes ────────────────────────────────────
    let mut side = Sz::default();
    {
        let m = backend.symbols.fqn_uri_index.read();
        side.add(m.audit_heap(|v| v.capacity()));
    }
    {
        let m = backend.symbols.fqn_origin_index.read();
        side.add(m.audit_heap(|_| 0));
    }
    eprintln!(
        "── fqn_uri_index + fqn_origin_index: {:.1} MB",
        mb(side.bytes)
    );

    let mut imports = Sz::default();
    {
        let m = backend.files.read();
        imports += map_buckets::<String, Arc<crate::file_state::FileState>>(m.capacity());
        for (uri, state) in m.iter() {
            let im = &state.use_map;
            imports.add(uri.capacity());
            imports.add(ARC + size_of::<crate::file_state::FileState>());
            imports += map_buckets::<String, String>(im.capacity());
            for (k, v) in im {
                imports.add(k.capacity());
                imports.add(v.capacity());
            }
        }
    }
    let mut rnames = Sz::default();
    let mut n_rname_entries = 0usize;
    {
        let m = backend.files.read();
        for rn in m.values().filter_map(|state| state.resolved_names.as_ref()) {
            let (entries, bytes) = rn.audit_heap();
            n_rname_entries += entries;
            rnames.add(ARC + bytes);
        }
    }
    eprintln!(
        "── file states + imports {:.1} MB ({} allocs) | resolved_names {:.1} MB ({} entries)",
        mb(imports.bytes),
        imports.allocs,
        mb(rnames.bytes),
        n_rname_entries,
    );

    // ── 5. Symbol maps ──────────────────────────────────────────────
    let mut sym = Sz::default();
    let mut span_structs = Sz::default();
    let mut span_strings = Sz::default();
    let mut member_idx = Sz::default();
    let mut n_spans = 0usize;
    let n_syms;
    {
        let m = backend.files.read();
        let maps: Vec<&Arc<crate::symbol_map::SymbolMap>> = m
            .values()
            .filter_map(|state| state.symbol_map.as_ref())
            .collect();
        n_syms = maps.len();
        for sm in maps {
            sym.add(ARC + size_of::<crate::symbol_map::SymbolMap>());
            n_spans += sm.spans.len();
            span_structs.add(sm.spans.capacity() * size_of::<crate::symbol_map::SymbolSpan>());
            for sp in &sm.spans {
                span_strings.add(sp.kind.audit_heap());
            }
            sym.add(sm.spans.capacity() * size_of::<crate::symbol_map::SymbolSpan>());
            for sp in &sm.spans {
                sym.add(sp.kind.audit_heap());
            }
            sym.add(
                sm.conditional_string_key_spans.capacity()
                    * size_of::<crate::symbol_map::ConditionalStringKeySpan>(),
            );
            for candidate in &sm.conditional_string_key_spans {
                sym.add(candidate.audit_heap());
            }
            sym += map_buckets::<Atom, Vec<usize>>(sm.member_access_indices.capacity());
            member_idx += map_buckets::<Atom, Vec<usize>>(sm.member_access_indices.capacity());
            for v in sm.member_access_indices.values() {
                sym.add(v.capacity() * size_of::<usize>());
                member_idx.add(v.capacity() * size_of::<usize>());
            }
            sym += map_buckets::<Atom, Vec<usize>>(sm.named_argument_indices.capacity());
            member_idx += map_buckets::<Atom, Vec<usize>>(sm.named_argument_indices.capacity());
            for v in sm.named_argument_indices.values() {
                sym.add(v.capacity() * size_of::<usize>());
                member_idx.add(v.capacity() * size_of::<usize>());
            }
            sym.add(sm.named_function_bodies.capacity() * size_of::<(u32, u32)>());
            sym.add(sm.var_defs.capacity() * size_of::<crate::symbol_map::VarDefSite>());
            for v in &sm.var_defs {
                sym.add(v.name.capacity());
            }
            sym.add(sm.var_defs_by_name.capacity() * 4);
            sym.add(sm.scopes.heap_bytes());
            sym.add(sm.arrow_fn_scopes.capacity() * 4);
            sym.add(sm.body_scopes.capacity() * 8);
            sym.add(sm.narrowing_blocks.heap_bytes());
            sym.add(sm.assert_narrowing_offsets.capacity() * 4);
            sym.add(sm.template_defs.capacity() * size_of::<crate::symbol_map::TemplateParamDef>());
            sym.add(sm.call_sites.heap_bytes());
            sym.add(sm.discarded_calls.capacity() * 8);
            sym.add(sm.used_result_calls.capacity() * 8);
            sym.add(sm.breakable_scopes.capacity() * 8);
            sym.add(sm.loop_scopes.capacity() * 8);
            sym.add(sm.switch_scopes.capacity() * 8);
            sym.add(sm.static_method_scopes.capacity() * 8);
            sym.add(sm.instance_method_scopes.capacity() * 8);
            sym.add(
                sm.untyped_closure_sites.capacity()
                    * size_of::<crate::symbol_map::UntypedClosureSite>(),
            );
            sym.add(
                sm.typed_receiver_sites.capacity()
                    * size_of::<crate::symbol_map::TypedReceiverSite>(),
            );
            for site in &sm.typed_receiver_sites {
                sym.add(site.key.capacity());
            }
            sym.add(
                sm.messenger_handlers.capacity()
                    * size_of::<crate::symbol_map::MessengerHandlerSite>(),
            );
            sym.add(
                sm.event_constant_keys.capacity()
                    * size_of::<crate::symbol_map::EventConstantKey>(),
            );
            sym.add(sm.event_listener_lists.capacity() * size_of::<(u32, u32)>());
            sym.add(
                sm.twig_callables.capacity() * size_of::<crate::symbol_map::TwigCallableSite>(),
            );
            sym.add(
                sm.twig_contexts.capacity() * size_of::<crate::symbol_map::TwigContextSite>()
                    + sm.twig_contexts
                        .iter()
                        .map(|site| {
                            site.vars.capacity() * size_of::<crate::symbol_map::TwigContextVar>()
                        })
                        .sum::<usize>(),
            );
            sym.add(
                sm.container_values.capacity() * size_of::<crate::symbol_map::ContainerValueSite>(),
            );
            sym.add(
                sm.service_decorations.capacity()
                    * size_of::<crate::symbol_map::ServiceDecoration>(),
            );
            sym.add(
                sm.entity_types.capacity() * size_of::<crate::symbol_map::EntityTypeSite>()
                    + sm.entity_types
                        .iter()
                        .flat_map(|site| site.keys.iter().chain(&site.revision_metadata_keys))
                        .map(|(key, value)| {
                            size_of::<(String, String)>() + key.capacity() + value.capacity()
                        })
                        .sum::<usize>()
                    + sm.entity_types
                        .iter()
                        .filter_map(|site| site.bundle_entity_type.as_ref())
                        .map(String::capacity)
                        .sum::<usize>(),
            );
            if let Some(fields) = &sm.drupal_fields {
                sym.add(size_of::<crate::symbol_map::DrupalFieldSites>());
                sym.add(
                    fields.base_field_methods.capacity()
                        * size_of::<crate::symbol_map::BaseFieldMethodSite>(),
                );
                for site in &fields.base_field_methods {
                    sym.add(
                        site.fields.capacity() * size_of::<crate::symbol_map::BaseFieldSite>()
                            + site.includes.capacity()
                                * size_of::<crate::symbol_map::BaseFieldInclude>()
                            + site.removed.capacity()
                                * size_of::<crate::symbol_map::BaseFieldName>()
                            + site
                                .removed
                                .iter()
                                .map(|name| match name {
                                    crate::symbol_map::BaseFieldName::Literal(name)
                                    | crate::symbol_map::BaseFieldName::Key(name)
                                    | crate::symbol_map::BaseFieldName::RevisionMetadataKey(
                                        name,
                                    ) => name.capacity(),
                                })
                                .sum::<usize>(),
                    );
                    for field in &site.fields {
                        sym.add(
                            field.field_type.capacity()
                                + match &field.target {
                                    Some(crate::symbol_map::FieldTarget::EntityType(target)) => {
                                        target.capacity()
                                    }
                                    _ => 0,
                                },
                        );
                    }
                }
                sym.add(
                    fields.field_items.capacity() * size_of::<crate::symbol_map::FieldItemSite>(),
                );
                for site in &fields.field_items {
                    if let Some(definitions) = &site.property_definitions {
                        sym.add(
                            definitions.properties.capacity()
                                * size_of::<crate::symbol_map::ItemPropertySite>()
                                + definitions.removed.capacity() * size_of::<String>()
                                + definitions
                                    .removed
                                    .iter()
                                    .map(String::capacity)
                                    .sum::<usize>(),
                        );
                        for property in &definitions.properties {
                            sym.add(
                                property.name.capacity()
                                    + property.data_type.as_ref().map_or(0, String::capacity),
                            );
                        }
                    }
                    if let Some(
                        crate::symbol_map::DefaultTarget::Declared(Some(target))
                        | crate::symbol_map::DefaultTarget::FromParent {
                            otherwise: Some(Some(target)),
                        },
                    ) = &site.default_target
                    {
                        sym.add(target.capacity());
                    }
                }
                if let Some(storage) = &fields.storage {
                    sym.add(
                        storage.entity_type.capacity()
                            + storage.field_name.capacity()
                            + storage.field_type.capacity()
                            + storage.target_type.as_ref().map_or(0, String::capacity),
                    );
                }
            }
            sym.add(
                sm.drupal_plugin_classes.capacity()
                    * size_of::<crate::symbol_map::PluginClassSite>(),
            );
            sym.add(
                sm.drupal_plugin_managers.capacity()
                    * size_of::<crate::symbol_map::PluginManagerSite>(),
            );
            sym.add(
                sm.drupal_plugins.capacity()
                    * size_of::<crate::symbol_map::PluginDeclarationSite>(),
            );
            sym.add(sm.drupal_route_patterns.capacity() * size_of::<String>());
            sym.add(sm.drupal_route_aliases.capacity() * size_of::<String>());
            sym.add(sm.drupal_hooks.capacity() * size_of::<crate::symbol_map::HookSite>());
            sym.add(
                sm.drupal_computed_hooks.capacity()
                    * size_of::<crate::symbol_map::ComputedHookSite>(),
            );
            for site in &sm.drupal_computed_hooks {
                sym.add(site.shape.capacity());
            }
            sym.add(
                sm.drupal_callbacks.capacity() * size_of::<crate::symbol_map::DrupalCallbackSite>(),
            );
            for name in sm
                .drupal_route_patterns
                .iter()
                .chain(&sm.drupal_route_aliases)
            {
                sym.add(name.capacity());
            }
            sym.add(sm.drupal_routes.capacity() * size_of::<crate::symbol_map::DrupalRouteSite>());
            for route in &sm.drupal_routes {
                sym.add(route.name.capacity() + route.path.capacity());
                sym.add(route.controller.as_ref().map_or(0, String::capacity));
                sym.add(route.title_callback.as_ref().map_or(0, String::capacity));
                sym.add(route.entity_type.as_ref().map_or(0, String::capacity));
                sym.add(
                    route.parameters.capacity() * size_of::<crate::symbol_map::DeclaredParameter>(),
                );
                for parameter in &route.parameters {
                    sym.add(parameter.name.capacity());
                    sym.add(parameter.ty.as_ref().map_or(0, String::capacity));
                }
                sym.add(route.defaults.capacity() * size_of::<(String, bool)>());
                for (name, _) in &route.defaults {
                    sym.add(name.capacity());
                }
            }
            sym.add(sm.routes.capacity() * size_of::<crate::symbol_map::RouteSite>());
            for route in &sm.routes {
                sym.add(route.path.as_ref().map_or(0, String::capacity));
                sym.add(route.handler.as_ref().map_or(0, String::capacity));
                sym.add(
                    route.placeholders.capacity()
                        * size_of::<crate::symbol_map::RoutePlaceholder>(),
                );
                for placeholder in &route.placeholders {
                    sym.add(placeholder.name.capacity());
                }
            }
            sym.add(
                sm.yii_definitions.capacity() * size_of::<crate::symbol_map::YiiDefinitionSite>(),
            );
            sym.add(
                sm.yii_definition_bodies.capacity()
                    * size_of::<crate::symbol_map::YiiDefinitionBody>(),
            );
            sym.add(std::mem::size_of_val(sm.tempest_routes.as_ref()));
            sym.add(std::mem::size_of_val(sm.tempest_uri_calls.as_ref()));
            for route in &sm.tempest_routes {
                sym.add(route.path.capacity());
                sym.add(route.original_path.as_deref().map_or(0, str::len));
                sym.add(std::mem::size_of_val(route.decorators.as_ref()));
                sym.add(route.placeholders.capacity() * size_of::<(u32, u32)>());
                sym.add(std::mem::size_of_val(route.parameters.as_ref()));
            }
            sym.add(sm.yii_relations.capacity() * size_of::<crate::symbol_map::YiiRelationSite>());
            for site in &sm.yii_relations {
                sym.add(site.subject.heap_bytes());
            }
            sym.add(sm.yii_queries.capacity() * size_of::<crate::symbol_map::YiiQuerySite>());
            for site in &sm.yii_queries {
                sym.add(site.subject.heap_bytes());
                sym.add(site.tables.capacity() * size_of::<crate::symbol_map::YiiQueryTable>());
            }
            sym.add(sm.yii_query_names.capacity() * size_of::<crate::symbol_map::YiiQueryName>());
        }
    }
    eprintln!(
        "── symbol_maps: {} files, {:.1} MB total | {} spans: structs {:.1} MB + strings {:.1} MB ({} allocs) | span indices {:.1} MB | other vecs {:.1} MB",
        n_syms,
        mb(sym.bytes),
        n_spans,
        mb(span_structs.bytes),
        mb(span_strings.bytes),
        span_strings.allocs,
        mb(member_idx.bytes),
        mb(sym
            .bytes
            .saturating_sub(span_structs.bytes + span_strings.bytes + member_idx.bytes)),
    );

    // ── 6. Reference index ──────────────────────────────────────────
    // Per key, only the distinct contributing URIs are stored (as a
    // shared per-file `Arc<str>`) mapped to a non-declaration span
    // count, so there is no per-span duplication left to account for.
    let mut refs = Sz::default();
    let mut n_key_uri_pairs = 0usize;
    let n_resolved_member_files;
    let mut n_resolved_member_accesses = 0usize;
    let n_keys;
    let mut distinct_uris: HashSet<*const u8> = HashSet::new();
    {
        let idx = backend.reference_index.read();
        let (by_key, uri_keys, resolved_members) = idx.audit_maps();
        n_keys = by_key.len();
        refs += map_buckets::<
            crate::reference_index::ReferenceIndexKey,
            crate::reference_index::FxMap<Arc<str>, u32>,
        >(by_key.capacity());
        for (k, inner) in by_key {
            refs.add(k.audit_heap());
            n_key_uri_pairs += inner.len();
            refs += map_buckets::<Arc<str>, u32>(inner.capacity());
            for uri in inner.keys() {
                distinct_uris.insert(Arc::as_ptr(uri).cast::<u8>());
            }
        }
        refs += map_buckets::<Arc<str>, Vec<crate::reference_index::ReferenceIndexKey>>(
            uri_keys.capacity(),
        );
        for (uri, keys) in uri_keys {
            refs.add(ARC + uri.len());
            refs.add(keys.capacity() * size_of::<crate::reference_index::ReferenceIndexKey>());
            for k in keys {
                refs.add(k.audit_heap());
            }
        }
        refs += map_buckets::<Arc<str>, Arc<crate::reference_index::ResolvedMemberFile>>(
            resolved_members.capacity(),
        );
        n_resolved_member_files = resolved_members.len();
        for (uri, file) in resolved_members {
            distinct_uris.insert(Arc::as_ptr(uri).cast::<u8>());
            let (accesses, bytes, allocations) = file.audit_heap();
            n_resolved_member_accesses += accesses;
            refs.add(ARC + size_of::<crate::reference_index::ResolvedMemberFile>());
            refs.add(bytes);
            refs.allocs += allocations;
        }
    }
    eprintln!(
        "── reference_index: {} keys, {} (key, uri) pairs, {} exact member accesses in {} files, {} distinct uris, {:.1} MB ({} allocs)",
        n_keys,
        n_key_uri_pairs,
        n_resolved_member_accesses,
        n_resolved_member_files,
        distinct_uris.len(),
        mb(refs.bytes),
        refs.allocs,
    );

    let (member_names, member_entries, member_locations, member_bytes, member_allocations) =
        backend.member_ref_counts.audit_heap();
    eprintln!(
        "── member_reference_cache: {} names, {} declarations, {} locations, {:.1} MB ({} allocs)",
        member_names,
        member_entries,
        member_locations,
        mb(member_bytes),
        member_allocations,
    );

    // ── 7. Remaining session stores ─────────────────────────────────
    let mut open = Sz::default();
    {
        let m = backend.open_files.read();
        for (uri, content) in m.iter() {
            open.add(uri.capacity());
            open.add(ARC + content.capacity());
        }
    }
    let mut misc = Sz::default();
    misc.add(backend.stub_index.read().audit_heap(|_| 0));
    misc.add(backend.stub_function_index.read().audit_heap(|_| 0));
    {
        let m = backend.stub_constant_index.read();
        misc += map_buckets::<&'static str, &'static str>(m.capacity());
    }
    {
        let m = backend.parsed_uris.read();
        misc += map_buckets::<String, ()>(m.capacity());
        for s in m.iter() {
            misc.add(s.capacity());
        }
    }
    misc.add(backend.symbols.class_not_found_cache.read().audit_heap());
    {
        let m = backend.symbols.uri_globals_index.read();
        misc += map_buckets::<String, crate::UriGlobals>(m.capacity());
        for (uri, (fns, consts)) in m.iter() {
            misc.add(uri.capacity());
            misc += vs(fns);
            misc += vs(consts);
        }
    }
    misc.add(
        backend
            .symbols
            .autoload_function_index
            .read()
            .audit_heap(|p| p.as_os_str().len()),
    );
    {
        let m = backend.symbols.autoload_constant_index.read();
        misc += map_buckets::<String, std::path::PathBuf>(m.capacity());
        for (k, p) in m.iter() {
            misc.add(k.capacity());
            misc.add(p.as_os_str().len());
        }
    }
    {
        let m = backend.symbols.autoload_file_paths.read();
        misc.add(m.capacity() * size_of::<std::path::PathBuf>());
        for p in m.iter() {
            misc.add(p.as_os_str().len());
        }
    }
    let laravel_keys = laravel_key_bytes(backend);
    let mut blade = Sz::default();
    let n_blade;
    {
        let m = backend.files.read();
        let lowerings: Vec<&crate::file_state::TemplateFileState> = m
            .values()
            .filter_map(|state| state.template.as_ref())
            .collect();
        n_blade = lowerings.len();
        for lowering in lowerings {
            blade.add(ARC + lowering.virtual_php.capacity());
        }
    }
    blade += blade_scope_bytes(backend, &mut misc);
    eprintln!(
        "── stub/autoload/uri-globals/negative caches {:.1} MB | laravel string keys {:.1} MB | blade virtual content: {} files {:.1} MB",
        mb(misc.bytes),
        mb(laravel_keys.bytes),
        n_blade,
        mb(blade.bytes),
    );
    eprintln!(
        "── analyze runner file contents (transient, alive at audit): {:.1} MB",
        mb(runner_content_bytes),
    );

    let (rss_pre, _) = read_proc_status();
    trim_heap();
    let (rss, hwm) = read_proc_status();
    let (map_file, map_heap, map_stack, map_anon) = smaps_breakdown();
    eprintln!(
        "── resident by mapping (post-collect): file-backed {:.1} MB | [heap] {:.1} MB | [stack] {:.1} MB | anon (arenas + thread stacks) {:.1} MB",
        mb(map_file),
        mb(map_heap),
        mb(map_stack),
        mb(map_anon),
    );
    eprintln!(
        "── open_files {:.1} MB | ustr interner: {} entries, {:.1} MB | RSS before collect {:.1} MB",
        mb(open.bytes),
        ustr::num_entries(),
        mb(ustr::total_allocated()),
        mb(rss_pre),
    );

    let grand = a.total()
        + cache_overhead.bytes
        + idx_overhead.bytes
        + fn_overhead.bytes
        + def_overhead.bytes
        + side.bytes
        + imports.bytes
        + rnames.bytes
        + sym.bytes
        + refs.bytes
        + open.bytes
        + misc.bytes
        + laravel_keys.bytes
        + blade.bytes
        + runner_content_bytes
        + ustr::total_allocated();
    eprintln!("── all members deduped across every store:");
    a.print_members("global totals");
    a.print_reclaim();

    TYPE_STATS.with(|s| {
        let s = s.borrow();
        let mut v: Vec<_> = s.variants.iter().map(|(k, n)| (*k, *n)).collect();
        v.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        let listed: Vec<String> = v
            .iter()
            .map(|(k, n)| format!("{k} {:.1}%", 100.0 * *n as f64 / s.total.max(1) as f64))
            .collect();
        eprintln!(
            "── PhpType occurrences walked: {} | distinct interned nodes: {} ({:.1}x sharing) | interner holds {}",
            s.total,
            s.distinct.len(),
            s.total as f64 / s.distinct.len().max(1) as f64,
            crate::php_type::interned_len(),
        );
        eprintln!("    variant mix: {}", listed.join(", "));
    });
    let (heap_bytes, heap_allocs) = live_heap();

    // ── 8. Drop-and-measure probe for stores without a walker ───────
    //
    // Runs last, after every walker, because it destroys the stores it
    // measures. Shared `Arc`s only show up in the store that releases
    // the final reference, so these are lower bounds for stores that
    // share data, and exact for stores that own theirs.
    eprintln!("── drop-and-measure (exact bytes released per store):");
    // Drop one part of every file's state, keeping the rest, so each part
    // is measured on its own.
    fn clear_file_state_field(
        backend: &Backend,
        clear: impl Fn(&mut crate::file_state::FileState),
    ) {
        for state in backend.files.write().values_mut() {
            clear(Arc::make_mut(state));
        }
    }
    let probe = |label: &str, f: &mut dyn FnMut()| {
        let (before, before_n) = live_heap();
        f();
        let (after, after_n) = live_heap();
        eprintln!(
            "    {label}: {:.1} MB, {} allocations",
            mb(before.saturating_sub(after)),
            before_n.saturating_sub(after_n),
        );
    };
    probe("blade lowerings", &mut || {
        clear_file_state_field(backend, |state| state.template = None)
    });
    probe("schema_index", &mut || {
        *backend.laravel.schema_index.write() = Default::default()
    });
    probe("laravel_macros", &mut || {
        *backend.laravel.macros.write() = Default::default()
    });
    probe("laravel_provider_resources", &mut || {
        *backend.laravel.provider_resources.write() = Default::default()
    });
    probe("laravel_provider_scans", &mut || {
        *backend.laravel.provider_scans.write() = Default::default()
    });
    probe("laravel_string_key_cache", &mut || {
        *backend.laravel.string_key_cache.write() = Default::default()
    });
    probe("member_completion_cache", &mut || {
        *backend.member_completion_cache.lock() = Default::default()
    });
    probe("member_reference_cache", &mut || {
        backend.member_ref_counts.clear_cached()
    });
    probe("auth_user_type_cache", &mut || {
        *backend.laravel.auth_user_type_cache.write() = Default::default()
    });
    probe("storage_disk_type_cache", &mut || {
        *backend.laravel.storage_disk_type_cache.write() = None
    });
    probe("parse_errors", &mut || {
        clear_file_state_field(backend, |state| state.parse_errors = Default::default())
    });
    probe("file_namespaces", &mut || {
        clear_file_state_field(backend, |state| state.namespaces = Default::default())
    });
    probe("resolved_names", &mut || {
        clear_file_state_field(backend, |state| state.resolved_names = None)
    });
    probe("file_imports", &mut || {
        clear_file_state_field(backend, |state| state.use_map = Default::default())
    });
    probe("file_symbol_imports", &mut || {
        clear_file_state_field(backend, |state| state.symbol_imports = Default::default())
    });
    probe("symbol_maps", &mut || {
        clear_file_state_field(backend, |state| state.symbol_map = None)
    });
    probe("reference_index", &mut || {
        let uris: Vec<Arc<str>> = backend
            .reference_index
            .read()
            .audit_maps()
            .1
            .keys()
            .cloned()
            .collect();
        for uri in uris {
            backend.evict_reference_index_uri(&uri);
        }
    });
    probe("resolved_class_cache", &mut || {
        *backend.resolved_class_cache.write() = Default::default()
    });
    probe("fqn_class_index", &mut || {
        *backend.symbols.fqn_class_index.write() = Default::default()
    });
    probe("uri_classes_index", &mut || {
        *backend.symbols.uri_classes_index.write() = Default::default()
    });
    probe("global_functions", &mut || {
        *backend.symbols.global_functions.write() = crate::ci_map::CiMap::new()
    });
    probe("global_defines", &mut || {
        *backend.symbols.global_defines.write() = Default::default()
    });
    probe("gti_index", &mut || {
        *backend.symbols.gti_index.write() = Default::default();
        *backend.symbols.gti_parents_index.write() = Default::default();
    });
    probe("uri_globals_index", &mut || {
        *backend.symbols.uri_globals_index.write() = Default::default()
    });
    probe("fqn_uri + fqn_origin index", &mut || {
        *backend.symbols.fqn_uri_index.write() = Default::default();
        *backend.symbols.fqn_origin_index.write() = Default::default();
    });
    probe("autoload indexes", &mut || {
        *backend.symbols.autoload_function_index.write() = Default::default();
        *backend.symbols.autoload_function_origin_index.write() = Default::default();
        *backend.symbols.autoload_constant_index.write() = Default::default();
        *backend.symbols.autoload_constant_origin_index.write() = Default::default();
        *backend.symbols.autoload_file_paths.write() = Default::default();
    });
    probe("class_not_found_cache", &mut || {
        *backend.symbols.class_not_found_cache.write() = Default::default()
    });
    probe("stub indexes", &mut || {
        *backend.stub_index.write() = Default::default();
        *backend.stub_function_index.write() = Default::default();
        *backend.stub_constant_index.write() = Default::default();
    });
    probe("parsed_uris", &mut || {
        *backend.parsed_uris.write() = Default::default()
    });
    probe("laravel_aliases", &mut || {
        backend.laravel.aliases.invalidate()
    });
    probe("laravel seed/mixin/pivot/command sets", &mut || {
        *backend.laravel.macro_seeds.write() = Default::default();
        *backend.laravel.macro_mixin_uris.write() = Default::default();
        *backend.laravel.date_seed_uris.write() = Default::default();
        *backend.laravel.pivots.write() = Default::default();
        *backend.laravel.commands.write() = Default::default();
        *backend.laravel.gates.write() = Default::default();
        *backend.laravel.events.write() = Default::default();
        *backend.laravel.runtime_config_keys.write() = Default::default();
    });
    probe("blade_uris", &mut || {
        *backend.blade.uris.write() = Default::default()
    });
    probe("phar_archives", &mut || {
        *backend.phar_archives.write() = Default::default()
    });
    probe("open_files", &mut || {
        *backend.open_files.write() = Default::default()
    });
    probe("did_change_parse_locks", &mut || {
        *backend.did_change_parse_locks.lock() = Default::default()
    });
    probe("kept_parse", &mut || *backend.kept_parse.lock() = None);
    probe("workspace psr4 + vendor paths", &mut || {
        *backend.workspace.psr4_mappings.write() = Default::default();
        *backend.workspace.vendor_uri_prefixes.lock() = Default::default();
        *backend.workspace.vendor_dir_paths.lock() = Default::default();
        *backend.workspace.vendor_package_origin_roots.write() = Default::default();
        *backend.workspace.composer_projects.write() = Default::default();
        backend.workspace.forget_project_scopes();
    });
    probe("diagnostic state", &mut || {
        *backend.diag.pending_uris.lock() = Default::default();
        *backend.diag.edits_awaiting_parse.lock() = Default::default();
        *backend.diag.in_flight_uris.lock() = Default::default();
        *backend.diag.pull_generations.lock() = Default::default();
        *backend.diag.last_slow.lock() = Default::default();
        *backend.diag.slow_computed_on.lock() = Default::default();
        *backend.diag.last_fast.lock() = Default::default();
        *backend.diag.last_full.lock() = Default::default();
        *backend.diag.result_ids.lock() = Default::default();
        *backend.diag.suppressed.lock() = Default::default();
        *backend.diag.assemble_locks.lock() = Default::default();
        *backend.diag.workspace_diags.lock() = Default::default();
    });

    let (residual_bytes, residual_allocs) = live_heap();
    eprintln!(
        "    ── residual after every probe: {:.1} MB in {} allocations (runner file contents {:.1} MB; the rest is ustr, thread-local caches, and runtime state)",
        mb(residual_bytes),
        residual_allocs,
        mb(runner_content_bytes),
    );

    eprintln!(
        "── audited live total {:.1} MB (cache section {:.1} MB) | VmRSS after collect {:.1} MB | VmHWM {:.1} MB",
        mb(grand),
        mb(cache_total),
        mb(rss),
        mb(hwm),
    );
    eprintln!(
        "── allocator: {:.1} MB live in {} live allocations (avg {:.0} B) | audit covers {:.0}% of live heap | allocator+page overhead {:.1} MB ({:.0}% of RSS)",
        mb(heap_bytes),
        heap_allocs,
        heap_bytes as f64 / heap_allocs.max(1) as f64,
        100.0 * grand as f64 / heap_bytes.max(1) as f64,
        mb(rss.saturating_sub(heap_bytes)),
        100.0 * rss.saturating_sub(heap_bytes) as f64 / rss.max(1) as f64,
    );
    eprintln!("══ end PHPANTOM_MEM_AUDIT ══\n");
}

/// The bytes the Laravel string-key catalogues hold.
#[cfg(feature = "laravel")]
fn laravel_key_bytes(backend: &Backend) -> Sz {
    let mut laravel_keys = Sz::default();
    let c = backend.laravel.string_key_cache.read();
    if let Some(keys) = &c.config_keys {
        laravel_keys += vs(keys);
    }
    if let Some(names) = &c.view_names {
        laravel_keys += vs(names);
    }
    if let Some(catalog) = &c.translations {
        laravel_keys += vs(&catalog.keys);
    }
    if let Some(discovery) = &c.routes {
        if let Some(first) = discovery.routes.first() {
            laravel_keys.add(discovery.routes.capacity() * size_of_val(first));
        }
        for route in &discovery.routes {
            laravel_keys.add(route.name.capacity());
            laravel_keys.add(route.uri.capacity());
            if let Some(first) = route.declarations.first() {
                laravel_keys.add(route.declarations.capacity() * size_of_val(first));
            }
        }
        for source in &discovery.sources {
            laravel_keys.add(source.capacity());
        }
        for prefix in &discovery.open_prefixes {
            laravel_keys.add(prefix.capacity());
        }
        for suffix in &discovery.open_suffixes {
            laravel_keys.add(suffix.capacity());
        }
    }
    if let Some(trees) = &c.config_trees {
        // ConfigNode is recursive; count the spine only.
        laravel_keys.add(trees.capacity() * 64);
        for (k, _) in trees.iter() {
            laravel_keys.add(k.capacity());
        }
    }
    if let Some(discovery) = &c.blade_discovery {
        for (name, path) in &discovery.views {
            laravel_keys.add(name.capacity() + path.as_os_str().len() + 48);
        }
        for map in [&discovery.components, &discovery.livewire] {
            for (name, fqn) in map {
                laravel_keys.add(name.capacity() + fqn.capacity() + 48);
            }
        }
    }
    if let Some(groups) = &c.shared_view_vars {
        laravel_keys
            .add(groups.capacity() * size_of::<crate::blade::shared_vars::SharedVarGroup>());
        for group in groups.iter() {
            laravel_keys.add(group.views.capacity() * size_of::<String>());
            laravel_keys.add(group.vars.capacity() * size_of::<(String, String)>());
            for pattern in &group.views {
                laravel_keys.add(pattern.capacity());
            }
            for (name, ty) in &group.vars {
                laravel_keys.add(name.capacity() + ty.capacity());
            }
        }
    }
    laravel_keys
}

#[cfg(not(feature = "laravel"))]
fn laravel_key_bytes(_backend: &Backend) -> Sz {
    Sz::default()
}

/// The bytes the scopes call-site inference gives Blade templates hold,
/// with the buckets of their map counted into `misc`.
#[cfg(feature = "laravel")]
fn blade_scope_bytes(backend: &Backend, misc: &mut Sz) -> Sz {
    let mut blade = Sz::default();
    let m = backend.blade.injected_vars.read();
    *misc += map_buckets::<String, crate::blade::call_site_inference::BladeScope>(m.capacity());
    for (k, scope) in m.iter() {
        blade.add(k.capacity());
        blade.add(scope.vars.capacity() * size_of::<(String, String)>());
        for (name, ty) in &scope.vars {
            blade.add(name.capacity());
            blade.add(ty.capacity());
        }
        if let Some(fqn) = &scope.this_class {
            blade.add(fqn.capacity());
        }
    }

    blade
}

#[cfg(not(feature = "laravel"))]
fn blade_scope_bytes(_backend: &Backend, _misc: &mut Sz) -> Sz {
    Sz::default()
}
