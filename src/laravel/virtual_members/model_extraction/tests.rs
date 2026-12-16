use std::collections::HashMap;

use crate::Backend;
use crate::atom::atom;

#[test]
fn casts_method_returning_a_single_line_array_keeps_its_last_entry() {
    let src = r#"<?php
class User {
protected function casts(): array {
    return ['nickname' => 'string', 'is_admin' => 'boolean'];
}
}
"#;
    let classes = Backend::parse_php_versioned_with_namespaces(src, None);
    let laravel = classes[0].0.laravel().unwrap();
    assert_eq!(
        laravel.casts_definitions,
        [
            ("nickname".to_string(), "string".to_string()),
            ("is_admin".to_string(), "boolean".to_string()),
        ]
    );
}

#[test]
fn class_based_cast_calls_keep_their_method_and_arguments() {
    let src = r#"<?php
class User {
protected function casts(): array {
    return [
        'statuses' => AsEnumCollection::of(OrderStatus::class),
        'flavors' => AsEnumArrayObject::of(JamFlavor::class),
        'options' => AsArrayObject::class,
        'tags' => AsCollection::class,
        'toppings' => AsCollection::of(Frosting::class),
        'notes' => AsCollection::using(PostCollection::class),
        'mapped' => AsCollection::using(PostCollection::class, Frosting::class),
        'secrets' => AsEncryptedCollection::of(Frosting::class),
        'directory' => AsStringable::class,
        'uuid' => AsBinary::uuid(),
        'ulid' => AsBinary::ulid(),
        'binary' => AsBinary::of('uuid'),
        'address' => Address::class.':nullable',
        'joined' => AsEnumCollection::class.':'.OrderStatus::class,
    ];
}
}
"#;
    let classes = Backend::parse_php_versioned_with_namespaces(src, None);
    let laravel = classes[0].0.laravel().unwrap();
    assert_eq!(
        laravel.casts_definitions,
        [
            (
                "statuses".to_string(),
                "AsEnumCollection::of:OrderStatus".to_string()
            ),
            (
                "flavors".to_string(),
                "AsEnumArrayObject::of:JamFlavor".to_string()
            ),
            ("options".to_string(), "AsArrayObject".to_string()),
            ("tags".to_string(), "AsCollection".to_string()),
            (
                "toppings".to_string(),
                "AsCollection::of:Frosting".to_string()
            ),
            (
                "notes".to_string(),
                "AsCollection::using:PostCollection".to_string()
            ),
            (
                "mapped".to_string(),
                "AsCollection::using:PostCollection,Frosting".to_string()
            ),
            (
                "secrets".to_string(),
                "AsEncryptedCollection::of:Frosting".to_string()
            ),
            ("directory".to_string(), "AsStringable".to_string()),
            ("uuid".to_string(), "AsBinary::uuid".to_string()),
            ("ulid".to_string(), "AsBinary::ulid".to_string()),
            ("binary".to_string(), "AsBinary::of:uuid".to_string()),
            ("address".to_string(), "Address:nullable".to_string()),
            (
                "joined".to_string(),
                "AsEnumCollection:OrderStatus".to_string()
            ),
        ]
    );
}

#[test]
fn laravel_model_table_and_connection_attributes_are_extracted() {
    let src = r#"<?php
use Illuminate\Database\Eloquent\Attributes\Connection;
use Illuminate\Database\Eloquent\Attributes\Table;

#[Connection('analytics')]
#[Table('event_records')]
class EventRecord {}
"#;
    let classes = Backend::parse_php_versioned_with_namespaces(src, None);
    let class = classes
        .iter()
        .find(|(c, _)| c.name == atom("EventRecord"))
        .map(|(c, _)| c)
        .unwrap();
    let laravel = class.laravel().unwrap();
    assert_eq!(laravel.connection_name.as_deref(), Some("analytics"));
    assert_eq!(laravel.table_name.as_deref(), Some("event_records"));
}

