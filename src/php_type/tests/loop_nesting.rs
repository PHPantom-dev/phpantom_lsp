use super::*;

fn grow(now: &str, before: &str, entered: &str, folding: Folding) -> Option<PhpType> {
    PhpType::parse(now).fold_loop_growth(&PhpType::parse(before), &PhpType::parse(entered), folding)
}

#[test]
fn arrays_nested_too_deep_fold_into_one_that_holds_itself() {
    let now = "0|array{array{array{array{array{array{array{0}}}}}}}";
    let folded = grow(now, "0", "0", Folding::Entry).expect("seven levels fold");
    assert_eq!(folded.to_string(), "0|__recursive<array{0|__recursion}>");
    assert!(PhpType::parse(now).is_subtype_of(&folded));

    // The loop's own exit spells the first level out.
    let left = grow(now, "0", "0", Folding::Exit).expect("seven levels fold");
    assert_eq!(
        left.to_string(),
        "0|array{0|__recursive<array{0|__recursion}>}"
    );
}

#[test]
fn arrays_that_stopped_growing_keep_their_levels() {
    let deep = "array{array{array{array{array{array{array{int}}}}}}}";
    assert_eq!(grow(deep, deep, "0", Folding::Entry), None);
    assert_eq!(
        grow("0|array{array{0}}", "0|array{0}", "0", Folding::Entry),
        None
    );
    // Nested arrays of different kinds are a structure, not a repetition.
    let structure = "array{a: array{b: array{c: array{d: array{e: array{f: array{g: 1}}}}}}}";
    assert_eq!(grow(structure, "array{}", "array{}", Folding::Entry), None);
}

#[test]
fn arrays_that_hold_each_other_fold_together() {
    let now = "0|array{0|array{0}|array{k: 0}}|array{k: 0|array{0}|array{k: 0}}";
    let folded = grow(now, "0|array{0}|array{k: 0}", "0", Folding::Entry).expect("they fold");
    assert!(PhpType::parse(now).is_subtype_of(&folded), "{folded}");
    for wrapped in ["array{%}", "array{k: %}"] {
        let next = PhpType::parse(&wrapped.replace('%', &folded.to_string()));
        assert!(next.is_subtype_of(&folded), "{next} is not in {folded}");
    }
}

#[test]
fn many_kinds_holding_each_other_fold_into_a_plain_array() {
    let kinds = ["a", "b", "c", "d"];
    let before = format!("0|{}", kinds.map(|k| format!("array{{{k}: 0}}")).join("|"));
    let now = format!(
        "0|{}",
        kinds.map(|k| format!("array{{{k}: {before}}}")).join("|")
    );
    let folded = grow(&now, &before, "0", Folding::Entry).expect("they fold");
    assert_eq!(folded.to_string(), "0|array");
}
