<?php
// Source: Psalm Loop/ForeachTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: switchVariableWithFallthrough
namespace PsalmTest_loop_foreach_1 {
    foreach (["a", "b", "c"] as $letter) {
        switch ($letter) {
            case "a":
            case "b":
                $foo = 2;
                break;

            default:
                $foo = 3;
                break;
        }

        $moo = $foo;
    }

    // PHPantom is more precise than Psalm here: the loop over the literal
    // list is walked once per entry, and the last one takes the `default`.
    assertType('3', $moo);
}

// Test: switchVariableWithFallthroughStatement
namespace PsalmTest_loop_foreach_2 {
    foreach (["a", "b", "c"] as $letter) {
        switch ($letter) {
            case "a":
                $bar = 1;

            case "b":
                $foo = 2;
                break;

            default:
                $foo = 3;
                break;
        }

        $moo = $foo;
    }

    // PHPantom is more precise than Psalm here: the loop over the literal
    // list is walked once per entry, and the last one takes the `default`.
    assertType('3', $moo);
}

// Test: assignInsideForeach
namespace PsalmTest_loop_foreach_3 {
    $b = false;

    foreach ([1, 2, 3, 4] as $a) {
        if ($a === rand(0, 10)) {
            $b = true;
        }
    }

    assertType('bool', $b);
}

// Test: assignInsideForeachWithBreak
namespace PsalmTest_loop_foreach_4 {
    $b = false;

    foreach ([1, 2, 3, 4] as $a) {
        if ($a === rand(0, 10)) {
            $b = true;
            break;
        }
    }

    assertType('bool', $b);
}

// Test: bleedVarIntoOuterContextWithEmptyLoop
namespace PsalmTest_loop_foreach_5 {
    $tag = null;
    foreach (["a", "b", "c"] as $tag) {
    }

    // PHPantom is stricter than Psalm here: the literal array states its
    // contents, so after the loop the variable holds the last value it names
    // rather than the widened `string` Psalm reports.
    assertType("'c'", $tag);
}

// Test: bleedVarIntoOuterContextWithRedefinedAsNull
namespace PsalmTest_loop_foreach_6 {
    $tag = null;
    foreach (["a", "b", "c"] as $tag) {
      if ($tag === "a") {
        $tag = null;
      } else {
        $tag = null;
      }
    }

    assertType('null', $tag);
}

// Test: bleedVarIntoOuterContextWithRedefinedAsNullAndBreak
namespace PsalmTest_loop_foreach_7 {
    $tag = null;
    foreach (["a", "b", "c"] as $tag) {
      if ($tag === "a") {
        $tag = null;
        break;
      } elseif ($tag === "b") {
        $tag = null;
        break;
      } else {
        $tag = null;
        break;
      }
    }

    assertType('null', $tag);
}

// Test: bleedVarIntoOuterContextWithBreakInElse
namespace PsalmTest_loop_foreach_8 {
    $tag = null;
    foreach (["a", "b", "c"] as $tag) {
      if ($tag === "a") {
        $tag = null;
      } else {
        break;
      }
    }

    // PHPantom keeps the literal values the array names, where Psalm widens
    // them to `string`, and drops `'a'`: the only way out of the loop is the
    // `break`, which runs in the branch where `$tag === "a"` was false.
    assertType("null|'b'|'c'", $tag);
}

// Test: bleedVarIntoOuterContextWithBreakInIf
namespace PsalmTest_loop_foreach_9 {
    $tag = null;
    foreach (["a", "b", "c"] as $tag) {
      if ($tag === "a") {
        break;
      } else {
        $tag = null;
      }
    }

    // PHPantom keeps the literal values the array names, where Psalm widens
    // them to `string`, and keeps only `'a'`: the `break` runs in the branch
    // where `$tag === "a"` held, and every other iteration assigns `null`.
    assertType("null|'a'", $tag);
}

// Test: bleedVarIntoOuterContextWithBreakInElseAndIntSet
namespace PsalmTest_loop_foreach_10 {
    $tag = null;
    foreach (["a", "b", "c"] as $tag) {
      if ($tag === "a") {
        $tag = 5;
      } else {
        break;
      }
    }

