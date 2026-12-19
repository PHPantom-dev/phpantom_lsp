//! `global $x;` with no type of its own takes the type the `@global` tags of
//! library and project code give `$x`, or else the type `$x` is assigned
//! where the global itself is written.

use crate::common::{line_char_of, markup_hover_at, message_text, open_php, write_file};
use std::path::Path;

use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const MAIN: &str = "<?php\nfunction acme_count(): void\n{\n    global $wpdb;\n    $wpdb;\n}\n";

const WPDB_CLASS: &str = r#"<?php
class wpdb
{
    public function get_var(): ?string { return null; }
}
"#;

const OPTION_FUNCTIONS: &str = r#"<?php
/**
 * Retrieves an option value.
 *
 * @global wpdb $wpdb WordPress database abstraction object.
 */
function get_option($option) {}
"#;

/// A backend for the workspace `root`/`plugin` holding `main.php`, with
/// `files` written relative to the workspace, and `main.php` open.
async fn open_plugin(root: &Path, files: &[(&str, &str)], main: &str) -> (Backend, Uri) {
    let plugin = root.join("plugin");
    for (name, content) in files {
        write_file(&plugin.join(name), content);
    }
    write_file(&plugin.join("main.php"), main);

    let backend = Backend::new_test_with_workspace(plugin.clone(), Vec::new());
    backend.initialized(InitializedParams {}).await;
    let uri = Uri::from_file_path(plugin.join("main.php")).unwrap();
    open_php(&backend, &uri, main).await;
    (backend, uri)
}

async fn hover_on(backend: &Backend, uri: &Uri, main: &str, needle: &str) -> String {
    let (line, character) = line_char_of(main, needle);
    let indent = needle.len() - needle.trim_start().len();
    markup_hover_at(backend, uri, line, (character as usize + indent + 1) as u32).await
}

/// WordPress core indexed as library code, with no stubs, types `$wpdb`
/// through the tags its functions write.
#[tokio::test]
async fn a_global_takes_its_type_from_the_tags_of_library_code() {
    let dir = tempfile::tempdir().unwrap();
    let files = [
        (".phpantom.toml", "[indexing]\ninclude = [\"../core\"]\n"),
        ("../core/wp-includes/class-wpdb.php", WPDB_CLASS),
        ("../core/wp-includes/option.php", OPTION_FUNCTIONS),
    ];
    let (backend, uri) = open_plugin(dir.path(), &files, MAIN).await;
    let hover = hover_on(&backend, &uri, MAIN, "    $wpdb;").await;
    assert!(hover.contains("$wpdb = wpdb\n"), "{hover}");
}

/// `wp-settings.php` declares nothing, and documents the globals it
/// assigns at the top level.
#[tokio::test]
async fn a_tag_on_a_top_level_assignment_counts() {
    let dir = tempfile::tempdir().unwrap();
    let settings = r#"<?php
/**
 * WordPress Query object
 *
 * @global WP_Query $wp_the_query WordPress Query object.
 */
$GLOBALS['wp_the_query'] = new WP_Query();
"#;
    let files = [
        (
            "wp-includes/class-wp-query.php",
            "<?php\nclass WP_Query {}\n",
        ),
        ("wp-settings.php", settings),
    ];
    let main =
        "<?php\nfunction acme_query(): void\n{\n    global $wp_the_query;\n    $wp_the_query;\n}\n";
    let (backend, uri) = open_plugin(dir.path(), &files, main).await;
    let hover = hover_on(&backend, &uri, main, "    $wp_the_query;").await;
    assert!(hover.contains("$wp_the_query = WP_Query\n"), "{hover}");
}

/// A plugin's own global, documented on one function, types it where
/// another function imports it untagged.
#[tokio::test]
async fn a_plugins_own_tag_types_the_global_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let registry = r#"<?php
class Acme_Registry {}

/** @global Acme_Registry $acme_registry */
function acme_boot(): void
{
    global $acme_registry;
    $acme_registry = new Acme_Registry();
}
"#;
    let main =
        "<?php\nfunction acme_use(): void\n{\n    global $acme_registry;\n    $acme_registry;\n}\n";
    let (backend, uri) = open_plugin(dir.path(), &[("boot.php", registry)], main).await;
    let hover = hover_on(&backend, &uri, main, "    $acme_registry;").await;
    assert!(
        hover.contains("$acme_registry = Acme_Registry\n"),
        "{hover}"
    );
}

