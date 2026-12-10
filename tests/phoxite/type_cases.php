<?php
// Ported from Phoxite (Apache-2.0) fixtures/php-types/: prelude.php and the
// cases under cases/, each in a namespace named after its number. A caret
// before a member only one class has became an assertType() on the receiver,
// so the type must be exactly that class (Phoxite's `absent:` lines). Left
// out: the two array-key completion cases (35, 41) and `@mixin` (55), which
// test members offered rather than a type. See README.md.
namespace Types {
// What every case of cases/ has to work with. A member named `…Only` exists on one class
// alone, so offering it says which class a type was inferred to be.

class User {
    public string $name = '';
    public function userOnly(): void {}
    public function fluent(): static { return $this; }
    /** @return $this */
    public function chain() { return $this; }
    public static function make(): static { return new static(); }
    /** @return Collection<int, static> */
    public static function all() { return new Collection([]); }
}
class Admin extends User {
    public function adminOnly(): void {}
}
class Post {
    public string $title = '';
    public function postOnly(): void {}
}
/** @template T */
class Box {
    /** @param T $v */
    public function __construct(public mixed $v) {}
    /** @return T */
    public function get(): mixed { return $this->v; }
    /**
     * @template U
     * @param callable(T): U $f
     * @return Box<U>
     */
    public function map(callable $f): Box { return new Box($f($this->v)); }
    /**
     * @template V
     * @param V $v
     * @return Box<V>
     */
    public static function of(mixed $v): Box { return new Box($v); }
}
/**
 * @template TKey of array-key
 * @template TValue
 * @implements \IteratorAggregate<TKey, TValue>
 */
class Collection implements \IteratorAggregate {
    /** @param array<TKey, TValue> $items */
    public function __construct(private array $items) {}
    /** @return TValue|null */
    public function first(): mixed { return null; }
    /**
     * @template R
     * @param callable(TValue): R $cb
     * @return Collection<TKey, R>
     */
    public function map(callable $cb): Collection { return new Collection([]); }
    /**
     * @param callable(TValue): bool $cb
     * @return static
     */
    public function filter(callable $cb): static { return $this; }
    /** @param callable(TValue, TKey): void $cb */
    public function each(callable $cb): void {}
    /** @return array<TKey, TValue> */
    public function all(): array { return $this->items; }
    /** @return \ArrayIterator<TKey, TValue> */
    public function getIterator(): \ArrayIterator { return new \ArrayIterator($this->items); }
}
function makeUser(): User { return new User(); }
/** @return mixed */
function anything() { return null; }
}

namespace Types\C32 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// foreach over User[]

/** @param User[] $xs */
function f(array $xs): void {
    foreach ($xs as $x) { assertType('Types\\User', $x); }
}
}

namespace Types\C33 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// foreach over iterable<Post>

/** @param iterable<Post> $xs */
function f(iterable $xs): void {
    foreach ($xs as $x) { assertType('Types\\Post', $x); }
}
}

namespace Types\C34 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// array shape value: array{user: User, post: Post}

/** @return array{user: User, post: Post} */
function shape(): array { return anything(); }
assertType('Types\\Post', shape()['post']);
}

namespace Types\C36 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// nested shape with list

/** @return array{items: list<array{owner: User}>} */
function deep(): array { return anything(); }
$d = deep();
assertType('Types\\User', $d['items'][0]['owner']);
}

namespace Types\C37 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// object shape: object{owner: User}

/** @return object{owner: User} */
function obj(): object { return anything(); }
assertType('Types\\User', obj()->owner);
}

namespace Types\C38 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// keyed destructuring of a shape

/** @return array{user: User, post: Post} */
function shape(): array { return anything(); }
['post' => $p] = shape();
assertType('Types\\Post', $p);
}

namespace Types\C39 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// list destructuring of array{User, Post}

/** @return array{User, Post} */
function pair(): array { return anything(); }
[$a, $b] = pair();
assertType('Types\\Post', $b);
}

namespace Types\C40 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// literal array, no annotation: value by key

$a = ['u' => new User(), 'p' => new Post()];
assertType('Types\\Post', $a['p']);
}

namespace Types\C42 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// $l[] = new Post(); then $l[0]

$l = [];
$l[] = new Post();
assertType('Types\\Post', $l[0]);
}

namespace Types\C43 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// array_map return preserves element type

/** @var list<Post> $posts */
$posts = anything();
$users = array_map(fn(Post $p) => new User(), $posts);
assertType('Types\\User', $users[0]);
}

namespace Types\C44 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// array_pop(list<User>)

