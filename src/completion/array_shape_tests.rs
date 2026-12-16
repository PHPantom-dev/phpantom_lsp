use super::*;

#[test]
fn test_detect_single_quote_empty() {
    // $config['
    let content = "<?php\n$config['";
    let pos = Position {
        line: 1,
        character: 9,
    };
    let ctx = detect_array_key_context(content, pos).unwrap();
    assert_eq!(
        ctx.subject,
        ArrayKeySubject::Variable("$config".to_string())
    );
    assert_eq!(ctx.partial_key, "");
    assert_eq!(ctx.quote_char, Some('\''));
    assert_eq!(ctx.key_start_col, 9);
    assert!(ctx.prefix_keys.is_empty());
}

#[test]
fn test_detect_single_quote_partial() {
    // $config['na
    let content = "<?php\n$config['na";
    let pos = Position {
        line: 1,
        character: 11,
    };
    let ctx = detect_array_key_context(content, pos).unwrap();
    assert_eq!(
        ctx.subject,
        ArrayKeySubject::Variable("$config".to_string())
    );
    assert_eq!(ctx.partial_key, "na");
    assert_eq!(ctx.quote_char, Some('\''));
    assert_eq!(ctx.key_start_col, 9);
    assert!(ctx.prefix_keys.is_empty());
}

#[test]
fn test_detect_double_quote_empty() {
    let content = "<?php\n$config[\"";
    let pos = Position {
        line: 1,
        character: 9,
    };
    let ctx = detect_array_key_context(content, pos).unwrap();
    assert_eq!(
        ctx.subject,
        ArrayKeySubject::Variable("$config".to_string())
    );
    assert_eq!(ctx.partial_key, "");
    assert_eq!(ctx.quote_char, Some('"'));
    assert_eq!(ctx.key_start_col, 9);
    assert!(ctx.prefix_keys.is_empty());
}

#[test]
fn test_detect_bracket_only() {
    // $config[
    let content = "<?php\n$config[";
    let pos = Position {
        line: 1,
        character: 8,
    };
    let ctx = detect_array_key_context(content, pos).unwrap();
    assert_eq!(
        ctx.subject,
        ArrayKeySubject::Variable("$config".to_string())
    );
    assert_eq!(ctx.partial_key, "");
    assert_eq!(ctx.quote_char, None);
    assert_eq!(ctx.key_start_col, 8);
    assert!(ctx.prefix_keys.is_empty());
}

#[test]
fn test_no_context_without_bracket() {
    let content = "<?php\n$config";
    let pos = Position {
        line: 1,
        character: 7,
    };
    assert!(detect_array_key_context(content, pos).is_none());
}

#[test]
fn test_no_context_without_variable() {
    let content = "<?php\nfoo['";
    let pos = Position {
        line: 1,
        character: 5,
    };
    assert!(detect_array_key_context(content, pos).is_none());
}

#[test]
fn test_detect_chained_single_key() {
    // $response['meta'][
    let content = "<?php\n$response['meta'][";
    let pos = Position {
        line: 1,
        character: 18,
    };
    let ctx = detect_array_key_context(content, pos).unwrap();
    assert_eq!(
        ctx.subject,
        ArrayKeySubject::Variable("$response".to_string())
    );
    assert_eq!(ctx.partial_key, "");
    assert_eq!(ctx.quote_char, None);
    assert_eq!(ctx.prefix_keys, vec!["meta"]);
}

#[test]
fn test_detect_chained_single_key_with_quote() {
    // $response['meta']['
    let content = "<?php\n$response['meta']['";
    let pos = Position {
        line: 1,
        character: 19,
    };
    let ctx = detect_array_key_context(content, pos).unwrap();
    assert_eq!(
        ctx.subject,
        ArrayKeySubject::Variable("$response".to_string())
    );
    assert_eq!(ctx.partial_key, "");
    assert_eq!(ctx.quote_char, Some('\''));
    assert_eq!(ctx.prefix_keys, vec!["meta"]);
}

#[test]
fn test_detect_chained_two_keys() {
    // $data['a']['b'][
    let content = "<?php\n$data['a']['b'][";
    let pos = Position {
        line: 1,
        character: 16,
    };
    let ctx = detect_array_key_context(content, pos).unwrap();
    assert_eq!(ctx.subject, ArrayKeySubject::Variable("$data".to_string()));
    assert_eq!(ctx.prefix_keys, vec!["a", "b"]);
}

#[test]
fn test_detect_autoclosed_bracket() {
    // $config[] — cursor between [ and ]
    let content = "<?php\n$config[]";
    let pos = Position {
        line: 1,
        character: 8,
    };
    let ctx = detect_array_key_context(content, pos).unwrap();
    assert_eq!(
        ctx.subject,
        ArrayKeySubject::Variable("$config".to_string())
    );
    assert_eq!(ctx.partial_key, "");
    assert_eq!(ctx.quote_char, None);
    assert_eq!(ctx.key_start_col, 8);
}

#[test]
fn test_detect_autoclosed_quote_bracket() {
    // $config[''] — cursor between the two quotes
    let content = "<?php\n$config['']";
    let pos = Position {
        line: 1,
        character: 9,
    };
    let ctx = detect_array_key_context(content, pos).unwrap();
    assert_eq!(
        ctx.subject,
        ArrayKeySubject::Variable("$config".to_string())
    );
    assert_eq!(ctx.partial_key, "");
    assert_eq!(ctx.quote_char, Some('\''));
    assert_eq!(ctx.key_start_col, 9);
}

fn subject_at_end(line: &str) -> Option<ArrayKeySubject> {
    let content = format!("<?php\n{line}");
    let pos = Position {
        line: 1,
        character: line.encode_utf16().count() as u32,
    };
    detect_array_key_context(&content, pos).map(|ctx| ctx.subject)
}

#[test]
fn test_detect_expression_subjects() {
    for line in [
        "foo()[",
        "foo()['na",
        "(new Foo())->bar()[\"",
        "$this->prop['",
        "Foo::$bar['",
        "Foo::BAR['",
        "$rows[0]['",
        "foo()['a']['",
    ] {
        assert_eq!(
            subject_at_end(line),
            Some(ArrayKeySubject::Expression),
            "{line}"
        );
    }
}

#[test]
fn test_no_context_for_array_literals_and_attributes() {
    for line in ["return ['", "$a = ['", "foo(['", "#[", "fn() => ['"] {
        assert_eq!(subject_at_end(line), None, "{line}");
    }
}

#[test]
fn test_after_array_access_skips_what_is_written_of_the_access() {
    assert_eq!(after_array_access("", None), "");
    assert_eq!(after_array_access("];", None), ";");
    assert_eq!(after_array_access("'];", Some('\'')), ";");
    assert_eq!(after_array_access("me']);", Some('\'')), ");");
    assert_eq!(after_array_access("\n}", Some('\'')), "\n}");
}
