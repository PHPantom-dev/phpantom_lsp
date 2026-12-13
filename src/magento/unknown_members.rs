//! Magento's data objects answer a closed set of magic names.
//!
//! `DataObject::__call()` and `SessionManager::__call()` answer the names
//! that start with `get`, `set`, `uns`, or `has`, and throw for anything
//! else (see [`crate::magento::data_object`]).  A class that overrides
//! `__call` itself stays silent.

use std::sync::Arc;

use crate::types::ClassInfo;

use crate::diagnostics::unknown_members::UnknownMemberPass;

impl UnknownMemberPass<'_> {
    /// Whether every class among `classes` whose magic handler would take
    /// a call to `name` is a data object that throws for it.
    pub(crate) fn magento_rejects_call(
        &self,
        name: &str,
        classes: &[Arc<ClassInfo>],
        has_magic_call: impl Fn(usize) -> bool,
    ) -> bool {
        let loader = self.class_loader();
        let mut any = false;
        for (i, class) in classes.iter().enumerate() {
            if !has_magic_call(i) {
                continue;
            }
            if !crate::magento::data_object::rejects_magic_call(class, name, loader) {
                return false;
            }
            any = true;
        }
        any
    }
}
