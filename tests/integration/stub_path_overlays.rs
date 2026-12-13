//! A `[stubs]` path class laid over the vendor class of the same name.
//!
//! Ported from Mago's vendor patch cases (`cases/patch_*` and
//! `cases/issue_2469`).  Mago's patches correct types only: a patch that
//! adds a member, a trait or a class is reported and ignored.  A PHPantom
//! stub path also stands for code that only exists at runtime, so it adds
//! what the vendor class lacks; those cases record PHPantom's answer.
//! Both keep the vendor class's hierarchy, modifiers and parameter list.

use crate::common::{hover_on, message_text, open_php};
use std::fs;

use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

struct Workspace {
    backend: Backend,
    uri: Uri,
    main: &'static str,
    _dir: tempfile::TempDir,
}

impl Workspace {
    /// A project whose `[stubs]` path holds `stubs`, with `vendor` as its
    /// library code and `main` open as `main.php`.
    async fn new(stubs: &[(&str, &str)], vendor: &str, main: &'static str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("stubs")).unwrap();
        fs::create_dir_all(root.join("lib")).unwrap();
        for (name, content) in stubs {
            fs::write(root.join("stubs").join(name), content).unwrap();
        }
        fs::write(root.join("lib/vendor.php"), vendor).unwrap();
        fs::write(
            root.join(".phpantom.toml"),
            "[stubs]\npaths = [\"stubs\"]\n",
        )
        .unwrap();
        fs::write(root.join("main.php"), main).unwrap();

        let backend = Backend::new_test_with_workspace(root.to_path_buf(), Vec::new());
        backend.initialized(InitializedParams {}).await;
        let uri = Uri::from_file_path(root.join("main.php")).unwrap();
        open_php(&backend, &uri, main).await;
        Self {
            backend,
            uri,
            main,
            _dir: dir,
        }
    }

    /// The type hover gives the variable `name` (with its `$`) where
    /// `needle` first occurs.
    async fn type_of(&self, needle: &str, name: &str) -> String {
        let hover = hover_on(&self.backend, &self.uri, self.main, needle).await;
        let prefix = format!("{name} = ");
        hover
            .lines()
            .find_map(|line| line.strip_prefix(prefix.as_str()))
            .unwrap_or_else(|| panic!("no type for {name} in: {hover}"))
            .to_string()
    }

    /// The messages of the diagnostics reported on `main.php`.
    fn diagnostics(&self) -> Vec<String> {
        let mut diags = Vec::new();
        self.backend
            .collect_slow_diagnostics(self.uri.as_str(), self.main, &mut diags);
        diags
            .iter()
            .map(|d| message_text(&d.message).to_string())
            .collect()
    }
}

/// A method the vendor class only inherits takes the stub's narrower
/// return type (`patch_inherited_method_override`).
#[tokio::test]
async fn a_stub_overrides_a_method_the_class_inherits() {
    let vendor = r#"<?php
class Animal { public function name(): string { return 'animal'; } }
class Dog extends Animal { public function fetch(): string { return 'stick'; } }
class Shelter { public function adopt(): Animal { return new Animal(); } }
class DogShelter extends Shelter {}
"#;
    let stub = r#"<?php
class DogShelter extends Shelter
{
    public function adopt(): Dog {}
}
"#;
    let main = r#"<?php
function rescue(DogShelter $shelter): string
{
    $pet = $shelter->adopt();
    $pet;
    return $pet->fetch();
}
"#;
    let ws = Workspace::new(&[("patch.php", stub)], vendor, main).await;
    assert_eq!(ws.type_of("$pet;", "$pet").await, "Dog");
    assert_eq!(ws.diagnostics(), Vec::<String>::new());
}

/// An untyped vendor method takes the stub's return type
/// (`patch_method_merged_after_vendor`).
#[tokio::test]
async fn a_stub_types_an_untyped_method() {
    let vendor = "<?php\nclass Vendor\n{\n    public function doSomething() {}\n}\n";
    let stub = "<?php\nclass Vendor\n{\n    /** @return string */\n    public function doSomething(): string {}\n}\n";
    let main = "<?php\nfunction run(Vendor $v): void\n{\n    $s = $v->doSomething();\n    $s;\n}\n";
    let ws = Workspace::new(&[("patch.php", stub)], vendor, main).await;
    assert_eq!(ws.type_of("$s;", "$s").await, "string");
}

