<?php

/**
 * PHP Showcase — Code Actions
 *
 * The quick fixes and refactorings offered on the lightbulb: importing and
 * tidying `use` statements, generating docblocks, constructors, accessors
 * and property hooks, changing visibility, extracting a function, promoting
 * a constructor parameter, and simplifying an expression.
 *
 * One of the demo files listed in README.md. Supporting fixtures live in
 * scaffolding/scaffolding.php (namespace Demo\Scaffolding), and the runtime
 * assertions that verify the type claims in the comments below live in
 * scaffolding/assertions.php.
 */

namespace Demo;

use Closure;
use Demo\Scaffolding;

// ── Code Action: Import Class ───────────────────────────────────────────────
// Place cursor on `MutateArrayInsertSpec` and press Ctrl+. (or Cmd+. on Mac)
// to see "Import `Couchbase\MutateArrayInsertSpec`" in the quick-fix menu.
// Accepting inserts a `use Couchbase\MutateArrayInsertSpec;` at the top.
//
// Because this file has two unresolved names, the quick-fix menu also shows
// "Import all missing classes" which imports both at once.

class ImportClassDemo
{
    public function demo(): void
    {
        // Ctrl+. on `MutateArrayInsertSpec` → offers to import
        $spec = new MutateArrayInsertSpec('path', ['value']);

        // Ctrl+. on `Cluster` → offers to import Couchbase\Cluster
        Cluster::connect('couchbase://localhost');
    }
}


// ── Code Action: Import Qualified Name ─────────────────────────────────────
// Place the cursor on either qualified name and trigger "Code Action".
// The refactoring adds the appropriate import and replaces every equivalent
// usage in this file with its short name. The companion action alongside it,
// "Import all qualified symbols and shorten usages", does the same for every
// qualified class, function, and constant in this namespace at once.

class ImportQualifiedNameDemo
{
    public function demo(): Scaffolding\Pen
    {
        return \Demo\Scaffolding\makePen();
    }
}


// ── Code Action: Remove Unused Import ───────────────────────────────────────
// The `use ReflectionClass;` below is unused — it appears dimmed in the editor.
// Place cursor on it and press Ctrl+. → "Remove unused import 'ReflectionClass'"

use ReflectionClass;

class RemoveUnusedImportDemo
{
    public function demo(): void
    {
        // ReflectionClass is deliberately NOT used here so its import stays dimmed.
        // Ctrl+. on the dimmed `use ReflectionClass;` above → remove it.
        $x = 42;
    }
}


// ── Code Action: Remove Unused Member Of A Wrapped Group Import ─────────────
// A group import written across several lines is checked member by member,
// the same as a single-line `use Foo\{Bar, Baz};` is. Neither engine below is
// used, so both names appear dimmed.
// Ctrl+. on either → "Remove unused import" takes that member's line with it;
// "Remove all unused imports" removes the whole statement instead.

use Random\Engine\{
    Mt19937,
    Secure,
};


// ── Code Action: Sort Use Statements ────────────────────────────────────────
// The two imports below are out of alphabetical order. Place cursor on either
// one and press Ctrl+. → "Sort use statements" reorders them so `ArrayObject`
// comes before `SplStack`.

use SplStack;
use ArrayObject;

class SortUseStatementsDemo
{
    public function demo(): void
    {
        $stack = new SplStack();
        $wrapped = new ArrayObject([1, 2, 3]);
        $stack->push($wrapped);
    }
}


// ── Code Action: Alias Or Unalias An Import ─────────────────────────────────
// Place cursor on `use SplQueue as Line;` below and press Ctrl+. → "Remove
// alias `Line`" turns it into `use SplQueue;` and every `Line` in this file
// into `SplQueue`. On an import without an alias, such as `use Closure;` at
// the top, the action is "Alias `Closure` as `GlobalClosure`" instead.
// Renaming `Line` (F2), here or on any `Line` below, renames only the alias.
// Completing a class whose short name another import already holds imports
// it under an alias the same way, e.g. `EloquentCollection`.

use SplQueue as Line;

class ImportAliasDemo
{
    public function demo(): Line
    {
        $line = new Line();
        $line->enqueue('first');
        return $line;
    }
}


// ── PHPDoc Block Generation ─────────────────────────────────────────────────
// Typing `/**` above a declaration generates a docblock skeleton.  Tags are
// only emitted when the native type hint needs enrichment: missing types get
// @param/${mixed}, bare `array` gets a placeholder, and classes with @template
// parameters get generic type tab stops (e.g. Collection<TKey, TValue>).
// Fully-typed scalar params/return types are skipped.  Properties and
// constants always get @var.  Uncaught exceptions always get @throws.
// No special treatment for overrides.