/// A tag's type names the class its own file's namespace and imports say,
/// not the one of the same short name the caller sees.
#[tokio::test]
async fn a_library_tag_is_read_with_its_own_files_names() {
    let dir = tempfile::tempdir().unwrap();
    let library = r#"<?php
namespace Acme;

use Lib\Db;

/**
 * @global Db $acme_db
 * @global Cache $acme_cache
 */
function acme_boot() {}
"#;
    let classes = "<?php\nnamespace Lib { class Db {} }\nnamespace Acme { class Cache {} }\nnamespace { class Db {} class Cache {} }\n";
    let main = "<?php\nnamespace App;\n\nclass Db {}\n\nfunction report(): void\n{\n    global $acme_db, $acme_cache;\n    $acme_db;\n    $acme_cache;\n}\n";
    let files = [("library.php", library), ("classes.php", classes)];
    let (backend, uri) = open_plugin(dir.path(), &files, main).await;
    let db = hover_on(&backend, &uri, main, "    $acme_db;").await;
    assert!(db.contains("namespace Lib;\n$acme_db = Db\n"), "{db}");
    let cache = hover_on(&backend, &uri, main, "    $acme_cache;").await;
    assert!(
        cache.contains("namespace Acme;\n$acme_cache = Cache\n"),
        "{cache}"
    );
}

/// Where a stub path documents the global, only its tags count.
#[tokio::test]
async fn the_tags_of_the_stubs_win_over_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let legacy =
        "<?php\nclass LegacyDb {}\n\n/** @global LegacyDb $wpdb */\nfunction legacy_boot() {}\n";
    let stubs =
        format!("{WPDB_CLASS}\n/** @global wpdb $wpdb */\nfunction get_option($option) {{}}\n",);
    let files = [
        (".phpantom.toml", "[stubs]\npaths = [\"stubs\"]\n"),
        ("stubs/wordpress.php", stubs.as_str()),
        ("legacy.php", legacy),
    ];
    let (backend, uri) = open_plugin(dir.path(), &files, MAIN).await;
    let hover = hover_on(&backend, &uri, MAIN, "    $wpdb;").await;
    assert!(hover.contains("$wpdb = wpdb\n"), "{hover}");
}

/// A saved change to a file's tags is what the global then holds.
#[tokio::test]
async fn a_changed_tag_replaces_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let classes = "<?php\nclass wpdb {}\nclass OtherDb {}\n";
    let files = [("classes.php", classes), ("option.php", OPTION_FUNCTIONS)];
    let (backend, uri) = open_plugin(dir.path(), &files, MAIN).await;
    let hover = hover_on(&backend, &uri, MAIN, "    $wpdb;").await;
    assert!(hover.contains("$wpdb = wpdb\n"), "{hover}");

    let option = dir.path().join("plugin/option.php");
    write_file(
        &option,
        &OPTION_FUNCTIONS.replace("@global wpdb", "@global OtherDb"),
    );
    backend
        .did_change_watched_files(DidChangeWatchedFilesParams {
            changes: vec![FileEvent {
                uri: Uri::from_file_path(&option).unwrap(),
                kind: FileChangeType::Changed,
            }],
        })
        .await;

    let hover = hover_on(&backend, &uri, MAIN, "    $wpdb;").await;
    assert!(hover.contains("$wpdb = OtherDb\n"), "{hover}");
}