#[test]
fn laravel_model_table_and_connection_attributes_read_named_arguments() {
    let src = r#"<?php
use Illuminate\Database\Eloquent\Attributes\Connection;
use Illuminate\Database\Eloquent\Attributes\Table;

#[Connection(name: 'analytics')]
#[Table(key: 'uuid', name: 'event_records')]
class EventRecord {}
"#;
    let classes = Backend::parse_php_versioned_with_namespaces(src, None);
    let class = classes
        .iter()
        .find(|(c, _)| c.name == atom("EventRecord"))
        .map(|(c, _)| c)
        .unwrap();
    let laravel = class.laravel().unwrap();
    assert_eq!(laravel.connection_name.as_deref(), Some("analytics"));
    assert_eq!(laravel.table_name.as_deref(), Some("event_records"));
}

#[test]
fn laravel_model_table_reads_literal_keys_by_position_and_name() {
    use crate::laravel::virtual_members::LaravelModelProvider;
    use crate::test_fixtures::no_loader;
    use crate::virtual_members::VirtualMemberProvider;

    for (attribute, name, key, ty) in [
        (
            "Storage(null, 'uuid', 'string', false)",
            None,
            "uuid",
            "string",
        ),
        (
            "Storage('users', 'code', keyType: 'string')",
            Some("users"),
            "code",
            "string",
        ),
        (
            "Storage(keyType: 'string', key: 'ref', name: 'accounts')",
            Some("accounts"),
            "ref",
            "string",
        ),
        (
            r"\Illuminate\Database\Eloquent\Attributes\Table(key: 'number')",
            None,
            "number",
            "int",
        ),
        ("Storage(keyType: 'string')", None, "id", "string"),
        (
            "Storage(key: (('uuid')), keyType: ('string'))",
            None,
            "uuid",
            "string",
        ),
        (
            "Storage(key: self::KEY, keyType: 'string')",
            None,
            "id",
            "string",
        ),
        (
            "Storage(key: 'u' . 'uid', keyType: self::TYPE)",
            None,
            "id",
            "int",
        ),
        ("Table(key: 'uuid', keyType: 'string')", None, "id", "int"),
    ] {
        let src = format!(
            r"<?php
namespace App;
use Illuminate\Database\Eloquent\Attributes\Table as Storage;
#[{attribute}]
class Member extends \Illuminate\Database\Eloquent\Model {{
    public $timestamps = false;
}}"
        );
        let classes = Backend::parse_php_versioned_with_namespaces(&src, None);
        let model = &classes[0].0;
        assert_eq!(
            model.laravel().unwrap().table_name.as_deref(),
            name,
            "{attribute}"
        );
        let members = LaravelModelProvider.provide(model, &no_loader, None);
        let keys: Vec<_> = members
            .properties
            .iter()
            .map(|property| (property.name.as_str(), property.type_hint_str()))
            .collect();
        assert_eq!(keys, [(key, Some(ty.into()))], "{attribute}");
    }
}

#[test]
fn laravel_model_table_applies_to_escaped_default_properties() {
    let src = r#"<?php
use Illuminate\Database\Eloquent\Attributes\Table;
#[Table(key: 'uuid', keyType: 'string')]
class Member extends \Illuminate\Database\Eloquent\Model {
    protected $primaryKey = "\x69d";
    protected $keyType = "\x69nt";
}"#;
    let classes = Backend::parse_php_versioned_with_namespaces(src, None);
    let metadata = classes[0].0.laravel().unwrap();
    assert_eq!(metadata.effective_primary_key(), ("uuid", "string"));
}

