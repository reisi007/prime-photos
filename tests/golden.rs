//! Checked-in golden-baseline gate for the Rune live-fixture matrix (Linux).
//!
//! The matrix is single-sourced in `scripts/ui-fixture-matrix.sh` (parsed
//! at runtime by the `matrix` submodule, and cross-checked against the fixture's
//! `const SCENES` array in `src/rune_backup_live/live_fixture.rs`); the
//! capture script sources the same fragment. It replicates
//! `scripts/capture-rune-ui-review.sh` exactly: every
//! `--rune-backup-live-fixture` capture at `--scale 1`, German locale
//! (`LC_ALL=de_DE.UTF-8`), one PNG per scene x theme x size.
//! Baselines live in `tests/golden/<name>.png` and are compared pixel-wise
//! (Hex semantics: a pixel differs when any RGBA channel moves by more than
//! 12; at most 1/500 = 0.2% of pixels may differ).
//!
//! Modes:
//! - Compare (default, CI): every matrix entry must have a baseline. A
//!   missing baseline, a size change, a decode error, or drift beyond the
//!   tolerance fails and copies the fresh render to
//!   `target/golden-actual/<name>.png` for inspection (uploaded by CI).
//!   A render failure (spawn error, nonzero exit, missing/empty output) is
//!   always a failure -- this test has no skip path, so a missing renderer
//!   can never pass vacuously. With `PRIME_REQUIRE_RENDERER=1` (set by CI)
//!   the test additionally fails unless `VK_ICD_FILENAMES` names a Lavapipe
//!   ICD (contains `lvp`).
//! - Update (local re-baseline only, never in CI):
//!   `PRIME_UPDATE_GOLDENS=1 VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json cargo test --locked --features rune-ui-spike --test golden -- --nocapture`
//!   renders into the temp renders dir first and copies each successful
//!   render into `tests/golden/` (a failed render therefore never destroys
//!   the existing baseline), then prints the written baselines.
//!   Guard: update mode refuses to run unless this is a Linux build **and**
//!   `VK_ICD_FILENAMES` contains `lvp` (Lavapipe), so a macOS/Metal or
//!   other-font run cannot silently produce baselines Linux CI would
//!   reject. `PRIME_ALLOW_ANY_RENDERER=1` overrides the Lavapipe half of
//!   the guard and prints a loud warning when used. CI additionally pins
//!   `PRIME_UPDATE_GOLDENS`/`PRIME_ALLOW_ANY_RENDERER` to `"0"` in the step
//!   env (which wins over `$GITHUB_ENV` poisoning from earlier steps), and
//!   this test itself refuses update mode combined with
//!   `PRIME_REQUIRE_RENDERER=1`.
//!
//! About-scene masking (compare only): the About view prints build-stamped
//! text -- `Version: <crate version> (<git short hash>)` from `build.rs`
//! and the copyright year -- which changes at almost every commit by
//! design. The version and copyright text rows are filled (zeroed) in both
//! baseline and fresh render before diffing, the same freeze treatment as
//! any other nondeterministic content; everything else on the About page
//! (title, buttons, layout) stays fully gated. Update mode always writes
//! the real, unmasked render.
//!
//! The file set in `tests/golden/*.png` must equal the matrix exactly; an
//! orphan or missing file fails with both sides listed. All failures are
//! collected and reported together so one run shows every drift. Stale
//! outputs cannot leak into a verdict: each render target is removed
//! before spawning, and `target/golden-actual/` is cleared at test start.
//!
//! Without `--features rune-ui-spike` the real gate is compiled out; a
//! loud stub test then runs instead (and passes) so the absence is visible
//! locally. In a plain `cargo test` run the stub's `eprintln` is captured
//! (it needs `--nocapture` to show) -- the always-visible signal is the
//! test name `golden_gate_compiled_out_without_feature` itself. The
//! gating CI job always passes the feature.

// The submodule lives beside the baselines in `tests/golden/`; the
// explicit path also keeps Cargo from discovering it as its own target.
#[cfg(feature = "rune-ui-spike")]
#[path = "golden/matrix.rs"]
mod matrix;

#[cfg(feature = "rune-ui-spike")]
mod gate {
    use super::matrix::{self, Entry};
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// Per-channel delta tolerated between renderers for blending / glyph
    /// coverage differences (Hex default).
    const CHANNEL_TOLERANCE: u8 = 12;