/** @var list<User> $l */
$l = anything();
// Phoxite completes through the `null` of an empty list.
assertType('Types\\User|null', array_pop($l));
}

namespace Types\C45 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// array_filter keeps element type

/** @var list<Post> $l */
$l = anything();
$kept = array_filter($l);
foreach ($kept as $p) { assertType('Types\\Post', $p); }
}

namespace Types\C27 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// arrow function return: $f()

$f = fn() => new User();
assertType('Types\\User', $f());
}

namespace Types\C28 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// closure return inferred from body

$g = function () { return new Post(); };
assertType('Types\\Post', $g());
}

namespace Types\C29 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// first-class callable makeUser(...)

$f = makeUser(...);
assertType('Types\\User', $f());
}

namespace Types\C30 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @param callable(): User, then $f()

/** @param callable(): User $f */
function run(callable $f): void {
    assertType('Types\\User', $f());
}
}

namespace Types\C31 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @param \Closure(int): Post, then $f(1)

/** @param \Closure(int): Post $f */
function run2(\Closure $f): void {
    assertType('Types\\Post', $f(1));
}
}

namespace Types\C22 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// arrow fn in Collection<int, User>::map

/** @var Collection<int, User> $c */
$c = anything();
$c->map(fn($u) => assertType('Types\\User', $u));
}

namespace Types\C23 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// closure in Collection<int, Post>::each

/** @var Collection<int, Post> $c */
$c = anything();
$c->each(function ($p) {
    assertType('Types\\Post', $p);
});
}

namespace Types\C24 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// callable(Post): void of a plain function

/** @param callable(Post): void $cb */
function walk(callable $cb): void {}
walk(function ($p) {
    assertType('Types\\Post', $p);
});
}

namespace Types\C25 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// array_map(fn($u), list<User>)

/** @var list<User> $l */
$l = anything();
array_map(fn($u) => assertType('Types\\User', $u), $l);
}

namespace Types\C26 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// usort callback over list<Post>

/** @var list<Post> $l */
$l = anything();
usort($l, function ($a, $b) {
    assertType('Types\\Post', $a);
    return 0;
});
}

namespace Types\C01 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @var Box<User>, then get()

/** @var Box<User> $b */
$b = anything();
assertType('Types\\User', $b->get());
}

namespace Types\C02 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// constructor infers T: new Box(new User())

$b = new Box(new User());
assertType('Types\\User', $b->get());
}

namespace Types\C03 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// generic static factory Box::of(new Post())

$b = Box::of(new Post());
assertType('Types\\Post', $b->get());
}

namespace Types\C04 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// method template: map(fn(User): Post) gives Box<Post>

$b = (new Box(new User()))->map(fn(User $u) => new Post());
assertType('Types\\Post', $b->get());
}

namespace Types\C05 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// Collection<int, User>::first()

/** @var Collection<int, User> $c */
$c = anything();
assertType('Types\\User|null', $c->first());
}

namespace Types\C06 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @return static keeps type arguments (filter)

/** @var Collection<int, User> $c */
$c = anything();
assertType('Types\\User|null', $c->filter(fn(User $u) => true)->first());
}

namespace Types\C07 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// generic property: @var Collection<int, Post>

class Blog {
    /** @var Collection<int, Post> */
    public Collection $posts;
}
function f(Blog $b): void {
    assertType('Types\\Post|null', $b->posts->first());
}
}

namespace Types\C08 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// nested: array<string, Box<User>>

/** @return array<string, Box<User>> */
function boxes(): array { return []; }
assertType('Types\\User', boxes()['k']->get());
}

namespace Types\C09 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// Collection<int, static> on a subclass

assertType('Types\\Admin|null', Admin::all()->first());
}

namespace Types\C15 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// identity: @param T, @return T

/**
 * @template T
 * @param T $x
 * @return T
 */
function id(mixed $x): mixed { return $x; }
assertType('Types\\User', id(new User()));
}

namespace Types\C16 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// class-string<T> returns T

/**
 * @template T of object
 * @param class-string<T> $class
 * @return T
 */
function instance(string $class): object { return new $class(); }
assertType('Types\\Post', instance(Post::class));
}

namespace Types\C17 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// bound: T of User, members of the bound

/**
 * @template T of User
 * @param T $x
 */
function bound(mixed $x): void {
    assertType('T of Types\\User (function Types\\C17\\bound(), argument)', $x);
}
}

namespace Types\C18 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// T from array<T>

/**
 * @template T
 * @param array<T> $xs
 * @return T
 */
