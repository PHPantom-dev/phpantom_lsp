use super::*;
use std::collections::HashMap;
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::argument::Argument;

use crate::atom::{Atom, atom, bytes_to_str};
use crate::parser::unwrap_parens;
use crate::php_type::{LiteralValue, PhpType, TypeKind};
use crate::type_engine::resolver::{VarResolutionCtx, WrittenNames};
use crate::type_engine::type_ops::condition_facts;
use crate::types::{MethodInfo, PropertyInfo, ResolvedType};

mod apply;
mod array_checks;
mod assertion_aliases;
mod assertions;
mod assigned_sources;
mod bool_comparisons;
mod coalesce_comparison;
mod count_size;
mod emptiness;
mod enum_cases;
mod in_array;
mod instanceof;
mod key_domain;
mod key_types;
mod logical_chains;
mod loose_equality;
mod member_exists;
mod native_bounds;
mod null_identity;
mod null_narrowing;
mod overwritten;
mod phpstan_assert;
mod predicates;
mod preg;
mod property_checks;
mod scope_edits;
mod seeding;
mod short_circuit;
mod stored_conditions;
mod subject_comparison;
mod type_guards;

use assertions::*;
pub(crate) use assertions::{
    correct_entry_in_shapes, narrow_to_assertion, rewrite_shape_key_in, shape_entry_at,
    write_offset_into_enclosing_shapes,
};
use assigned_sources::*;
use bool_comparisons::*;
use coalesce_comparison::*;
pub(crate) use count_size::apply_count_assertion;
use count_size::*;
pub(crate) use emptiness::narrow_type_by_literal_identity;
use emptiness::*;
use instanceof::*;
use key_domain::*;
pub(crate) use key_types::declared_key_type;
use key_types::*;
pub(crate) use logical_chains::*;
use native_bounds::*;
pub(crate) use native_bounds::{
    narrow_native_bound, native_admits_instance_of, native_bound_of_value,
};
use null_identity::*;
use overwritten::*;
use property_checks::*;
pub(crate) use scope_edits::truthy_part_of_ranges;

pub(crate) use apply::*;
pub(crate) use array_checks::*;
pub(crate) use assertion_aliases::*;
pub(crate) use enum_cases::*;
pub(crate) use in_array::*;
pub(crate) use loose_equality::*;
pub(crate) use member_exists::*;
pub(crate) use null_narrowing::*;
pub(crate) use phpstan_assert::*;
pub(crate) use predicates::*;
pub(crate) use preg::*;
pub(crate) use scope_edits::*;
pub(crate) use seeding::*;
use short_circuit::*;
pub(crate) use stored_conditions::*;
pub(crate) use subject_comparison::*;
pub(crate) use type_guards::*;