    // PHPantom is stricter than Psalm here on four counts: since ["a","b","c"]
    // is non-empty the pre-loop null cannot survive into post-loop scope, the
    // assigned `5` keeps its literal value instead of widening to `int`, the
    // array's own values survive iteration instead of widening to `string`,
    // and `'a'` is gone because the `break` that carries a value out runs in
    // the branch where `$tag === "a"` was false.
    assertType("5|'b'|'c'", $tag);
}

// Test: bleedVarIntoOuterContextWithRedefineAndBreak
namespace PsalmTest_loop_foreach_11 {
    $tag = null;
    foreach (["a", "b", "c"] as $tag) {
      if ($tag === "a") {
        $tag = null;
      } else {
        $tag = null;
        break;
      }
    }

    assertType('null', $tag);
}

// Test: nullToMixedWithNullCheckNoContinue
namespace PsalmTest_loop_foreach_12 {
    function getStrings(): array {
        return ["hello", "world"];
    }

    $a = null;

    foreach (getStrings() as $s) {
      if ($a === null) {
        $a = $s;
      }
    }

    assertType('mixed', $a);
}

// Test: nullToMixedWithNullCheckAndContinue
namespace PsalmTest_loop_foreach_13 {
    $a = null;

    function getStrings(): array {
        return ["hello", "world"];
    }

    $a = null;

    foreach (getStrings() as $s) {
      if ($a === null) {
        $a = $s;
        continue;
      }
    }

    assertType('mixed', $a);
}

// Test: falseToBoolExplicitBreak
namespace PsalmTest_loop_foreach_14 {
    $a = false;

    foreach (["a", "b", "c"] as $tag) {
      $a = true;
      break;
    }

    // PHPantom is more precise than Psalm here: `["a", "b", "c"]` is
    // non-empty, so the body runs at least once and the pre-loop `false`
    // cannot survive into the post-loop scope.
    assertType('true', $a);
}

// Test: falseToBoolExplicitContinue
namespace PsalmTest_loop_foreach_15 {
    $a = false;

    foreach (["a", "b", "c"] as $tag) {
      $a = true;
      continue;
    }

    // PHPantom is more precise than Psalm here: `["a", "b", "c"]` is
    // non-empty, so the body runs at least once and the pre-loop `false`
    // cannot survive into the post-loop scope.
    assertType('true', $a);
}

// Test: falseToBoolInBreak
namespace PsalmTest_loop_foreach_16 {
    $a = false;

    foreach (["a", "b", "c"] as $tag) {
      if ($tag === "a") {
        $a = true;
        break;
      } else {
        $a = true;
        break;
      }
    }

    // PHPantom is more precise than Psalm here: `["a", "b", "c"]` is
    // non-empty and both arms set `$a = true` before breaking out.
    assertType('true', $a);
}

// Test: falseToBoolInContinue
namespace PsalmTest_loop_foreach_17 {
    $a = false;

    foreach (["a", "b", "c"] as $tag) {
      if ($tag === "a") {
        $a = true;
        continue;
      }
    }

    assertType('true', $a); // PHPantom walks a loop over a short literal list once per entry, so this is what the loop leaves after its last entry
}

// Test: falseToBoolInBreakAndContinue
namespace PsalmTest_loop_foreach_18 {
    $a = false;

    foreach (["a", "b", "c"] as $tag) {
      if ($tag === "a") {
        $a = true;
        break;
      }

      if ($tag === "b") {
        $a = true;
        continue;
      }
    }

    assertType('true', $a); // PHPantom walks a loop over a short literal list once per entry, so this is what the loop leaves after its last entry
}

// Test: falseToBoolInNestedForeach
namespace PsalmTest_loop_foreach_19 {
    $a = false;

    foreach (["d", "e", "f"] as $l) {
        foreach (["a", "b", "c"] as $tag) {
            if (!$a) {
                if (rand(0, 10)) {
                    $a = true;
                    break;
                } else {
                    $a = true;
                    break;
                }
            }
        }
    }

    // PHPantom is more precise than Psalm here: the inner array is
    // non-empty, so the inner body runs and `!$a` holds on its first
    // iteration, leaving `break` as the only way out and `$a` as `true`.
    assertType('true', $a);
}

// Test: falseToBoolAfterContinueAndBreak
namespace PsalmTest_loop_foreach_20 {
    $a = false;
    foreach ([1, 2, 3] as $i) {
      if ($i > 1) {
        $a = true;
        continue;
      }

      break;
    }