function firstOf(array $xs): mixed { return $xs[0]; }
assertType('Types\\User', firstOf([new User()]));
}

namespace Types\C19 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// T from variadic T ...$xs

/**
 * @template T
 * @param T ...$xs
 * @return T
 */
function pickOne(mixed ...$xs): mixed { return $xs[0]; }
assertType('Types\\Post', pickOne(new Post(), new Post()));
}

namespace Types\C20 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// T from callable(): T

/**
 * @template T
 * @param callable(): T $f
 * @return T
 */
function call(callable $f): mixed { return $f(); }
assertType('Types\\User', call(fn() => new User()));
}

namespace Types\C21 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// T from Box<T> argument

/**
 * @template T
 * @param Box<T> $b
 * @return T
 */
function unbox(Box $b): mixed { return $b->get(); }
assertType('Types\\Post', unbox(new Box(new Post())));
}

namespace Types\C10 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @extends Collection<int, Post>

/** @extends Collection<int, Post> */
class PostCollection extends Collection {}
assertType('Types\\Post|null', (new PostCollection([]))->first());
}

namespace Types\C11 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @implements Repo<User>

/** @template T */
interface Repo {
    /** @return T */
    public function find(int $id);
}
/** @implements Repo<User> */
class UserRepo implements Repo {
    public function find(int $id) { return anything(); }
}
assertType('Types\\User', (new UserRepo())->find(1));
}

namespace Types\C12 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @use Holds<Post> (generic trait)

/** @template T */
trait Holds {
    /** @return T */
    public function held() { return anything(); }
}
class Holder {
    /** @use Holds<Post> */
    use Holds;
}
assertType('Types\\Post', (new Holder())->held());
}

namespace Types\C13 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// foreach over IteratorAggregate<int, User>

/** @var Collection<int, User> $c */
$c = anything();
foreach ($c as $u) {
    assertType('Types\\User', $u);
}
}

namespace Types\C14 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// foreach over Generator<int, User>

/** @return \Generator<int, User> */
function gen(): \Generator { yield new User(); }
foreach (gen() as $u) {
    assertType('Types\\User', $u);
}
}

namespace Types\C74 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// 8.4 property hook: public User $owner { get }

class Team {
    private User $o;
    public User $owner {
        get => $this->o;
    }
}
function f(Team $t): void {
    assertType('Types\\User', $t->owner);
}
}

namespace Types\C75 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// 8.4 new without parentheses: new Post()->

assertType('Types\\Post', new Post());
}

namespace Types\C76 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// 8.5 pipe operator: new User() |> id(...)

/**
 * @template T
 * @param T $x
 * @return T
 */
function id(mixed $x): mixed { return $x; }
$u = new User() |> id(...);
assertType('Types\\User', $u);
}

namespace Types\C77 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// constructor promotion with a generic docblock

class Shelf {
    /** @param Collection<int, Post> $posts */
    public function __construct(public Collection $posts) {}
}
assertType('Types\\Post|null', (new Shelf(new Collection([])))->posts->first());
}

namespace Types\C78 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// named arguments pick the right template
// absent: userOnly

/**
 * @template A
 * @template B
 * @param A $a
 * @param B $b
 * @return B
 */
function second(mixed $a, mixed $b): mixed { return $b; }
assertType('Types\\Post', second(b: new Post(), a: new User()));
}

namespace Types\C58 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// instanceof on mixed

function f(mixed $x): void {
    if ($x instanceof Post) {
        assertType('Types\\Post', $x);
    }
}
}

namespace Types\C59 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// else branch of instanceof on User|Post
// absent: userOnly

function f(User|Post $x): void {
    if ($x instanceof User) {
        return;
    } else {
        assertType('Types\\Post', $x);
    }
}
}

namespace Types\C60 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// after early return: User|Post minus User
// absent: userOnly

function f(User|Post $x): void {
    if ($x instanceof User) {
        return;
    }
    assertType('Types\\Post', $x);
}
}

namespace Types\C61 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// negated guard: if (!$x instanceof User) return

function f(mixed $x): void {
    if (!$x instanceof User) {
        return;
    }
    assertType('Types\\User', $x);
}
}

namespace Types\C62 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// assert($x instanceof User)

function f(mixed $x): void {
    assert($x instanceof User);
    assertType('Types\\User', $x);
}
}

namespace Types\C63 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @phpstan-assert User $x

/** @phpstan-assert User $x */
function assertUser(mixed $x): void {}
function f(mixed $x): void {
    assertUser($x);
    assertType('Types\\User', $x);
}
}

