# Prime Photos — experimental Blood native desktop spike

Isolated feasibility experiment, not a replacement for the Rust/Rune app. It
does not use Amazon Photos, credentials, the current Prime Photos configuration,
the original photo contents or network transport.

## Toolchain

Pin: Blood 0.0.30, official release
https://github.com/anomalyco/blood/releases/tag/v0.0.30, commit
`c28f09053cb2fdabfd3bd6ee6aa8222ad3614309`. The workspace pins the compiler and
the dependency lock pins the 11 official UI packages at this exact commit with
content hashes. This is the actual GPU-native `pkg/ui` and `ui.app` toolkit,
not blood-web or a browser wrapper. The Linux x86_64 compiler archive is
`blood-0.0.30-linux-x86_64.tar.gz`; its official SHA-256, verified before use:
`634709a5df3dcea0b6922ad6d48c426cfe92987f1457c4a13e678ab4915cf1ab`.
Verify the appropriate platform archive against the official release notes
before installing. The release is pre-alpha; upstream explicitly warns that
its crypto/TLS bindings are not audited for production use.

Run the following from this directory after installing the pinned compiler
and platform dependencies. Package fetch downloads the locked official source
packages; subsequent checks/builds need no network.

```sh
blood pkg fetch
blood --frozen check
blood --frozen lint
blood --frozen test --engine native
mkdir -p target
blood --frozen build prime_cli.main -o target/prime-scan
python3 smoke.py target/prime-scan
blood --frozen build prime_desktop.main -o target/prime-desktop
```

Unix commands are shown; on Windows use a native shell and an `.exe` suffix.
The CLI reads only the directory listing of its single explicit folder argument.
The desktop app takes the same argument and displays the folder, photo count,
unreadable directory count and an expandable list of the first 100 detected
photos. On macOS, interactive native UI testing must follow the existing repo
Tart VM policy (see `docs/dev/VM_TESTING.md` at repo root); the source here
does not adapt the existing Rust launch harness. Do not start a host window.
The automated headless layout fixture needs no window or user input.

Platform requirements from the pinned
[Blood UI README](https://github.com/anomalyco/blood/blob/v0.0.30/pkg/ui/README.md):
macOS Xcode Command Line Tools 16.3+, and on Apple Silicon Apple Clang 17+ or
upstream Clang 18+. Linux requires Clang 19+, Vulkan driver, wgpu-native v29,
and the Wayland/XCB/xkbcommon/FreeType/HarfBuzz/Fontconfig development libraries
for an actual native window. A minimal headless build is possible without
those renderer libraries. Windows support is experimental upstream;
Win32/Direct3D 12/DirectWrite. None of the three platform window/GPU paths
is verified here.

## Implemented and tested

- The 28-element case-insensitive extension policy in `src/folders.rs`
  (standard + RAW, no XMP or videos). As in Rust, the scanner classifies by
  extension, not by inspecting the image contents.
- Recursive, read-only collection of regular image paths; skips symbolic links
  and non-files, reports unavailable directories. Unlike the Rust traversal
  order, this spike sorts the results to make the preview deterministic.
- An actual `ui.app.run` entrypoint and a headless native layout test that
  checks the summary and toggles the file list.
- A CLI smoke creates two valid 1x1 PNGs, a sidecar, a directory with a photo
  extension and a symlink (where supported); it runs the native scanner,
  asserts both image paths, and checks all original fixture hashes are
  unchanged.

## Measurements and verification (Linux x86_64 cloud)

Blood 0.0.30, authenticated Debian Clang 19.1.7/lld extracted into temporary
directories. No system toolchain installation or repository CI change.

| Item | Result |
| --- | --- |
| Compiler type/ownership check | passed |
| Lint | 0 findings |
| Native tests (including headless UI scene) | 4/4 passed |
| Native CLI actual PNG smoke | passed |
| Native CLI binary | 174,232 bytes |
| Native desktop binary (no GPU renderer) | 1,258,048 bytes |
| CLI build | 4.2 s, warmed compiler store |
| Desktop initial build of same UI | 40.3 s (first native backend compilation) |
| Desktop rebuild after workspace entrypoint refactor | 6.4 s, warmed compiler store |
| Final native test suite | 5.4 s, warmed compiler store |

The desktop binary is a genuine linked native Linux ELF, not a WebView. The
headless scene fixture uses the toolkit's `Window.headless` and `OutlineText`
and verifies layout/state only, not raster output or a functioning display
backend. We did **not** open a visible native window or claim screenshot,
GPU, macOS, or Windows verification.

The original Rust source is unchanged (31,339 lines across `src/` at
`bdd3cc0`, including inline tests). The experimental implementation is
160 Blood lines including its native tests (plus manifests, lock and a short
Python smoke). This is **not** a like-for-like size or compile-time comparison;
the original Rust build was not timed.

## What remains before a genuine port

The only covered production behavior is the local scan/filter slice. The
preview is not a production backup utility. The CLI has a line-based output
format and the scan retains a complete path list in memory; robust arbitrary
OS filenames, bounded streaming, file-dialog interaction, watcher/watermark
parity and performance need separate work. There is intentionally no upload,
sign-in/webview, credential storage, content hashing/dedup/SQLite persistence,
durable queue, conflict handling, account sync, tray/notifications,
start-at-login/single-instance handling, translations/theme integration,
production app assets, packaging, signing, or real account/network tests.

A full port should be considered only after verifying these gaps, the upstream
native desktop stack on the three product platforms (especially Apple Silicon),
and stable, audited transport/credential primitives. Keep the existing app and
release pipeline in place regardless of this experiment.