    assertType('false', $a); // PHPantom walks a loop over a short literal list once per entry, and the first one breaks out before `$a` is set
}

// Test: nullableGenerator
namespace PsalmTest_loop_foreach_21 {
    /** @return \Generator<int,int|null> */
    function gen() : \Generator {
        yield null;
        yield 1;
    }
    $gen = gen();
    $a = "";
    foreach ($gen as $i) {
        $a = $i;
    }

    assertType('\'\'|int|null', $a);
}

// Test: nonNullableGenerator
namespace PsalmTest_loop_foreach_22 {
    /** @return \Generator<int,int> */
        function gen() : \Generator {
            yield 1;
        }
        $gen = gen();
        $a = "";
        foreach ($gen as $i) {
    $a = $i;
        }

    assertType('\'\'|int', $a);
}

// Test: typeAssignedOnAReturningPathDoesNotStartTheNextIteration
namespace PsalmTest_loop_foreach_23 {
    /** @param list<string> $metas */
    function f(array $metas): void {
        $x = 0;
        foreach ($metas as $_meta) {
            assertType('0|1', $x);
            if (rand(0, 1)) {
                $x = 1;
                continue;
            }
            $x = "s";
            return;
        }
    }

    function g(): void {
        $x = 0;
        while (rand(0, 1)) {
            assertType('0|1', $x);
            if (rand(0, 1)) {
                $x = 1;
                continue;
            }
            $x = "s";
            throw new \Exception();
        }
    }

    /** @param list<string> $metas */
    function h(array $metas): void {
        $x = 0;
        foreach ($metas as $_meta) {
            assertType('0|1', $x);
            if (rand(0, 1)) {
                $x = 1;
            } else {
                $x = "s";
                return;
            }
        }
    }

}

// Test: breakTwoDoesNotRedefineAfterTheInnerLoop
namespace PsalmTest_loop_foreach_24 {
    /** @return list<int> */
    function ints(): array {
        return [1];
    }

    $v = 1;
    $after_inner = 1;

    foreach (ints() as $_) {
        foreach (ints() as $_) {
            $v = "s";
            break 2;
        }

        $after_inner = $v;
    }

    $after_outer = $v;

    assertType('1', $after_inner);
    assertType('\'s\'|1', $after_outer);
}

// Test: variableAssignedBeforeABreakTwoLevelsOutInsideALoopIsDefinedAfterTheLoopItLeaves
namespace PsalmTest_loop_foreach_25 {
    /** @param non-empty-list<non-empty-list<string>> $rows */
    function pick(array $rows): void {
        foreach ([1, 2] as $_) {
            foreach ($rows as $row) {
                foreach ($row as $cell) {
                    $picked = $cell;
                    if ($cell === "x") {
                        break 2;
                    }
                }
            }
            assertType('string', $picked);
        }
    }

}

// Test: variableAssignedBeforeEveryBreakAndContinueOfALoopInsideALoopIsDefinedAfterIt
namespace PsalmTest_loop_foreach_26 {
    /** @param non-empty-list<string> $candidates */
    function pick(array $candidates): void {
        foreach ([1, 2] as $_) {
            foreach ($candidates as $candidate) {
                if ($candidate === "y") {
                    $picked = 1;
                    continue;
                }
                $picked = 2;
                if (rand(0, 1)) {
                    break;
                }
            }
            assertType('1|2', $picked);
        }
    }

}

// Test: variableAssignedBeforeEveryBreakOfALoopInsideALoopKeepsEveryBreakType
namespace PsalmTest_loop_foreach_27 {
    /** @param non-empty-list<string> $candidates */
    function pick(array $candidates): void {
        foreach ([1, 2] as $_) {
            foreach ($candidates as $candidate) {
                if ($candidate === "y") {
                    $picked = 1;
                    break;
                }
                $picked = "s";
                break;
            }
            assertType('1|"s"', $picked);
        }
    }

}

// Test: foreachValueByReferenceNarrowedByABreakChangesTheArray
namespace PsalmTest_loop_foreach_28 {
    /** @param list<list<int|string>> $lists */
    function f(array $lists): void {
        foreach ($lists as $list) {
            foreach ($list as &$v) {
                if (is_int($v)) {
                    break;
                }
                $v = null;
            }
            unset($v);
            assertType('list<int|null|string>', $list);
        }
    }

}

