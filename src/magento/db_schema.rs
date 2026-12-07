//! Database tables and columns: the names a module's `db_schema.xml`
//! declares.
//!
//! ```xml
//! <!-- etc/db_schema.xml -->
//! <schema>
//!     <table name="acme_cart" comment="Acme Shop Cart">
//!         <column xsi:type="int" name="cart_id" comment="Cart ID"/>
//!         <constraint xsi:type="primary" referenceId="PRIMARY">
//!             <column name="cart_id"/>
//!         </constraint>
//!     </table>
//! </schema>
//! ```
//!
//! ```php
//! $this->_init('acme_cart', 'cart_id');
//! $connection->select()->from($this->getTable('acme_cart'));
//! ```
//!
//! A table is a [`StringKeyKind::MagentoTable`] key, and a column a
//! [`StringKeyKind::MagentoTableColumn`] key spelled `table.column`.  Magento
//! merges every module's `db_schema.xml`, so a module that adds columns to
//! another module's table writes the table again: every `<table>` declares
//! it, and every `<column>` directly in a table declares that column, unless
//! it is `disabled`, which drops it.  A `<column>` in a constraint or an
//! index reads a column of its table, and a foreign key reads the table and
//! the column it is on and the ones it references.  In PHP a resource
//! model's `_init()` reads its main table and, second, that table's ID
//! field, and `getTable()` and `getTableName()` read a table.
//!
//! A table may be created by an install script rather than a
//! `db_schema.xml`, so a name no `db_schema.xml` declares is not reported.
//!
//! The `db_schema.xml` of every module the component map lists is read on
//! first use, those in `vendor/` included, and kept until one of them or a
//! module changes.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use tower_lsp_server::gen_lsp_types::{Location, Position};

use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolSpan};
use crate::xml::{XmlEvent, read};

/// The character between a table and a column in a column's key.
const COLUMN_SEPARATOR: char = '.';

/// Whether `uri` names a module's `etc/db_schema.xml`.
pub(crate) fn is_db_schema_uri(uri: &str) -> bool {
    uri.ends_with("/etc/db_schema.xml")
}

/// Whether `name` is spelled like a table or a column: letters, digits, and
/// `_`.
pub(crate) fn is_db_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// The key of the column `column` of the table `table`.
pub(crate) fn column_key(table: &str, column: &str) -> String {
    let mut key = String::with_capacity(table.len() + 1 + column.len());
    key.push_str(table);
    key.push(COLUMN_SEPARATOR);
    key.push_str(column);
    key
}

/// The table and the column a column's key was made from.
pub(crate) fn split_column_key(key: &str) -> (&str, &str) {
    key.split_once(COLUMN_SEPARATOR).unwrap_or(("", key))
}

/// A table or a column a `db_schema.xml` writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SchemaName {
    /// [`StringKeyKind::MagentoTable`] or
    /// [`StringKeyKind::MagentoTableColumn`].
    pub(crate) kind: StringKeyKind,
    pub(crate) key: String,
    /// Where the name is written.
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// Whether this is where the table or the column is declared.
    pub(crate) declares: bool,
    /// The `comment` of a declaration.
    pub(crate) comment: Option<String>,
    /// The `xsi:type` of a column's declaration.
    pub(crate) column_type: Option<String>,
}