/// `@method` and `@property` tags on the stub add magic members
/// (`patch_new_pseudo_member_ok`).
#[tokio::test]
async fn stub_tags_add_magic_members() {
    let vendor = "<?php\nclass VendorClass {}\n";
    let stub = r#"<?php
/**
 * @method string doThing()
 * @property string $name
 * @property-read int $id
 */
class VendorClass {}
"#;
    let main = r#"<?php
function run(VendorClass $v): void
{
    $thing = $v->doThing();
    $thing;
    $name = $v->name;
    $name;
    $id = $v->id;
    $id;
}
"#;
    let ws = Workspace::new(&[("patch.php", stub)], vendor, main).await;
    assert_eq!(ws.type_of("$thing;", "$thing").await, "string");
    assert_eq!(ws.type_of("$name;", "$name").await, "string");
    assert_eq!(ws.type_of("$id;", "$id").await, "int");
    assert_eq!(ws.diagnostics(), Vec::<String>::new());
}

/// A template and a type alias the stub declares apply to the vendor class
/// (`patch_template_parameters_ok`, `patch_type_alias_ok`, which only check
/// that the patch is accepted; the methods using them are added here).
#[tokio::test]
async fn a_stub_template_and_type_alias_apply() {
    let vendor = r#"<?php
class Item {}
class VendorCollection
{
    public function first() {}
    public function status() {}
}
"#;
    let stub = r#"<?php
/**
 * @template T
 * @psalm-type StatusCode = 200|404
 */
class VendorCollection
{
    /** @return T */
    public function first() {}

    /** @return StatusCode */
    public function status() {}
}
"#;
    let main = r#"<?php
/** @param VendorCollection<Item> $items */
function run(VendorCollection $items): void
{
    $first = $items->first();
    $first;
    $status = $items->status();
    $status;
}
"#;
    let ws = Workspace::new(&[("patch.php", stub)], vendor, main).await;
    assert_eq!(ws.type_of("$first;", "$first").await, "Item");
    assert_eq!(ws.type_of("$status;", "$status").await, "200|404");
}

const GENERIC_VENDOR: &str = r#"<?php
namespace Vendor;

final class Item { public int $id = 0; }
final class OtherItem { public string $id = ''; }

/** @template T */
abstract class Repository
{
    /** @return T|null */
    public function find(int $id): mixed { return null; }
}

class ItemRepository extends Repository {}

/** @extends Repository<OtherItem> */
class BoundRepository extends Repository {}

/** @template T */
class GenericRepository extends Repository {}

class ItemList implements \IteratorAggregate
{
    public function getIterator(): \Iterator { return new \ArrayIterator([]); }
}

class ItemArray extends \ArrayObject {}

/** @template T */
interface FirstContract
{
    /** @return T */
    public function first(): mixed;
}

/** @template T */
interface SecondContract
{
    /** @return T */
    public function second(): mixed;
}

/**
 * @implements FirstContract<OtherItem>
 * @implements SecondContract<string>
 */
class MultipleBindings implements FirstContract, SecondContract
{
    public function first(): mixed { return new OtherItem(); }
    public function second(): mixed { return ''; }
}

interface ItemContract extends FirstContract {}
"#;

const GENERIC_STUB: &str = r#"<?php
namespace Vendor;

/** @extends Repository<Item> */
class ItemRepository extends Repository {}

/** @extends Repository<Item> */
class BoundRepository extends Repository {}

/**
 * @template T
 * @extends Repository<T>
 */
class GenericRepository extends Repository {}

/** @implements \IteratorAggregate<int, Item> */
class ItemList implements \IteratorAggregate {}

/** @extends \ArrayObject<int, Item> */
class ItemArray extends \ArrayObject {}

/** @implements FirstContract<Item> */
class MultipleBindings implements FirstContract, SecondContract {}

/** @extends FirstContract<Item> */
interface ItemContract extends FirstContract {}
"#;

