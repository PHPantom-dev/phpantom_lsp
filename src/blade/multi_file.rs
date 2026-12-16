//! The class of a Livewire 4 multi-file component.
//!
//! Such a component writes its class as `new class extends Component { … };`
//! in `name.php`, beside the view `name.blade.php` that Livewire renders with
//! that class bound to `$this`.  The PHP file is an ordinary one, so its class
//! is parsed as anonymous and named after its own offset, which only means
//! something inside that file.  The view, the tags that render the component,
//! and the `wire:` attributes in the view need a name for it that holds across
//! the project, the way a single-file component's class has one.
//!
//! The anonymous class keeps its own name, which is what finds `$this` inside
//! its body.  The project-wide name ([`super::view_component_class_name_for_path`]
//! of the PHP file) is registered here whenever something derives it from one
//! of the two files, and the class loader, finding nothing declared under it,
//! answers it with a copy of the anonymous class under that name.

use std::path::Path;
use std::sync::Arc;

use crate::Backend;
use crate::types::{ANONYMOUS_CLASS_PREFIX, ClassInfo};

/// A name registered for the class of a multi-file component.
pub(crate) struct MultiFileClass {
    /// The PHP file the class is written in.
    uri: String,
    /// The anonymous class last copied, and the copy carrying the name, so
    /// that a lookup copies the class again only after the file reparsed.
    named: Option<(Arc<ClassInfo>, Arc<ClassInfo>)>,
}

impl MultiFileClass {
    /// Whether the class is written in the PHP file at `uri`.
    pub(super) fn is_in(&self, uri: &str) -> bool {
        self.uri == uri
    }
}

impl Backend {
    /// The name the class of the multi-file component whose view is the
    /// template at `uri` is known by, when the template is such a view.
    pub(crate) fn multi_file_view_class(&self, uri: &str) -> Option<String> {
        let view = crate::util::uri_to_path(uri)?;
        let php = super::multi_file_component_php(&view)?;
        Some(self.register_multi_file_class(&php))
    }

    /// The name the class written in the PHP file of the multi-file
    /// component at `php` is known by, registered so the class loader can
    /// find it.
    pub(crate) fn register_multi_file_class(&self, php: &Path) -> String {
        let name = super::view_component_class_name_for_path(php);
        let uri = crate::util::path_to_uri(php);
        let known = self
            .blade
            .multi_file_classes
            .read()
            .get(&name)
            .is_some_and(|entry| entry.uri == uri);
        if !known {
            self.blade
                .multi_file_classes
                .write()
                .insert(name.clone(), MultiFileClass { uri, named: None });
        }
        name
    }

    /// The class `name` names when it is the name of a multi-file
    /// component's class, which nothing declares under it.
    pub(crate) fn multi_file_component_class(&self, name: &str) -> Option<Arc<ClassInfo>> {
        let name = name.trim_start_matches('\\');
        if !super::is_view_component_class(name) {
            return None;
        }
        let uri = self.blade.multi_file_classes.read().get(name)?.uri.clone();
        let named = self.multi_file_class(name, &uri)?;
        Some(self.link_loaded_class(named))
    }

    /// The anonymous class the PHP file at `uri` declares, copied under
    /// `name`.
    fn multi_file_class(&self, name: &str, uri: &str) -> Option<Arc<ClassInfo>> {
        let classes = match self.shared_classes_for_uri(uri) {
            Some(classes) => classes,
            None => self.parse_and_cache_file(&crate::util::uri_to_path(uri)?)?,
        };
        // The component's class is the file's first anonymous class: any
        // other one is nested in it or comes after it.
        let source = classes
            .iter()
            .filter(|class| class.name.starts_with(ANONYMOUS_CLASS_PREFIX))
            .min_by_key(|class| class.start_offset)?;

        if let Some(entry) = self.blade.multi_file_classes.read().get(name)
            && let Some((copied, named)) = &entry.named
            && Arc::ptr_eq(copied, source)
        {
            return Some(Arc::clone(named));
        }

        let mut named = ClassInfo::clone(source);
        named.name = crate::atom::atom(name);
        named.file_namespace = None;
        named.cache_fqn();
        let named = Arc::new(named);
        if let Some(entry) = self.blade.multi_file_classes.write().get_mut(name)
            && entry.uri == uri
        {
            entry.named = Some((Arc::clone(source), Arc::clone(&named)));
        }
        Some(named)
    }

    /// The names registered for the class the PHP file at `uri` declares,
    /// which go stale with the file's anonymous class when it reparses.
    pub(crate) fn multi_file_class_names_in(&self, uri: &str) -> Vec<String> {
        let classes = self.blade.multi_file_classes.read();
        if classes.is_empty() {
            return Vec::new();
        }
        classes
            .iter()
            .filter(|(_, entry)| entry.is_in(uri))
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// The PHP file declaring the multi-file component class `name`.
    pub(crate) fn multi_file_class_uri(&self, name: &str) -> Option<String> {
        let name = name.trim_start_matches('\\');
        if !super::is_view_component_class(name) {
            return None;
        }
        self.blade
            .multi_file_classes
            .read()
            .get(name)
            .map(|entry| entry.uri.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_component_is_forgotten_only_once_its_file_is_gone() {
        let dir = tempfile::tempdir().expect("temp dir");
        let php = dir.path().join("steps.php");
        std::fs::write(&php, "<?php\nnew class extends Component {};\n").expect("write");
        let php = dunce::canonicalize(&php).expect("canonicalize");
        let uri = crate::util::path_to_uri(&php);

        let backend = Backend::new_test();
        let name = backend.register_multi_file_class(&php);

        // A file that changed is cleared before it is parsed again.
        backend.clear_file_maps(&uri);
        assert_eq!(backend.multi_file_class_names_in(&uri), vec![name]);

        std::fs::remove_file(&php).expect("remove");
        backend.clear_file_maps(&uri);
        assert!(backend.blade.multi_file_classes.read().is_empty());
    }
}