/// Read the tables and columns `content`, a `db_schema.xml`, writes, in
/// source order.
pub(crate) fn read_db_schema(content: &str) -> Vec<SchemaName> {
    let mut names = Vec::new();
    // Each open element's name, and the table the open `<table>` writes,
    // with whether it is disabled.
    let mut open: Vec<&str> = Vec::new();
    let mut table: Option<(String, bool)> = None;
    fn attribute<'a>(
        content: &str,
        element: &crate::xml::Element<'a>,
        name: &str,
    ) -> Option<crate::xml::XmlValue<'a>> {
        element
            .attribute(&[name])
            .and_then(|value| value.trimmed(content))
            .filter(|value| is_db_name(&value.value))
    }
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let disabled = element
                    .attribute(&["disabled"])
                    .is_some_and(|value| value.value.trim() == "true");
                match element.name() {
                    "table" if open.last() == Some(&"schema") => {
                        let written = attribute(content, &element, "name");
                        if let Some(name) = &written {
                            names.push(SchemaName {
                                kind: StringKeyKind::MagentoTable,
                                key: name.value.to_string(),
                                start: name.start,
                                end: name.end,
                                declares: !disabled,
                                comment: comment(&element),
                                column_type: None,
                            });
                        }
                        if !element.is_empty {
                            table = written.map(|name| (name.value.into_owned(), disabled));
                        }
                    }
                    "column" => {
                        let in_table = open.last() == Some(&"table");
                        if let Some((table, table_disabled)) = &table
                            && let Some(name) = attribute(content, &element, "name")
                        {
                            names.push(SchemaName {
                                kind: StringKeyKind::MagentoTableColumn,
                                key: column_key(table, &name.value),
                                start: name.start,
                                end: name.end,
                                declares: in_table && !disabled && !table_disabled,
                                comment: in_table.then(|| comment(&element)).flatten(),
                                column_type: in_table
                                    .then(|| {
                                        element
                                            .attribute(&["xsi:type"])
                                            .map(|value| value.value.trim().to_string())
                                    })
                                    .flatten(),
                            });
                        }
                    }
                    "constraint" if open.last() == Some(&"table") => {
                        // A foreign key: the table and the column it is on,
                        // and the ones it references.
                        for (table_attribute, column_attribute) in
                            [("table", "column"), ("referenceTable", "referenceColumn")]
                        {
                            let written = attribute(content, &element, table_attribute);
                            if let Some(name) = &written {
                                names.push(read_name(
                                    StringKeyKind::MagentoTable,
                                    name.value.to_string(),
                                    name.start,
                                    name.end,
                                ));
                            }
                            let table = written.map(|name| name.value.into_owned()).or_else(|| {
                                table
                                    .as_ref()
                                    .filter(|_| table_attribute == "table")
                                    .map(|(table, _)| table.clone())
                            });
                            if let Some(table) = table
                                && let Some(name) = attribute(content, &element, column_attribute)
                            {
                                names.push(read_name(
                                    StringKeyKind::MagentoTableColumn,
                                    column_key(&table, &name.value),
                                    name.start,
                                    name.end,
                                ));
                            }
                        }
                    }
                    _ => {}
                }
                if !element.is_empty {
                    open.push(element.name());
                }
            }
            XmlEvent::End(name) => {
                open.pop();
                if name == "table" {
                    table = None;
                }
            }
            XmlEvent::Text(_) => {}
        }
    }
    names
}

fn read_name(kind: StringKeyKind, key: String, start: usize, end: usize) -> SchemaName {
    SchemaName {
        kind,
        key,
        start,
        end,
        declares: false,
        comment: None,
        column_type: None,
    }
}

fn comment(element: &crate::xml::Element<'_>) -> Option<String> {
    element
        .attribute(&["comment"])
        .map(|value| value.value.trim().to_string())
        .filter(|comment| !comment.is_empty())
}

/// The spans of the tables and columns `content`, a `db_schema.xml`, names.
pub(crate) fn db_schema_spans(content: &str) -> Vec<SymbolSpan> {
    read_db_schema(content)
        .into_iter()
        .map(|name| SymbolSpan {
            start: name.start as u32,
            end: name.end as u32,
            kind: SymbolKind::StringKey {
                kind: name.kind,
                key: name.key,
                is_write: name.declares,
                is_optional: false,
            },
        })
        .collect()
}

/// The string the argument before the one whose opening quote is at
/// `quote` holds, when it is the call's first argument and a plain string
/// literal: the table `_init('acme_cart', '` names.
pub(crate) fn first_argument_before(content: &str, quote: usize) -> Option<&str> {
    let before = content
        .get(..quote)?
        .trim_end()
        .strip_suffix(',')?
        .trim_end();
    let closing = before.chars().last().filter(|c| *c == '\'' || *c == '"')?;
    let inside = &before[..before.len() - 1];
    let opening = inside.rfind(closing)?;
    let value = &inside[opening + 1..];
    inside[..opening]
        .trim_end()
        .ends_with('(')
        .then_some(value)
        .filter(|value| is_db_name(value))
}

/// A table or a column some `db_schema.xml` declares.
struct Declared {
    location: Location,
    comment: Option<String>,
    column_type: Option<String>,
}

/// The tables and columns every module's `db_schema.xml` declares.
#[derive(Default)]
pub(crate) struct DbSchema {
    tables: HashMap<String, Vec<Declared>>,
    /// By `table.column`.
    columns: HashMap<String, Vec<Declared>>,
    /// Each table's columns, in the order they are declared.
    table_columns: HashMap<String, Vec<String>>,
}

/// What the modules' `db_schema.xml` files declare, kept between requests.
#[derive(Default)]
pub(crate) struct DbSchemaState {
    schema: RwLock<Option<Arc<DbSchema>>>,
    /// Held while the files are read, so that they are read once.
    building: Mutex<()>,
}

impl DbSchemaState {
    /// Forget everything, for a change to a `db_schema.xml` or to the
    /// modules.
    pub(crate) fn clear(&self) {
        *self.schema.write() = None;
    }
}