namespace Types\C64 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @phpstan-assert-if-true Post $x

/** @phpstan-assert-if-true Post $x */
function isPost(mixed $x): bool { return $x instanceof Post; }
function f(mixed $x): void {
    if (isPost($x)) {
        assertType('Types\\Post', $x);
    }
}
}

namespace Types\C65 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// subclass narrowing: User to Admin

function f(User $x): void {
    if ($x instanceof Admin) {
        assertType('Types\\Admin', $x);
    }
}
}

namespace Types\C66 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// match (true) arm with instanceof

function f(mixed $x): void {
    match (true) {
        $x instanceof Post => assertType('Types\\Post', $x),
        default => null,
    };
}
}

namespace Types\C67 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// && short-circuit: $x instanceof User && $x->

function f(mixed $x): bool {
    return $x instanceof User && (assertType('Types\\User', $x)) === null;
}
}

namespace Types\C46 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// conditional return: ($flag is true ? User : Post), true
// absent: postOnly

/** @return ($flag is true ? User : Post) */
function pick(bool $flag): object { return anything(); }
assertType('Types\\User', pick(true));
}

namespace Types\C47 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// conditional return, false
// absent: userOnly

/** @return ($flag is true ? User : Post) */
function pick(bool $flag): object { return anything(); }
assertType('Types\\Post', pick(false));
}

namespace Types\C48 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// conditional on a template: (T is User ? Post : User)
// absent: userOnly

/**
 * @template T
 * @param T $x
 * @return (T is User ? Post : User)
 */
function flip(mixed $x): object { return anything(); }
assertType('Types\\Post', flip(new User()));
}

namespace Types\C49 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @phpstan-type alias

/** @phpstan-type Pair array{user: User, post: Post} */
class Defs {
    /** @return Pair */
    public function pair(): array { return anything(); }
}
assertType('Types\\Post', (new Defs())->pair()['post']);
}

namespace Types\C50 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @phpstan-import-type

/** @phpstan-type Pair array{user: User, post: Post} */
class Defs {}
/** @phpstan-import-type Pair from Defs */
class Uses {
    /** @return Pair */
    public function pair(): array { return anything(); }
}
assertType('Types\\User', (new Uses())->pair()['user']);
}

namespace Types\C51 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @phpstan-return overrides the native type

/** @phpstan-return User */
function viaPhpstan(): object { return anything(); }
assertType('Types\\User', viaPhpstan());
}

namespace Types\C52 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @psalm-return overrides the native type

/** @psalm-return Post */
function viaPsalm(): object { return anything(); }
assertType('Types\\Post', viaPsalm());
}

namespace Types\C53 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// value-of<array{a: User}>

/** @return value-of<array{a: User}> */
function valueOf(): mixed { return anything(); }
assertType('Types\\User', valueOf());
}

namespace Types\C54 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// indexed access T[K] on a shape alias
// absent: userOnly

/**
 * @template K of 'user'|'post'
 * @param K $key
 * @return array{user: User, post: Post}[K]
 */
function part(string $key): mixed { return anything(); }
assertType('Types\\Post', part('post'));
}

namespace Types\C56 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @property Post $latest

/** @property Post $latest */
class Magic {}
assertType('Types\\Post', (new Magic())->latest);
}

namespace Types\C57 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @method User owner()

/** @method User owner() */
class Magic {}
assertType('Types\\User', (new Magic())->owner());
}

namespace Types\C68 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// native : static on a subclass

assertType('Types\\Admin', (new Admin())->fluent());
}

namespace Types\C69 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// @return $this on a subclass

assertType('Types\\Admin', (new Admin())->chain());
}

namespace Types\C70 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// static factory: Admin::make()

assertType('Types\\Admin', Admin::make());
}

namespace Types\C71 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// enum case method
// expect: statusOnly

enum Status: string {
    case Open = 'open';
    public function statusOnly(): string { return ''; }
}
assertType('Types\\C71\\Status::Open', Status::Open);
}

namespace Types\C72 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// Enum::from() and ::cases()[0]
// expect: statusOnly

enum Status: string {
    case Open = 'open';
    public function statusOnly(): string { return ''; }
}
assertType('Types\\C72\\Status::Open', Status::cases()[0]);
}

namespace Types\C73 {
use Types\{User, Admin, Post, Box, Collection};
use function Types\{makeUser, anything};
use function PHPStan\Testing\assertType;

// nullsafe chain on ?User

function f(?User $u): void {
    assertType('Types\\User|null', $u?->fluent());
}
}