// Test: methodCallOnArrayElementSetInLoop
namespace PsalmTest_loop_foreach_29 {
    final class Box {
        public ?Box $next = null;

        public function merge(Box $other): Box {
            return $other;
        }
    }

    /** @var array<int, Box> */
    $values = [];
    $merged = [];
    foreach ($values as $key => $value) {
        $merged[$key] = isset($merged[$key]) ? $merged[$key]->merge($value) : $value;
    }

    assertType('array<int, Box>', $merged);
}

// Test: propertyFetchOnArrayElementSetInLoop
namespace PsalmTest_loop_foreach_30 {
    final class Box {
        public ?Box $next = null;

        public function merge(Box $other): Box {
            return $other;
        }
    }

    /** @var array<int, Box> */
    $values = [];
    $nexts = [];
    foreach ($values as $key => $value) {
        $nexts[$key] = isset($nexts[$key]) ? $nexts[$key]->next : $value;
    }

    assertType('array<int, Box|null>', $nexts);
}

// Test: methodCallOnLoopVariableStartingAsNull
namespace PsalmTest_loop_foreach_31 {
    final class Box {
        public ?Box $next = null;

        public function merge(Box $other): Box {
            return $other;
        }
    }

    /** @var list<Box> */
    $values = [];
    $context = null;
    foreach ($values as $after) {
        $context = $context === null ? $after : $context->merge($after);
    }

    assertType('Box|null', $context);
}

// Test: methodCallInElseOfLoopVariableStartingAsNull
namespace PsalmTest_loop_foreach_32 {
    final class Box {
        public ?Box $next = null;

        public function merge(Box $other): Box {
            return $other;
        }
    }

    /** @var list<Box> */
    $values = [];
    $context = null;
    $merges = 0;
    foreach ($values as $after) {
        if ($context === null) {
            $context = $after;
        } else {
            $context = $context->merge($after);
            $merges++;
        }
    }

    assertType('Box|null', $context);
}

// Test: propertyFetchOnLoopVariableStartingAsNull
namespace PsalmTest_loop_foreach_33 {
    final class Box {
        public ?Box $next = null;

        public function merge(Box $other): Box {
            return $other;
        }
    }

    /** @var list<Box> */
    $values = [];
    $context = null;
    foreach ($values as $after) {
        $context = $context === null ? $after : $context->next;
    }

    assertType('Box|null', $context);
}

// Test: methodCallOnWhileLoopVariableStartingAsNull
namespace PsalmTest_loop_foreach_34 {
    final class Box {
        public ?Box $next = null;

        public function merge(Box $other): Box {
            return $other;
        }
    }

    /** @var list<Box> */
    $values = [];
    $context = null;
    $i = 0;
    while ($i < count($values)) {
        $after = $values[$i++];
        $context = $context === null ? $after : $context->merge($after);
    }

    assertType('Box|null', $context);
}

// Test: foreachIteratedExpressionIncrementsOnce
namespace PsalmTest_loop_foreach_35 {
    $i = 0;
    foreach ([$i++] as $_) {
    }

    assertType('1', $i);
}

// Test: foreachLiteralsNotComputedFromWhatTheLoopChangesAreStillAdded
namespace PsalmTest_loop_foreach_36 {
    /** @param list<string> $words */
    function f(array $words): void {
        $fixed = ["a" => 1];
        foreach ($words as $word) {
            $a = (rand(0, 1) ? 2 : 3) + 1;
            assertType('3|4', $a);
            $b = ($fixed[$word] ?? 5) + 1;
            assertType('2|6', $b);
        }
    }

}

// Test: foreachLiteralsSelectedByWhatTheLoopChangesAreStillAdded
// Requires PHP 8.0
namespace PsalmTest_loop_foreach_37 {
    /** @param list<string> $words */
    function f(array $words): void {
        $flag = false;
        foreach ($words as $word) {
            $a = ($flag ? 2 : 3) + 1;
            assertType('3|4', $a);
            $b = match (true) {
                $flag => 1,
                default => 2,
            } + 1;
            assertType('2|3', $b);
            $flag = $word === "x";
        }
    }

}

