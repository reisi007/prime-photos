# Prime Photos

A cross-platform desktop app (Rust + Rune) that backs up photos from local folders to your own Amazon Photos account.

## Disclaimer

Prime Photos is **not** an official Amazon product and is **not** affiliated with, endorsed by, or supported by Amazon. It is a third-party tool that works with **your own** Amazon Photos account, using your own credentials. It never presents itself as an Amazon app — no Amazon logos or wordmarks are used as its identity. Only the functionally required protocol details (real hosts/URLs, header and cookie names, and sign-in wording such as "Mit Amazon anmelden" where a sign-in genuinely happens) are used.

## Status

- **Early stage / MVP.**
- **macOS (Apple Silicon) is the primary target and the only platform that has been built *and* run-tested.** The macOS bundle is built locally, not in CI.
- **Windows and Linux are declared, equal targets.** The release workflow **builds** them (Windows x64 on `windows-latest`, Linux x64 on `ubuntu-latest`), and both legs have been green on every release so far — they are **compiled in CI but not run-tested**.
- **Signing:** Windows binaries are Authenticode-signed via **SignPath** once the SignPath Foundation approval is granted and the token is configured (**currently unsigned**); Linux ships a detached **GPG** signature (`.asc`) per artifact — the tarball and the `.deb` — when the GPG key is configured (otherwise unsigned), and the `.deb` declares its runtime dependencies, including the `dlopen`ed AppIndicator library (Flatpak and AppImage are not offered); macOS bundles are signed **ad-hoc** by default (a self-signed identity only when passed explicitly via `CODESIGN_IDENTITY`) and are **not notarized**.

See [`docs/dev/BUILD.md`](docs/dev/BUILD.md) §1 for the full test boundary.

## Screenshots

All screenshots use the debug-only Rune fixtures, not a real account; folder paths, names, and file names are synthetic. The backup and sign-in fixtures render German, the settings captures German and English. Light and dark captures use the deterministic fixture theme.

**Backup page** — running upload with aggregate progress, backup targets and the per-file queue:

![Backup page with a running upload](docs/images/backup.png)

**Backup page — dark mode:**

![Backup page in dark mode with a running upload and backup targets](docs/images/backup-dark-en.png)

**Errors and partial runs** — failed files and a folder with errors:

![Backup page showing failed files and a folder with errors](docs/images/backup-failures.png)

**Settings** — language, album, notifications, background sync, start-at-login and slow mode:

![Settings page](docs/images/settings.png)

**Settings — dark mode:**

![English General settings page in dark mode with appearance and upload options](docs/images/settings-dark-en.png)

**Sign-in** — pick your Amazon marketplace once, then sign in through the embedded web view:

![Sign-in screen with marketplace selection](docs/images/sign-in.png)

## Code signing policy

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

> **Note:** the sentence above describes the signing policy this project has **applied for**. The SignPath Foundation approval for this project is **still pending**; until it is granted and the `SIGNPATH_API_TOKEN` repository secret is configured, Windows builds are published **unsigned**.

