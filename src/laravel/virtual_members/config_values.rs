//! Reading Laravel `config/*.php` **values** by dotted key, merging the
//! framework's and packages' defaults beneath the project's own files.
//! The value tree itself is [`crate::array_file::values`].

use super::config_keys::ConfigSourceKind;
use crate::Backend;
use crate::array_file::values::{ConfigNode, parse_config_tree};
use crate::php_type::PhpType;

/// The options of a framework config file that `LoadConfiguration` merges
/// entry by entry rather than letting the application's value replace
/// them whole, as listed in its `mergeableOptions()`.
fn framework_mergeable_options(file: &str) -> &'static [&'static str] {
    match file {
        "auth" => &["guards", "providers", "passwords"],
        "broadcasting" => &["connections"],
        "cache" => &["stores"],
        "database" => &["connections"],
        "filesystems" => &["disks"],
        "logging" => &["channels"],
        "mail" => &["mailers"],
        "queue" => &["connections"],
        _ => &[],
    }
}

impl Backend {
    pub(crate) fn resolve_config_type(&self, dotted_key: &str) -> Option<PhpType> {
        self.with_config_node(dotted_key, ConfigNode::to_php_type)
    }

    /// Run `f` on the node a dotted config key names, if a config file
    /// declares it.
    pub(crate) fn with_config_node<R>(
        &self,
        dotted_key: &str,
        f: impl FnOnce(&ConfigNode) -> R,
    ) -> Option<R> {
        let parts: Vec<&str> = dotted_key.split('.').collect();
        let trees = self.cached_config_trees();
        for (prefix, tree) in trees.iter() {
            let prefix_parts: Vec<&str> = prefix.split('.').collect();
            if parts.len() < prefix_parts.len() {
                continue;
            }
            if parts[..prefix_parts.len()] != prefix_parts[..] {
                continue;
            }
            return tree.get(&parts[prefix_parts.len()..]).map(f);
        }
        None
    }

    pub(crate) fn cached_config_trees(&self) -> std::sync::Arc<Vec<(String, ConfigNode)>> {
        self.cached_laravel_enumeration(
            &self.laravel.string_key_build_locks.config_trees,
            |cache| &cache.config_trees,
            |cache| &mut cache.config_trees,
            |_, _| {},
            || std::sync::Arc::new(self.enumerate_config_trees()),
        )
    }

    fn enumerate_config_trees(&self) -> Vec<(String, ConfigNode)> {
        // Lower-precedence sources only fill the top-level keys the
        // higher-precedence tree for the same prefix leaves unset, so a
        // project `config/app.php` that publishes just a handful of keys
        // still inherits the framework defaults for everything it does not
        // override, while a group it does publish is its own whole value.
        let mut trees: Vec<(String, ConfigNode)> = Vec::new();
        self.for_each_config_source(|prefix, kind, content| {
            let Some(tree) = parse_config_tree(content) else {
                return;
            };
            match trees.iter_mut().find(|(p, _)| p == prefix) {
                Some((_, existing)) => {
                    let deep = match kind {
                        ConfigSourceKind::Framework => framework_mergeable_options(prefix),
                        ConfigSourceKind::Project | ConfigSourceKind::Package => &[],
                    };
                    existing.merge_beneath(tree, deep);
                }
                None => trees.push((prefix.to_string(), tree)),
            }
        });
        trees
    }
}