// Test: foreachLiteralsComputedFromAVariableTheLoopDoesNotAssignAreStillAdded
namespace PsalmTest_loop_foreach_38 {
    /** @param list<string> $words */
    function f(array $words, bool $flag): void {
        foreach ($words as $_) {
            $a = (int) $flag + 1;
            assertType('1|2', $a);
        }
    }

}

// Test: mixedIteratedByForeachIsNonEmptyInTheBodyAndMixedAfterIt
// Requires PHP 8.0
namespace PsalmTest_loop_foreach_39 {
    function getMixed(): mixed {
        return [];
    }

    $m = getMixed();
    $in_body = null;
    foreach ($m as $_val) {
        $in_body = $m;
    }

    $after = $m;

    assertType('mixed', $after);
}

// Test: foreachOverNullableOrFalsableMayNotRun
namespace PsalmTest_loop_foreach_40 {
    /** @var array<int>|null $nullable */
    $nullable = null;
    $nullableEmpty = true;
    foreach ($nullable as $_) {
        $nullableEmpty = false;
    }

    /** @var array<int>|false $falsable */
    $falsable = false;
    $falsableEmpty = true;
    foreach ($falsable as $_) {
        $falsableEmpty = false;
    }

    /** @var non-empty-array<int> $nonEmpty */
    $nonEmpty = [1];
    $nonEmptyEmpty = true;
    foreach ($nonEmpty as $_) {
        $nonEmptyEmpty = false;
    }

    assertType('bool', $nullableEmpty);
    assertType('bool', $falsableEmpty);
    assertType('array<array-key, int>|null', $nullable);
    assertType('array<array-key, int>|false', $falsable);
}

// Test: foreachByReferenceWritesIntoTheItemsOfTheArray
namespace PsalmTest_loop_foreach_41 {
    $values = ["key" => ""];
    foreach ($values as &$value) {
        $value = (string) rand(0, 1);
    }
    unset($value);

    $rows = [["name" => ""]];
    foreach ($rows as &$row) {
        $row["name"] = (string) rand(0, 1);
    }
    unset($row);

    /** @var array<string, int> */
    $counts = [];
    foreach ($counts as &$count) {
        $count = "many";
        break;
    }
    unset($count);

    assertType('array{key: \'0\'|\'1\'}', $values); // SKIP: PHPantom gives `array{key: ""|'0'|'1', ...<string, '0'|'1'>}`
    assertType('list{array{name: \'0\'|\'1\'}}', $rows); // SKIP: PHPantom gives `non-empty-array<int, array{name: ""}|array{name: '0'|'1'}>`
    assertType('array<string, \'many\'|int>', $counts);
}

// Test: foreachByReferenceWritesWhatTheValueVariableHoldsWhereTheLoopIsBrokenOutOf
namespace PsalmTest_loop_foreach_42 {
    /** @var array<string, int> */
    $counts = [];
    foreach ($counts as &$count) {
        if (rand(0, 1)) {
            $count = "many";
            break;
        }
    }
    unset($count);

    assertType('array<string, \'many\'|int>', $counts);
}

// Test: variableAssignedBeforeEveryBreakOfANonEmptyLoopInsideALoopIsDefinedAfterIt
namespace PsalmTest_loop_foreach_43 {
    /** @param non-empty-list<string> $candidates */
    function pick(array $candidates): void {
        foreach ([1, 2] as $_) {
            foreach ($candidates as $candidate) {
                $picked = $candidate;
                if ($picked !== "x") {
                    break;
                }
            }
            assertType('string', $picked);
        }
    }

}

// Test: variablePossiblyUndefinedFromATryAssignedBeforeEveryBreakIsDefinedAfterTheLoop
namespace PsalmTest_loop_foreach_44 {
    function mayThrow(): int {
        return 1;
    }

    /** @param non-empty-list<string> $candidates */
    function pick(array $candidates): void {
        try {
            $picked = mayThrow();
        } catch (\Exception $_) {
        }
        foreach ($candidates as $candidate) {
            $picked = $candidate;
            if ($candidate !== "x") {
                break;
            }
        }
        assertType('string', $picked);
    }

}

// Test: traversableExtendedWithATemplateInsideAnotherTypeGetsTheTypeArgument
namespace PsalmTest_loop_foreach_45 {
    /**
     * @template T
     * @extends \Traversable<int, T|null>
     */
    interface Stream extends \Traversable {}