- **Windows:** once the approval is granted and signing is configured, `prime-photos.exe` carries a SignPath Authenticode signature; the publisher shown is the **SignPath Foundation**. A valid signature does **not** guarantee that SmartScreen stops warning — SmartScreen reputation is built separately and is not granted by a signature.
- **Linux:** when a GPG release key is configured, both Linux artifacts ship with a detached ASCII-armored signature of their own (`Prime-Photos-linux-x64.tar.gz.asc`, `Prime-Photos-linux-x64.deb.asc`) plus the public key (`Prime-Photos-release-key.asc`). The `.deb` is **not** dpkg-signed (that would need `debsig-verify` or a signed repository, a separate distribution channel). Desktop environments do **not** validate this automatically; verification is manual ([`docs/dev/RELEASE.md`](docs/dev/RELEASE.md) §7).
- **macOS:** the bundle is signed **ad-hoc** by default (a self-signed identity only when explicitly requested) and is **not notarized**; Gatekeeper therefore blocks the first start of a downloaded copy — see [`docs/dev/RELEASE.md`](docs/dev/RELEASE.md) §5–§6.
- **Build provenance:** the release workflow attests build provenance with GitHub Artifact Attestations for the files **it publishes itself** (the Windows `.zip`, the Linux `.tar.gz` and `.deb` and, when GPG is configured, the `.asc` files and the public key). Artifacts from older releases and the manually attached macOS DMG are **not** attested. Verify a download with `gh attestation verify <artifact> --repo reisi007/prime-photos`.
- **Roles:** committers and reviewers are the repository collaborators with push access ([access settings](https://github.com/reisi007/prime-photos/settings/access)); the approver is the repository owner [@reisi007](https://github.com/reisi007). The repository owner and every account with write access **must** use multi-factor authentication (enforced in the account/organisation settings).
- **Privacy:** This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. Backups and sign-in talk only to the user's own Amazon Photos account; there is no telemetry.

## Download

Current builds are attached to the [GitHub Releases](https://github.com/reisi007/prime-photos/releases) page. macOS is built locally and uploaded by hand; Windows/Linux come from the release workflow.

| Asset | Platform | Install |
|---|---|---|
| `Prime-Photos-macos-arm64.dmg` | macOS (Apple Silicon) | Open the DMG, drag **Prime Photos** into `/Applications`. The bundle is signed locally (ad-hoc or with a certificate identity) and not notarized, so Gatekeeper blocks the first start — see [`docs/dev/RELEASE.md`](docs/dev/RELEASE.md) §5. |
| `Prime-Photos-windows-x64.zip` | Windows x64 | Unzip, then run `prime-photos.exe`. |
| `Prime-Photos-linux-x64.tar.gz` | Linux x64 | `tar -xzf Prime-Photos-linux-x64.tar.gz`, then run `./prime-photos`. |
| `Prime-Photos-linux-x64.deb` | Linux x64 (`amd64` only) | `sudo apt install ./Prime-Photos-linux-x64.deb`. Debian/Ubuntu package with desktop entry and icons; the AppIndicator tray library is a declared dependency. No ARM64 package, and no Flatpak or AppImage build is offered. |

When the GPG release key is configured, each Linux artifact ships with its own `.asc` (`Prime-Photos-linux-x64.tar.gz.asc`, `Prime-Photos-linux-x64.deb.asc`) plus `Prime-Photos-release-key.asc`; verification steps are in [`docs/dev/RELEASE.md`](docs/dev/RELEASE.md) §3. The `.deb` is built by the release workflow from the same binary as the tarball and attached to the release that run creates.

Per-platform verification steps: [`docs/dev/RELEASE.md`](docs/dev/RELEASE.md) §7.

## Features

- **One-time sign-in** through an embedded login web view (device/PKCE flow); only the **refresh token** is stored, in the OS keychain (macOS Keychain / Windows Credential Manager / Linux Secret Service). Access token and session cookies stay in memory.
- **Persistent backup targets**: pair a local folder with an upload policy (content filter, interval, dedup, name-conflict policy).
- **Content-based deduplication**: a persistent local MD5 index in SQLite — the same bytes are never uploaded twice, even under a different path/name.
- **Name-conflict handling**: ask, ignore, save as a new file (server renames), or replace — with safe replace that only overwrites the node a local path is bound to.
- **Event-driven change detection**: one OS file-system watch per backup folder (FSEvents / ReadDirectoryChangesW / inotify), with a start-up watermark as a safety net.
- **Per-file progress** (byte-accurate) in the live queue: each file shows its state or transfer percentage, alongside a running completed/total count.
- **Pause/resume** (globally, from the backup header and the tray).
- **One-off queue via drag & drop** (persisted so a restart resumes it).
- **Tray icon**, **desktop notifications**, and an **About window with third-party licenses**.
- **Background app**: closing the window hides it and keeps the app running, and the Dock icon follows the window — there while a window is open, gone while the app sits in the tray. Started at login it runs silently (no window, tray only). Bring the window back from the tray, by relaunching the app, or by a second launch. Only one instance runs at a time — a second launch shows the running window instead of opening a new one.
- **UI language and appearance:** German/English (OS locale by default) and System/Light/Dark themes (System follows OS appearance).

## Build & run

Requires Rust (edition 2024 ⇒ rustc ≥ 1.85). The normal start and the shipped release build run the Rune UI; release builds have no user-facing CLI options. The debug-only fixture harness is documented in [`docs/dev/UI_FIXTURES.md`](docs/dev/UI_FIXTURES.md).

```sh
cargo build                          # debug binary: target/debug/prime-photos (Rune UI)
cargo run                            # build (if needed) and start the Rune UI
cargo build --release                # release binary: target/release/prime-photos (Rune UI)
```

Per-platform prerequisites (macOS / Windows / Linux system packages) are in **[`docs/dev/BUILD.md`](docs/dev/BUILD.md)**.

macOS `.app` bundle (ad-hoc signed by default; an identity only via `CODESIGN_IDENTITY`):

```sh
./packaging/make-app.sh  # -> target/dist/Prime Photos.app
```

A manual developer gate bounds disposable Cargo build artefacts in `target/`
without touching iconsets, golden/review evidence or release outputs:
`./scripts/check` (or `python3 scripts/target-gc.py --dry-run` first).
See [`docs/dev/TARGET_GC.md`](docs/dev/TARGET_GC.md) for the fail-closed policy.

See [`packaging/README.md`](packaging/README.md) for details.

## Configuration paths

All files live under the `prime_photos` config folder (`dirs::config_dir()/prime_photos/`):

- `config.toml` — app settings
- `folders.toml` — backup targets
- `dedup.sqlite3` — persistent dedup index

Exact paths per platform: [`docs/dev/BUILD.md`](docs/dev/BUILD.md) §6.

## Documentation

- [`docs/features/FEATURES.md`](docs/features/FEATURES.md) — feature documentation (one file per feature).
- [`docs/dev/BUILD.md`](docs/dev/BUILD.md) — build & run per platform, prerequisites, config paths.
- [`docs/dev/RELEASE.md`](docs/dev/RELEASE.md) — release process, artifacts, signing, verification.
- [`docs/protocol/PROTOCOL.md`](docs/protocol/PROTOCOL.md) — the wire protocol notes.
- [`docs/dev/I18N.md`](docs/dev/I18N.md) — the internationalization layer.
- [`docs/dev/DEV_NOTES.md`](docs/dev/DEV_NOTES.md) — codebase pitfalls (developer knowledge).
- [`docs/dev/UI_FIXTURES.md`](docs/dev/UI_FIXTURES.md) — Rune UI fixtures and the screenshot harness (developer-only).
- [`docs/dev/THIRD_PARTY.md`](docs/dev/THIRD_PARTY.md) — third-party component attribution.
- [`AGENTS.md`](AGENTS.md) — durable agent rules (agent/developer-oriented, not an end-user guide).

## License

Licensed under **MIT OR Apache-2.0**, at your option.

- [`LICENSE-MIT`](LICENSE-MIT)
- [`LICENSE-APACHE`](LICENSE-APACHE)
