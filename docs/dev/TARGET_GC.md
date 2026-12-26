# Cargo-`target/`-GC (Developer-Gate, manuell)

`scripts/target-gc.py` begrenzt Cargo-Ausgaben unter `<repo>/target` mit einem
Fail-Closed-Allowlist-Verfahren (Python-Standardbibliothek, keine externen
Abhängigkeiten). Es ist **kein** täglicher Sweep und läuft nicht in CI oder im
Release-Workflow.

## Policy

| Parameter | Default | Bedeutung |
|---|---|---|
| `--max-gb` | `$TARGET_GC_MAX_GB` oder `5` GiB | weiche Größengrenze für **entsorgbare Cargo-Artefakte** |
| `--min-age-days` | `1` Tag | nur Inode-Gruppen, deren alle Links mindestens so alt sind |
| `--target-dir` | `$CARGO_TARGET_DIR` oder `<repo>/target` | Zielverzeichnis; muss Cargo-Target-Validierung bestehen |
| `--dry-run` | aus | berichtet, ändert aber nichts |

Eviction erfolgt ganze Dateien / ganze Inode-Gruppen, älteste `mtime` zuerst,
bis die Summe der entsorgbaren Cargo-Artefakte unter dem Limit liegt. Beide
Grenzwerte müssen endlich und ≥ 0 sein.

## Scope: nur entsorgbare Cargo-Artefakte

GC betrachtet ausschließlich reguläre Dateien in validierten Cargo-Profilbäumen:

```text
<target>/<profile>/{deps,build,incremental,.fingerprint,examples,native,*.dSYM}/**
<target>/<profile>/<Binary>.{d,rlib,rmeta,so,dylib,dll,a,pdb,lib,o,bc,wasm}
<target>/<triple>/<profile>/… (gleiches Layout)
```

Die Prime-Photos-Executables an der Profilwurzel (`prime-photos`,
`prime-photos.exe`, auch unter einem Target-Triple) sind geschützte Outputs
und werden nie entsorgt; extensionslose Dateien an der Profilwurzel sind
ebenfalls außerhalb des Scopes.

Profile sind `debug`, `release` plus alle in `Cargo.toml` deklarierten
`[profile.<name>]` (hier `dev-fulldebug`). Ein Profilverzeichnis muss echte
`deps/`- und `.fingerprint/`-Verzeichnisse besitzen. Alles andere in `target/`
wird nicht gelesen, nicht verändert und nicht gezählt.

### Audit der realen `target/`-Inhalte und Schutzgründe

Stand 2026-12-26 (Hauptcheckout, ~9,6 GiB): `debug` ~8,8 GiB, `release` ~652 MiB,
`dist` 62 MiB, `release-assets-check` 19 MiB, `golden-actual` / `golden-renders`
je 1,6 MiB, `pp-appicon.iconset` 212 KiB, `pp-macos.iconset` 172 KiB,
`rune-ui-review` 148 KiB, `.rustc_info.json`, `release-cli-smoke.err`.

| Artefakt | Quelle / Konsument | Schutzgrund |
|---|---|---|
| `pp-macos.iconset/` | `build.rs` → `packaging/make-app.sh` (`iconutil`) | Packaging-Eingabe für das ad-hoc signierte macOS-Bundle; `SKIP_BUILD=1` liest es direkt |
| `pp-appicon.iconset/` | `build.rs` → `packaging/make-deb.sh`, `scripts/icon-comparison.py` | Packaging-Eingabe für die Linux-Icons und Icon-Vergleich |
| `golden-actual/` | `tests/golden.rs`, CI-Upload bei Fehler | Golden-Failure-Evidence (Abweichungsbilder) |
| `golden-renders/` | Golden-Fixture-Renders | visuelle Referenz-/Fehlerbelege |
| `rune-ui-review/` | `scripts/capture-rune-ui-review.sh`, `rune-ui-headless-review.yml` | Review-Captures und `UI_REVIEW_FINDINGS.md`, CI-Artefakt |
| `dist/`, `dist-v*/` | `packaging/make-app.sh`, `scripts/vm-test.sh`, `docs/dev/RELEASE.md` | `.app`-Bundle, DMG, Demo-Screenshots; Release-/VM-Test-Eingaben |
| `release-assets-check/` | `docs/dev/RELEASE.md` | geprüfte Release-Assets / DMG-Belege |
| `release-cli-smoke.err`, `icon-comparison.png`, `rune-macos-native-evidence/`, `*.dmg`, `Prime Photos.app.previous-*` | `docs/dev/RELEASE.md`, `scripts/icon-comparison.py` | lokale Release-/Prüfbelege |
| `CACHEDIR.TAG`, `.rustc_info.json`, `.cargo-lock` | Cargo | Target-Identität und Cargo-Lock; nie Eviction-Kandidat |
| `build.rs`-PNG-Ausgaben in `$OUT_DIR` | `include_bytes!` in `src/tray.rs`, `src/icons/rune_ui.rs` | liegen innerhalb `debug/build/*/out`, werden von `build.rs` deterministisch regeneriert — entsorgbar |