impl Backend {
    /// What the `db_schema.xml` files of the workspace's Magento projects
    /// declare.  Empty outside a Magento project.
    fn magento_db_schema(&self) -> Arc<DbSchema> {
        if !self.is_magento_project() {
            return Arc::default();
        }
        let state = &self.magento.db_schema;
        if let Some(schema) = state.schema.read().as_ref() {
            return Arc::clone(schema);
        }
        let _building = state.building.lock();
        if let Some(schema) = state.schema.read().as_ref() {
            return Arc::clone(schema);
        }
        let schema = Arc::new(self.read_db_schemas());
        *state.schema.write() = Some(Arc::clone(&schema));
        schema
    }

    fn read_db_schemas(&self) -> DbSchema {
        let components = self.magento_components();
        let mut schema = DbSchema::default();
        for module in components.modules() {
            let path = module.dir.join("etc").join("db_schema.xml");
            let Some(uri) = crate::util::path_to_url(&path) else {
                continue;
            };
            let Some(content) = self.content_at_path(&path) else {
                continue;
            };
            for name in read_db_schema(&content) {
                if !name.declares {
                    continue;
                }
                let declared = Declared {
                    location: Location {
                        uri: uri.clone(),
                        range: crate::text_position::byte_range_to_lsp_range(
                            &content, name.start, name.end,
                        ),
                    },
                    comment: name.comment,
                    column_type: name.column_type,
                };
                if name.kind == StringKeyKind::MagentoTable {
                    schema.tables.entry(name.key).or_default().push(declared);
                    continue;
                }
                let (table, column) = split_column_key(&name.key);
                let columns = schema.table_columns.entry(table.to_string()).or_default();
                if !columns.iter().any(|known| known == column) {
                    columns.push(column.to_string());
                }
                schema.columns.entry(name.key).or_default().push(declared);
            }
        }
        schema
    }

    /// Forget what a changed `db_schema.xml` or `module.xml` declared, so
    /// that the files are read again on next use.
    pub(crate) fn note_magento_db_schema_change(&self, uri: &str) {
        if is_db_schema_uri(uri) || uri.ends_with("/module.xml") {
            self.magento.db_schema.clear();
        }
    }

    /// Every table some `db_schema.xml` declares, sorted.
    pub(crate) fn magento_table_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.magento_db_schema().tables.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    /// The columns the `db_schema.xml` files declare for `table`, in the
    /// order they are declared.
    pub(crate) fn magento_table_column_names(&self, table: &str) -> Vec<String> {
        self.magento_db_schema()
            .table_columns
            .get(table)
            .cloned()
            .unwrap_or_default()
    }

