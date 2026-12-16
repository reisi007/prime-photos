//! Fixture-matrix parsing for the golden gate in `tests/golden.rs`.
//!
//! Split out of `golden.rs` so the gate file stays under the repository's
//! 500-line ceiling for maintained Rust files. This module owns the
//! runtime parsing of `scripts/ui-fixture-matrix.sh` (the single source
//! of the capture matrix) and the cross-check of `UI_SCENES` against the
//! fixture's `const SCENES` array; `golden.rs` drives rendering,
//! comparison and coverage from the entries built here.

use std::path::Path;

pub struct Entry {
    /// Capture name without extension, e.g. `live-mixed-light-1400x900`.
    pub name: String,
    /// Arguments before `--scale 1 --snap <path>`, mirroring the capture
    /// script's `capture_png` invocation order.
    pub args: Vec<String>,
}

fn entry(scene: &str, theme: &str, size: &str) -> Entry {
    Entry {
        name: format!("live-{scene}-{theme}-{size}"),
        args: vec![
            "--rune-backup-live-fixture".to_owned(),
            "--scene".to_owned(),
            scene.to_owned(),
            "--theme".to_owned(),
            theme.to_owned(),
            "--size".to_owned(),
            size.to_owned(),
        ],
    }
}

/// The fixture matrix, parsed from `scripts/ui-fixture-matrix.sh`.
struct Matrix {
    themes: Vec<String>,
    scenes: Vec<String>,
    extra_size_scenes: Vec<String>,
    extra_sizes: Vec<String>,
    base_size: String,
}

/// Strip one pair of surrounding single or double quotes, if present.
fn strip_surrounding_quotes(token: &str) -> &str {
    let bytes = token.as_bytes();
    if bytes.len() >= 2
        && ((bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\''))
    {
        &token[1..token.len() - 1]
    } else {
        token
    }
}

fn unique_matrix_line<'a>(
    content: &'a str,
    var: &str,
    expected: &str,
    path: &Path,
    failures: &mut Vec<String>,
) -> Option<&'a str> {
    let prefix = format!("{var}=");
    let mut definitions = content.lines().filter(|line| line.starts_with(&prefix));
    let Some(line) = definitions.next() else {
        failures.push(format!(
            "{}: missing expected variable {var} (`{expected}` line)",
            path.display()
        ));
        return None;
    };
    if definitions.next().is_some() {
        failures.push(format!(
            "{}: duplicate definitions for {var} (expected exactly one `{expected}` line)",
            path.display()
        ));
        return None;
    }
    Some(line)
}

/// Parse one `NAME=(token token ...)` line from the matrix fragment.
/// A missing or malformed variable is a collected failure naming the
/// file and the expected variable -- never a silent fallback.
fn parse_matrix_array(
    content: &str,
    var: &str,
    path: &Path,
    failures: &mut Vec<String>,
) -> Option<Vec<String>> {
    let expected = format!("{var}=(...)");
    let Some(line) = unique_matrix_line(content, var, &expected, path, failures) else {
        return None;
    };
    let prefix = format!("{var}=(");
    if !line.starts_with(&prefix) {
        failures.push(format!(
            "{}: malformed {var} definition `{line}` (expected array form `{expected}`)",
            path.display()
        ));
        return None;
    }
    let (Some(open), Some(close)) = (line.find('('), line.rfind(')')) else {
        failures.push(format!(
            "{}: malformed {var} definition `{line}` (expected `{expected}`)",
            path.display()
        ));
        return None;
    };
    if close <= open {
        failures.push(format!(
            "{}: malformed {var} definition `{line}` (expected `{expected}`)",
            path.display()
        ));
        return None;
    }
    let tokens: Vec<String> = line[open + 1..close]
        .split_whitespace()
        .map(|token| strip_surrounding_quotes(token).to_owned())
        .collect();
    if tokens.is_empty() {
        failures.push(format!(
            "{}: malformed {var} definition `{line}` (empty token list)",
            path.display()
        ));
        return None;
    }
    Some(tokens)
}

/// Parse one `NAME=value` line from the matrix fragment (value trimmed,
/// surrounding quotes stripped). Missing/empty is a collected failure.
fn parse_matrix_scalar(
    content: &str,
    var: &str,
    path: &Path,
    failures: &mut Vec<String>,
) -> Option<String> {
    let prefix = format!("{var}=");
    let expected = format!("{var}=value");
    let Some(line) = unique_matrix_line(content, var, &expected, path, failures) else {
        return None;
    };
    let raw_value = line[prefix.len()..].trim();
    if raw_value.starts_with('(') {
        failures.push(format!(
            "{}: malformed {var} definition `{line}` (expected scalar `{expected}`, not array form)",
            path.display()
        ));
        return None;
    }
    let value = strip_surrounding_quotes(raw_value);
    if value.is_empty() {
        failures.push(format!(
            "{}: malformed {var} definition `{line}` (empty value)",
            path.display()
        ));
        return None;
    }
    Some(value.to_owned())
}