/// The generic arguments a stub gives the parent and interfaces bind them,
/// replacing the vendor's own binding (`issue_2469`).
#[tokio::test]
async fn stub_generic_bindings_reach_inherited_members() {
    let main = r#"<?php
namespace Host;

use Vendor\BoundRepository;
use Vendor\GenericRepository;
use Vendor\Item;
use Vendor\ItemArray;
use Vendor\ItemContract;
use Vendor\ItemList;
use Vendor\ItemRepository;
use Vendor\MultipleBindings;

final class DescendantRepository extends BoundRepository {}

/** @param GenericRepository<Item> $generic */
function run(
    ItemRepository $repository,
    BoundRepository $bound,
    DescendantRepository $descendant,
    GenericRepository $generic,
    ItemList $list,
    ItemArray $array,
    MultipleBindings $multiple,
    ItemContract $contract,
): void {
    $viaExtends = $repository->find(1);
    $viaExtends;
    $viaExistingBinding = $bound->find(1);
    $viaExistingBinding;
    $viaDescendant = $descendant->find(1);
    $viaDescendant;
    $viaForwarding = $generic->find(1);
    $viaForwarding;
    foreach ($list as $viaImplements) {
        $viaImplements;
    }
    $viaArrayObject = $array[0];
    $viaArrayObject;
    $viaPatchedInterface = $multiple->first();
    $viaPatchedInterface;
    $viaUntouchedInterface = $multiple->second();
    $viaUntouchedInterface;
    $viaInterfaceExtends = $contract->first();
    $viaInterfaceExtends;
}
"#;
    let ws = Workspace::new(&[("patch.php", GENERIC_STUB)], GENERIC_VENDOR, main).await;
    for (name, expected) in [
        ("$viaExtends", "Item|null"),
        ("$viaExistingBinding", "Item|null"),
        ("$viaDescendant", "Item|null"),
        ("$viaForwarding", "Item|null"),
        ("$viaImplements", "Item"),
        ("$viaArrayObject", "Item"),
        ("$viaPatchedInterface", "Item"),
        ("$viaUntouchedInterface", "string"),
        ("$viaInterfaceExtends", "Item"),
    ] {
        let needle = format!("{name};");
        assert_eq!(ws.type_of(&needle, name).await, expected, "{name}");
    }
}

/// A trait the stub uses is added, where Mago reports the patch and ignores
/// the trait, and a trait the vendor class uses stays when the stub leaves
/// it out (`patch_declared_traits_error`).
#[tokio::test]
async fn stub_traits_are_added_and_vendor_traits_kept() {
    let vendor = r#"<?php
trait SomeTrait { public function doSomething(): int { return 1; } }
class VendorClass {}
class VendorClassWithTrait { use SomeTrait; }
"#;
    let stub =
        "<?php\nclass VendorClass\n{\n    use SomeTrait;\n}\n\nclass VendorClassWithTrait {}\n";
    let main = r#"<?php
function run(VendorClass $added, VendorClassWithTrait $kept): void
{
    $fromStub = $added->doSomething();
    $fromStub;
    $fromVendor = $kept->doSomething();
    $fromVendor;
}
"#;
    let ws = Workspace::new(&[("patch.php", stub)], vendor, main).await;
    assert_eq!(ws.type_of("$fromStub;", "$fromStub").await, "int");
    assert_eq!(ws.type_of("$fromVendor;", "$fromVendor").await, "int");
}

/// The vendor's parent stays when the stub names another or none, and a
/// method only the stub declares is added, where Mago rejects every member
/// of a patch whose hierarchy disagrees (`patch_hierarchy_mismatch`).
#[tokio::test]
async fn a_stub_keeps_the_vendor_parent() {
    let vendor = r#"<?php
class ActualParent { public function actual(): int { return 1; } }
class WrongParent { public function wrong(): int { return 1; } }
class ClassParentMismatch extends ActualParent {}
class ClassParentOmitted extends ActualParent {}
class ClassForHierarchyMismatchMethodCheck extends ActualParent {}
"#;
    let stub = r#"<?php
class ClassParentMismatch extends WrongParent {}
class ClassParentOmitted {}
class ClassForHierarchyMismatchMethodCheck extends WrongParent
{
    public function methodFromPatch(): string {}
}
"#;
    let main = r#"<?php
function run(
    ClassParentMismatch $mismatch,
    ClassParentOmitted $omitted,
    ClassForHierarchyMismatchMethodCheck $check,
): void {
    $mismatch->actual();
    $mismatch->wrong();
    $omitted->actual();
    $fromPatch = $check->methodFromPatch();
    $fromPatch;
}
"#;
    let ws = Workspace::new(&[("patch.php", stub)], vendor, main).await;
    assert_eq!(ws.type_of("$fromPatch;", "$fromPatch").await, "string");
    let diags = ws.diagnostics();
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert!(diags[0].contains("wrong"), "{diags:?}");
}