#[test]
fn laravel_model_table_casts_string_keys_case_insensitively() {
    use crate::laravel::virtual_members::LaravelModelProvider;
    use crate::test_fixtures::no_loader;
    use crate::virtual_members::VirtualMemberProvider;

    let src = r"<?php
use Illuminate\Database\Eloquent\Attributes\Table;
#[Table(key: 'uuid', keyType: ' String ')]
class Member extends \Illuminate\Database\Eloquent\Model {}";
    let classes = Backend::parse_php_versioned_with_namespaces(src, None);
    let members = LaravelModelProvider.provide(&classes[0].0, &no_loader, None);
    let key = members
        .properties
        .iter()
        .find(|p| p.name == "uuid")
        .unwrap();
    assert_eq!(key.type_hint_str().as_deref(), Some("string"));
}

#[test]
fn local_connection_and_table_attributes_are_ignored() {
    let src = r#"<?php
namespace App\Models;

#[Connection('analytics')]
#[Table('event_records')]
class EventRecord {}
"#;
    let classes = Backend::parse_php_versioned_with_namespaces(src, None);
    let class = classes
        .iter()
        .find(|(c, _)| c.name == atom("EventRecord"))
        .map(|(c, _)| c)
        .unwrap();
    let laravel = class.laravel().unwrap();
    assert_eq!(laravel.connection_name, None);
    assert_eq!(laravel.table_name, None);
}

#[test]
fn laravel_model_get_table_override_is_detected() {
    let src = r#"<?php
class ReportRow {
public function getTable(): string { return 'dynamic_' . date('Y'); }
public function getConnectionName(): string { return tenant_connection(); }
}
"#;
    let classes = Backend::parse_php_versioned_with_namespaces(src, None);
    let class = classes
        .iter()
        .find(|(c, _)| c.name == atom("ReportRow"))
        .map(|(c, _)| c)
        .unwrap();
    let laravel = class.laravel().unwrap();
    assert!(laravel.has_get_table_method);
    assert!(laravel.has_get_connection_name_method);
}

#[test]
fn laravel_model_primary_key_config_is_extracted() {
    let src = r#"<?php
class Passport {
protected $primaryKey = 'passport_number';
protected $keyType = 'string';
public function getKeyName(): string { return $this->primaryKey; }
}
"#;
    let classes = Backend::parse_php_versioned_with_namespaces(src, None);
    let class = classes
        .iter()
        .find(|(c, _)| c.name == atom("Passport"))
        .map(|(c, _)| c)
        .unwrap();
    let laravel = class.laravel().unwrap();
    assert_eq!(laravel.primary_key.as_deref(), Some("passport_number"));
    assert_eq!(laravel.key_type.as_deref(), Some("string"));
    assert!(laravel.has_get_key_name_method);
}

#[test]
fn laravel_factory_model_property_is_extracted_and_resolved() {
    let src = r#"<?php
namespace Database\Factories;

use App\Models\Draft as DraftModel;

class ClassConstantFactory {
protected $model = DraftModel::class;
}

class StringFactory {
protected $model = 'Domain\\Models\\PublishedDraft';
}

class DoubleQuotedStringFactory {
protected $model = "Domain\\Models\\PreviewDraft";
}

class DynamicFactory {
protected $model = model_name();
}

class InterpolatedFactory {
protected $model = "App\\Models\\$model";
}
"#;
    let mut classes: Vec<_> = Backend::parse_php_versioned_with_namespaces(src, None)
        .into_iter()
        .map(|(class, _)| class)
        .collect();
    let use_map = HashMap::from([("DraftModel".to_string(), "App\\Models\\Draft".to_string())]);
    Backend::resolve_parent_class_names(
        &mut classes,
        &use_map,
        &HashMap::new(),
        &Some("Database\\Factories".to_string()),
    );

    let model_type = |class_name: &str| {
        classes
            .iter()
            .find(|class| class.name == atom(class_name))
            .and_then(|class| class.laravel())
            .and_then(|laravel| laravel.factory_model.as_ref())
            .map(ToString::to_string)
    };

    assert_eq!(
        model_type("ClassConstantFactory").as_deref(),
        Some("App\\Models\\Draft")
    );
    assert_eq!(
        model_type("StringFactory").as_deref(),
        Some("Domain\\Models\\PublishedDraft")
    );
    assert_eq!(
        model_type("DoubleQuotedStringFactory").as_deref(),
        Some("Domain\\Models\\PreviewDraft")
    );
    assert_eq!(model_type("DynamicFactory"), None);
    assert_eq!(model_type("InterpolatedFactory"), None);
}