/// Extract, in order, the first string literal of each `("<name>",`
/// entry of the fixture's `const SCENES` array. Finding none means the
/// fixture structure changed -- a loud failure, not a silent skip.
fn fixture_scene_names(path: &Path, failures: &mut Vec<String>) -> Option<Vec<String>> {
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) => {
            failures.push(format!(
                "{}: cannot read fixture scenes for the UI_SCENES cross-check: {error}",
                path.display()
            ));
            return None;
        }
    };
    let Some(start) = content.find("const SCENES") else {
        failures.push(format!(
            "{}: no `const SCENES` array found; cannot cross-check UI_SCENES",
            path.display()
        ));
        return None;
    };
    let rest = &content[start..];
    let (Some(open), Some(close)) = (rest.find('['), rest.find("];")) else {
        failures.push(format!(
            "{}: malformed `const SCENES` array (no closing `];`); cannot cross-check UI_SCENES",
            path.display()
        ));
        return None;
    };
    if close <= open {
        failures.push(format!(
            "{}: malformed `const SCENES` array; cannot cross-check UI_SCENES",
            path.display()
        ));
        return None;
    }
    let segment = &rest[open..close];
    let mut names = Vec::new();
    let mut search_from = 0;
    while let Some(rel) = segment[search_from..].find("(\"") {
        let name_start = search_from + rel + 2;
        let Some(rel_end) = segment[name_start..].find('"') else {
            break;
        };
        names.push(segment[name_start..name_start + rel_end].to_owned());
        search_from = name_start + rel_end + 1;
    }
    if names.is_empty() {
        failures.push(format!(
            "{}: extracted no scene names from `const SCENES` (structure changed?); cannot cross-check UI_SCENES",
            path.display()
        ));
        return None;
    }
    Some(names)
}

