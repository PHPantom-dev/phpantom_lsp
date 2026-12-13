//! Whether the workspace is a Yii application, and the configuration it
//! reads on first use.

use super::{aliases, definitions, events, migrations, params, translations};

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use parking_lot::RwLock;

use crate::Backend;
use crate::composer;

/// The project's Yii path aliases, read on first use and dropped when a
/// configuration file changes.
#[derive(Default)]
pub(crate) struct YiiState {
    pub(super) aliases: RwLock<Option<Arc<aliases::Aliases>>>,
    /// The DI definitions the installed packages contribute, read on first
    /// use and dropped when the dependencies change.
    pub(super) package_definitions:
        parking_lot::Mutex<Option<Arc<Vec<definitions::PackageDefinitionFile>>>>,
    /// The event listeners the installed packages attach, read on first
    /// use and dropped when the dependencies change.
    pub(super) package_listeners: parking_lot::Mutex<Option<Arc<Vec<events::PackageListenerFile>>>>,
    /// The project's merge plan, read on first use and dropped when a
    /// configuration file changes.
    pub(super) config_plan: RwLock<Option<Arc<params::ConfigPlan>>>,
    /// The merged params, read on first use and dropped when a
    /// configuration file or the dependencies change.
    pub(super) params: parking_lot::Mutex<Option<Arc<params::Params>>>,
    /// The names of the config groups the installed packages declare, read
    /// on first use and dropped when the dependencies change.
    pub(super) package_groups: parking_lot::Mutex<Option<Arc<Vec<String>>>>,
    /// The message files, read on first use and dropped when a
    /// configuration file, a message file, or the dependencies change.
    pub(super) messages: parking_lot::Mutex<Option<Arc<translations::Messages>>>,
    /// The directories the message files were last read from.
    pub(super) message_dirs: RwLock<Vec<std::path::PathBuf>>,
    /// The tables the project's migrations create, read on first use and
    /// dropped when a configuration file, a migration, or the dependencies
    /// change.
    pub(super) schema: parking_lot::Mutex<Option<Arc<migrations::Schema>>>,
}

/// The class names a string given to an HTML tag's `class()` names, each
/// with its byte offset in the string.  The string is written into the
/// tag's `class` attribute as it is, so every name separated by whitespace
/// is a class of its own.  A name written with an escape or built with
/// interpolation is not read.
pub(crate) fn css_class_names(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split(|c: char| c.is_ascii_whitespace())
        .filter(|name| !name.is_empty() && !name.contains(['\\', '$', '{', '}']))
        .map(move |name| (name.as_ptr() as usize - text.as_ptr() as usize, name))
}

impl Backend {
    /// The Yii application's root, where its `config/` and
    /// `composer.json` are read: the Yii subproject a monorepo workspace
    /// holds, or the workspace root otherwise.
    pub(crate) fn yii_root(&self) -> Option<PathBuf> {
        self.app_root(composer::AppFramework::Yii)
    }

    /// Whether the project is a Yii application; see
    /// [`Backend::is_yii`](crate::Backend::is_yii).
    pub(crate) fn is_yii_project(&self) -> bool {
        self.is_yii.load(Ordering::Relaxed)
    }

    /// Record whether the project is a Yii application, once the workspace's
    /// `composer.json` files have been read.
    pub(crate) fn set_is_yii(&self, is_yii: bool) {
        self.is_yii.store(is_yii, Ordering::Relaxed);
    }

    /// The path aliases the project's configuration declares.
    pub(crate) fn yii_aliases(&self) -> Arc<aliases::Aliases> {
        if let Some(aliases) = self.yii.aliases.read().as_ref() {
            return Arc::clone(aliases);
        }
        let root = self.yii_root();
        let aliases = Arc::new(
            root.map(|root| aliases::Aliases::load(&root))
                .unwrap_or_default(),
        );
        *self.yii.aliases.write() = Some(Arc::clone(&aliases));
        aliases
    }

    /// Every alias the project's configuration declares, with where.
    pub(crate) fn yii_alias_declarations(
        &self,
    ) -> Vec<(String, PathBuf, tower_lsp_server::gen_lsp_types::Range)> {
        self.yii_aliases()
            .declarations()
            .map(|(name, declaration)| {
                (
                    name.to_string(),
                    declaration.file.clone(),
                    declaration.range,
                )
            })
            .collect()
    }

    /// Whether the merged params declare the key path `key`, or `None`
    /// when that cannot be told.
    pub(crate) fn yii_param_declared(&self, key: &str) -> Option<bool> {
        self.yii_params().declares(key)
    }

    /// Whether a message file of `category` declares the message `id`, or
    /// `None` when that cannot be told.
    pub(crate) fn yii_message_declared(&self, category: Option<&str>, id: &str) -> Option<bool> {
        self.yii_messages().declares(category, id)
    }

    /// The category a translator looks a message up in when a call names
    /// `category`: the default one when it names none.
    pub(crate) fn yii_message_category(&self, category: Option<&str>) -> String {
        match category {
            Some(category) => category.to_string(),
            None => self.yii_messages().default_category().to_string(),
        }
    }

    /// Forget the aliases, the params, the message files, and the tables
    /// when the file at `uri` may declare some, so the next lookup reads
    /// them again.
    pub(crate) fn note_yii_config_change(&self, uri: &str) {
        if !self.is_yii_project() {
            return;
        }
        if uri.ends_with(".php")
            && (uri.contains("/config/") || self.is_yii_config_plugin_file(uri))
        {
            *self.yii.aliases.write() = None;
            self.forget_yii_params();
            self.forget_yii_messages();
            self.forget_yii_schema();
        } else if let Some(path) = crate::util::uri_to_path(uri) {
            self.note_yii_message_change(&path);
            self.note_yii_migration_change(&path);
        }
    }
}