#[test]
fn laravel_factory_model_property_resolves_supported_class_name_forms() {
    let src = r#"<?php
namespace Database\Factories;

use App\Models as Models;

class LocalDraft {}

class NamespaceRelativeFactory {
public function definition(): array { return []; }

protected $unused = null, $model = LocalDraft::CLASS;
}

class QualifiedImportFactory {
protected $model = Models\QualifiedDraft::class;
}

class FullyQualifiedFactory {
protected $model = \App\Models\AbsoluteDraft::class;
}

class AbsoluteStringFactory {
protected $model = '\\Domain\\Models\\AbsoluteDraft';
}

class BinaryStringFactory {
protected $model = b'Domain\\Models\\BinaryDraft';
}

class EscapedDoubleQuotedStringFactory {
protected $model = "\x44omain\\Models\\EscapedDraft";
}
"#;
    let mut classes: Vec<_> = Backend::parse_php_versioned_with_namespaces(src, None)
        .into_iter()
        .map(|(class, _)| class)
        .collect();
    let use_map = HashMap::from([("Models".to_string(), "App\\Models".to_string())]);
    Backend::resolve_parent_class_names(
        &mut classes,
        &use_map,
        &HashMap::new(),
        &Some("Database\\Factories".to_string()),
    );

    let model_type = |class_name: &str| {
        classes
            .iter()
            .find(|class| class.name == atom(class_name))
            .and_then(|class| class.laravel())
            .and_then(|laravel| laravel.factory_model.as_ref())
            .map(ToString::to_string)
    };

    assert_eq!(
        model_type("NamespaceRelativeFactory").as_deref(),
        Some("Database\\Factories\\LocalDraft")
    );
    assert_eq!(
        model_type("QualifiedImportFactory").as_deref(),
        Some("App\\Models\\QualifiedDraft")
    );
    assert_eq!(
        model_type("FullyQualifiedFactory").as_deref(),
        Some("App\\Models\\AbsoluteDraft")
    );
    assert_eq!(
        model_type("AbsoluteStringFactory").as_deref(),
        Some("Domain\\Models\\AbsoluteDraft")
    );
    assert_eq!(
        model_type("BinaryStringFactory").as_deref(),
        Some("Domain\\Models\\BinaryDraft")
    );
    assert_eq!(
        model_type("EscapedDoubleQuotedStringFactory").as_deref(),
        Some("Domain\\Models\\EscapedDraft")
    );
}

#[test]
fn laravel_factory_model_property_ignores_non_model_initializers() {
    let src = r#"<?php
namespace Database\Factories;

class FactoryParent {}

class UninitializedFactory {
protected $model;
}

class EmptyStringFactory {
protected $model = '   ';
}

class SelfFactory {
protected $model = self::class;
}

class StaticFactory {
protected $model = static::class;
}

class ParentFactory extends FactoryParent {
protected $model = parent::class;
}

class OtherConstantFactory {
private const MODEL_CLASS = 'App\\Models\\Draft';
protected $model = self::MODEL_CLASS;
}

class UnrelatedPropertyFactory {
protected $notModel = \App\Models\Draft::class;
}

class StaticPropertyFactory {
protected static $model = \App\Models\Draft::class;
}

class NonUtf8StringFactory {
protected $model = "\xff";
}

class InvalidEscapeFactory {
protected $model = "\u{}";
}
"#;
    let mut classes: Vec<_> = Backend::parse_php_versioned_with_namespaces(src, None)
        .into_iter()
        .map(|(class, _)| class)
        .collect();
    Backend::resolve_parent_class_names(
        &mut classes,
        &HashMap::new(),
        &HashMap::new(),
        &Some("Database\\Factories".to_string()),
    );

    for class_name in [
        "UninitializedFactory",
        "EmptyStringFactory",
        "SelfFactory",
        "StaticFactory",
        "ParentFactory",
        "OtherConstantFactory",
        "UnrelatedPropertyFactory",
        "StaticPropertyFactory",
        "NonUtf8StringFactory",
        "InvalidEscapeFactory",
    ] {
        let class = classes
            .iter()
            .find(|class| class.name == atom(class_name))
            .expect("factory model fixture should parse");
        let model = class
            .laravel()
            .and_then(|laravel| laravel.factory_model.as_ref());
        assert!(model.is_none(), "{class_name} must not declare a model");
    }
}

