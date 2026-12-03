<?php
// Ported from Phoxite (Apache-2.0)
// crates/phoxite/src/types/resolve/generics/tests.rs: the `LIB` fixture and
// the `laravel_style_collection`, `function_templates_from_arguments`,
// `an_argument_of_unknown_type_leaves_the_rest_of_the_return_type`,
// `bounds_defaults_and_trait_use`, `foreach_over_generic_iterables`,
// `undocumented_parameters_inherit_param_tags` and
// `inside_the_generic_class_templates_stay` tables. See README.md.
namespace Lib {


class Book { public int $pages = 0; public string $title = ''; }
class Author {}

/**
 * @template TKey of array-key
 * @template-covariant TValue
 * @implements \ArrayAccess<TKey, TValue>
 * @implements \IteratorAggregate<TKey, TValue>
 */
class LCollection implements \ArrayAccess, \IteratorAggregate {
    /** @param array<TKey, TValue> $items */
    public function __construct($items = []) {}

    /**
     * @template TMakeKey of array-key
     * @template TMakeValue
     * @param array<TMakeKey, TMakeValue> $items
     * @return static<TMakeKey, TMakeValue>
     */
    public static function make($items = []) { return new static($items); }

    /**
     * @template TMapValue
     * @param callable(TValue, TKey): TMapValue $callback
     * @return static<TKey, TMapValue>
     */
    public function map(callable $callback) { return $this; }

    /** @return static */
    public function filter(?callable $callback = null) { return $this; }

    /** @return TValue|null */
    public function first() { return null; }

    /**
     * Laravel's `first()` and `get()`: the default's own template.
     *
     * @template TPickDefault
     * @param (callable(TValue, TKey): bool)|null $callback
     * @param TPickDefault|(\Closure(): TPickDefault) $default
     * @return TValue|TPickDefault
     */
    public function pick(?callable $callback = null, $default = null) { return null; }

    /** @return array<TKey, TValue> */
    public function all() { return []; }

    /**
     * @param TKey $key
     * @return TValue
     */
    public function offsetGet($key): mixed { return null; }

    /** @return \ArrayIterator<TKey, TValue> */
    public function getIterator(): \Traversable { return new \ArrayIterator([]); }

    public function keys() { return $this->map(fn ($v, $k) => $k); }

