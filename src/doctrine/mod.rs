//! Doctrine ORM: the fields an entity maps, and what its repository makes
//! of them.
//!
//! `EntityRepository::__call()` answers `findBy<Field>()`,
//! `findOneBy<Field>()`, and `countBy<Field>()` for each field and
//! association the entity maps, and throws for any other name.  Its
//! `findBy()`, `findOneBy()`, and `count()` take the same names as the keys
//! of their criteria, and `findBy()` and `findOneBy()` as the keys of their
//! `$orderBy`.
//!
//! A repository's entity is the `T` its `EntityRepository<T>` ancestor is
//! bound to, through the `@extends` chain of a repository of its own
//! (`UserRepository extends ServiceEntityRepository<User>`) or by the type
//! a value carries (`EntityRepository<User>`, which `getRepository()`
//! returns for an entity without a repository of its own).  The entity's
//! fields come from its mapping: the attributes the parser records on the
//! class, its parents, and its traits, or an XML or YAML mapping file.
//! Where neither maps the entity, its fields are not known, and nothing
//! here claims anything about it.
//!
//! Doctrine support is compiled only with the `doctrine` Cargo feature.
//! The core reaches it through the items this module exports and the
//! `Backend` methods named `*doctrine*` and `*dql*`, never through its
//! submodules' internals.  With the feature off they come from
//! `disabled.rs`, with the same signatures, and find nothing, so no call
//! site needs a `#[cfg]` of its own.  See "Framework Features" in
//! `docs/ARCHITECTURE.md`.

#[cfg(feature = "doctrine")]
pub(crate) mod completion;
#[cfg(feature = "doctrine")]
pub(crate) mod connection;
#[cfg(feature = "doctrine")]
pub(crate) mod dql;
#[cfg(feature = "doctrine")]
pub(crate) mod dql_confirmation;
#[cfg(feature = "doctrine")]
pub(crate) mod dql_diagnostics;
#[cfg(feature = "doctrine")]
pub(crate) mod dql_syntax;
#[cfg(feature = "doctrine")]
pub(crate) mod extraction;
#[cfg(feature = "doctrine")]
pub(crate) mod mapping_files;
#[cfg(feature = "doctrine")]
pub(crate) mod project;
#[cfg(feature = "doctrine")]
pub(crate) mod query;
#[cfg(feature = "doctrine")]
pub(crate) mod query_builder;
#[cfg(feature = "doctrine")]
pub(crate) mod query_calls;
#[cfg(feature = "doctrine")]
pub(crate) mod repository_calls;
#[cfg(feature = "doctrine")]
pub(crate) mod rhs_calls;
#[cfg(feature = "doctrine")]
pub(crate) mod sites;
#[cfg(feature = "doctrine")]
pub(crate) mod unknown_members;

#[cfg(feature = "doctrine")]
pub(crate) use extraction::ExtractionState;
#[cfg(feature = "doctrine")]
pub(crate) use extraction::dql::{
    finish_dql, note_builder_assignment, note_dql_body, note_dql_method, record_dql_call,
    record_dql_instantiation, record_dql_passes,
};
#[cfg(feature = "doctrine")]
pub(crate) use extraction::fields::emit_entity_field_spans;
#[cfg(feature = "doctrine")]
pub(crate) use mapping_files::{MappingFileIndex, new_mapping_file_index};
#[cfg(feature = "doctrine")]
pub(crate) use project::*;
#[cfg(feature = "doctrine")]
pub(crate) use query_builder::process_dql_builder_call;
#[cfg(feature = "doctrine")]
pub(crate) use query_calls::{builder_returned_by, query_at_call};
#[cfg(feature = "doctrine")]
pub(crate) use repository_calls::repository_at_call;
#[cfg(feature = "doctrine")]
pub(crate) use rhs_calls::{
    try_resolve_builder_owner_call, try_resolve_create_query_type, try_resolve_dql_builder_call,
    try_resolve_query_result_type,
};
#[cfg(feature = "doctrine")]
pub(crate) use sites::FileFacts;

#[cfg(not(feature = "doctrine"))]
mod disabled;
#[cfg(not(feature = "doctrine"))]
pub(crate) use disabled::*;