    /// At most `1 / MISMATCH_DIVISOR` (0.2%) of pixels may exceed the tolerance.
    const MISMATCH_DIVISOR: usize = 500;

    /// Pixel rects `(x0, y0, x1, y1)` (exclusive ends) zeroed in both images
    /// before an About comparison. Measured on both themes of the
    /// 1400x900 About baseline (identical rows/cols): the version line
    /// occupies rows 437..=449, cols 741..=886; the copyright line rows
    /// 565..=575, cols 752..=875. The rects pad those rows by ~6 px and
    /// span the full text-block width (700..930) with slack for a longer
    /// version string. Only the About scene is captured at 1400x900.
    const ABOUT_MASK_RECTS: [(u32, u32, u32, u32); 2] =
        [(700, 431, 930, 456), (700, 560, 930, 581)];

    fn env_is_one(name: &str) -> bool {
        std::env::var(name).is_ok_and(|value| value == "1")
    }

    /// True when `VK_ICD_FILENAMES` names a Lavapipe (software Vulkan) ICD.
    fn vk_icd_is_lavapipe() -> bool {
        std::env::var("VK_ICD_FILENAMES").is_ok_and(|value| value.contains("lvp"))
    }

    /// Render one matrix entry to `out` via the test binary. Any failure is
    /// an `Err` carrying the exit status and captured stdout/stderr. A
    /// stale file at `out` is removed first so a failed render can never
    /// be mistaken for a fresh one by the metadata check below.
    fn render(entry: &Entry, out: &Path) -> Result<(), String> {
        match std::fs::remove_file(out) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "cannot remove stale render output {}: {error}",
                    out.display()
                ));
            }
        }
        let bin = env!("CARGO_BIN_EXE_prime-photos");
        let mut argv: Vec<String> = entry.args.clone();
        argv.push("--scale".to_owned());
        argv.push("1".to_owned());
        argv.push("--snap".to_owned());
        argv.push(out.to_string_lossy().into_owned());

        let output = Command::new(bin)
            .args(&argv)
            .env("LC_ALL", "de_DE.UTF-8")
            .output()
            .map_err(|error| format!("spawn of {bin} failed: {error}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            return Err(format!(
                "{bin} {} exited with {} ({} bytes stdout, {} bytes stderr)\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
                argv.join(" "),
                output.status,
                output.stdout.len(),
                output.stderr.len(),
            ));
        }
        match std::fs::metadata(out) {
            Ok(metadata) if metadata.is_file() && metadata.len() > 0 => Ok(()),
            Ok(metadata) => Err(format!(
                "render output {} is not a non-empty file ({} bytes)\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
                out.display(),
                metadata.len(),
            )),
            Err(error) => Err(format!(
                "render output {} missing after successful exit: {error}\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
                out.display(),
            )),
        }
    }

    fn copy_actual(rendered: &Path, actual_dir: &Path, name: &str) -> PathBuf {
        let actual_path = actual_dir.join(format!("{name}.png"));
        if let Some(parent) = actual_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::copy(rendered, &actual_path) {
            Ok(_) => actual_path,
            Err(error) => {
                eprintln!("could not copy actual render for {name}: {error}");
                actual_path
            }
        }
    }

    /// Zero the build-stamped About text lines (see `ABOUT_MASK_RECTS`).
    fn apply_about_mask(image: &mut image::RgbaImage) {
        let (width, height) = image.dimensions();
        for &(x0, y0, x1, y1) in &ABOUT_MASK_RECTS {
            for y in y0..y1.min(height) {
                for x in x0..x1.min(width) {
                    image.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
                }
            }
        }
    }

    /// Compare one fresh render against its checked-in baseline.
    fn compare(
        entry: &Entry,
        rendered: &Path,
        golden: &Path,
        actual_dir: &Path,
    ) -> Result<(), String> {
        if !golden.exists() {
            let actual_path = copy_actual(rendered, actual_dir, &entry.name);
            return Err(format!(
                "{}: missing baseline {}; actual render at {} (never auto-created; \
                 re-baseline locally with PRIME_UPDATE_GOLDENS=1)",
                entry.name,
                golden.display(),
                actual_path.display(),
            ));
        }
        let mut expected = match image::open(golden) {
            Ok(opened) => opened.to_rgba8(),
            Err(error) => {
                let actual_path = copy_actual(rendered, actual_dir, &entry.name);
                return Err(format!(
                    "{}: cannot decode baseline {}: {error}; actual render at {}",
                    entry.name,
                    golden.display(),
                    actual_path.display(),
                ));
            }
        };
        let mut actual = match image::open(rendered) {
            Ok(opened) => opened.to_rgba8(),
            Err(error) => {
                let actual_path = copy_actual(rendered, actual_dir, &entry.name);
                return Err(format!(
                    "{}: cannot decode fresh render {}: {error}; raw render at {}",
                    entry.name,
                    rendered.display(),
                    actual_path.display(),
                ));
            }
        };
        if expected.dimensions() != actual.dimensions() {
            let actual_path = copy_actual(rendered, actual_dir, &entry.name);
            let (expected_w, expected_h) = expected.dimensions();
            let (actual_w, actual_h) = actual.dimensions();
            return Err(format!(
                "{}: size changed ({expected_w}x{expected_h} -> {actual_w}x{actual_h}); actual render at {}",
                entry.name,
                actual_path.display(),
            ));
        }
        if entry.name.starts_with("live-about-") {
            apply_about_mask(&mut expected);
            apply_about_mask(&mut actual);
        }
        let differing = actual
            .as_raw()
            .chunks_exact(4)
            .zip(expected.as_raw().chunks_exact(4))
            .filter(|(a, b)| {
                a.iter()
                    .zip(b.iter())
                    .any(|(x, y)| x.abs_diff(*y) > CHANNEL_TOLERANCE)
            })
            .count();
        let (width, height) = actual.dimensions();
        let limit = (width as usize * height as usize) / MISMATCH_DIVISOR;
        if differing > limit {
            let actual_path = copy_actual(rendered, actual_dir, &entry.name);
            return Err(format!(
                "{}: {differing} pixels differ from baseline (limit {limit} = {width}x{height}/{MISMATCH_DIVISOR}); actual render at {}",
                entry.name,
                actual_path.display(),
            ));
        }
        Ok(())
    }

    pub(super) fn run() {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let golden_dir = manifest.join("tests").join("golden");
        let renders_dir = manifest.join("target").join("golden-renders");
        let actual_dir = manifest.join("target").join("golden-actual");
        let update = env_is_one("PRIME_UPDATE_GOLDENS");
        let require_renderer = env_is_one("PRIME_REQUIRE_RENDERER");
        let require_note = if require_renderer {
            " [PRIME_REQUIRE_RENDERER=1: rendering must be available, no skip]"
        } else {
            ""
        };

        if update {
            if require_renderer {
                panic!(
                    "PRIME_UPDATE_GOLDENS=1 refused in the gating configuration: \
                     update mode must never coincide with PRIME_REQUIRE_RENDERER=1 \
                     (CI pins both switches in the step env; an update here would \
                     skip the comparison and pass vacuously)"
                );
            }
            let allow_any = env_is_one("PRIME_ALLOW_ANY_RENDERER");
            if allow_any {
                eprintln!(
                    "WARNING: PRIME_ALLOW_ANY_RENDERER=1 -- bypassing the Lavapipe \
                     requirement for golden updates; baselines produced may not \
                     match the Linux CI gate"
                );
            }
            if !cfg!(target_os = "linux") || !(vk_icd_is_lavapipe() || allow_any) {
                panic!(
                    "PRIME_UPDATE_GOLDENS=1 refused: golden baselines may only be \
                     written on Linux with a Lavapipe renderer \
                     (VK_ICD_FILENAMES containing \"lvp\"), or with the explicit \
                     PRIME_ALLOW_ANY_RENDERER=1 override. Current environment: \
                     target_os={}, VK_ICD_FILENAMES={:?}",
                    std::env::consts::OS,
                    std::env::var("VK_ICD_FILENAMES").unwrap_or_default(),
                );
            }
        }

        let mut failures: Vec<String> = Vec::new();
        let mut written: Vec<String> = Vec::new();

        if require_renderer && !vk_icd_is_lavapipe() {
            failures.push(
                "PRIME_REQUIRE_RENDERER=1 but VK_ICD_FILENAMES is unset or does not \
                 name a Lavapipe ICD (contains \"lvp\"); refusing to pass without \
                 the gated renderer"
                    .to_owned(),
            );
        }

        let bin = env!("CARGO_BIN_EXE_prime-photos");
        if !Path::new(bin).is_file() {
            failures.push(format!(
                "prime-photos binary not found at {bin}{require_note}"
            ));
        }
        // Clear stale actuals so a later CI artifact upload can never
        // contain renders from an earlier run.
        match std::fs::remove_dir_all(&actual_dir) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => failures.push(format!(
                "cannot clear stale actuals in {}: {error}",
                actual_dir.display()
            )),
        }
        for dir in [&golden_dir, &renders_dir, &actual_dir] {
            if let Err(error) = std::fs::create_dir_all(dir) {
                failures.push(format!("cannot create {}: {error}", dir.display()));
            }
        }

        let entries = match matrix::matrix(&manifest) {
            Ok(entries) => Some(entries),
            Err(mut matrix_failures) => {
                failures.append(&mut matrix_failures);
                None
            }
        };
        if let Some(entries) = &entries {
            for entry in entries {
                // Both modes render into the temp renders dir first. In
                // update mode the render is copied into `golden_dir` only
                // after it succeeded, so a failed render can never destroy
                // the existing baseline it was meant to replace.
                let destination = renders_dir.join(format!("{}.png", entry.name));
                if let Err(error) = render(entry, &destination) {
                    failures.push(format!(
                        "{}: render failed{require_note}: {error}",
                        entry.name
                    ));
                    continue;
                }
                if update {
                    let target = golden_dir.join(format!("{}.png", entry.name));
                    match std::fs::copy(&destination, &target) {
                        Ok(_) => written.push(format!("{}.png", entry.name)),
                        Err(error) => failures.push(format!(
                            "{}: cannot copy rendered baseline to {}: {error}",
                            entry.name,
                            target.display()
                        )),
                    }
                } else {
                    let golden = golden_dir.join(format!("{}.png", entry.name));
                    if let Err(error) = compare(entry, &destination, &golden, &actual_dir) {
                        failures.push(error);
                    }
                }
            }

            // Coverage: the baseline file set must equal the matrix exactly.
            let expected: BTreeSet<String> = entries
                .iter()
                .map(|entry| format!("{}.png", entry.name))
                .collect();
            match std::fs::read_dir(&golden_dir) {
                Ok(read_dir) => {
                    let mut on_disk: BTreeSet<String> = BTreeSet::new();
                    for item in read_dir {
                        match item {
                            Ok(item) => {
                                let name = item.file_name().to_string_lossy().into_owned();
                                if name.ends_with(".png") {
                                    on_disk.insert(name);
                                }
                            }
                            Err(error) => {
                                failures.push(format!(
                                    "cannot read entry in {}: {error}",
                                    golden_dir.display()
                                ));
                            }
                        }
                    }
                    let missing: Vec<&String> = expected.difference(&on_disk).collect();
                    let orphans: Vec<&String> = on_disk.difference(&expected).collect();
                    if !missing.is_empty() || !orphans.is_empty() {
                        let missing_text: Vec<&str> =
                            missing.iter().map(|name| name.as_str()).collect();
                        let orphan_text: Vec<&str> =
                            orphans.iter().map(|name| name.as_str()).collect();
                        failures.push(format!(
                            "golden coverage mismatch in {}: matrix entries without baseline: [{}]; \
                             baseline files without matrix entry: [{}] \
                             (matrix has {} entries, directory has {} PNGs)",
                            golden_dir.display(),
                            missing_text.join(", "),
                            orphan_text.join(", "),
                            expected.len(),
                            on_disk.len(),
                        ));
                    }
                }
                Err(error) => {
                    failures.push(format!(
                        "cannot read golden directory {}: {error}",
                        golden_dir.display()
                    ));
                }
            }
        }

        if update {
            println!(
                "PRIME_UPDATE_GOLDENS=1: wrote {} baseline(s) into {}:",
                written.len(),
                golden_dir.display()
            );
            for name in &written {
                println!("  {name}");
            }
        }

        assert!(
            failures.is_empty(),
            "golden gate failed with {} failure(s):\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}

#[cfg(feature = "rune-ui-spike")]
#[test]
fn golden_gate() {
    gate::run();
}

#[cfg(not(feature = "rune-ui-spike"))]
#[test]
fn golden_gate_compiled_out_without_feature() {
    eprintln!(
        "WARNING: the golden gate is compiled out in this build (feature \
         `rune-ui-spike` is off); no pixel comparison ran. The gating CI job \
         runs `cargo test --locked --features rune-ui-spike --test golden`."
    );
}
