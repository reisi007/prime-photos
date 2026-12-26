use super::{
    parse_matrix_array, parse_matrix_scalar, safe_matrix_value, trim_shell_hspace,
    validate_matrix_fragment,
};
use std::path::Path;
use tear_pbt::prelude::*;

const MATRIX_PATH: &str = "scripts/ui-fixture-matrix.sh";
const DUPLICATE: &str = "duplicate definitions";

fn assert_error<T>(
    content: &str,
    var: &str,
    expected: &str,
    parser: fn(&str, &str, &Path, &mut Vec<String>) -> Option<T>,
) {
    let mut failures = Vec::new();
    assert!(parser(content, var, Path::new(MATRIX_PATH), &mut failures).is_none());
    for needle in [MATRIX_PATH, var, expected] {
        assert!(failures[0].contains(needle));
    }
}

fn assert_array_error(content: &str, expected: &str) {
    assert_error(content, "UI_SCENES", expected, parse_matrix_array);
}

fn assert_scalar_error(content: &str, expected: &str) {
    assert_error(content, "UI_BASE_SIZE", expected, parse_matrix_scalar);
}

fn assert_invalid_fragment(content: &str) {
    let mut failures = Vec::new();
    assert!(!validate_matrix_fragment(
        content,
        Path::new(MATRIX_PATH),
        &mut failures
    ));
    assert!(!failures.is_empty() && failures[0].contains(MATRIX_PATH));
}

fn assert_invalid_fragment_for(content: &str, var: &str) {
    let mut failures = Vec::new();
    assert!(!validate_matrix_fragment(
        content,
        Path::new(MATRIX_PATH),
        &mut failures
    ));
    assert!(failures[0].contains(MATRIX_PATH));
    assert!(failures[0].contains(var));
}

#[test]
fn parse_matrix_array_rejects_duplicate_definitions() {
    assert_array_error("UI_SCENES=(alpha)\nUI_SCENES=(beta)\n", DUPLICATE);
}

#[test]
fn parse_matrix_array_rejects_cross_form_duplicate_definitions() {
    assert_array_error("UI_SCENES=(mixed)\nUI_SCENES=empty\n", DUPLICATE);
}

#[test]
fn parse_matrix_array_rejects_scalar_definition() {
    assert_array_error("UI_SCENES=empty\n", "array form");
}

#[test]
fn parse_matrix_array_rejects_indented_assignments() {
    for content in [
        "UI_SCENES=(mixed)\n UI_SCENES=empty\n",
        "\tUI_SCENES=empty\n",
    ] {
        assert_array_error(content, "column 0");
    }
}

#[test]
fn matrix_rejects_crlf_and_unicode_array_whitespace() {
    assert_invalid_fragment_for("UI_SCENES=(alpha beta)\r\n", "UI_SCENES");
    assert_invalid_fragment_for("UI_SCENES=(alpha\u{00a0}beta)\n", "UI_SCENES");
    assert_invalid_fragment_for("UI_SCENES=(alpha)\u{00a0}\n", "UI_SCENES");
    assert_invalid_fragment("\t\r\n");

    assert_array_error("UI_SCENES=(alpha beta)\r\n", "trailing text");
    assert_array_error("UI_SCENES=(alpha\u{00a0}beta)\n", "invalid token");
    assert_array_error("UI_SCENES=(alpha)\u{00a0}\n", "trailing text");
}

#[test]
fn parse_matrix_array_accepts_ascii_space_and_tab_separators() {
    for separator in [' ', '\t'] {
        let content = format!("UI_SCENES=(alpha{separator}beta)\n");
        let mut failures = Vec::new();

        assert_eq!(
            parse_matrix_array(&content, "UI_SCENES", Path::new(MATRIX_PATH), &mut failures),
            Some(vec!["alpha".to_owned(), "beta".to_owned()])
        );
        assert!(validate_matrix_fragment(
            &content,
            Path::new(MATRIX_PATH),
            &mut failures
        ));
        assert!(failures.is_empty());
    }
}

#[test]
fn parsers_reject_shell_commands_and_trailing_array_text() {
    for content in [
        "UI_SCENES=(mixed)\n UI_SCENES=empty\n",
        "export UI_SCENES=empty\n",
        "echo unsafe\n",
    ] {
        assert_invalid_fragment(content);
    }
    assert_array_error("UI_SCENES=(mixed); UI_SCENES=empty\n", "trailing text");
}

