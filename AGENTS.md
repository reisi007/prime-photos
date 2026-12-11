# Agentenregeln

## Zweck und Ablage

- **Nur Regeln, keine Entscheidungen:** Diese Datei enthält ausschließlich Regeln — Anweisungen, die für jede Arbeit in diesem Repo gelten; keine Projektbeschreibung, Doku-Navigation oder Feature-Spezifikation. Dauerhafte Entscheidungen, Begründungen, Messwerte und Historie gehören nicht hierher, sondern in `docs/features/` bzw. die Projekt-Doku; offene Punkte nach `AGENTS.todo.md`; Erledigtes in die Git-Historie.
- `AGENTS.todo.md` enthält ausschließlich offene Arbeit. Verifizierte erledigte TODOs werden gelöscht, nicht abgehakt.
- Regeln dieser Ebene gelten repo-weit; was nur ein Verzeichnis betrifft, gehört in die `AGENTS.md` dieses Verzeichnisses — sie wird geladen, wenn eine Datei daraus gelesen wird.
- Änderungen an plattformabhängigem Code müssen macOS (Apple Silicon), Windows und Linux berücksichtigen. Build und Tests werden in diesem Projekt nur auf macOS ausgeführt; keine Verifikation für andere Plattformen behaupten.

## Invarianten

- **Branding:** Projekt, Repo und App heißen **„Prime Photos"**; nichts darf wie eine offizielle Amazon-App aussehen (keine Amazon-Logos/-Identität im eigenen Fenster). Funktional Notwendiges (echte Hosts/URLs, `x-amzn-*`-Header, „Bei Amazon anmelden") bleibt erlaubt.
- **Marktplatzabhängige URLs** ausschließlich in `src/urls.rs` definieren; keine TLD-Literale anderswo. Jede neue Route erhält dort eine Util-Funktion und Tests für `de` sowie mindestens einen Nicht-DE-Marktplatz.
- **Assets:** Änderungen müssen die Pipeline `assets/*.svg` → `build.rs` (resvg) → `OUT_DIR` (Iconset-Raster via `packaging/make-app.sh`) → `include_bytes!` erhalten.
- **README versionsfrei halten:** keine Release-Anzahl oder Versionsnummer in `README.md`; Releases dort nur über den Link auf die Release-Seite sichtbar machen.
- Subagenten dürfen nichts außerhalb des Auftrags einführen. Unklarheiten zurückmelden, statt sie eigenmächtig zu entscheiden.

## Arbeitsweise

- **Build-Verify-Loop:** Skill `build-verify` befolgen (Pull → Umsetzer-Subagent mit vollständiger Spezifikation → unabhängiger Verifier → Commit nach jeder Runde; bei bereits gepushten Commits **neuer** Commit statt `--amend` → Push + CI). **UI-Tests nur in der Headless-VM:** Keine App-Starts, Klicks oder Screenshots auf dem Host — ausschließlich `scripts/vm-test.sh` in der Tart-VM; Details im versteckten Skill `macos-vm-ui-testing` (exakte ID laden) und in `docs/dev/VM_TESTING.md`.
- **Der Orchestrator editiert keine `src/`-Datei** — nur `AGENTS.md`, `AGENTS.todo.md`, `AGENTS.skills.md`; alles andere machen Subagenten. Lesen/Untersuchen ist frei.
- **macOS wird ad-hoc signiert und manuell veröffentlicht:** macOS-Bundles werden mit `codesign --sign -` **ad-hoc** signiert, nicht mit einer lokalen selbstsignierten Identität; `packaging/make-app.sh` nutzt ad-hoc als Standard, eine andere Identität nur explizit über `CODESIGN_IDENTITY`. Jedes Release wird lokal gebaut, ad-hoc signiert und vor dem Veröffentlichen verifiziert (`codesign --verify`, Bundle/DMG, Screenshot-Smoke); die Belege gehören in `docs/dev/RELEASE.md`. Der CI-Release-Workflow baut **kein** macOS-Bundle: das lokal ad-hoc signierte Bundle/DMG wird **vor** dem GitHub-Release **manuell** hochgeladen; der GitHub-Release selbst wird nur nach ausdrücklicher Freigabe veröffentlicht.
- **Spec-first:** vor Implementierungen die Clean-Room-Specs in `docs/original/` bzw. das Original-Bundle (`/Applications/Amazon Photos.app`, nur lesend; Decompile via `ilspycmd`) heranziehen.
- **Feature-Verhalten und fachliche Entscheidungen** in `docs/features/` dokumentieren; vor Verhaltensänderungen die einschlägige Original-Spezifikation in `docs/original/` lesen.
- **Live-Werte bleiben beim Hauptagent** (Cookies, Konto-Parameter); abgebrochene Subagent-Session: auf dem vorhandenen Diff fortsetzen, nicht neu beginnen.
- **Release-Belege nur für veröffentlichte Releases:** `docs/dev/RELEASE.md` führt je **veröffentlichtem** Release genau einen Beleg-Abschnitt (Tag, Assets, Digests, Prüfungen). Lokale, nie veröffentlichte Kandidaten und Build-Iterationen sind interne Artefakte: kein eigener Abschnitt, keine Historie im Repo — sie gehen im Beleg des veröffentlichten Releases auf; Zwischenstände bleiben in `target/` und in der Git-Historie.
- **GitHub-Releases nur mit ausdrücklicher Freigabe (User-Regel 2026-11-23):** Kein Release, kein Tag und kein DMG-Upload darf ohne vorherige, explizite Zustimmung des Benutzers veröffentlicht werden. Ein Build, ein lokaler Test oder ein erfolgreicher CI-Lauf ist **keine** Freigabe. Vor jedem Veröffentlichen (`gh release create/upload`, `git push <tag>`, manueller Asset-Upload) aktiv nachfragen; ohne Antwort nichts veröffentlichen. Wurde versehentlich etwas veröffentlicht, ist es auf Anweisung umgehend zu löschen (Release und Tag, lokal und remote).

## Gates

- **Jede Warnung ist ein Fehler** (`[lints.rust] warnings = "deny"`); keine neuen `#[allow]`/`#[expect]`.
- **Ratchet-Gates sind Pflicht:** `ratchet check` muss lokal und in der CI grün sein (Preset `agent-rules`). `ratchet.config.jsonc`, `ratchet.baseline.json` und `scripts/ratchet-count.sh` gehören zusammen und werden nur gemeinsam geändert; die Baseline bewegt ausschließlich `ratchet baseline update` (nur in Richtung) bzw. `ratchet baseline raise` mit Begründung — nie per Hand. Ein neuer Zähler braucht eine Entscheidung, keinen beiläufigen Zusatz.
- `cargo fmt --check` ist **kein** Gate, solange das Repo nicht fmt-clean ist; nach der einmaligen Formatierung des Altbestands gilt er als Gate (Begründung: `docs/dev/DEV_NOTES.md` §8).
