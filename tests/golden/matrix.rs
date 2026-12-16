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

/// Parse one `NAME=(token token ...)` line from the matrix fragment.
/// A missing or malformed variable is a collected failure naming the
/// file and the expected variable -- never a silent fallback.
fn parse_matrix_array(
    content: &str,
    var: &str,
    path: &Path,
    failures: &mut Vec<String>,
) -> Option<Vec<String>> {
    let prefix = format!("{var}=(");
    let Some(line) = content.lines().find(|line| line.starts_with(&prefix)) else {
        failures.push(format!(
            "{}: missing expected variable {var} (`{var}=(...)` line)",
            path.display()
        ));
        return None;
    };
    let (Some(open), Some(close)) = (line.find('('), line.rfind(')')) else {
        failures.push(format!(
            "{}: malformed {var} definition `{line}` (expected `{var}=(...)`)",
            path.display()
        ));
        return None;
    };
    if close <= open {
        failures.push(format!(
            "{}: malformed {var} definition `{line}` (expected `{var}=(...)`)",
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
    let Some(line) = content.lines().find(|line| line.starts_with(&prefix)) else {
        failures.push(format!(
            "{}: missing expected variable {var} (`{var}=value` line)",
            path.display()
        ));
        return None;
    };
    let value = strip_surrounding_quotes(line[prefix.len()..].trim());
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
