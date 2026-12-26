//! Building a file's index update from its parse.
//!
//! [`Backend::build_ast_index_update`] parses a PHP file into an
//! [`AstIndexUpdate`]: its classes, functions, `define()` constants,
//! imports, namespace blocks, resolved names and symbol map, which
//! [`super::ast_publish`] then publishes to the indexes.  The names the
//! parsed declarations spell are qualified by [`super::name_resolution`].
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::ParseErrorEntry;
use crate::atom::atom;
use crate::backend::file_access::FileView;
use crate::names::OwnedResolvedNames;
use crate::reference_index::ReferenceEntries;
use crate::symbol_map::SymbolMap;
use crate::types::{ClassInfo, DefineInfo, FunctionInfo, NamespaceSpan};

use mago_allocator::LocalArena;

use mago_span::HasSpan;
use mago_syntax::parser::parse_file_content;

use crate::Backend;

use super::DocblockCtx;
use super::ast_update::TemplateLowering;
use super::file_declarations::FileDeclarations;

/// The longest source whose parse reuses the thread-local arena; see
/// [`with_reusable_arena`].
const REUSABLE_ARENA_MAX_SOURCE_BYTES: usize = 512 * 1024;

/// Run `f` with a parsing arena, reusing a thread-local `LocalArena` across
/// calls instead of allocating a fresh one each time.
///
/// `update_ast_inner` is invoked on every keystroke (each `didChange`),
/// so a fresh `LocalArena::new()` per call returns its backing pages to the OS
/// via `munmap` on drop and re-acquires them via `mmap` on the next
/// parse. Reusing one arena and `reset()`ing it (an O(1) bump-pointer
/// rewind that keeps the pages allocated) eliminates those syscalls
/// during active editing.
///
/// Resolution can trigger a nested parse on the same thread (e.g.
/// `find_or_load_function` calls `update_ast` while the outer parse is
/// still using the arena). Such re-entrant calls fall back to a throwaway
/// `LocalArena` so the shared arena is never aliased — the borrow held for the
/// duration of `f` makes `try_borrow_mut` fail for the nested call.
///
/// A reset keeps the arena's last chunk, which grows to the size of
/// everything the arena held before it, so one parse of a multi-megabyte
/// file (a stub package that declares a whole framework in one file)
/// would leave its thread holding tens of megabytes for good. Sources
/// longer than [`REUSABLE_ARENA_MAX_SOURCE_BYTES`] therefore parse in a
/// throwaway arena, which costs nothing next to parsing them.
pub(super) fn with_reusable_arena<R>(source_len: usize, f: impl FnOnce(&LocalArena) -> R) -> R {
    thread_local! {
        static ARENA: RefCell<LocalArena> = const { RefCell::new(LocalArena::new()) };
    }

    if source_len > REUSABLE_ARENA_MAX_SOURCE_BYTES {
        return f(&LocalArena::new());
    }
    ARENA.with(|cell| match cell.try_borrow_mut() {
        Ok(mut arena) => {
            arena.reset();
            f(&arena)
        }
        Err(_) => f(&LocalArena::new()),
    })
}

pub(crate) enum AstIndexParseResult {
    Update(Box<AstIndexUpdate>),
    ParseFailed {
        uri: String,
        errors: Vec<ParseErrorEntry>,
    },
}

impl AstIndexParseResult {
    /// The file that was parsed.
    pub(crate) fn uri(&self) -> &str {
        match self {
            Self::Update(update) => &update.uri,
            Self::ParseFailed { uri, .. } => uri,
        }
    }
}

pub(crate) struct AstIndexUpdate {
    pub(super) uri: String,
    pub(super) parse_errors: Vec<ParseErrorEntry>,
    pub(crate) classes: Vec<Arc<ClassInfo>>,
    /// The classes an open file declared until now that `classes` lacks only
    /// because the text is half typed (see [`super::held_declarations`]).
    pub(super) held_classes: Vec<Arc<ClassInfo>>,
    pub(super) use_map: HashMap<String, String>,
    pub(super) symbol_imports: crate::types::SymbolImports,
    pub(super) resolved_names: Arc<OwnedResolvedNames>,
    /// What a Pest test file binds to itself (see [`crate::pest::file_uses`]).
    pub(super) pest_uses: Option<Arc<[String]>>,
    pub(super) namespace_spans: Vec<NamespaceSpan>,
    pub(super) functions: Vec<FunctionInfo>,
    pub(super) defines: Vec<(String, DefineInfo)>,
    pub(super) class_aliases: Vec<crate::class_aliases::ClassAlias>,
    pub(super) symbol_map: Arc<SymbolMap>,
    /// The lowering a template was parsed as, published together with
    /// `symbol_map` because the map's offsets index its virtual PHP.
    pub(super) template: Option<TemplateLowering>,
    /// The database connections the file configures through
    /// `DriverManager::getConnection()`.
    #[cfg(feature = "doctrine")]
    pub(super) doctrine_connections: Vec<crate::doctrine::connection::Connection>,
    /// The file's reference-index entries, when a parse worker built them
    /// alongside the symbol map so the serial publication only inserts
    /// them.  `None` leaves them to the publication.
    pub(super) reference_entries: Option<ReferenceEntries>,
}