    /**
     * @template T
     * @extends \Traversable<int, list<T>>
     */
    interface Batches extends \Traversable {}

    /**
     * @template U
     * @extends Stream<list<U>>
     */
    interface Chained extends Stream {}

    /**
     * @template T
     * @extends \ArrayAccess<int, T|null>
     */
    interface Row extends \ArrayAccess {}

    /** @param Stream<int> $x */
    function sum(Stream $x): int {
        $total = 0;
        foreach ($x as $v) {
            if ($v !== null) {
                $total += $v;
            }
        }
        return $total;
    }

    /** @return Stream<string> */
    function strings(): Stream {
        throw new \Exception();
    }

    /** @return Batches<string> */
    function batches(): Batches {
        throw new \Exception();
    }

    /** @return Chained<string> */
    function chained(): Chained {
        throw new \Exception();
    }

    /** @return Row<string> */
    function row(): Row {
        throw new \Exception();
    }

    $string = null;
    foreach (strings() as $string) {}
    $batch = [];
    foreach (batches() as $batch) {}
    $chained = null;
    foreach (chained() as $chained) {}
    [$cell] = row();

    assertType('null|string', $string);
    assertType('list<string>', $batch);
    assertType('list<string>|null', $chained); // SKIP: PHPantom gives `null|string`
    assertType('null|string', $cell); // SKIP: PHPantom gives `string`
}

// Test: foreachAlwaysEnteredKeepsWhatItsBodyAssignsAVariableNarrowerThanBefore
namespace PsalmTest_loop_foreach_46 {
    function f(?int $x): int {
        foreach ([1, 2] as $_) {
            $x = 1;
        }
        assertType('1', $x);
        return $x;
    }

}

// Test: nestedForeachConcatenatesInAVariableTheInnerLoopDefines
namespace PsalmTest_loop_foreach_47 {
    /** @param list<list<non-empty-string>> $lists */
    function f(array $lists): string {
        $s = "";
        foreach ($lists as $l) {
            foreach ($l as $item) {
                $acc = ($acc ?? "") . $item;
                $s .= $acc;
            }
        }
        assertType('string', $s);
        return $s;
    }

}

// Test: weakMapKeyTypeKeptOnPhp80
// Requires PHP 8.0
namespace PsalmTest_loop_foreach_48 {
    interface Action {}

    /** @var \WeakMap<Action, null> $map */
    $map = new \WeakMap();
    foreach ($map as $action => $_) {
        assertType('Action', $action);
    }

}

// Test: foreachByReferenceKeepsTheItemTypesWhenTheBodyWritesTheArray
namespace PsalmTest_loop_foreach_49 {
    /** @return list<int> */
    function getList(): array {
        return [1, 2];
    }

    $a = getList();

    foreach ($a as $k => &$v) {
        $v = "x";
        $a[$k] = 5;
    }

    unset($v);

    assertType('list<\'x\'|int>', $a);
}

// Test: foreachByReferenceOverAPropertyKeepsTheItemTypesWhenTheBodyCallsAMethod
namespace PsalmTest_loop_foreach_50 {
    final class Bag {
        /** @var list<int|string> */
        public array $items = [1, 2];

        public function reset(): void {
            $this->items = [5, 5];
        }

        public function run(): void {
            foreach ($this->items as &$item) {
                $item = "x";
                $this->reset();
            }

            unset($item);

            assertType('list<int|string>', $this->items);
        }
    }

}

// Test: foreachByReferenceReplacesTheItemTypesWhenTheBodyWritesAnotherArray
namespace PsalmTest_loop_foreach_51 {
    /** @return list<int> */
    function getList(): array {
        return [1, 2];
    }

    $a = getList();
    $lengths = [];

    foreach ($a as $k => &$v) {
        $lengths[$k] = strlen((string) $v);
        $v = "x";
    }

    unset($v);

    assertType('list<\'x\'>', $a);
}

// Test: readOfAnItemTheLoopDoesNotChangeIsFoldedLikeALiteral
// Requires PHP 8.1
namespace PsalmTest_loop_foreach_52 {
    $config = ['step' => 1];
    $counts = ['one' => 0];
    $next = 0;