/// A tag written into an open file counts once the file is saved, though
/// the file held none before.
#[tokio::test]
async fn a_tag_saved_in_an_open_file_counts() {
    let dir = tempfile::tempdir().unwrap();
    let untagged = "<?php\nfunction get_option($option) {}\n";
    let files = [("classes.php", WPDB_CLASS), ("option.php", untagged)];
    let (backend, uri) = open_plugin(dir.path(), &files, MAIN).await;
    let hover = hover_on(&backend, &uri, MAIN, "    $wpdb;").await;
    assert!(!hover.contains("$wpdb = wpdb\n"), "{hover}");

    let option = dir.path().join("plugin/option.php");
    let option_uri = Uri::from_file_path(&option).unwrap();
    open_php(&backend, &option_uri, OPTION_FUNCTIONS).await;
    write_file(&option, OPTION_FUNCTIONS);
    backend
        .did_change_watched_files(DidChangeWatchedFilesParams {
            changes: vec![FileEvent {
                uri: option_uri,
                kind: FileChangeType::Changed,
            }],
        })
        .await;

    let hover = hover_on(&backend, &uri, MAIN, "    $wpdb;").await;
    assert!(hover.contains("$wpdb = wpdb\n"), "{hover}");
}

/// An entry script's top level is global scope, so a global it reads
/// before assigning holds what the tags say the bootstrap left there.
#[tokio::test]
async fn a_top_level_read_takes_the_tag_type() {
    let dir = tempfile::tempdir().unwrap();
    let main = "<?php\nrequire_once __DIR__ . '/wp-load.php';\n\n$wpdb;\n$wpdb->get_var();\n$wpdb->nope();\n";
    let files = [
        ("classes.php", WPDB_CLASS),
        ("option.php", OPTION_FUNCTIONS),
    ];
    let (backend, uri) = open_plugin(dir.path(), &files, main).await;
    let hover = hover_on(&backend, &uri, main, "$wpdb;").await;
    assert!(hover.contains("$wpdb = wpdb\n"), "{hover}");

    let mut out = Vec::new();
    backend.collect_unknown_member_diagnostics(uri.as_str(), main, &mut out);
    let messages: Vec<&str> = out.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("nope"), "{messages:?}");
}

/// What the file assigns, and a `@var` above the read, win over the tag.
#[tokio::test]
async fn a_top_level_assignment_or_var_tag_wins_over_the_tag() {
    let dir = tempfile::tempdir().unwrap();
    let classes = "<?php\nclass wpdb {}\nclass OtherDb {}\n";
    let main = "<?php\n$wpdb = new OtherDb();\n$wpdb;\n/** @var OtherDb $wp_db */\n$wp_db;\n";
    let tags = "<?php\n/**\n * @global wpdb $wpdb\n * @global wpdb $wp_db\n */\nfunction get_option($option) {}\n";
    let files = [("classes.php", classes), ("option.php", tags)];
    let (backend, uri) = open_plugin(dir.path(), &files, main).await;
    let assigned = hover_on(&backend, &uri, main, "$wpdb;").await;
    assert!(assigned.contains("$wpdb = OtherDb\n"), "{assigned}");
    let documented = hover_on(&backend, &uri, main, "$wp_db;").await;
    assert!(documented.contains("$wp_db = OtherDb\n"), "{documented}");
}

const DATABASE_CLASSES: &str = r#"<?php
class moodle_database
{
    public static function get_driver_instance(): moodle_database { return new moodle_database(); }
    public function get_record(): ?stdClass { return null; }
}
"#;

const SETUP_DB: &str = r#"<?php
function setup_DB(): void
{
    global $CFG, $DB;
    $DB = moodle_database::get_driver_instance();
}
"#;

/// With no tag, a global holds what a file's top level, or a function
/// that imports it, assigns it.
#[tokio::test]
async fn an_untagged_global_takes_the_type_it_is_assigned() {
    let dir = tempfile::tempdir().unwrap();
    let files = [
        (
            "config.php",
            "<?php
$CFG = new stdClass();
",
        ),
        ("lib/dml.php", DATABASE_CLASSES),
        ("lib/dmllib.php", SETUP_DB),
    ];
    let main = "<?php
function anywhere(): void
{
    global $CFG, $DB;
    $CFG;
    $DB;
    $DB->get_record();
    $DB->nope();
}
";
    let (backend, uri) = open_plugin(dir.path(), &files, main).await;
    let cfg = hover_on(&backend, &uri, main, "    $CFG;").await;
    assert!(cfg.contains("$CFG = stdClass\n"), "{cfg}");
    let db = hover_on(&backend, &uri, main, "    $DB;").await;
    assert!(db.contains("$DB = moodle_database\n"), "{db}");

    let mut out = Vec::new();
    backend.collect_unknown_member_diagnostics(uri.as_str(), main, &mut out);
    let messages: Vec<&str> = out.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("nope"), "{messages:?}");
}

