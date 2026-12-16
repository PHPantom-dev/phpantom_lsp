//! The Blade state a `Backend` keeps beyond each template's own lowering
//! (see [`FileState`](crate::file_state::FileState)).

use std::collections::{HashMap, HashSet};

use parking_lot::RwLock;

/// What the server knows about the project's Blade templates.
#[derive(Default)]
pub(crate) struct BladeState {
    /// The Blade directives the project's templates can write: the built-in
    /// ones the installed Blade compiler defines, and the ones its providers
    /// register, expanded from the merged table's `custom_directives` into
    /// every name a template can write.  Kept separate from the table
    /// because the Blade preprocessor reads it on every keystroke in a
    /// template and must not pay for the expansion each time.
    pub(crate) directives: RwLock<super::directives::BladeDirectives>,
    /// URIs opened with `languageId == "blade"` that don't have a `.blade.php` extension.
    /// Allows editors to signal Blade files via languageId alone.
    pub(crate) uris: RwLock<HashSet<String>>,
    /// Per-template scope seeded into the virtual PHP on the last
    /// preprocess: the declared and call-site-inferred variables, and the
    /// class `$this` is bound to.  Lets re-inference passes skip templates
    /// whose scope is unchanged.
    pub(crate) injected_vars: RwLock<HashMap<String, super::call_site_inference::BladeScope>>,
    /// The names given to the classes of multi-file Livewire components,
    /// each with the PHP file declaring it (see [`super::multi_file`]).
    pub(crate) multi_file_classes: RwLock<HashMap<String, super::multi_file::MultiFileClass>>,
}

impl crate::Backend {
    /// Track a file the client opened with languageId "blade", so it gets
    /// Blade preprocessing even without a `.blade.php` extension.
    pub(crate) fn note_blade_language(&self, uri: &str, language_id: &str) {
        if language_id == "blade" && !super::is_blade_file(uri) {
            self.blade.uris.write().insert(uri.to_string());
        }
    }

    /// Forget what is tracked about the Blade or component file at `uri`,
    /// which is gone, closed, or about to be parsed again.
    ///
    /// The name of a multi-file component's class goes only with the file
    /// itself: the parsed templates that use the name do not register it
    /// again when the PHP file is merely parsed again.
    pub(crate) fn forget_blade_uri(&self, uri: &str) {
        self.blade.uris.write().remove(uri);
        self.blade.injected_vars.write().remove(uri);
        if !self.multi_file_class_names_in(uri).is_empty()
            && !crate::util::uri_to_path(uri).is_some_and(|path| path.is_file())
        {
            self.blade
                .multi_file_classes
                .write()
                .retain(|_, entry| !entry.is_in(uri));
        }
    }
}