#[test]
fn model_column_attributes_parse_literal_arrays_and_variadic_arguments() {
    use crate::types::model_declaration::*;
    let src = r#"<?php
namespace App\Models;
use Illuminate\Database\Eloquent\Attributes as Lists;
use Illuminate\Database\Eloquent\Attributes\Fillable as Assignable;
#[Assignable(['name', 'shared', 'it\'s', "line\nname"])]
#[Lists\Guarded('secret', 'shared', extra: 'named')]
#[Lists\Hidden(array(0 => 'token', 'shared', ...UNKNOWN, 12, SOME_CONSTANT))]
#[Lists\Visible(['public'], 'ignored')]
#[Lists\Appends(['computed'])]
class Record {
    protected $fillable = ['existing', 'shared'];
}
"#;
    let classes = Backend::parse_php_versioned_with_namespaces(src, None);
    let metadata = classes[0].0.laravel().unwrap();
    let columns: HashMap<_, _> = metadata
        .column_lists()
        .map(|(name, flags)| (name.as_str(), flags))
        .collect();
    for name in ["name", "existing", "it's", "line\nname"] {
        assert_eq!(columns[name], FILLABLE);
    }
    assert_eq!(columns["shared"], FILLABLE | GUARDED | HIDDEN);
    assert_eq!(columns["secret"], GUARDED);
    assert_eq!(columns["named"], GUARDED);
    assert_eq!(columns["token"], HIDDEN);
    assert_eq!(columns["public"], VISIBLE);
    assert_eq!(columns["computed"], APPENDS);
    assert_eq!(columns.len(), 10);
}

#[test]
fn model_column_attributes_follow_php_name_resolution() {
    for (namespace, imports, attribute, recognized) in [
        ("App", "", "Fillable", false),
        ("", "", "Fillable", false),
        ("App", "use Fillable;", "Fillable", false),
        ("App", "use Other\\Fillable;", "Fillable", false),
        (
            "App",
            "",
            "Illuminate\\Database\\Eloquent\\Attributes\\Fillable",
            false,
        ),
        (
            "App",
            "",
            "\\Illuminate\\Database\\Eloquent\\Attributes\\Fillable",
            true,
        ),
        (
            "App",
            "use Illuminate\\Database\\Eloquent\\Attributes\\Fillable as Fields;",
            "fields",
            true,
        ),
        (
            "App",
            "use Illuminate\\Database\\Eloquent\\Attributes as Lists;",
            "Lists\\Fillable",
            true,
        ),
        (
            "Illuminate\\Database\\Eloquent\\Attributes",
            "",
            "Fillable",
            true,
        ),
        (
            "Illuminate\\Database\\Eloquent\\Attributes",
            "",
            "namespace\\Fillable",
            true,
        ),
        (
            "App",
            "",
            "\\Illuminate\\Database\\Eloquent\\Attributes\\Other",
            false,
        ),
    ] {
        let namespace = if namespace.is_empty() {
            String::new()
        } else {
            format!("namespace {namespace};")
        };
        let src =
            format!("<?php {namespace} {imports} #[{attribute}(['column'])] class Record {{}}");
        let classes = Backend::parse_php_versioned_with_namespaces(&src, None);
        let metadata = classes[0].0.laravel().unwrap();
        assert_eq!(
            metadata.column_names.contains(&"column".to_string()),
            recognized,
            "{src}"
        );
    }
}

