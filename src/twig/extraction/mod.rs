//! What a file's symbol map records for Twig, read during the extraction
//! walk.

mod callables;
mod contexts;

pub(crate) use callables::*;
pub(crate) use contexts::*;
