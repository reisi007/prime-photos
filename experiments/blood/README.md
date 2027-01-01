# Prime Photos — experimental native Blood desktop port

Isolated native desktop port of the local planning and settings workflow, not
yet a replacement for the Rust/Rune backup app. It does not access Amazon
Photos, credentials, the existing Prime Photos configuration, photo contents,
or network transport.

## Toolchain

Pin: Blood 0.0.30, official release
https://github.com/anomalyco/blood/releases/tag/v0.0.30, commit
`c28f09053cb2fdabfd3bd6ee6aa8222ad3614309`. The workspace pins the compiler and
the dependency lock pins the 12 official UI packages at this exact commit with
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
The desktop app accepts an optional folder argument to prefill the path. It
provides backup-target management, settings, and about pages, an explicit
manual scan, a persistent one-time selection, and a pause control. Files are
not uploaded. The state resides in the platform state directory, under
`prime-photos-blood-experiment/state.json`; existing Rust settings remain
untouched. The native picker falls back to typed paths when unsupported. On macOS, interactive native UI testing must follow the existing repo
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

## Feature parity checklist

| Original workflow | Native Blood experiment |
| --- | --- |
| Multiple backup targets | Add/remove/enable, persistent local settings |
| Folder selection | Native file-picker abstraction; manual path fallback |
| Recursive scan | Read-only extension policy, sorted results, bounded retained paths, explicit incomplete scan |
| Manual/all-target scan and pause | Implemented; enabled targets respected, overlapping paths listed once |
| One-time selection | Durable local plan; append distinct paths, explicit clear, never claims an upload |
| Dedup and conflict policy | Settings saved; no remote dedup or conflict processing |
| Language and local navigation | DE/EN, Backups, Settings, About |
| State safety | Private isolated atomic replacement; invalid/externally changed state rejects edits |
| Amazon sign-in, actual upload, remote account sync | Not implemented |
| Credential/keychain and authenticated transport | Not implemented; Blood is pre-alpha, crypto/TLS unaudited |
| File watcher, background upload, tray, notifications, start at login | Not implemented |
| Single instance, theme/assets, native packaging/signing | Not implemented |
| Real platform window/picker/rendering | Not verified; Linux picker is unsupported upstream; headless tests only |

The synchronous scans and optimistic state-change detection are not a
production background scheduler or a multi-instance lock. Scope is limited to
local planning; no real photo or account data is required for verification.
The original Rust application and release pipeline remain the supported path.
This branch must not replace the production backup app until transport,
credentials, queue processing, background operation and platform tests exist.

## Verified on Linux x86_64

- Blood 0.0.30 release archive checksum matched; 12 locked dependencies verified.
- Frozen compiler check and lint (0 findings) passed.
- 15/15 native tests passed, including filesystem state persistence, queue,
  file-picker memory fixture and headless native layout.
- Native CLI smoke passed on synthetic PNGs (originals unchanged).
- Native CLI ELF: 176,160 bytes; native desktop ELF: 1,453,568 bytes.
- Desktop window, actual display backend, macOS and Windows not verified.