class PhpDocGenerationDemo extends Scaffolding\ScaffoldingException
{
    public const int MAX_ITEMS = 100;
    const LABEL = 'demo';

    public string $title = '';
    public $description;

    public function demo($data, array $items, Closure $handler, callable $fallback, Scaffolding\TypedCollection $primary, string $boring, Scaffolding\TypedCollection $secondary): array
    {
        try {
            throw new Scaffolding\ValidationException('Invalid id');
        } catch (Scaffolding\ValidationException $e) {
            // Caught — should NOT appear in @throws.
        }

        /** @throws Scaffolding\NotFoundException */
        Scaffolding\getUnknownValue();

        $this->throwsException();

        return [];
    }
}


// Class-level @extends with template tab stops.  The parent Scaffolding\TypedCollection
// has @template TKey and @template TValue, so typing `/**` above this class
// generates `@extends Scaffolding\TypedCollection<TKey, TValue>` with tab stops.
// Try: type `/**` above this class.
class DocGenExtendsDemo extends Scaffolding\TypedCollection
{
    public function customMethod(): void {}
}


// ── Implement Missing Methods (Code Action) ─────────────────────────────────
// Uncomment the class below, place the cursor inside it, and trigger
// "Quick Fix" or "Code Action" to see "Implement 3 missing methods".
// The generated stubs include correct visibility, parameter types, defaults,
// and return types.  Re-comment when done (PHP fatals on unimplemented
// abstract methods).

// class ImplementMethodsDemo extends Scaffolding\ScaffoldingAbstractShape implements Scaffolding\ScaffoldingDrawable
// {
// }


// ── Generate Constructor (Code Action) ──────────────────────────────────────
// Place the cursor inside the class below and trigger "Code Action" to see
// "Generate constructor".  The generated constructor includes a parameter
// and assignment for each non-static property.  Readonly properties are
// included because they must be initialized in the constructor.  Default
// values are carried over and required parameters are placed before
// optional ones.

class GenerateConstructorDemo
{
    public int $age;
    public string $name;
    public string $status = 'active';
    public ?string $email;
    public readonly string $id;
    public static int $instanceCount;     // excluded (static)
}


// ── Generate Getter/Setter (Code Action) ────────────────────────────────────
// Place the cursor on a property declaration below and trigger "Code Action"
// to see "Generate getter", "Generate setter", and "Generate getter and
// setter".  Bool properties use an `is` prefix (`isActive()`).  Readonly
// properties only offer a getter.  Static properties generate static
// methods.  If a getter or setter already exists, the corresponding action
// is suppressed.

class GenerateGetterSetterDemo
{
    protected string $name = '';
    protected bool $active = false;
    public readonly int $id;
    protected static int $count;
    /** @var list<string> */
    public $tags;
}


// ── Generate Property Hooks (Code Action, PHP 8.4+) ────────────────────────
// Place the cursor on a property declaration below and trigger "Code Action"
// to see "Generate get hook", "Generate set hook", and "Generate get and set
// hooks".  The property declaration is rewritten to include hook blocks
// inline.  Readonly properties are skipped (PHP 8.4 forbids hooks on readonly
// properties).  Static properties are also skipped.  Interface
// properties generate abstract hook signatures without bodies.  Properties
// that already have one hook only offer the missing one.

class GeneratePropertyHooksDemo
{
    // Cursor here → all three hook actions offered
    public string $title;

    // Cursor here → no hook actions (readonly properties cannot have hooks)
    public readonly int $id;

    // Cursor here → no hook actions (static)
    public static int $counter;

    // Cursor here → only "Generate set hook" (get already exists)
    public string $label {
        get => $this->label;
    }

    // Default values are preserved when hooks are added
    public string $status = 'draft';
}


// ── Change Visibility ───────────────────────────────────────────────────────
// Place cursor on any member and trigger code actions (Ctrl+. / Cmd+.).
// PHPantom offers "Make protected", "Make private", etc.

class ChangeVisibilityDemo
{
    public string $title = '';
    protected int $count = 0;
    private bool $active = true;

    public function getTitle(): string { return $this->title; }
    protected function increment(): void { $this->count++; }
    private function toggle(): void { $this->active = !$this->active; }
    public function badge(): string { $this->toggle(); return self::SECRET . $this->name; }