/// A method that imports the global assigns it in the context of its own
/// class, and the type is joined over every place that assigns it.
#[tokio::test]
async fn the_assignments_of_every_file_are_joined() {
    let dir = tempfile::tempdir().unwrap();
    let page = r#"<?php
class core_renderer {}
class bootstrap_renderer {}
class moodle_page
{
    public function get_renderer(): core_renderer { return new core_renderer(); }
    public function initialise_theme(): void
    {
        global $OUTPUT;
        $OUTPUT = $this->get_renderer();
    }
}
"#;
    let setup = "<?php
global $OUTPUT;
if (!isset($OUTPUT)) {
    $OUTPUT = new bootstrap_renderer();
}
";
    let files = [("lib/pagelib.php", page), ("lib/setup.php", setup)];
    let main = "<?php
function header_html(): void
{
    global $OUTPUT;
    $OUTPUT;
}
";
    let (backend, uri) = open_plugin(dir.path(), &files, main).await;
    let hover = hover_on(&backend, &uri, main, "    $OUTPUT;").await;
    assert!(hover.contains("bootstrap_renderer"), "{hover}");
    assert!(hover.contains("core_renderer"), "{hover}");
}

/// A tag declares what the global holds, so it wins over what any file
/// assigns.
#[tokio::test]
async fn a_tag_wins_over_an_assignment() {
    let dir = tempfile::tempdir().unwrap();
    let classes = "<?php
class wpdb {}
class OtherDb {}
";
    let boot = "<?php
function boot(): void
{
    global $wpdb;
    $wpdb = new OtherDb();
}
";
    let files = [
        ("classes.php", classes),
        ("option.php", OPTION_FUNCTIONS),
        ("boot.php", boot),
    ];
    let (backend, uri) = open_plugin(dir.path(), &files, MAIN).await;
    let hover = hover_on(&backend, &uri, MAIN, "    $wpdb;").await;
    assert!(hover.contains("$wpdb = wpdb\n"), "{hover}");
}

/// A file's top level starts with what functions assign a global.  What
/// another file's top level assigns it is only there once this file
/// includes that one, and a variable no `global` statement imports is no
/// global at all.
#[tokio::test]
async fn a_top_level_read_takes_what_functions_assign_the_global() {
    let dir = tempfile::tempdir().unwrap();
    let classes = "<?php\nclass App {}\nclass Script {}\nclass Helper {}\n";
    let lib = "<?php\nfunction boot(): void\n{\n    global $app;\n    $app = new App();\n}\nfunction user(): void\n{\n    global $script;\n}\n";
    let other = "<?php\n$script = new Script();\n$helper = new Helper();\n";
    let files = [
        ("classes.php", classes),
        ("lib.php", lib),
        ("other.php", other),
    ];
    let main = "<?php\n$app;\n$script;\n$helper;\n";
    let (backend, uri) = open_plugin(dir.path(), &files, main).await;
    let app = hover_on(&backend, &uri, main, "$app;").await;
    assert!(app.contains("$app = App\n"), "{app}");
    let script = hover_on(&backend, &uri, main, "$script;").await;
    assert!(!script.contains("Script"), "{script}");
    let helper = hover_on(&backend, &uri, main, "$helper;").await;
    assert!(!helper.contains("Helper"), "{helper}");
}