#[test]
fn parse_matrix_scalar_rejects_duplicate_definitions() {
    assert_scalar_error("UI_BASE_SIZE=1400x900\nUI_BASE_SIZE=1600x1000\n", DUPLICATE);
}

#[test]
fn parse_matrix_scalar_rejects_array_definition() {
    assert_scalar_error("UI_BASE_SIZE=(1400x900)\n", "not array form");
}

#[test]
fn parse_matrix_parsers_accept_single_active_definition() {
    let mut failures = Vec::new();
    let array = parse_matrix_array(
        "# UI_SCENES=(ignored)\n  # UI_SCENES=also-ignored\nUI_SCENES=(alpha beta)\n",
        "UI_SCENES",
        Path::new(MATRIX_PATH),
        &mut failures,
    );
    let scalar = parse_matrix_scalar(
        "# UI_BASE_SIZE=ignored\n\t# UI_BASE_SIZE=also-ignored\nUI_BASE_SIZE='1400x900'\n",
        "UI_BASE_SIZE",
        Path::new(MATRIX_PATH),
        &mut failures,
    );

    assert_eq!(array, Some(vec!["alpha".to_owned(), "beta".to_owned()]));
    assert_eq!(scalar.as_deref(), Some("1400x900"));
    assert!(failures.is_empty());
    assert!(validate_matrix_fragment(
        "# ignored\n \t# UI_SCENES=(ignored)\nUI_SCENES=(alpha beta)\n",
        Path::new(MATRIX_PATH),
        &mut failures
    ));
}

#[test]
fn backslash_ended_comments_do_not_hide_following_assignments() {
    for content in [
        "# harmless \\\nUI_SCENES=(alpha beta)\n",
        "# harmless \\\r\nUI_SCENES=(alpha beta)\n",
    ] {
        let mut failures = Vec::new();

        assert!(validate_matrix_fragment(
            content,
            Path::new(MATRIX_PATH),
            &mut failures
        ));
        assert_eq!(
            parse_matrix_array(content, "UI_SCENES", Path::new(MATRIX_PATH), &mut failures),
            Some(vec!["alpha".to_owned(), "beta".to_owned()])
        );
        assert!(failures.is_empty());
    }
}

#[tear_pbt::test(runs = 100)]
fn scene_array_suffix_is_only_accepted_when_whitespace() {
    property(gens::ascii_printable().max_len(16), |_cx, suffix| {
        let content = format!("UI_SCENES=(alpha){suffix}\n");
        let mut failures = Vec::new();
        let accepted = validate_matrix_fragment(&content, Path::new(MATRIX_PATH), &mut failures);

        prop_assert_eq!(accepted, trim_shell_hspace(&suffix).is_empty());
    })
    .check();
}

#[tear_pbt::test(runs = 100)]
fn scene_array_separator_matches_shell_whitespace() {
    property(gens::char(), |_cx, separator| {
        let content = format!("UI_SCENES=(alpha{separator}beta)\n");
        let mut failures = Vec::new();
        let accepted = validate_matrix_fragment(&content, Path::new(MATRIX_PATH), &mut failures);

        // Only space/tab separate tokens. A safe token character (the
        // counterexample 'a' from the 2026-12-26 CI flake) does not
        // separate either: it becomes part of the single accepted scene
        // token `alpha<separator>beta`. Anything else is rejected.
        let expected_tokens = if matches!(separator, ' ' | '\t') {
            Some(vec!["alpha".to_owned(), "beta".to_owned()])
        } else if safe_matrix_value(&separator.to_string()) {
            Some(vec![format!("alpha{separator}beta")])
        } else {
            None
        };
        prop_assert_eq!(accepted, expected_tokens.is_some());

        let mut failures = Vec::new();
        let parsed =
            parse_matrix_array(&content, "UI_SCENES", Path::new(MATRIX_PATH), &mut failures);
        prop_assert_eq!(parsed, expected_tokens);
    })
    .example('\u{00a0}')
    .example('a')
    .example(' ')
    .example('\t')
    .check();
}
