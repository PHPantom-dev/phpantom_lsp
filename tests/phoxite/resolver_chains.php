<?php
// Ported from Phoxite (Apache-2.0)
// crates/phoxite/src/types/resolve/tests.rs: `chains_across_files`,
// `cycles_end`, `declared_types_win_over_inference`,
// `a_return_documented_against_the_native_type_gives_way`,
// `trait_members_see_the_using_class`,
// `classes_that_mix_each_other_in_see_each_others_members` and
// `type_operators_on_class_constants_and_enums`. See README.md.
namespace {
function global_len(): int { return 0; }
}
namespace App {
function make() { return new Repo(); }
function chain() { return make()->find(); }
class Repo {
  public function find() { return $this->first(); }
  public function first(): ?Book { return null; }
  public function fluent() { return $this; }
  public function made() { return new static(); }
  public static function instance() { return new self(); }
}
class ChildRepo extends Repo {}
class Book {
  const KIND = 'book';
  const ALIAS = self::KIND;
  public $title = 'Untitled';
  public $pages = [1, 2];
  public static $shelf = Shelf::Top;
  public static function create() { return new static(); }
  public function shelf() { return static::$shelf; }
}
class Novel extends Book {}
enum Shelf { case Top; case Bottom; }
const DEFAULT_KIND = Book::KIND;
const ANSWER = 42;
function local_len() { return \global_len(); }
function answer() { return ANSWER; }
function cyc_a() { return cyc_a(); }
function cyc_b(bool $x) { if ($x) { return 1; } return cyc_b($x); }
function cyc_e(bool $x) { if ($x) { return 'x'; } return cyc_f(); }
function cyc_f() { return cyc_e(true); }
class P { public function m() { return $this->n(); } public function n() { return $this->m(); } }
class X extends Y { public function own() { return $this->own(); } }
class Y extends X {}
/** @template T */
class Sale {
  /** @return array */
  public function average(): ?float { return 1.0; }
  /** @return \Countable */
  public function counted(): Sale { return $this; }
}
/** @return string */
function total(): int { return 1; }
trait Makes { public function make() { return new self(); } public function me() { return $this; } }
class Factory { use Makes; }
class Sub extends Factory {}
class Opts {
    const FLAG_A = 1;
    const OTHER = 64;
    /** @return int-mask<self::FLAG_A, self::OTHER> */
    public function mask() {}
}
}
namespace Pest {
/** @mixin Mixins\Expectation */
final class Expectation {
  public function and(mixed $value): Expectation { return $this; }
}
}
namespace Pest\Mixins {
/** @mixin \Pest\Expectation */
final class Expectation {
  /** @return self */
  public function toBe(mixed $expected): self { return $this; }
}
}
namespace Main {
use function PHPStan\Testing\assertType;
function t(\App\ChildRepo $c, \App\Novel $n, \App\Book $b, \App\Sale $s, \App\Sub $sub, \App\Opts $o, \App\P $p, \App\Y $y, \Pest\Expectation $e) {
    assertType('App\\Book|null', \App\chain());
    assertType('int', \App\local_len());
    assertType('42', \App\answer());
    assertType('\'book\'', \App\DEFAULT_KIND);
    assertType('\'book\'', \App\Novel::ALIAS);
    assertType('string', $b->title); // SKIP: an untyped property is not typed from its default
    assertType('list{1, 2}', $b->pages); // SKIP: an untyped property is not typed from its default
    assertType('App\\Shelf', $n->shelf()); // SKIP: an untyped property is not typed from its default
    assertType('App\\ChildRepo', $c->fluent());
    assertType('App\\ChildRepo', $c->made());
    assertType('App\\Repo', $c::instance());
    assertType('App\\Novel', \App\Novel::create());
    assertType('mixed', \App\cyc_a());
    assertType('1', \App\cyc_b(true)); // SKIP: a function that calls itself returns nothing from its body
    assertType('\'x\'', \App\cyc_f()); // SKIP: a function that calls itself returns nothing from its body
    assertType('mixed', $p->m());
    assertType('mixed', $y->own());
    assertType('float|null', $s->average());
    // A `@return` the native type rules out gives way to the native type,
    // as PHPStan has it (Phoxite keeps the documented `Countable`).
    assertType('App\\Sale', $s->counted());
    assertType('int', \App\total());
    assertType('App\\Factory', $sub->make());
    assertType('App\\Sub', $sub->me());
    assertType('0|1|64|65', $o->mask());
    assertType('Pest\\Mixins\\Expectation', $e->toBe(1));
    assertType('Pest\\Expectation', $e->toBe(1)->and(2));
}
}