    public const VERSION = 1;
    protected const LIMIT = 100;
    private const SECRET = 'shh';

    // Promoted constructor parameters also support visibility change:
    public function __construct(
        private string $name,
        protected int $age,
        public string $role = 'user',
    ) {}
}


// ── Remove Parameter ────────────────────────────────────────────────────────
// Place cursor on `$unused` in `format()` (or on the `true` argument passed
// for it below) and trigger code actions. "Remove parameter `$unused`"
// drops it from `format()`, from the override in `LoudPriceFormatter`, from
// the `@param` tags, and the argument from every call. It is only offered
// for a parameter the body does not read, so `$label` has none. It is also
// the quick fix of the opt-in `unused-parameters` diagnostic, which flags
// such a parameter on a function or a private or final method.

class PriceFormatter
{
    /**
     * @param int $cents the amount
     * @param string $label shown before the amount
     * @param bool $unused not read by the body
     */
    public function format(int $cents, string $label, bool $unused = false): string
    {
        return $label . ' ' . number_format($cents / 100, 2);
    }

    public function demo(): string
    {
        return $this->format(1999, 'EUR') . $this->format(500, 'DKK', true);
    }
}

class LoudPriceFormatter extends PriceFormatter
{
    public function format(int $cents, string $label, bool $unused = false): string
    {
        return strtoupper(parent::format($cents, $label));
    }
}


// ── Update Docblock ─────────────────────────────────────────────────────────
// Place cursor on a method with a stale docblock and trigger code actions.
// PHPantom offers "Update docblock to match signature" when the @param
// tags are out of sync with the actual parameters.

class UpdateDocblockDemo
{
    /**
     * This docblock is out of date: $old was removed, $added is new,
     * and $renamed had its type changed from string to int.
     *
     * @param string $old This param was removed
     * @param string $renamed Wrong type, should be int
     * @return string Wrong return type, should be array
     */
    public function staleDocblock(int $renamed, bool $added): array
    {
        return [];
    }

    /**
     * Redundant @return void is removed when the signature already says void.
     *
     * @param string $name
     * @return void
     */
    public function redundantReturn(string $name): void {}

    /**
     * Refinement types in docblocks are preserved (not overwritten).
     *
     * @param non-empty-string $label A descriptive label
     * @param array<int, string> $tags Tag list
     */
    public function refinementsPreserved(string $label, array $tags): void {}
}


// ── Extract Function / Method (Code Action) ────────────────────────────────
// Select one or more complete statements inside a method body and trigger
// "Code Action" to see "Extract function" or "Extract method".
//
// Variables defined before the selection become parameters.  Variables
// written inside the selection and read afterwards become return values.
// When $this is used, the code is extracted as a private method.

class ExtractFunctionDemo
{
    private int $factor = 3;

    public function demo(): void
    {
        // Select these two lines and extract:
        // → creates a function with $x as return value (read after selection)
        $x = 10;
        $y = $x * 2;

        echo $x + $y;
    }

    public function methodExtraction(): void
    {
        // Select this line and extract:
        // → creates a private method (uses $this)
        $result = $this->factor * 42;

        echo $result;
    }

    public static function staticExtraction(): void
    {
        // Select these lines and extract:
        // → creates a private static method
        $a = 1;
        $b = 2;

        echo $a + $b;
    }
}


// ── Inline Call ─────────────────────────────────────────────────────────────
// Place cursor on `withTax` in `checkout()` and trigger code actions.
// "Inline call to `withTax()`" replaces the call with the method's body,
// the argument taking the parameter's place: `$total = 100 * $this->rate;`.
// The second call's argument runs code, so it is assigned to a local
// first.  Inlining `$item->label()` turns `$this` into the receiver,
// giving `$item->name`.  "Inline all calls to `withTax()` and remove the
// method" (on a call or on the declaration) inlines both calls and
// deletes the method.

class InlineCallDemo
{
    private float $rate = 1.25;

    public function checkout(InlineCallItem $item): string
    {
        $total = $this->withTax(100);
        $other = $this->withTax(count([1, 2]));

        return $item->label() . ': ' . $total . ' / ' . $other;
    }

    private function withTax(int $cents): float
    {
        return $cents * $this->rate;
    }
}

final class InlineCallItem
{
    public string $name = 'Pen';

    public function label(): string
    {
        return $this->name;
    }
}

// ── Pull Method Up ──────────────────────────────────────────────────────────
// Place cursor on `describe` in `PullUpSquare` and trigger code actions.
// "Pull `describe()` up to `PullUpShape`" moves the method to the parent
// class and removes the identical copy from `PullUpTriangle`.  It is not
// offered on `corners()`, which reads a private property of its class.