#[tokio::test]
async fn an_explicit_include_overrides_the_initial_type_without_hiding_other_global_writes() {
    let dir = tempfile::tempdir().unwrap();
    let files = [
        (
            "classes.php",
            "<?php class BootDb {} class IncludedDb {} class OtherDb {}",
        ),
        (
            "boot.php",
            "<?php function boot() { global $db; $db = new BootDb(); }",
        ),
        ("init.php", "<?php $db = new IncludedDb();"),
        ("other.php", "<?php $db = new OtherDb();"),
    ];
    let main = r#"<?php
$initial = $db;
require __DIR__ . '/init.php';
$included = $db;
function useDatabase() {
    global $db;
    $db;
}
"#;
    let (backend, uri) = open_plugin(dir.path(), &files, main).await;
    let initial = hover_on(&backend, &uri, main, "$initial =").await;
    assert!(initial.contains("$initial = BootDb\n"), "{initial}");
    let included = hover_on(&backend, &uri, main, "$included =").await;
    assert!(included.contains("$included = IncludedDb\n"), "{included}");
    let imported = hover_on(&backend, &uri, main, "    $db;").await;
    for expected in ["BootDb", "IncludedDb", "OtherDb"] {
        assert!(imported.contains(expected), "{imported}");
    }
}

/// A function that imports a global another file's top level assigns
/// reads that assignment, since the function may run after it.
#[tokio::test]
async fn a_function_reads_what_a_top_level_assigns_the_global() {
    let dir = tempfile::tempdir().unwrap();
    let other = "<?php\nclass Script {}\n$script = new Script();\n";
    let main = "<?php\nfunction user(): void\n{\n    global $script;\n    $script;\n}\n";
    let (backend, uri) = open_plugin(dir.path(), &[("other.php", other)], main).await;
    let hover = hover_on(&backend, &uri, main, "    $script;").await;
    assert!(hover.contains("$script = Script\n"), "{hover}");
}

/// Globals assigned from each other, or from themselves, are read without
/// looping.
#[tokio::test]
async fn globals_assigned_from_each_other_are_read_once() {
    let dir = tempfile::tempdir().unwrap();
    let lib = r#"<?php
class Course {}
function load_site(): void
{
    global $SITE, $COURSE;
    $SITE = $COURSE;
}
function load_course(): void
{
    global $SITE, $COURSE, $counter;
    $COURSE = new Course();
    $COURSE = $SITE ?? $COURSE;
    $counter = $counter + 1;
}
"#;
    let main = "<?php
function show(): void
{
    global $SITE, $COURSE, $counter;
    $SITE;
    $COURSE;
    $counter;
}
";
    let (backend, uri) = open_plugin(dir.path(), &[("lib.php", lib)], main).await;
    let course = hover_on(&backend, &uri, main, "    $COURSE;").await;
    assert!(course.contains("$COURSE = Course\n"), "{course}");
    let site = hover_on(&backend, &uri, main, "    $SITE;").await;
    assert!(site.contains("Course"), "{site}");
    let counter = hover_on(&backend, &uri, main, "    $counter;").await;
    assert!(counter.contains("int"), "{counter}");
}

/// A saved change to what a file assigns is what the global then holds.
#[tokio::test]
async fn a_changed_assignment_replaces_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let classes = "<?php
class FirstDb {}
class OtherDb {}
";
    let boot = "<?php
function boot(): void
{
    global $db;
    $db = new FirstDb();
}
";
    let main = "<?php
function run(): void
{
    global $db;
    $db;
}
";
    let files = [("classes.php", classes), ("boot.php", boot)];
    let (backend, uri) = open_plugin(dir.path(), &files, main).await;
    let hover = hover_on(&backend, &uri, main, "    $db;").await;
    assert!(hover.contains("$db = FirstDb\n"), "{hover}");

    let boot_path = dir.path().join("plugin/boot.php");
    write_file(&boot_path, &boot.replace("FirstDb", "OtherDb"));
    backend
        .did_change_watched_files(DidChangeWatchedFilesParams {
            changes: vec![FileEvent {
                uri: Uri::from_file_path(&boot_path).unwrap(),
                kind: FileChangeType::Changed,
            }],
        })
        .await;

    let hover = hover_on(&backend, &uri, main, "    $db;").await;
    assert!(hover.contains("$db = OtherDb\n"), "{hover}");
}