/// Visibility and `readonly` stay the vendor's, whatever the stub declares
/// (`patch_member_checks`, `patch_kind_mismatch`).
#[tokio::test]
async fn a_stub_keeps_the_vendor_modifiers() {
    let vendor = r#"<?php
abstract class VendorClass
{
    protected function disallowLooseningVisibility(): void {}
}
class WritableClass { public mixed $value; }
readonly class ReadonlyClass { public mixed $value; }
"#;
    let stub = r#"<?php
abstract class VendorClass
{
    public function disallowLooseningVisibility(): void {}
}
readonly class WritableClass { public mixed $value; }
class ReadonlyClass { public mixed $value; }
"#;
    let main = r#"<?php
function visibility(VendorClass $v): void
{
    $v->disallowLooseningVisibility();
}
function writable(WritableClass $obj): void
{
    $obj->value = 'new';
}
function readonly_(ReadonlyClass $obj): void
{
    $obj->value = 'new';
}
"#;
    let ws = Workspace::new(&[("patch.php", stub)], vendor, main).await;
    let diags = ws.diagnostics();
    assert_eq!(diags.len(), 2, "{diags:?}");
    assert!(
        diags
            .iter()
            .any(|d| d.contains("disallowLooseningVisibility")),
        "{diags:?}"
    );
    assert!(
        diags.iter().any(|d| d.contains("ReadonlyClass")),
        "{diags:?}"
    );
}

/// The vendor's parameter list stays when the stub declares another
/// (`patch_method_parameter_count_mismatch`).
#[tokio::test]
async fn a_stub_keeps_the_vendor_parameter_list() {
    let vendor = "<?php\nclass VendorClass\n{\n    public function process(mixed $a, mixed $b): void {}\n}\n";
    let stub = "<?php\nclass VendorClass\n{\n    public function process(string $a, string $b, string $c): void {}\n}\n";
    let main = r#"<?php
function run(VendorClass $v): void
{
    $v->process('a', 'b');
    $v->process('a');
}
"#;
    let ws = Workspace::new(&[("patch.php", stub)], vendor, main).await;
    let diags = ws.diagnostics();
    assert_eq!(
        diags.len(),
        1,
        "only the one-argument call is short: {diags:?}"
    );
    assert!(diags[0].contains("got 1"), "{diags:?}");
}

/// A method, property, constant or enum case only the stub declares is
/// added, and a stub class nothing else declares is the class
/// (`patch_new_symbols_rejected`, `patch_orphan_class`).  Mago reports
/// these patches and ignores what they add.
#[tokio::test]
async fn a_stub_adds_new_members_and_classes() {
    let vendor = r#"<?php
class VendorClass
{
    public function existing(): void {}
    public const EXISTING = 1;
    public mixed $existing;
}
enum VendorEnum {}
"#;
    let stub = r#"<?php
class VendorClass
{
    public function ghost(): int {}
    public const GHOST = 2;
    public string $ghost;
}
enum VendorEnum
{
    case Pending;
}
class Orphan
{
    public function actuallyWantInt(int $x): float {}
}
"#;
    let main = r#"<?php
function run(VendorClass $v, Orphan $orphan): void
{
    $method = $v->ghost();
    $method;
    $property = $v->ghost;
    $property;
    $constant = VendorClass::GHOST;
    $constant;
    $case = VendorEnum::Pending;
    $case;
    $orphaned = $orphan->actuallyWantInt(1);
    $orphaned;
}
"#;
    let ws = Workspace::new(&[("patch.php", stub)], vendor, main).await;
    assert_eq!(ws.type_of("$method;", "$method").await, "int");
    assert_eq!(ws.type_of("$property;", "$property").await, "string");
    assert_eq!(ws.type_of("$constant;", "$constant").await, "2");
    assert_eq!(ws.type_of("$case;", "$case").await, "VendorEnum::Pending");
    assert_eq!(ws.type_of("$orphaned;", "$orphaned").await, "float");
    assert_eq!(ws.diagnostics(), Vec::<String>::new());
}

/// Two stub files that correct the same class both apply their type
/// (`patch_duplicate_target`; Mago reports the second file).
#[tokio::test]
async fn two_stubs_for_one_class() {
    let vendor = "<?php\nclass DuplicatePatchTarget\n{\n    public mixed $value;\n}\n";
    let stub = "<?php\nclass DuplicatePatchTarget\n{\n    public int $value;\n}\n";
    let main = "<?php\nfunction run(DuplicatePatchTarget $obj): void\n{\n    $value = $obj->value;\n    $value;\n}\n";
    let ws = Workspace::new(&[("patch.php", stub), ("patch2.php", stub)], vendor, main).await;
    assert_eq!(ws.type_of("$value;", "$value").await, "int");
}