    /// Where the table or the column `key` is declared: each `<table>` or
    /// `<column>` that declares it.
    pub(crate) fn magento_db_name_locations(
        &self,
        kind: StringKeyKind,
        key: &str,
    ) -> Vec<Location> {
        let schema = self.magento_db_schema();
        let declared = match kind {
            StringKeyKind::MagentoTable => schema.tables.get(key),
            _ => schema.columns.get(key),
        };
        declared
            .map(|declared| {
                declared
                    .iter()
                    .map(|declared| declared.location.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The places in the workspace that name the table or the column `key`,
    /// and its declarations when `include_declaration` holds, which for a
    /// module in `vendor/` are in a file no workspace walk reads.
    pub(crate) fn magento_db_name_references(
        &self,
        kind: StringKeyKind,
        key: &str,
        include_declaration: bool,
    ) -> Vec<Location> {
        let reference_key = crate::reference_index::string_key_reference_key(kind, key);
        let snapshot = self.user_file_symbol_maps_for_reference_keys(&[reference_key]);
        let mut locations = crate::virtual_members::laravel::find_string_key_usages(
            &kind,
            key,
            self,
            &snapshot,
            include_declaration,
        );
        if include_declaration {
            for location in self.magento_db_name_locations(kind, key) {
                if !locations.contains(&location) {
                    locations.push(location);
                }
            }
        }
        locations
    }

    /// The hover text of the table `table`: its comment and its columns.
    pub(crate) fn magento_table_detail(&self, table: &str) -> String {
        let schema = self.magento_db_schema();
        let Some(declared) = schema.tables.get(table) else {
            return "No `db_schema.xml` declares it".to_string();
        };
        let mut lines = Vec::new();
        if let Some(comment) = declared.iter().find_map(|d| d.comment.as_deref()) {
            lines.push(format!("Comment: {comment}"));
        }
        if let Some(columns) = schema.table_columns.get(table) {
            let columns: Vec<String> = columns.iter().map(|c| format!("`{c}`")).collect();
            lines.push(format!("Columns: {}", columns.join(", ")));
        }
        if lines.is_empty() {
            return "Declared in `db_schema.xml`".to_string();
        }
        lines.join("\n\n")
    }

    /// The hover text of the column `key`: its type and its comment.
    pub(crate) fn magento_table_column_detail(&self, key: &str) -> String {
        let schema = self.magento_db_schema();
        let Some(declared) = schema.columns.get(key) else {
            return "No `db_schema.xml` declares it".to_string();
        };
        let mut lines = Vec::new();
        if let Some(column_type) = declared.iter().find_map(|d| d.column_type.as_deref()) {
            lines.push(format!("Type: `{column_type}`"));
        }
        if let Some(comment) = declared.iter().find_map(|d| d.comment.as_deref()) {
            lines.push(format!("Comment: {comment}"));
        }
        if lines.is_empty() {
            return "Declared in `db_schema.xml`".to_string();
        }
        lines.join("\n\n")
    }

    /// Complete a column of the table a resource model's `_init()` names
    /// first, in the string starting at `literal_start`.
    pub(crate) fn magento_column_completion(
        &self,
        content: &str,
        literal_start: usize,
        cursor: usize,
        position: Position,
    ) -> Option<tower_lsp_server::gen_lsp_types::CompletionResponse> {
        let table = first_argument_before(content, literal_start.checked_sub(1)?)?;
        self.symfony_names_response(
            StringKeyKind::MagentoTableColumn,
            self.magento_table_column_names(table),
            content,
            literal_start,
            cursor,
            position,
        )
    }

    /// Complete a table or a column where a `db_schema.xml` reads one; see
    /// [`schema_typing_site`].
    pub(crate) fn magento_db_schema_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<tower_lsp_server::gen_lsp_types::CompletionResponse> {
        if !is_db_schema_uri(uri) || !self.is_magento_project() {
            return None;
        }
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let (kind, start, table) = schema_typing_site(content, cursor)?;
        let names = match kind {
            StringKeyKind::MagentoTable => self.magento_table_names(),
            _ => self.magento_table_column_names(&table?),
        };
        self.symfony_names_response(kind, names, content, start, cursor, position)
    }
}

/// What the cursor at `cursor` in `content`, a `db_schema.xml`, is typing:
/// a table, in a foreign key's `referenceTable` or `table`, or a column, in
/// its `referenceColumn` or `column`, or a `<column name>` in a constraint
/// or an index, with where it starts and the table the column is of.  A
/// foreign key's `table` and `column`, and the columns in a constraint or an
/// index, are of the table they are written in unless the key names another.
fn schema_typing_site(
    content: &str,
    cursor: usize,
) -> Option<(StringKeyKind, usize, Option<String>)> {
    let crate::xml::TypingSite::Attribute {
        element,
        attribute,
        start,
    } = crate::xml::typing_site(content, cursor)?
    else {
        return None;
    };
    if !content
        .get(start..cursor)?
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return None;
    }
    let tag_at = content[..start].rfind('<')?;
    // The open elements around the tag, and the table the open `<table>`
    // declares.
    let mut open: Vec<&str> = Vec::new();
    let mut table: Option<String> = None;
    for event in read(&content[..tag_at]) {
        match event {
            XmlEvent::Start(element) if !element.is_empty => {
                if element.name() == "table" {
                    table = element
                        .attribute(&["name"])
                        .map(|name| name.value.trim().to_string());
                }
                open.push(element.name());
            }
            XmlEvent::End(name) => {
                open.pop();
                if name == "table" {
                    table = None;
                }
            }
            _ => {}
        }
    }
    let own_table = || {
        crate::magento::xml_names::tag_attribute(content, start, cursor, "table")
            .map(|table| table.trim().to_string())
            .or_else(|| table.clone())
    };
    let site = match (element, attribute) {
        ("constraint", "referenceTable" | "table") if open.last() == Some(&"table") => {
            (StringKeyKind::MagentoTable, None)
        }
        ("constraint", "referenceColumn") if open.last() == Some(&"table") => (
            StringKeyKind::MagentoTableColumn,
            crate::magento::xml_names::tag_attribute(content, start, cursor, "referenceTable")
                .map(|table| table.trim().to_string()),
        ),
        ("constraint", "column") if open.last() == Some(&"table") => {
            (StringKeyKind::MagentoTableColumn, own_table())
        }
        ("column", "name") if matches!(open.last(), Some(&("constraint" | "index"))) => {
            (StringKeyKind::MagentoTableColumn, table)
        }
        _ => return None,
    };
    Some((site.0, start, site.1))
}

#[cfg(test)]
#[path = "db_schema_tests.rs"]
mod tests;