/// An assignment is read with the namespace and imports of its own file.
#[tokio::test]
async fn an_assignment_is_read_with_its_own_files_names() {
    let dir = tempfile::tempdir().unwrap();
    let boot = "<?php\nnamespace Acme;\n\nuse Lib\\Db;\n\nfunction boot(): void\n{\n    global $acme_db;\n    $acme_db = new Db();\n}\n";
    let classes = "<?php\nnamespace Lib { class Db {} }\nnamespace { class Db {} }\n";
    let main = "<?php\nfunction report(): void\n{\n    global $acme_db;\n    $acme_db;\n}\n";
    let files = [("boot.php", boot), ("classes.php", classes)];
    let (backend, uri) = open_plugin(dir.path(), &files, main).await;
    let hover = hover_on(&backend, &uri, main, "    $acme_db;").await;
    assert!(hover.contains("namespace Lib;\n$acme_db = Db\n"), "{hover}");
}

/// A library file the assignment is read from is parsed only for what it
/// declares, and the names in its code still resolve against its own
/// namespace and imports.
#[tokio::test]
async fn an_assignment_in_library_code_reads_its_names_in_its_own_namespace() {
    let dir = tempfile::tempdir().unwrap();
    let files = [
        (".phpantom.toml", "[indexing]\ninclude = [\"../core\"]\n"),
        (
            "../core/thing.php",
            "<?php\nnamespace Other;\nclass Thing {}\n",
        ),
        (
            "../core/boot.php",
            "<?php\nnamespace Lib;\nuse Other\\Thing;\n$thing = new Thing();\n",
        ),
    ];
    let main = "<?php
function anywhere(): void
{
    global $thing;
    $thing;
}
";
    let (backend, uri) = open_plugin(dir.path(), &files, main).await;
    let hover = hover_on(&backend, &uri, main, "    $thing;").await;
    assert!(
        hover.contains("namespace Other;\n$thing = Thing\n"),
        "{hover}"
    );
}

/// A global assigned in more files than are worth reading takes no type
/// from what they assign, at a file's top level or where a function
/// imports it, while a tag still types it.
#[tokio::test]
async fn a_global_assigned_in_a_hundred_files_takes_no_type_from_them() {
    let main =
        "<?php\n$config;\nfunction report(): void\n{\n    global $config;\n    $config;\n}\n";
    let boots: Vec<(String, String)> = (0..100)
        .map(|i| {
            (
                format!("boot/boot{i}.php"),
                format!(
                    "<?php\nfunction boot{i}(): void\n{{\n    global $config;\n    $config = new Config();\n}}\n"
                ),
            )
        })
        .collect();
    let tags =
        "<?php\nclass Tagged {}\n\n/** @global Tagged $config */\nfunction documented() {}\n";
    for tag in [None, Some(tags)] {
        let dir = tempfile::tempdir().unwrap();
        let mut files: Vec<(&str, &str)> = boots
            .iter()
            .map(|(name, content)| (name.as_str(), content.as_str()))
            .collect();
        files.extend(tag.map(|tags| ("tags.php", tags)));
        let (backend, uri) = open_plugin(dir.path(), &files, main).await;
        for needle in ["$config;", "    $config;"] {
            let hover = hover_on(&backend, &uri, main, needle).await;
            if tag.is_some() {
                assert!(hover.contains("$config = Tagged\n"), "{hover}");
            } else {
                assert!(!hover.contains("Config"), "{hover}");
            }
        }
    }
}

/// A function in a file whose own top level assigns a global that too many
/// other files assign does not take the file's own assignment as all the
/// global holds, since the function may run after any of the others.
#[tokio::test]
async fn a_global_assigned_in_too_many_files_is_not_narrowed_to_the_local_assignment() {
    let main = "<?php\nclass Local {}\n$config = new Local();\nfunction report(): void\n{\n    global $config;\n    $config;\n}\n";
    let scripts: Vec<(String, String)> = (0..100)
        .map(|i| {
            (
                format!("scripts/script{i}.php"),
                "<?php\nclass Config {}\n$config = new Config();\n".to_owned(),
            )
        })
        .collect();
    let files: Vec<(&str, &str)> = scripts
        .iter()
        .map(|(name, content)| (name.as_str(), content.as_str()))
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let (backend, uri) = open_plugin(dir.path(), &files, main).await;
    let hover = hover_on(&backend, &uri, main, "    $config;").await;
    assert!(!hover.contains("$config = Local\n"), "{hover}");
}
