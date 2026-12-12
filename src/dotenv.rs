//! The variables a project's dotenv files declare.

use std::path::Path;

/// The value the dotenv files of the Symfony project at `root` give `name`
/// in its default environment: `.env`, overridden by `.env.local`, then
/// `.env.dev` and `.env.dev.local`.
pub(crate) fn symfony_value(root: &Path, name: &str) -> Option<String> {
    symfony_declaration(root, name).map(|(_, value)| value)
}

/// [`symfony_value`], with the dotenv file whose value wins.
pub(crate) fn symfony_declaration(root: &Path, name: &str) -> Option<(&'static str, String)> {
    [".env.dev.local", ".env.dev", ".env.local", ".env"]
        .into_iter()
        .find_map(|file| {
            let content = crate::util::read_file_to_string(root.join(file)).ok()?;
            crate::virtual_members::laravel::declared_env_value(&content, name)
                .map(|value| (file, value))
        })
}
