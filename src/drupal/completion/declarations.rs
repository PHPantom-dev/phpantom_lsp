//! Completion in the declaration files of a Drupal site's extensions: the
//! services, routes, permissions, and libraries they name.

use tower_lsp_server::gen_lsp_types::{CompletionResponse, Position};

use crate::Backend;
use crate::completion::framework_string_keys::OfferedMethods;
use crate::drupal::DeclarationFile;
use crate::symbol_map::StringKeyKind;
use crate::symfony::completion::resource_key_at;

impl Backend {
    /// Whether `uri` is a Drupal libraries file or info file, whose library
    /// names are judged.
    pub(crate) fn reads_drupal_libraries(&self, uri: &str) -> bool {
        matches!(
            self.drupal_declaration_file(uri),
            Some(DeclarationFile::Libraries | DeclarationFile::Info)
        )
    }

    /// Whether `uri` is a declaration file of a Drupal site's extension.
    pub(crate) fn is_drupal_declaration_file(&self, uri: &str) -> bool {
        self.drupal_declaration_file(uri).is_some()
    }

    /// What completion offers at `cursor` in the Drupal declaration file
    /// `uri`: the response when the site answers it outright, else the kind
    /// of name being typed and where it starts.  `None` when nothing is
    /// offered there.
    pub(crate) fn drupal_declaration_completion(
        &self,
        uri: &str,
        content: &str,
        cursor: usize,
        position: Position,
    ) -> Option<Result<CompletionResponse, (StringKeyKind, usize)>> {
        let key = match self.drupal_declaration_file(uri)? {
            DeclarationFile::Services => {
                if let Some(response) = self.service_call_completion(uri, content, cursor, position)
                {
                    return Some(Ok(response));
                }
                resource_key_at(content, cursor)?
            }
            DeclarationFile::Links => (
                StringKeyKind::DrupalRoute,
                crate::drupal::links::links_route_name_start(content, cursor)?,
            ),
            DeclarationFile::Routing => {
                if let Some(response) =
                    self.drupal_service_method_completion(content, cursor, position)
                {
                    return Some(Ok(response));
                }
                (
                    StringKeyKind::DrupalPermission,
                    crate::drupal::permissions::routing_permission_start(content, cursor)?,
                )
            }
            DeclarationFile::Permissions => return None,
            DeclarationFile::Libraries => (
                StringKeyKind::DrupalLibrary,
                crate::drupal::libraries::libraries_file_name_start(content, cursor)?,
            ),
            DeclarationFile::Info => (
                StringKeyKind::DrupalLibrary,
                crate::drupal::libraries::info_file_name_start(content, cursor)?,
            ),
        };
        Some(Err(key))
    }

    /// Complete the method of a Drupal `_controller` or `_title_callback`
    /// written as `service:method` with the public methods of the
    /// service's classes.
    fn drupal_service_method_completion(
        &self,
        content: &str,
        cursor: usize,
        position: Position,
    ) -> Option<CompletionResponse> {
        let (service, start) = crate::drupal::routing::service_method_start(content, cursor)?;
        let classes = self.symfony_service_classes(&service);
        self.public_method_response(
            &classes,
            content,
            start,
            cursor,
            position,
            OfferedMethods::Instance,
        )
    }
}