#[test]
fn model_column_attributes_ignore_unknown_values_and_invalid_argument_shapes() {
    for arguments in [
        "",
        "()",
        "(columns: ['ignored'])",
        "(...COLUMNS)",
        "(UNKNOWN)",
        "(UNKNOWN, 'ignored')",
        "(['', 1, UNKNOWN])",
        "('' . 'ignored')",
        "(SomeClass::class)",
        "('known', ...UNKNOWN, 3)",
    ] {
        let src = format!(
            "<?php use Illuminate\\Database\\Eloquent\\Attributes\\Fillable; #[Fillable{arguments}] class Record {{}}"
        );
        let classes = Backend::parse_php_versioned_with_namespaces(&src, None);
        let metadata = classes[0].0.laravel().unwrap();
        assert_ne!(
            metadata.declared & crate::types::model_declaration::FILLABLE_ATTRIBUTE,
            0
        );
        let expected = if arguments.contains("known") {
            vec!["known"]
        } else {
            vec![]
        };
        assert_eq!(metadata.column_names, expected, "{src}");
    }
}

#[test]
fn model_column_attributes_use_first_declaration_and_preserve_empty_overrides() {
    use crate::types::model_declaration::*;
    let src = r#"<?php
use Illuminate\Database\Eloquent\Attributes\{Fillable, Hidden, Unguarded};
#[Fillable([]), Fillable(['ignored']), Hidden(UNKNOWN), Unguarded]
class Record {}
"#;
    let classes = Backend::parse_php_versioned_with_namespaces(src, None);
    let metadata = classes[0].0.laravel().unwrap();
    assert!(metadata.column_names.is_empty());
    assert_eq!(
        metadata.declared,
        FILLABLE_ATTRIBUTE | HIDDEN_ATTRIBUTE | UNGUARDED_ATTRIBUTE
    );
}

#[test]
fn key_declaring_traits_only_reach_models() {
    use std::sync::Arc;

    use crate::class_lookup::Fqn;
    use crate::types::ClassInfo;

    let src = r"<?php
trait HasCode {
    protected $primaryKey = 'code';
    protected $keyType = 'string';
    public function getKeyName(): string { return 'code'; }
}
class Plain { use HasCode; }
class Member extends Model { use HasCode; }
";
    // The parser leaves names as written; the backend resolves them later.
    let classes: Vec<Arc<ClassInfo>> = Backend::parse_php_versioned_with_namespaces(src, None)
        .into_iter()
        .map(|(mut class, _)| {
            if class.parent_class.is_some() {
                class.parent_class = Some(atom("Illuminate\\Database\\Eloquent\\Model"));
            }
            Arc::new(class)
        })
        .collect();
    let find = |fqn: &str| classes.iter().find(|c| c.fqn().as_str() == fqn).cloned();
    let model = ClassInfo {
        name: atom("Model"),
        file_namespace: Some(atom("Illuminate\\Database\\Eloquent")),
        ..ClassInfo::default()
    };
    let loader = |name: Fqn<'_>| -> Option<Arc<ClassInfo>> {
        if name.as_str() == "Illuminate\\Database\\Eloquent\\Model" {
            Some(Arc::new(model.clone()))
        } else {
            find(name.as_str())
        }
    };

    let plain = crate::resolve_class_fully(&find("Plain").unwrap(), &loader);
    assert!(plain.laravel().is_none_or(|l| l.primary_key.is_none()
        && l.key_type.is_none()
        && !l.has_get_key_name_method));

    let member = crate::resolve_class_fully(&find("Member").unwrap(), &loader);
    let laravel = member.laravel().unwrap();
    assert_eq!(laravel.primary_key.as_deref(), Some("code"));
    assert!(laravel.has_get_key_name_method);
}
