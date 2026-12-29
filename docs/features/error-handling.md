# Error handling in the UI

End-user error messages are **understandable** — technical details never
appear in the visible UI. They go to the log (`log::warn!`) instead.

## How it works

- In the visible UI (especially the login header) only **understandable**
  messages appear; technical details (`IO error: …`, wry errors, URLs, error
  codes) go to the log, **never** to the surface.
- The header rest (logo + "Prime Photos" + subtitle) is also cleanly
  vertically centred.
- `config_error` is made **understandable**: the technical detail goes to
  the log, a plain sentence is shown in the UI — and it is **also shown on
  the sign-in screen** (after signing out it would otherwise be invisible).
- **No cancel button in the UI** for upload abort (not commissioned) — the
  abort is tied solely to signing out (see [sign-out.md](sign-out.md)).
- A click on empty space triggers **no action** — no folder picker, no
  Finder, no visible feedback. The **only** allowed interaction with "empty"
  space is **drag & drop** of images.

## Desktop log retention

The file sink writes the same accepted records as the existing stderr
logger (default `warn`, overridable with `RUST_LOG`). The fixed application
log names in the platform configuration directory's `prime_photos/`
subdirectory are `prime-photos.log` (current) and `prime-photos.log.1`
(previous). Each is limited to 10 MiB: normal retained log contents total
at most 20 MiB. Before a whole record would exceed the current file's
limit, the previous archive is replaced by the current file. Oversized
individual records are truncated with a marker on a UTF-8 boundary.

The first launch after upgrading from append-only logging keeps a
bounded suffix of recent complete lines from an oversized existing log,
not the full historical log. A persistent empty `prime-photos.log.lock`
holds an OS file lock during the process's lifetime; a concurrent launch
cannot rotate or append to the same logs even before the app's separate
single-instance guard. If the lease, file, retention or write fails,
stderr logging remains available. A failed oversized-history migration
may lose old diagnostic entries; it never touches photos, configuration,
deduplication data, or any unrelated path. Existing symlinks/non-regular
log paths are refused (Unix also refuses hard links). The cap applies to
this version's cooperating writers; stop older versions before upgrading
and do not externally write to these app-owned files.

There is no new log content, network upload or change to the credentials
policy. Logs are local technical diagnostics, can contain sensitive
context already logged by the application and should be reviewed before
sharing. New files are created with owner-only permissions on Unix;
existing file permissions are otherwise unchanged.

## 401 / expired session

- **Soll-Vertrag (Issue #6):** use the stored **device-flow refresh token** for
  session renewal ([session-refresh.md](session-refresh.md)); the background
  worker renews access and mints the upload cookies from that token. The
  refresh token is in the OS keychain; access tokens and cookies are
  memory-only.
- If the session cannot be renewed and is declared invalid, the app clears its
  session and returns to sign-in. The user signs in again through the app's
  device-flow/PKCE path ([login.md](login.md)); no app restart is required.
- Do **not** recommend `config_update.py` or copying browser cookies as a
  recovery procedure. Those manual-cookie instructions do not match the
  current session model and are not a supported way to restore it; the existing
  401 log copy that mentions the script is legacy guidance. This contract does
  not promise that every individual upload `401` is synchronously repaired or
  specify a retry count.

## Decisions

- **Keine technischen Fehlermeldungen im Endnutzer-UI (User-Regel 2026-10-15):**
  Im sichtbaren UI (v. a. im Login-Header) erscheinen nur **verständliche**
  Meldungen; technische Details (`IO error: …`, wry-Fehler, URLs,
  Fehlercodes) gehen ins Log (`log::warn!`), **nie** in die Oberfläche.
  Anlass: „Cookies konnten nicht gelesen werden: IO error: timed out waiting
  for cookies response" stand im Login-Header. Auch der Header-Rest (Logo +
  „Prime Photos" + Untertitel) wird vertikal sauber zentriert.

- **`config_error` verständlich machen** (User-Regel „keine technischen
  Fehlermeldungen im Endnutzer-UI"): das technische Detail geht ins Log, im
  UI steht ein verständlicher Satz — und er wird **auch auf dem Login-Screen**
  angezeigt (nach dem Abmelden ist er sonst unsichtbar).