impl AstIndexUpdate {
    /// The parse as name lookups read it, before it is published.
    pub(super) fn view(&self) -> FileView<'_> {
        FileView {
            uri: &self.uri,
            resolved_names: Some(&self.resolved_names),
            use_map: &self.use_map,
            namespaces: &self.namespace_spans,
            classes: &self.classes,
        }
    }
}

impl Backend {
    pub(super) fn build_ast_index_update(&self, uri: &str, content: &str) -> AstIndexUpdate {
        with_reusable_arena(content.len(), |arena| {
            let (parse_errors, program) = parse_with_errors(arena, content);
            self.ast_index_update_from(arena, uri, content, parse_errors, program)
        })
    }

    /// The `define()` and top-level `const` constants an embedded stub file
    /// declares, read as `uri` for the constant lookup that loads it.
    ///
    /// Only the constants: the file's classes and functions are loaded by
    /// their own lookups, under their own URIs, and publishing them a
    /// second time under this one would make them look redeclared.
    pub(crate) fn parse_stub_defines(&self, uri: &str, content: &str) -> Vec<(String, DefineInfo)> {
        with_reusable_arena(content.len(), |arena| {
            let (_, program) = parse_with_errors(arena, content);
            let doc_ctx = DocblockCtx {
                trivias: program.trivia.as_slice(),
                content,
                php_version: Some(self.php_version()),
                // A bundled extension's `@since` tags name PHP versions.
                reads_since: crate::stubs::is_bundled_extension_stub_file(content),
                use_map: HashMap::new(),
                namespace: None,
            };
            let decls = Self::collect_file_declarations(program, &doc_ctx);
            file_defines(program, content, uri, &decls, &doc_ctx)
        })
    }