**Keine Relocation nötig:** Der Allowlist-Scope schließt sämtliche Non-Cargo-
Outputs aus; die Pfadverträge von `build.rs`, `packaging/`, `tests/golden.rs` und
`scripts/capture-rune-ui-review.sh` bleiben unverändert. Einzig die Cargo-
Profilbäume werden bei Bedarf geleert.

## Fail-Closed-Sicherungen

- **Target-Root-Validierung:** kein Symlink / Windows-Junction, kein Checkout-
  Root, kein Vorfahre des Checkouts, nicht `/` oder `$HOME`, keine `Cargo.toml` /
  `.git` im Root; Cargo-Marker (`CACHEDIR.TAG` mit Cargo-Signatur *oder*
  `.rustc_info.json` für ältere Targets) plus mindestens ein echter
  Profilbaum. Symlinks/Reparse-Points und Nicht-Regulärdateien (FIFO, Socket)
  werden nie verfolgt oder gelöscht.
- **Aktiver Build:** läuft ein `cargo`-, `rustc`-, `rustdoc`-, `rustup`-,
  `cargo-*`-, Cargo-Build-Script- oder Shell-`-c`-Prozess mit Build-Befehl –
  auch über relative Pfade (`./cargo`, `../.cargo/bin/rustc`) oder Wrapper
  (`xcrun`, `nice`, `env`, `sudo`) –, wird nichts gelöscht. Ist die
  Prozessliste nicht lesbar/parsbar, ebenfalls nichts.
- **Hardlinks:** Gruppierung nach `(device, inode)`; die Bytes zählen einmal im
  Total und können einmal als freigegeben gemeldet werden. Eine Gruppe ist nur
  evictbar, wenn `st_nlink` exakt der Anzahl der Links innerhalb `target/`
  entspricht (kein externer Link). Vor jedem Unlink werden Inode, `mtime` und
  `st_nlink` über einen gehaltenen fd und `lstat` revalidiert; freigegeben
  wird nur, wenn `fstat(fd).st_nlink` danach den erwarteten Wert erreicht.
- **Lock:** `.target-gc.lock` via `O_EXCL`; ein vorhandener Lock wird nie
  automatisch zurückgesetzt (manuelle Bergung nach Prüfung, dass kein GC läuft).
- **POSIX `dir_fd`:** Traversal und Unlink sind an geöffnete Verzeichnis-fds
  ab dem validierten Target-Root gebunden; leere Verzeichnisse werden nicht
  geprunt.

## Integration in den Developer-Gate

`scripts/check` ist der dokumentierte, **manuell** aufgerufene Developer-Gate
(siehe `docs/dev/BUILD.md`). Er führt `test_config_update.py` und
`scripts/test_target_gc.py` aus und ruft `target-gc.py` **einmal im EXIT-Trap**
nach den Prüfungen auf; der GC-Status maskiert nie den Gate-Status.

```sh
./scripts/check                       # Tests + GC (5 GiB / 1 Tag)
TARGET_GC_DRY_RUN=1 ./scripts/check   # Tests + GC nur als Dry-Run
python3 scripts/target-gc.py --dry-run
python3 scripts/target-gc.py --max-gb 5 --min-age-days 1
python3 scripts/test_target_gc.py
```

Weder `.githooks/pre-commit`, noch `.github/workflows/`, noch `packaging/`
oder `release/` sind an den GC gebunden. Es gibt keinen zeitgesteuerten
Cron-/Daily-Sweep, keinen App-Start und keine Änderung am Release-Zustand.

## Ehrliche Grenzen

Weiche Grenze **nach** dem Build, keine Harte während eines Builds: ein
einzelner Cargo-Lauf kann das Limit überschreiten; der nächste Gate-Lauf holt
es zurück. Recent getouchte Dateien, extern hartgelinkte Inodes, geschützte
Non-Cargo-Outputs und aktive Build-/Lock-Guards führen zu „skip" statt Löschung.
Ein Same-UID-Prozess kann ein bereits geöffnetes Verzeichnis aus `target/`
wegrennen; die verankerte Unlink-Operation trifft dann diesen umbenannten
Scanned-Inode, keine fremde Datei (keine Rechteeskalation).