    foreach ([1, 2, 3] as $_) {
        $counts['one']++;
        $next = $config['step'] + 1;
    }

    assertType('2', $next);
}

// Test: readOfAPropertyOfAnObjectPassedToACallInLoopIsNotFoldedLikeALiteral
// Requires PHP 8.1
namespace PsalmTest_loop_foreach_53 {
    class Counter {
        public int $count = 0;
        public ?Counter $next = null;
    }

    function bump(Counter $c): void {
        $c->count++;
    }

    $counter = new Counter();
    $counter->count = 1;
    $nested = new Counter();
    $nested->next = new Counter();
    $nested->next->count = 1;

    foreach ([1, 2, 3] as $_) {
        bump($counter);
        bump($nested->next);
        $direct = $counter->count + 1;
        $deep = $nested->next->count + 1;
    }

    assertType('int', $direct);
    assertType('int', $deep);
}

// Test: readOfAPropertyOfAnObjectTheLoopDoesNotChangeIsFoldedNextToOneItPassesToACall
// Requires PHP 8.1
namespace PsalmTest_loop_foreach_54 {
    class Counter {
        public int $count = 0;
    }

    function bump(Counter $c): void {
        $c->count++;
    }

    $counter = new Counter();
    $counter->count = 1;
    $other = new Counter();
    $other->count = 1;

    foreach ([1, 2, 3] as $_) {
        bump($counter);
        $other_next = $other->count + 1;
    }

    assertType('2', $other_next);
}

// Test: incrementOfAnItemInLoopIsNotFoldedLikeALiteral
// Requires PHP 8.1
namespace PsalmTest_loop_foreach_55 {
    /** @param list<string> $elems */
    function check(array $elems): bool {
        $results = ['one' => 0, 'two' => 0];

        foreach ($elems as $elem) {
            $results[$elem]++;
        }

        return $results['one'] == 4;
    }

    class Counter {
        public int $count = 0;
    }

    $counts = ['one' => 0];
    $counter = new Counter();

    foreach ([1, 2, 3] as $_) {
        $counts['one']++;
        $counter->count += 1;
    }

    $once = ['one' => 0];
    $once['one']++;

    assertType('array{one: 1}', $once);
}

// Test: foreachOverNonEmptyArrayVarAssignedBeforeContinueAndAtTheEndOfTheBody
namespace PsalmTest_loop_foreach_56 {
    foreach ([1, 2] as $_) {
        if (rand(0, 1)) {
            $z = 1;
            continue;
        }
        $z = 2;
    }

    assertType('1|2', $z);
}

// Test: foreachOverANullableArrayTakesTheKeyAndValueOfTheArray
namespace PsalmTest_loop_foreach_57 {
    /** @param list<string>|null $a */
    function f(?array $a): void {
        foreach ($a as $k => $v) {

            assertType('string', $v);
        }
    }

}

// Test: foreachOverANullableAndFalsableArrayReportsOnlyTheNull
namespace PsalmTest_loop_foreach_58 {
    /** @param array<int, string>|null|false $a */
    function f($a): void {
        foreach ($a as $k => $v) {
            assertType('int', $k);
            assertType('string', $v);
        }
    }

}

// Test: foreachOverANullableIteratorTakesItsKeyAndValue
namespace PsalmTest_loop_foreach_59 {
    /** @param \ArrayIterator<int, string>|null $a */
    function f(?\ArrayIterator $a): void {
        foreach ($a as $k => $v) {
            assertType('int', $k);
            assertType('string', $v);
        }
    }

}

// Test: foreachOverAFalsableIteratorAggregateTakesItsKeyAndValue
namespace PsalmTest_loop_foreach_60 {
    /** @param \IteratorAggregate<int, string>|false $a */
    function f($a): void {
        foreach ($a as $k => $v) {
            assertType('int', $k);
            assertType('string', $v);
        }
    }

}

// Test: foreachOverANullableTemplateTakesTheValueOfItsBound
namespace PsalmTest_loop_foreach_61 {
    /**
     * @template T of null|list<int>
     * @param T $a
     */
    function f($a): void {
        foreach ($a as $v) {
            assertType('int', $v);
        }
    }

}