    /// The index update for `program`, the parse of `content`, with `arena`
    /// for scratch space.
    pub(super) fn ast_index_update_from(
        &self,
        arena: &LocalArena,
        uri: &str,
        content: &str,
        parse_errors: Vec<ParseErrorEntry>,
        program: &mago_syntax::cst::Program<'_>,
    ) -> AstIndexUpdate {
        // Run mago-names resolver while the arena is still alive.
        // This produces a `ResolvedNames` that maps every identifier's
        // byte offset to its fully-qualified name.  We immediately copy
        // the data into an owned `OwnedResolvedNames` so it survives
        // the arena drop.
        let name_resolver = mago_names::resolver::NameResolver::new(arena);
        let mago_resolved = name_resolver.resolve(program);
        let owned_resolved = OwnedResolvedNames::from_resolved(&mago_resolved);

        let doc_ctx = DocblockCtx {
            trivias: program.trivia.as_slice(),
            content,
            php_version: Some(self.php_version()),
            reads_since: false,
            use_map: HashMap::new(),
            namespace: None,
        };

        let mut decls = Self::collect_file_declarations(program, &doc_ctx);
        let mut functions = Self::extract_file_functions(program, &decls, &doc_ctx);

        // Drop the declarations the Blade lowering wrote itself: the
        // wrapper holding the template body and the prologue's marker
        // functions.  Every template lowers to the same ones, so
        // publishing them makes each template a redeclaration of the
        // last and puts boilerplate no file wrote into
        // workspace-symbol results.  They stay in the virtual PHP, so
        // the calls the lowering emits still resolve against them
        // within the template.
        if self.is_php_template(uri) {
            functions.retain(|func| !crate::blade::is_synthetic_function(&func.name));
        }

        // Apply stub patches when parsing phpstorm-stubs.  Without them
        // the functions and classes register with unpatched signatures,
        // silently dropping e.g. `array_map`'s template parameters and
        // breaking closure parameter inference for the rest of the
        // session.  A phpstorm-stubs checkout under a stub path has the
        // same gaps as the embedded copy, so it is corrected the same way.
        if self.is_phpstorm_stubs_uri(uri) {
            let unbundled = crate::stubs::is_unbundled_extension_stub(uri, content);
            for func in &mut functions {
                crate::stub_patches::apply_function_stub_patches(func);
                func.from_unbundled_extension = unbundled;
            }
            for (cls, _, _) in &mut decls.classes_with_ns {
                crate::stub_patches::apply_class_stub_patches(cls);
                cls.from_unbundled_extension = unbundled;
            }
        }

        for func in &mut functions {
            super::initializers::expand_parameter_file_constants(&mut func.parameters, uri);
        }

        Self::qualify_function_names(
            &mut functions,
            &decls.namespace_spans,
            &decls.use_map,
            &decls.symbol_imports.constants,
            &decls.namespace,
        );

        // A third-party correction is recognised by the classes the
        // function's signature names, so it waits for them to be resolved.
        if !self.is_phpstorm_stubs_uri(uri) && !self.is_external_stub_uri(uri) {
            for func in &mut functions {
                crate::stub_patches::apply_third_party_function_patches(func);
            }
        }

        // Extract define() constants from the already-parsed AST and
        // store them in the global_defines map so they appear in
        // completions.  This reuses the parse pass above rather than
        // doing a separate regex scan over the raw content.
        let defines = file_defines(program, content, uri, &decls, &doc_ctx);
        let class_aliases = crate::class_aliases::extract_class_aliases(program.statements.iter());

        // Post-process: resolve parent_class short names to fully-qualified
        // names so that cross-file inheritance resolution can find parent
        // classes via PSR-4.
        Self::resolve_parent_class_names_by_block(
            &mut decls.classes_with_ns,
            &decls.namespace_spans,
            &decls.use_map,
            &decls.symbol_imports.constants,
            &decls.namespace,
        );

        // Separate the classes from their namespace tags for storage,
        // stamping each ClassInfo with its namespace so that
        // `find_class_in_uri_classes_index` can distinguish classes with the same
        // short name in different namespace blocks.
        let from_stub_path = self.is_external_stub_uri(uri);
        let classes: Vec<Arc<ClassInfo>> = decls
            .classes_with_ns
            .into_iter()
            .map(|(mut cls, ns, _)| {
                super::initializers::expand_class_file_constants(&mut cls, uri);
                cls.file_namespace = ns.as_deref().map(atom);
                cls.cache_fqn_in_uri(uri);
                // Keyed by FQN, so this has to wait until the class
                // carries one.  A stub path says what its classes are,
                // so it is left as written.
                if !from_stub_path {
                    crate::stub_patches::apply_third_party_class_patches(&mut cls);
                }
                Arc::new(cls)
            })
            .collect();

        // Build the precomputed symbol map while the AST is still alive.
        // This must happen before the `Program` (and its arena) are dropped.
        // A stub file is never analysed or searched for references, so the
        // symbol map only matters once it is opened, which parses it again.
        // Stub packages can run to megabytes, where the map is a third of
        // the parse.
        let is_open = self.open_files.read().contains_key(uri);
        let mut symbol_map = if from_stub_path && !is_open {
            SymbolMap::default()
        } else {
            let yii_path = if self.is_yii_project() {
                crate::util::uri_to_path(uri)
            } else {
                None
            };
            let yii_dir = yii_path
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf);
            // Read on its own: a guard taken inside the call below lives until
            // the extraction ends, and a publication waiting to write the
            // cache would hold every other parse worker back behind it.
            let laravel = self.resolved_class_cache.read().is_laravel_enabled();
            let yii_params = yii_path.as_deref().is_some_and(|path| {
                memchr::memmem::find(content.as_bytes(), b"$params").is_some()
                    && self.yii_receives_params(path)
            });
            crate::symbol_map::extraction::extract_symbol_map_for_file(
                program,
                content,
                &owned_resolved,
                crate::symbol_map::extraction::Frameworks {
                    laravel,
                    symfony: self.is_symfony_project(),
                    service_container: self.reads_service_container(),
                    drupal: self.is_drupal_project(),
                    twig: self.is_twig_project(),
                    doctrine: self.is_doctrine_project(),
                    yii_params,
                    tempest: self.is_tempest_project(),
                    magento: self.is_magento_project(),
                },
                yii_dir.as_deref(),
                self.drupal_file(uri),
                uri.contains("/routes/"),
            )
        };
        // A router that loads its routes from somewhere else than the
        // routing files is a loader whose routes cannot be read (see
        // `resource_symbol_map` for the YAML and XML counterpart).
        if self.is_symfony_project() {
            crate::symfony::note_foreign_router_resource(
                uri,
                program,
                content,
                &owned_resolved,
                &mut symbol_map.symfony,
            );
        }
        // An open file's slow diagnostics are built on the previous
        // pass's, which is only sound if that pass read an index built
        // from exactly the text it diagnosed.
        if is_open {
            symbol_map.source_hash = Some(SymbolMap::hash_source(content));
        }
        let symbol_map = Arc::new(symbol_map);
        let pest_uses = crate::pest::file_uses(program.statements.iter(), &owned_resolved);
        #[cfg(feature = "doctrine")]
        let doctrine_connections = if self.configures_project_connection(uri, content) {
            crate::doctrine::connection::php_connections(program, &owned_resolved)
        } else {
            Vec::new()
        };