class PullUpShape
{
    protected int $sides = 0;
}

class PullUpSquare extends PullUpShape
{
    public function describe(): string
    {
        return "sides: {$this->sides}";
    }
}

class PullUpTriangle extends PullUpShape
{
    private int $corners = 3;

    public function describe(): string
    {
        return "sides: {$this->sides}";
    }

    public function corners(): int
    {
        return $this->corners;
    }
}

// ── Promote Constructor Parameter ───────────────────────────────────────────
// Place cursor on a constructor parameter (e.g. `string $name`) and trigger
// code actions to see "Promote to constructor property".  The action removes
// the property declaration, removes the `$this->name = $name;` assignment,
// and adds the visibility modifier directly on the parameter.  Attributes on
// the property move onto the parameter with it, so promoting `$slug` gives
// `#[Scaffolding\DemoColumn(type: 'string')] private string $slug`.

class PromoteConstructorParamDemo
{
    private string $name;
    protected int $age;
    private readonly string $email;

    #[Scaffolding\DemoColumn(type: 'string')]
    private string $slug;

    public function __construct(string $name, int $age, string $email, string $slug) {
        $this->name = $name;
        $this->age = $age;
        $this->email = $email;
        $this->slug = $slug;
    }

    public function contact(): string { return "{$this->name} <{$this->email}>"; }
}

// ── Simplify Null Coalescing / Null-Safe ────────────────────────────────────
// Place your cursor on any ternary below and trigger code actions.
// PHPantom offers "Simplify to ??" or "Simplify to ?->" where applicable.

class SimplifyNullDemo
{
    public function demo(?Scaffolding\Pen $pen, ?Scaffolding\User $user): void
    {
        // ── isset → ?? ─────────────────────────────────────────────
        // Code action: "Simplify to ??"  →  $pen ?? Scaffolding\makePen()
        $tool = isset($pen) ? $pen : Scaffolding\makePen();

        // ── !== null → ?? ──────────────────────────────────────────
        // Code action: "Simplify to ??"  →  $pen ?? Scaffolding\makePen()
        $tool2 = $pen !== null ? $pen : Scaffolding\makePen();

        // ── === null (reversed) → ?? ───────────────────────────────
        // Code action: "Simplify to ??"  →  $user ?? Scaffolding\createUser()
        $fallback = $user === null ? Scaffolding\createUser() : $user;

        // ── !== null + method call → ?-> ───────────────────────────
        // Code action: "Simplify to ?->"  →  $pen?->color()
        $color = $pen !== null ? $pen->color() : null;

        // ── !== null + property access → ?-> ───────────────────────
        // Code action: "Simplify to ?->"  →  $user?->email
        $email = $user !== null ? $user->email : null;

        // ── === null + method (reversed) → ?-> ─────────────────────
        // Code action: "Simplify to ?->"  →  $pen?->label()
        $label = $pen === null ? null : $pen->label();

        // ── Compound subject → correct ?-> placement ───────────────
        // Code action: "Simplify to ?->"  →  $user->getProfile()?->getDisplayName()
        $profile = $user->getProfile();
        $name = $profile !== null ? $profile->getDisplayName() : null;
    }
}


// ── Convert to String Interpolation ─────────────────────────────────────────
// Place your cursor on any concatenation below and trigger code actions.
// PHPantom offers "Convert to string interpolation" when the chain mixes
// literal text with simple variable expressions.

class ConvertToInterpolationDemo
{
    /** @param array<string, string> $row */
    public function demo(string $name, Scaffolding\User $user, Scaffolding\Pen $pen, array $row): string
    {
        // Code action: → "Hello {$name}, welcome!"
        $greeting = 'Hello ' . $name . ', welcome!';

        // Property read.  Code action: → "signed by {$user->email}"
        echo 'signed by ' . $user->email;

        // A method call needs the curly form to interpolate at all.
        // Code action: → "ink: {$pen->color()}"
        echo 'ink: ' . $pen->color();

        // Array read.  Code action: → "<{$row['email']}>"
        $contact = '<' . $row['email'] . '>';

        // Not offered: a numeric operand reads no better interpolated.
        $count = 'items: ' . 12;

        // Not offered: `strlen(…)` does not start with `$`, so PHP would not
        // interpolate it inside `{…}`.
        $length = 'length: ' . strlen($name);

        return $greeting . $contact . $count . $length;
    }
}