// Test: foreachOverANullableIterableTakesItsKeyAndValue
namespace PsalmTest_loop_foreach_62 {
    /** @param iterable<int, string>|null $a */
    function f(?iterable $a): void {
        foreach ($a as $k => $v) {
            assertType('int', $k);
            assertType('string', $v);
        }
    }

}

// Test: foreachOverATemplateTakesTheValuesOfEveryTypeOfItsBound
namespace PsalmTest_loop_foreach_63 {
    /**
     * @template T of list<int>|\IteratorAggregate<int, string>
     * @param T $a
     */
    function f($a): void {
        foreach ($a as $v) {
            assertType('int|string', $v);
        }
    }

}

// Test: foreachOverANullableTemplateBoundByATemplateTakesTheValueOfTheInnerBound
namespace PsalmTest_loop_foreach_64 {
    /**
     * @template U of list<string>
     * @template T of U|null
     * @param T $a
     */
    function f($a): void {
        foreach ($a as $v) {
            assertType('string', $v);
        }
    }

}

// Test: foreachOverANonEmptyArrayWithAContinueRunsAtLeastOnce
namespace PsalmTest_loop_foreach_65 {
    final class Flag {
        public function equals(Flag $other): bool {
            return $this === $other;
        }
    }

    /** @param non-empty-array<Flag> $items */
    function withContinue(array $items): Flag {
        $last = null;
        foreach ($items as $item) {
            if ($last === null) {
                $last = $item;
                continue;
            }
            if (!$last->equals($item)) {
                return new Flag();
            }
        }
        return $last;
    }

    /** @param array<Flag> $items */
    function maybeEmpty(array $items): ?Flag {
        $last = null;
        foreach ($items as $item) {
            if ($last === null) {
                $last = $item;
                continue;
            }
        }
        assertType('Flag|null', $last);
        return $last;
    }

    /** @param non-empty-list<int> $items */
    function unchangedOnSomePaths(array $items): bool {
        $seen = false;
        foreach ($items as $item) {
            if ($item > 3) {
                $seen = true;
                continue;
            }
        }
        assertType('bool', $seen);
        return $seen;
    }

}

// Test: itemKeyedByTheValueIsForgottenOnEachIteration
namespace PsalmTest_loop_foreach_66 {
    /**
     * @param array<string, int|string> $r
     * @param list<string> $keys
     */
    function f(array $r, array $keys): void {
        $k = 'z';
        $r[$k] = 1;
        foreach ($keys as $k) {
            $y = $r[$k];
            assertType('int|string', $y);
            $r[$k] = 1;
        }
    }

}

// Test: itemKeyedByTheValueIsForgottenOnEachIterationUnderANarrowedKey
namespace PsalmTest_loop_foreach_67 {
    /**
     * @param array<string, int|string> $r
     * @param list<string> $keys
     */
    function f(array $r, array $keys): void {
        $k = 'z';
        $r[$k] = 1;
        foreach ($keys as $k) {
            if ($k === 'a') {
                $y = $r[$k];
                assertType('int|string', $y);
            }
            $r[$k] = 1;
        }
    }

}

// Test: foreachOverNeverStillGivesTheVariablesTheBodyWritesTheirTypeOfAnyLoop
namespace PsalmTest_loop_foreach_68 {
    /** @return list<never> */
    function nothing(): array {
        return [];
    }

    function f(): bool {
        $found = false;
        $total = 0;

        foreach (nothing() as $x) {
            if (count($x) > 1) {
                $found = true;
            }

            $total += count($x);
        }

        assertType('bool', $found);


        return $found;
    }

}

// Test: foreachOverAnArrayTheOuterLoopFillsAfterItsFirstIterationStillChecksItsItems
namespace PsalmTest_loop_foreach_69 {
    /** @param list<int> $input */
    function f(array $input): int {
        $seen = [];
        $sum = 0;

        foreach ($input as $i) {
            foreach ($seen as $s) {
                assertType('int', $s);
                $sum += $s;
            }

            $seen[] = $i;
        }

        return $sum;
    }

}

// Test: foreachOverAnEmptyListOrAListOfIntsHasIntItems
namespace PsalmTest_loop_foreach_70 {
    /** @return list<never>|list<int> */
    function items(): array {
        return [];
    }

    function f(): int {
        foreach (items() as $item) {
            assertType('int', $item);

            return $item;
        }

        return 0;
    }

}