/// The capture matrix (18 captures with the current fragment), built
/// with the same loops as `capture_all` in
/// `scripts/capture-rune-ui-review.sh`. The matrix is READ and PARSED
/// from `scripts/ui-fixture-matrix.sh` at runtime (no hard-coded copy,
/// no fallback defaults), and `UI_SCENES` is cross-checked
/// order-sensitively against the fixture's `const SCENES` scenes.
/// Any missing/malformed variable or mismatch is a collected failure.
pub fn matrix(manifest: &Path) -> Result<Vec<Entry>, Vec<String>> {
    let mut failures: Vec<String> = Vec::new();
    let matrix_path = manifest.join("scripts").join("ui-fixture-matrix.sh");
    let content = match std::fs::read_to_string(&matrix_path) {
        Ok(content) => content,
        Err(error) => {
            failures.push(format!(
                "{}: cannot read fixture matrix (expected variables UI_THEMES, \
                 UI_SCENES, UI_EXTRA_SIZE_SCENES, UI_EXTRA_SIZES, UI_BASE_SIZE): {error}",
                matrix_path.display()
            ));
            return Err(failures);
        }
    };
    let themes = parse_matrix_array(&content, "UI_THEMES", &matrix_path, &mut failures);
    let scenes = parse_matrix_array(&content, "UI_SCENES", &matrix_path, &mut failures);
    let extra_size_scenes = parse_matrix_array(
        &content,
        "UI_EXTRA_SIZE_SCENES",
        &matrix_path,
        &mut failures,
    );
    let extra_sizes = parse_matrix_array(&content, "UI_EXTRA_SIZES", &matrix_path, &mut failures);
    let base_size = parse_matrix_scalar(&content, "UI_BASE_SIZE", &matrix_path, &mut failures);

    let fixture_path = manifest
        .join("src")
        .join("rune_backup_live")
        .join("live_fixture.rs");
    let fixture_scenes = fixture_scene_names(&fixture_path, &mut failures);
    if let (Some(fixture_scenes), Some(scenes)) = (&fixture_scenes, &scenes) {
        if fixture_scenes != scenes {
            failures.push(format!(
                "fixture scene mismatch: UI_SCENES in {} is {scenes:?} but \
                 `const SCENES` in {} is {fixture_scenes:?} (order matters)",
                matrix_path.display(),
                fixture_path.display()
            ));
        }
    }

    let (Some(themes), Some(scenes), Some(extra_size_scenes), Some(extra_sizes), Some(base_size)) =
        (themes, scenes, extra_size_scenes, extra_sizes, base_size)
    else {
        return Err(failures);
    };
    if !failures.is_empty() {
        return Err(failures);
    }
    let matrix = Matrix {
        themes,
        scenes,
        extra_size_scenes,
        extra_sizes,
        base_size,
    };
    let mut entries = Vec::new();
    for theme in &matrix.themes {
        for scene in &matrix.scenes {
            entries.push(entry(scene, theme, &matrix.base_size));
        }
        for scene in &matrix.extra_size_scenes {
            for size in &matrix.extra_sizes {
                entries.push(entry(scene, theme, size));
            }
        }
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::{parse_matrix_array, parse_matrix_scalar};
    use std::path::Path;

    const MATRIX_PATH: &str = "scripts/ui-fixture-matrix.sh";

    #[test]
    fn parse_matrix_array_rejects_duplicate_definitions() {
        let content = "UI_SCENES=(alpha)\nUI_SCENES=(beta)\n";
        let mut failures = Vec::new();

        let parsed =
            parse_matrix_array(content, "UI_SCENES", Path::new(MATRIX_PATH), &mut failures);

        assert!(parsed.is_none());
        assert_eq!(failures.len(), 1);
        assert!(failures[0].contains(MATRIX_PATH));
        assert!(failures[0].contains("UI_SCENES"));
        assert!(failures[0].contains("duplicate definitions"));
    }

    #[test]
    fn parse_matrix_array_rejects_cross_form_duplicate_definitions() {
        let content = "UI_SCENES=(mixed)\nUI_SCENES=empty\n";
        let mut failures = Vec::new();

        let parsed =
            parse_matrix_array(content, "UI_SCENES", Path::new(MATRIX_PATH), &mut failures);

        assert!(parsed.is_none());
        assert_eq!(failures.len(), 1);
        assert!(failures[0].contains(MATRIX_PATH));
        assert!(failures[0].contains("UI_SCENES"));
        assert!(failures[0].contains("duplicate definitions"));
    }

    #[test]
    fn parse_matrix_array_rejects_scalar_definition() {
        let mut failures = Vec::new();

        let parsed = parse_matrix_array(
            "UI_SCENES=empty\n",
            "UI_SCENES",
            Path::new(MATRIX_PATH),
            &mut failures,
        );

        assert!(parsed.is_none());
        assert_eq!(failures.len(), 1);
        assert!(failures[0].contains(MATRIX_PATH));
        assert!(failures[0].contains("UI_SCENES"));
        assert!(failures[0].contains("malformed"));
        assert!(failures[0].contains("array form"));
    }

    #[test]
    fn parse_matrix_scalar_rejects_duplicate_definitions() {
        let content = "UI_BASE_SIZE=1400x900\nUI_BASE_SIZE=1600x1000\n";
        let mut failures = Vec::new();

        let parsed = parse_matrix_scalar(
            content,
            "UI_BASE_SIZE",
            Path::new(MATRIX_PATH),
            &mut failures,
        );

        assert!(parsed.is_none());
        assert_eq!(failures.len(), 1);
        assert!(failures[0].contains(MATRIX_PATH));
        assert!(failures[0].contains("UI_BASE_SIZE"));
        assert!(failures[0].contains("duplicate definitions"));
    }

    #[test]
    fn parse_matrix_scalar_rejects_array_definition() {
        let mut failures = Vec::new();

        let parsed = parse_matrix_scalar(
            "UI_BASE_SIZE=(1400x900)\n",
            "UI_BASE_SIZE",
            Path::new(MATRIX_PATH),
            &mut failures,
        );

        assert!(parsed.is_none());
        assert_eq!(failures.len(), 1);
        assert!(failures[0].contains(MATRIX_PATH));
        assert!(failures[0].contains("UI_BASE_SIZE"));
        assert!(failures[0].contains("not array form"));
    }

    #[test]
    fn parse_matrix_parsers_accept_single_active_definition() {
        let mut failures = Vec::new();
        let array = parse_matrix_array(
            "# UI_SCENES=(ignored)\nUI_SCENES=(alpha beta)\n",
            "UI_SCENES",
            Path::new(MATRIX_PATH),
            &mut failures,
        );
        let scalar = parse_matrix_scalar(
            "# UI_BASE_SIZE=ignored\nUI_BASE_SIZE='1400x900'\n",
            "UI_BASE_SIZE",
            Path::new(MATRIX_PATH),
            &mut failures,
        );

        assert_eq!(array, Some(vec!["alpha".to_owned(), "beta".to_owned()]));
        assert_eq!(scalar.as_deref(), Some("1400x900"));
        assert!(failures.is_empty());
    }
}