    /** @return static<int, static> */
    public function chunk(int $size) { return $this; }
}

/** @extends LCollection<int, Book> */
class BookCollection extends LCollection {}

/**
 * @template T
 */
trait HoldsOne {
    /** @var T */
    public $held;
    /** @return T */
    public function held() { return $this->held; }
}

class Shelf {
    /** @use HoldsOne<Book> */
    use HoldsOne;
}

/**
 * @template T of object
 * @template D = Author
 */
class Box {
    /** @return T */
    public function get() {}
    /** @return D */
    public function extra() {}
    /** @return list<T> */
    public function all(): array { return []; }
}

/**
 * @template T of object
 * @param class-string<T> $class
 * @return T
 */
function make(string $class) { return new $class(); }

/**
 * @template T
 * @param array<T> $items
 * @return T
 */
function head(array $items) { return $items[0]; }

/**
 * @template T
 * @param T|null $value
 * @return T
 */
function or_fail($value) { return $value; }

/**
 * @template K
 * @template V
 * @param iterable<K, V> $items
 * @return array<K, V>
 */
function to_array(iterable $items): array { return []; }

/**
 * @template T
 * @param T ...$values
 * @return list<T>
 */
function list_of(...$values): array { return $values; }

/** @return \Generator<int, Book> */
function books() { yield new Book(); }

/** @return ?Book */
function maybe_book() { return null; }

/**
 * Laravel's `collect()`.
 *
 * @template TKey of array-key
 * @template TValue
 * @param LCollection<TKey, TValue>|iterable<TKey, TValue>|null $value
 * @return LCollection<TKey, TValue>
 */
function gather($value = []) { return new LCollection($value); }

function anything(): mixed { return null; }

function untyped() { return $GLOBALS['x']; }

}
namespace Main {
use Lib\{Book, Author, LCollection, BookCollection, Shelf, Box};
use function Lib\{make, head, or_fail, to_array, list_of, books, maybe_book, gather, anything, untyped};
use function PHPStan\Testing\assertType;
assertType('Lib\\LCollection<string, Lib\\Book>', LCollection::make(['a' => new Book()]));
assertType('Lib\\Book|null', LCollection::make([new Book()])->first());
assertType('Lib\\Book|null', LCollection::make([new Book()])->pick());
assertType('Lib\\Book|null', LCollection::make([new Book()])->pick(null));
// Phoxite widens the literal for display; the default's template binds the
// literal itself, as in PHPStan.
assertType('Lib\\Book|\'x\'', LCollection::make([new Book()])->pick(null, 'x'));
assertType('Lib\\Book|1', LCollection::make([new Book()])->pick(default: 1));
assertType('Lib\\LCollection<int, string>', LCollection::make([1])->map(fn (int $i): string => 'x'));
assertType('Lib\\Book', make(Book::class));
assertType('\'a\'|1', head(['a', 1]));
assertType('Lib\\Book', or_fail(maybe_book()));
assertType('Lib\\Author', or_fail(value: new Author()));
assertType('array<int, Lib\\Book>', to_array(books()));
assertType('list<1|2|3>', list_of(1, 2, 3));
assertType('list<Lib\\Book>', list_of(...[new Book()]));
// An empty array has no element for `T` to be, so the call cannot return
// (Phoxite falls back to the bound, `mixed`; PHPStan agrees with `never`).
assertType('never', head([]));
assertType('Lib\\LCollection<int, int>', gather([1, 2]));
assertType('Lib\\LCollection<array-key, mixed>', gather());
assertType('Lib\\LCollection<array-key, mixed>', gather(anything()));
assertType('Lib\\LCollection<array-key, mixed>', gather(untyped()));
assertType('Lib\\LCollection<array-key, Lib\\Book>', gather(anything())->map(fn ($v) => new Book()));

function f1(BookCollection $b) {
    assertType('Lib\\BookCollection', $b->filter());
    assertType('Lib\\Book|null', $b->filter()->first());
    assertType('array<int, Lib\\Book>', $b->all());
    assertType('Lib\\Book', $b[0]);
    // `static<TKey, TMapValue>` on a subclass that declares no templates of
    // its own. At runtime it is the subclass (`new static`), as PHPStan has
    // it; Phoxite answers with the declaring class.
    assertType('Lib\\BookCollection', $b->map(fn (Book $x): int => $x->pages)); // SKIP: the arguments of static<…> are kept on a class that declares no templates
    assertType('Lib\\BookCollection', $b->map(fn ($x) => $x)); // SKIP: the arguments of static<…> are kept on a class that declares no templates
    foreach ($b as $k => $v) { assertType('Lib\\Book', $v); assertType('int', $k); }
    foreach ($b->chunk(2) as $c) { assertType('Lib\\BookCollection', $c); }
}
/** @param LCollection<string, Author> $c */
function f2($c) { foreach ($c as $k => $v) { assertType('string', $k); } assertType('ArrayIterator<string, Lib\\Author>', $c->getIterator()); }
function f3(Box $b) { assertType('object', $b->get()); assertType('Lib\\Author', $b->extra()); assertType('list<object>', $b->all()); }
/** @param Box<Book> $b */
function f4($b) { assertType('Lib\\Book', $b->get()); assertType('Lib\\Author', $b->extra()); }
/** @param Box<Book, Book> $b */
function f5($b) { assertType('Lib\\Book', $b->extra()); }
function f6(Shelf $s) { assertType('Lib\\Book', $s->held()); assertType('Lib\\Book', $s->held); }
function f7() { $class = Author::class; assertType('Lib\\Author', make($class)); }
/** @template T */
interface Store { /** @param list<T> $items
 * @param int $n */
 public function put(array $items, $n, string $s); }
/** @implements Store<string> */
class S implements Store { public function put(array $xs, $n, string $s) { assertType('list<string>', $xs); assertType('int', $n); } }
/** @template U
 * @implements Store<U> */
class G implements Store { public function put(array $items, $n, string $s) { assertType('list<U>', $items); } }
class O implements Store { public function put(string $first, array $items, $n) { assertType('string', $first); } }
class P { /** @param string[] $groups */ public function __construct(?array $groups = null) {} }
class C extends P { public function __construct(?string $message = null) { assertType('string|null', $message); } }
/** @template T */
class Base { /** @return list<T> */ public function all() {} }
/** @extends Base<int> */
class Ints extends Base { public function f() { assertType('list<int>', $this->all()); assertType('list<int>', parent::all()); } }

}
