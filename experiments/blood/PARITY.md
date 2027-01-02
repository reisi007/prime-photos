# Prime Photos native Blood port: verified scope and limits

Status after the 2027-01-01 native experiment. This is a **pure Blood
application** using the pinned Blood native UI and libraries, not a Rust
backend bridge or a Rust WebView. The original Rust implementation is kept
unchanged on repository Main and in Git history. It is the working backup
application until this experiment reaches verified one-to-one feature parity.
The Blood workspace does not compile or run the Rust application. Native
graphics/system libraries may themselves contain native code.

## Parity against the existing working application

| Existing feature | Current native Blood status |
|---|---|
| Local folder targets, enable/disable, edit/remove | Implemented, native tests |
| Original TOML settings format | Explicit sanitized backup-copy activation, atomic targeted edits, unknown fields retained; not the live profile |
| Original SQLite data/queue | Same file format and table semantics; cross-engine current/legacy copy tests, real native queue |
| Existing dedup history | Can be preserved on an explicit consistent SQLite copy; local identity/planning and database operations tested; no confirmed remote-upload outcomes manufactured |
| One-time selection and restart | Native picker/typed path/explicit clipboard file paths (macOS and Windows API; unsupported Linux), persistent ordered SQLite selection, explicit clear, prior JSON adoption; manual local preparation journal survives restart |
| Folder watches and pause | Explicit local watch/preparation, Linux watcher/native tests; no uploaded bytes |
| Photos vs video/mixed targets | Photo planning for photo and mixed targets (photo portion only); copied video-only targets and video files remain unsupported, original settings unchanged; mixed-target enabled/dedup/conflict options can be changed without rewriting the content filter or unknown TOML fields; explicit removal is unchanged |
| Existing language and appearance | German/English, light/dark; copied System setting preserved with dark fallback, no automatic OS theme observation |
| Notifications | Explicit optional local-preparation notices; original upload preference retained, no claim of upload notifications |
| Progress and conflicts | Local preparation counts/journal, copied default policies for standalone one-time files and configured target overrides; remote transfer-byte progress, conflict decisions, confirmed dedup and safe remote replacement not implemented |
| Authentication, session and existing account | **Not implemented** in Blood; no credential transfer or private protocol reimplementation |
| Upload, remote account/folder sync | **Not implemented**; no working supported public Amazon Photos upload contract identified for the new native app |
| Drag/drop and native window/picker | Native picker and explicit clipboard file selection; file drag/drop is not implemented (reserved by the pinned UI API). Real platform interaction requires target tests |
| Tray, close-to-background, second-launch show/focus, start at login | Single-instance experiment lock only; remaining platform lifecycle features absent from pinned native UI API and not implemented |
| Native app bundle | Separate Apple Silicon packaging script, syntax/host refusal verified; real macOS packaging, window and OS notification not verified in Linux |
| Installer/signing and platform support | Experiment is not released; platform-specific builds and tests still required |

## Authentication and upload boundary

The current Blood UI 0.0.30 toolkit does not expose a documented embedded
browser/WebView or the complete native login/tray/lifecycle surface required
by the working app. The existing app's login and upload controller are
tightly coupled to its own trusted UI and credential-store boundary; the
owner chose not to retain a Rust bridge. Amazon's public help documents
the official application/manual upload workflow, but no current public
supported upload API for this independent native implementation was
verified. The official Login with Amazon service by itself is not proof
of a Photos upload scope.

For these reasons the Blood experiment must not claim sign-in, session
reuse or actual upload functionality. No real account, access token,
cookie, original profile or private service protocol is accessed or
reconstructed by these tests. A future complete implementation needs a
supported documented authorization/upload contract, appropriate platform
login integration, audited transport/credential handling and actual
user-authorized platform acceptance on disposable test photos. Never
replace the currently working backup app before those gates are met.

References:
- Blood v0.0.30 native UI: https://github.com/anomalyco/blood/blob/v0.0.30/pkg/ui/README.md
- Amazon Photos official transfer documentation: https://digprjsurvey.amazon.com/csad/help/node/GQFQXL85XKLKS6QE
- Existing application feature inventory: repository root README on Main.

## Verified baseline

Linux x86_64: frozen compiler check, zero lint findings, 67/67 native tests (including mixed-target photo-only scan, watch and copied option edits);
actual local CLI and desktop binary builds, ordinary synthetic PNG scanner
smoke, five SQLite cross-engine compatibility variants, explicit native
desktop SQLite/TOML activation and rollback-boundary smoke. New explicit
clipboard handling and standalone/default conflict policies have native
regression tests. The latest
previous desktop binary is 7,801,272 bytes. No actual Amazon, macOS or Windows
interactive operation is claimed.

Final migration handoff only after **all** required behavior above is
verified. Preserve a consistent backup and the existing working version;
the experimental application must not replace the only real backup client.
