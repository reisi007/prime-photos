# Prime Photos — experimental native Blood desktop port

Isolated native desktop port of the local planning and settings workflow, not
yet a replacement for the Rust/Rune backup app. It does not access Amazon
Photos, credentials, the existing Prime Photos configuration,
or network transport. Explicitly selected local photos may be read to compute a content identity.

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
| Recursive scan | Read-only photo extension policy (also photo portion of mixed targets), sorted results, bounded retained paths, explicit incomplete scan |
| Manual/all-target scan and pause | Implemented; enabled targets respected, overlapping paths listed once |
| One-time selection | Durable local plan; append distinct paths, explicit clear, never claims an upload |
| Dedup and conflict policy | Settings saved; no remote dedup or conflict processing |
| Language and local navigation | DE/EN, Backups, Settings, About |
| State safety | Private isolated atomic replacement; invalid/externally changed state rejects edits |
| Amazon sign-in, actual upload, remote account sync | Not implemented |
| Credential/keychain and authenticated transport | Not implemented; Blood is pre-alpha, crypto/TLS unaudited |
| File watcher and local background preparation | Explicit opt-in local watcher, durable journal; no remote transport |
| Background upload, tray, start at login | Not implemented; opt-in **local preparation** notifications only |
| Single instance | Isolated native process lock; second instance exits (no focus IPC) |
| Theme/assets, native packaging/signing | Light/dark and preserved System fallback; isolated macOS bundle script, real platform build/signing unverified |
| Real platform window/picker/rendering | Not verified; Linux picker is unsupported upstream; headless tests only |

The synchronous scans and optimistic state-change detection are not a
production background upload scheduler. The experiment has its own single-instance lock. Scope is limited to
local planning; no real photo or account data is required for verification.
See [the current feature parity and documented limits](PARITY.md) for the concrete replacement gate.
The original Rust application and release pipeline remain the supported path.
This branch must not replace the production backup app until transport,
credentials, queue processing, background operation and platform tests exist.

## Verified on Linux x86_64

- Blood 0.0.30 release archive checksum matched; 23 locked dependencies verified.
- Frozen compiler check and lint (0 findings) passed.
- 61/61 native tests passed, including filesystem state persistence, queue,
  file-picker memory fixture and headless native layout.
- Native CLI smoke passed on synthetic PNGs (originals unchanged).
- Native CLI ELF: 215,448 bytes; current native desktop ELF: 7,768,504 bytes.
- Desktop window, actual display backend, macOS and Windows not verified.

## Next backup slice: provider separation and TLS composition

`core/transfer.blood` defines an explicit single-step transfer plan that consumes
only the abstract `BackupProvider` service. Synthetic tests distinguish stored,
already present, definite pre-send failure, conflict, definitive rejection, and
uncertain outcomes. Only a definite pre-send failure can get the one deferred
retry; uncertain results are not blindly submitted again. This is a domain
fixture, not yet a durable transfer journal or a live upload adapter.

`transport_fixture` is a separate, test-only workspace package with no executable
entrypoint and no network capability. Application-like helpers depend only on
`crypto.Crypto` and `tls.Tls`, and the test's composition root chooses the
pinned official AWS-LC-backed providers. The fixture uses synthetic keys and
an in-memory TLS exchange, not a real account or even a socket. The production
CLI and desktop packages have no dependency on AWS-LC in this experiment.