        // For files without any explicit namespace blocks, synthesize a
        // single span covering the entire file with the detected namespace
        // (which will be None for files without namespace declarations).
        let mut namespace_spans = decls.namespace_spans;
        if namespace_spans.is_empty() {
            namespace_spans.push(NamespaceSpan {
                namespace: decls.namespace,
                start: 0,
                end: content.len() as u32,
                use_map: HashMap::new(),
                symbol_imports: Default::default(),
            });
        }

        AstIndexUpdate {
            uri: uri.to_string(),
            parse_errors,
            classes,
            held_classes: Vec::new(),
            use_map: decls.use_map,
            symbol_imports: decls.symbol_imports,
            resolved_names: Arc::new(owned_resolved),
            pest_uses,
            namespace_spans,
            functions,
            defines,
            class_aliases,
            symbol_map,
            template: None,
            #[cfg(feature = "doctrine")]
            doctrine_connections,
            reference_entries: None,
        }
    }

    /// Whether `content`, the text of `uri`, may configure the database
    /// connection of a Doctrine project: a file of the project's own that
    /// calls `getConnection()`.  An installed package's connections are
    /// those its users configure.
    #[cfg(feature = "doctrine")]
    fn configures_project_connection(&self, uri: &str, content: &str) -> bool {
        self.is_doctrine_project()
            && uri.starts_with("file:")
            && !self.is_external_stub_uri(uri)
            && crate::doctrine::connection::may_configure_connection(content)
            && !self
                .workspace
                .vendor_uri_prefixes
                .lock()
                .iter()
                .any(|prefix| uri.starts_with(prefix.as_str()))
    }
}

/// The `define()` and top-level `const` constants `program`, the parse of
/// `content` at `uri`, declares.
fn file_defines(
    program: &mago_syntax::cst::Program<'_>,
    content: &str,
    uri: &str,
    decls: &FileDeclarations,
    doc_ctx: &DocblockCtx<'_>,
) -> Vec<(String, DefineInfo)> {
    let mut define_entries = Vec::new();
    Backend::extract_defines_from_statements(
        program.statements.as_slice(),
        &mut define_entries,
        content,
        None,
        Some(doc_ctx),
    );
    // A value is read wherever the constant is, so the names in it are
    // qualified against the block that wrote it, as a class constant's
    // are.
    let multi_block = decls.namespace_spans.len() > 1;
    define_entries
        .into_iter()
        .map(|(name, offset, value)| {
            let block =
                NamespaceSpan::containing(&decls.namespace_spans, offset).filter(|_| multi_block);
            let (use_map, constant_imports, namespace) = match block {
                Some(span) => (
                    &span.use_map,
                    &span.symbol_imports.constants,
                    &span.namespace,
                ),
                None => (
                    &decls.use_map,
                    &decls.symbol_imports.constants,
                    &decls.namespace,
                ),
            };
            let value = value.map(|value| {
                let value =
                    super::initializers::expand_file_constants(&value, uri).unwrap_or(value);
                super::name_resolution::qualify_initializer(
                    &value,
                    use_map,
                    constant_imports,
                    namespace,
                )
                .unwrap_or(value)
            });
            (
                name,
                DefineInfo {
                    file_uri: uri.to_string(),
                    name_offset: offset,
                    namespace: namespace
                        .as_deref()
                        .filter(|_| {
                            value
                                .as_deref()
                                .is_some_and(super::initializers::names_unqualified_constant)
                        })
                        .map(atom),
                    value,
                },
            )
        })
        .collect()
}

/// Parse `content`, returning the syntax errors of the text as written and
/// the parse everything else reads, which keeps the code the first one
/// dropped.
pub(super) fn parse_with_errors<'a>(
    arena: &'a LocalArena,
    content: &'a str,
) -> (Vec<ParseErrorEntry>, &'a mago_syntax::cst::Program<'a>) {
    let file_id = mago_database::file::FileId::new(b"input.php");
    let program = parse_file_content(arena, file_id, content.as_bytes());

    let parse_errors: Vec<ParseErrorEntry> = program
        .errors
        .iter()
        .map(|e| {
            let span = e.span();
            (
                super::error_format::format_parse_error(e),
                span.start.offset,
                span.end.offset,
            )
        })
        .collect();

    let program = super::recovery::reparse_dropped_code(arena, program, content).unwrap_or(program);
    (parse_errors, program)
}

#[cfg(test)]
#[path = "index_update_tests.rs"]
mod tests;