For an eventual authorized backup provider, keep the same pattern: use the
abstract services in the domain/client module and choose the provider in one
composition root. After the native Blood crypto/TLS backend has actually been
audited and the upgrade tested, replace those providers, remove the AWS-LC
manifest dependencies, refresh the lockfile and rebuild. Blood's AWS-LC wrapper
itself is still unaudited; the underlying AWS-LC library is audited. See
[Blood 0.0.30 cryptography and TLS](https://github.com/anomalyco/blood/blob/v0.0.30/README.md#cryptography-and-tls).

Still required: durable admission/outcome journal, content identity and
remote dedup, a real authorized provider and secure platform credentials,
file-watcher/overflow reconciliation, background task lifecycle and actual
native display/platform verification. No unaudited native TLS is activated.

Verification of this slice on Linux x86_64: frozen check and lint (0 findings),
18/18 native tests passed including the real AWS-LC HMAC and in-memory TLS test;
a second frozen offline native run also passed 18/18. Native CLI PNG smoke
passed; CLI and desktop binary sizes remain 176,160 and 1,453,568 bytes,
respectively. This establishes that the AWS-LC test package does not increase
these two entrypoint binaries; it is not evidence of a complete backup client.

## Durable local backup workflow and target editing

The next core slice provides a streaming 64 KiB-chunk SHA-256 content identity
for explicitly selected regular photo files, a bounded isolated file journal,
pre-submit admission, prior-confirmation deduplication (same path and renamed
content), a single definite-before-send retry pass, and explicit job/token-bound
conflict outcomes. Changed or unavailable queued sources transition to a visible terminal state so later jobs proceed; explicitly preparing again creates a fresh job. Interrupted admissions are
recovered as uncertain, not resubmitted. A cached receipt means previously
confirmed within that synthetic/provider scope, not that today's remote object
still exists. Disabling dedup bypasses both local skip paths. There is no import
or modification of the Rust application's existing database or credentials.

The journal and provider are synthetic-tested domain functions at this stage;
the native desktop still only plans local work. No live provider is wired.
The target editor now supports draft/save/cancel, explicit missing-directory
refresh, and an official desktop file-manager reveal action where supported.
All real cloud, upload notification, background and autostart UI is explicitly
unavailable rather than represented as successful.

The existing AWS-LC fixture now proves bidirectional authenticated in-memory
TLS traffic, without network capability or real account data. See
[provider boundary and official service documentation](transport_fixture/README.md).
The original application's remote upload contract is not a verified public
third-party Photos API. Native full backup parity therefore still needs an
approved provider contract, credential support, durable worker/watcher scheduling,
scalable indexes, native notifications/tray/autostart/packaging, and actual
platform window and end-to-end verification.

Verified Linux x86_64: frozen check, 0 lint findings, 29/29 native tests, native
PNG CLI smoke with originals unchanged, CLI ELF 176,160 bytes and native desktop
ELF 1,471,752 bytes. Native display backend/macOS/Windows not verified.

## Native filesystem watcher adapter

The official pinned `watch` package now has an isolated adapter with no
production entrypoint. It watches only the enabled configured roots, receives
native OS events, accumulates bounded pending paths while paused, and marks
roots for an explicit complete rescan after overflow, unknown path attribution,
directory events, or missing-root restoration. A root deletion also invalidates the native binding and requests reattachment. A work generation is only
acknowledged after all paths are explicitly accepted by the caller; new events
or an incomplete scan retain pending work. The root set is reconciled when the
caller closes and reopens the watcher. No remote or local photo deletion occurs.

The native Linux test watches a temporary synthetic directory, observes a real
OS notification, parks it during pause, and verifies the resumed scan and
unchanged bytes. Additional memory tests cover scope, generation, overflow,
missing/restored roots, configuration removal, sidecars and new subdirectories.
The adapter is not yet attached to the desktop event loop or persistent worker.
It needs a dedicated lifecycle owner and durable journal integration before
background support is complete. Native macOS/Windows watcher execution and
actual desktop/tray remain unverified. Only the isolated watcher package has
its required Clock/Env/Fs and upstream read-only FFI grants; neither existing
CLI nor desktop entrypoint is wired to it, and there is no Net capability.

Verification: 19 locked dependencies verified; frozen check and lint (0 findings),
35/35 native tests including the real native watcher, synthetic PNG CLI smoke,
and native CLI/desktop binary builds all passed. Sizes unchanged from previous
slice (176,160 and 1,471,752 bytes).


## Native desktop watcher lifecycle

The desktop now has explicit Start/Stop controls for local monitoring. A scoped
worker owns the native watcher, with local journal preparation outside the UI
event loop. It watches only the currently enabled configured roots, parks work
while paused, rebuilds on configuration/native changes, and checks current
configuration before preparing each file. A single ongoing local scan or
fingerprint can finish before Stop/shutdown completes; no provider call occurs.
If the runtime cannot supply two carriers, the manual local interface remains
available rather than blocking its event loop.

The experiment persists local plans to its isolated journal.json. Repeated
observations of the same active identity/options do not create another job.
An unattempted stale plan can be replaced atomically. Already attempted or
uncertain entries cannot be silently replaced. Disabling/removing a root stops
new preparation; earlier journal entries remain local history and must not
imply ongoing authorization for any future real sender. No transport is enabled.
The native worker regression uses temporary synthetic files and verifies
explicit start, pause/resume, exactly two prepared paths, no outside access
or provider attempts, and unmodified originals. Actual native platform windows,
tray and real external account/upload workflows remain unverified.

Verified Linux x86_64: frozen check, 0 lint findings, 38/38 native tests, CLI PNG smoke, native CLI and desktop binary builds (175,840 and 2,154,952 bytes).


## Single-instance protection

The experiment takes a native process-bound exclusive lock inside its own
state directory before initializing local state, UI or watcher. A second
instance exits with code 3; OS release permits reopening and the lock file is
never removed. It does not activate the existing Rust app, focus an existing
window, or change any production app settings. The existing Rust profile is
untouched. Actual Linux native tests: 39/39; full binary smoke while a second
process held the synthetic state-dir lock exited 3 without creating state or
journal files. macOS/Windows real platform behavior still requires local testing.

## Existing Prime Photos data format: SQLite compatibility proof

The production Rust application is actively used. Existing local state must
remain compatible: dedup.sqlite3 contains upload history, scan watermarks and
ordered one-time queue; config.toml and folders.toml retain settings. Existing
credentials remain in the OS secure store. No profile is opened or changed by
this experiment, and no existing authentication protocol is implemented here.

The separate prime_sqlite_fixture package pins official Blood 0.0.30 sql.sqlite
and bsqlite (native Blood SQL implementation, no network/FFI). Its executable
has no profile lookup; the smoke script constructs only temporary synthetic
current/legacy SQLite databases using standard Python sqlite3, creates safe
SQLite backup copies, and compares all rows, order, schema, index, rollback and
integrity after the Blood adapter operates on the copies. The original fixture
hashes remain unchanged. A missing required old column is rejected without
schema or row changes. The test only demonstrates the represented schemas;
not all SQLite features or all real profile versions are proven. The fixture
is not an active app database or migration command.

On the pinned toolchain from this directory:

    blood --frozen build prime_sqlite_fixture.main -o target/prime-sqlite-fixture
    python3 sqlite_fixture_smoke.py target/prime-sqlite-fixture

All four cross-engine cases passed on Linux, including exact preservation of
legacy/current rows and ordered queue, transactional rollback, and failure on
malformed legacy and a conflicting schema with additive DDL rollback. Keep the existing format instead of converting to JSON; any
future one-time migration must use a consistent backup/copy, original app
stopped, verified integrity and rollback before an explicit cutover. No drops
or destructive repair; do not treat successful fixture results as permission
to operate on a real profile or reuse authentication secrets.

## Existing configuration formats: read-only TOML compatibility proof

The separate capability-free prime_toml_fixture package uses the official
pinned Blood TOML parser. It tests representative nonsecret portions of the
existing config.toml and folders.toml formats, including historical defaults,
folder order, current content/filter and conflict options, and preserving raw
unknown fields/comments. Specifically the global conflict default is replace,
while a legacy folder entry without its conflict setting is saveasnew. Invalid
known field types or enum values are rejected rather than silently defaulted.
The tested comment-preserving edit occurs only in a synthetic in-memory
string. There are no filesystem, network or credentials capabilities and no
profile migration or production UI activation. Some production fields and
whole-schema compatibility still need implementation and verification.

Final native workspace verification on Linux: 43/43 tests, 0 lint findings,
including four TOML fixture tests and all earlier watcher/single-instance
checks. The separate SQLite smoke additionally proves four cross-engine cases.

## Existing SQLite operational semantics (isolated candidate)

The native storage fixture now provides functions matching existing local
history lookups, path/content dedup, size/mtime checks (unknown time is never
a hit), confirmed outcome upsert and node-binding preservation, completed scan
watermarks, and atomic replacement/clear of the ordered one-time queue. Pending
local preparation is deliberately separate from confirmed history. These are
ordinary synthetic fixture operations, not a live-app storage cutover. The
schema gate additionally checks known column types, nullability, primary keys,
origin default and the expected MD5 index column. It rejects a wrong type or
unknown represented column layout instead of rewriting tables. More complete
production schema and concurrent-engine/WAL validation remains necessary before
any real profile is opened or changed. No cloud account or secure-store access.

Verified Linux: frozen check, 0 lint findings, 44/44 native tests and five
cross-engine cases all passed.

## Explicit legacy-settings preview and local selection preparation

For an intermediate compatibility check, create two **nonsecret copies** of
config.toml and folders.toml and select their absolute paths explicitly:

    target/prime-desktop --preview-import /absolute/nonsecret-config-copy.toml /absolute/nonsecret-folders-copy.toml

This launches a separate read-only preview, before normal experiment state,
locking, watcher or journal initialization. The bounded regular-file reads and
pure TOML parser project representative nonsecret fields, folder order and
settings into the preview. Neither source file is modified; no unknown raw
fields are rendered, no listed target path is resolved, and no existing profile
is automatically searched. It displays values without applying them. A malformed
or too-large copy fails closed. This is not a production migration or a test of
actual account/login compatibility.

The regular experiment also provides an explicit local preparation action for
the one-time selection and a journal summary/latest 100 entries. Preparation
runs in the existing worker, including when folder watching is stopped, and
honors pause and sticky cancellation when the selection changes. Clearing the
selection never removes already prepared journal entries. Re-adding identical
paths does not resume a cancelled generation without another deliberate action.
Existing journal entries are not represented as successful uploads. Only the
isolated experimental JSON journal is used in this UI slice; the native SQLite
compatibility adapter still requires integration before production cutover.
No external account or existing profile is accessed. A current file preparation
can finish before a subsequent stop/selection change takes effect.

Verified Linux: frozen check, 0 lint findings, 50/50 native tests and CLI PNG smoke.
No actual platform window was opened.

### Isolated desktop SQLite queue

The experimental desktop now stores its ordered one-time selection in the
isolated experiment's `dedup.sqlite3`; its JSON file holds settings but no
duplicate queue. The original Rust tables `uploads`, `folder_scan` and
`one_time_queue` keep their SQLite format. Existing historical records are
not converted into new upload successes. The application does not open the
live Rust profile or sync credentials.

For an older **experiment** profile with a JSON selection, close the
experiment, back up its files together and run the experimental executable
with `--adopt-json-queue`. The selection is copied into SQLite before JSON is
cleared; a restart after interruption recognizes an already identical queue.
A differing existing SQLite selection is not overwritten (exit 4); unreadable
state returns 1. Normal startup refuses an unadopted selection. For local
migration tests use a consistent SQLite backup copy, not a live database or
an arbitrary symlink. No production migration is performed here.

### macOS side-by-side test bundle

Install the official pinned Blood 0.0.30 release for Apple Silicon; verify
the published archive SHA-256 before extraction and put the directory
containing `blood` on PATH. Check `blood --version` and the Xcode Command
Line Tools requirements above. From this experiment directory run
`blood pkg fetch`, then `blood --frozen check`,
`blood --frozen test --engine native`, and
`bash packaging/make-macos-app.sh`. The latter creates a separately named,
ad-hoc-signed experimental bundle under `target/`, without installing it,
starting it, or overwriting another bundle. It is not notarized. The
macOS packaging and real window are not tested in this Linux environment.
Use the repo's Tart VM procedure for agent-driven native UI checks.

The original Rust app remains the working backup application. This
experiment is suitable for local UI/state testing; do not replace the only
working backup app or enable unattended uploads on the basis of these
local-only checks. Keep the original application and a consistent backup
of its state for rollback.

### Use original-format settings in the isolated app

The native app can now use explicit, **sanitized backup copies** of the
Rust-format `config.toml` and `folders.toml` as its authoritative settings
files. It does not open the original live profile, read credentials, or
automatically copy any files. Normally the original profile is under
`~/Library/Application Support/prime_photos` on macOS (see the Rust build
documentation for other platforms).

1. Quit the experiment if it is running. Keep the existing Rust app and
   profile backed up and unchanged. Obtain consistent standalone copies
   of the two TOML settings files; remove any historical authentication
   fields from the copies before use. If you also want the previous SQLite
   history, use a consistent SQLite backup copy from the closed Rust app,
   not a live database or symlink.
2. With the new experimental native binary, run
   `target/prime-desktop --print-experiment-state-dir` to print its isolated
   state directory (for the macOS bundle executable use
   `target/Prime Photos Blood Experiment.app/Contents/MacOS/prime-desktop`).
   Create that directory if necessary and place the explicitly selected
   copies inside it as `config.toml`, `folders.toml`, and optionally
   `dedup.sqlite3`. Never overwrite an existing experimental state file
   without a backup and explicit decision.
3. If an earlier experimental JSON selection exists, run
   `--adopt-json-queue` first using the same binary. A conflicting SQLite
   selection is retained and refuses adoption. Then run
   `--activate-toml-copies`. The app validates both copies and atomically
   marks TOML as the authoritative settings mode. Re-running activation
   is safe; it will never silently revert to JSON. The old experimental
   JSON remains unchanged.
4. Start the new application for a **local-only** test. Pause, language,
   targets, enabled/dedup/conflict options and one-time SQLite queue are
   integrated. Unrecognized settings and unrelated TOML text stay
   intact; explicitly removing a target removes its own stanza. Other
   settings retain their values but may not have runtime effects.
   Video/mixed-content targets remain visible but are not scanned or
   watched. No Amazon login or upload is implemented, and no background
   sync is started automatically.

For rollback, quit the experiment and start the original Rust app from
its unchanged profile. The experiment files and marker are separate.

The experimental desktop now supports explicit light/dark appearance
preferences, including a dark fallback for a copied `system` preference
(the pinned toolkit does not yet expose system-appearance observation).
The window declaration and palette use the selected appearance. Explicit
local preparation notifications are opt-in and count-only, not upload
success notifications. A completed manual selection is announced at most
once in the current UI session; opt-in is required when the request starts and remains enabled until completion. No retroactive notification when enabling later.
The extra experiment preference in an owned TOML copy is named
`blood_local_preparation_notices`; original upload notification settings
remain unchanged. The pinned Windows/Linux desktop notification backends
may report unsupported. Real macOS notification display still needs the
separate test bundle and local verification. Tray, login-item/autostart,
and real Amazon operations are not provided by this change.
