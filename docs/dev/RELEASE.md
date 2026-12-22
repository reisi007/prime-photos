# Prime Photos — Release & Verteilung

Wie ein Release dieses Projekts entsteht und wie ein heruntergeladener Build geprüft wird.
System-Voraussetzungen zum Bauen: `BUILD.md`. macOS-Bundle lokal: `packaging/README.md`.
Quelle der Entscheidungen: `AGENTS.md` „CI/Release".

---

## 1. Trigger

Ein Release wird **nur** durch einen Git-Tag `v*` ausgelöst (z. B. `v0.1.0`):

```sh
git tag v0.1.0
git push origin v0.1.0
```

`.github/workflows/release.yml` baut daraufhin die Matrix **Windows + Linux** und legt ein
GitHub Release mit den Artefakten an (`generate_release_notes: true` erzeugt die Release-Notes
automatisch aus den Commits seit dem letzten Tag).

**macOS wird im CI _nicht_ gebaut** (User-Entscheidung 2026-10-13). Das macOS-Bundle entsteht
lokal über `packaging/make-app.sh` und wird bei Bedarf manuell an ein Release gehängt (§4).

### Build-Gates (User-Entscheidung 2026-10-13)

- **Push/PR gegen `main`:** nur **Linux** — `cargo build` + `cargo test` als Pflicht-Gate; die
  anderen OS werden dort **nicht** gebaut. Zusätzlich läuft davor der Schritt
  `Ratchet quality gates` (`ratchet-cli`, Modus `validate`, eingeführt mit `d3896f2`) — **nur** in
  `ci.yml`; `release.yml` hat keinen Ratchet-Schritt (§9, fünfter Lauf).
- **Release:** **Git-Tag `v*`** → CI-Matrix-Build **Windows + Linux**; alle Beine müssen grün
  sein (`needs:`), sonst kein Release → GitHub Release mit den Artefakten.
- **macOS wird NICHT im CI gebaut** (User-Entscheidung 2026-10-13: „nur lokal macOS bauen ist
  ok") — lokal über `packaging/make-app.sh` (arm64) und bei Bedarf manuell ans Release hängen.
- **Signierung:** Windows wird bei konfiguriertem `SIGNPATH_API_TOKEN` über **SignPath**
  Authenticode-signiert, Linux bei konfiguriertem `GPG_PRIVATE_KEY` mit einer abgetrennten
  **GPG**-Signatur (`.asc`) versehen (§3). macOS wird ab 0.1.8 standardmäßig **ad-hoc**
  signiert (`codesign --sign -`, §4); von 0.1.4 bis 0.1.7 war die lokale Identität der Standard. Ob
  Benachrichtigungen mit ad-hoc funktionieren, ist weiterhin offen (§9).
  Signiert wird **nur** bei einem Tag-Push; ein konfigurierter, aber fehlschlagender Signaturschritt
  lässt den Job **fehlschlagen**, statt ein unsigniertes Artefakt still zu veröffentlichen.
- **Warnungs-Baseline 0:** `[lints.rust] warnings = "deny"` in `Cargo.toml` — jede Warnung ist
  ein harter Build-Fehler. Kein `.cargo/config.toml` mit `-Dwarnings` (würde auch Dependencies
  hart nehmen). `cargo fmt --check` ist **kein** Gate — das Repo ist nicht fmt-clean.
- **Secrets nur in `main`/Tag-Läufen** (fork-PRs erhalten keine Secrets). Windows: SignPath
  optional (sonst unsigniert + SmartScreen-Hinweis); Linux: GPG optional (sonst unsigniert).

---

## 2. Was das CI-Release erzeugt

Der `build`-Job ist eine Matrix (`fail-fast: false`). Der `release`-Job hat `needs: [build]` und
läuft damit **nur, wenn beide Beine grün sind** — sonst entsteht kein Release.

| Bein | Runner | Artefakt |
|---|---|---|
| Windows x64 | `windows-latest` | `Prime-Photos-windows-x64.zip` (enthält `prime-photos.exe`) |
| Linux x64 | `ubuntu-latest` | `Prime-Photos-linux-x64.tar.gz` (enthält `prime-photos`) **und** `Prime-Photos-linux-x64.deb` (+ je eine `.asc` und `Prime-Photos-release-key.asc`, wenn GPG konfiguriert) |

- Beide bauen mit `cargo build --release --locked`.
- Der Linux-Job installiert die System-Abhängigkeiten aus `BUILD.md` §5:
  `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev libssl-dev pkg-config build-essential`.
- **Es werden keine SHA256-Prüfsummen erzeugt** (nicht implementiert) — im Release liegt **keine**
  mitgelieferte Prüfsummendatei. Stattdessen erzeugt der Release-Workflow **ab dem ersten mit ihm
  gebauten Release** GitHub Artifact Attestations (Build-Provenance, §3.3), prüfbar mit
  `gh attestation verify`; für `v0.1.8` sind sie live verifiziert (§3.3, §9). Davon zu unterscheiden ist
  der `sha256`-**Digest**, den die GitHub-API **je Asset** liefert (abfragbar z. B. mit
  `gh release view <tag> --json assets`); das ist keine Datei im Release.

---

## 3. Signierung und Herkunftsnachweis

Alle Signaturschritte laufen **ausschließlich** im Release-Workflow, also nur bei einem Tag-Push im
Haupt-Repo. Fehlt das jeweilige Secret, wird unsigniert gebaut und veröffentlicht; ist es gesetzt und
der Schritt scheitert, **scheitert der Job** — es entsteht kein stilles unsigniertes Release.

### 3.1 Windows: SignPath (Authenticode)

Der Windows-Build wird über die **SignPath Foundation** Authenticode-signiert. Voraussetzung ist ein
`SIGNPATH_API_TOKEN`; zusätzlich müssen die Organisation/Projekt-/Policy-Slugs als Repository-
**Variablen** hinterlegt sein.

Ablauf im Workflow (`release.yml`, Windows-Bein, nur wenn `SIGNPATH_ENABLED == 'true'`):

1. Die unsignierte `target/release/prime-photos.exe` wird als Workflow-Artefakt
   `windows-signing-input` hochgeladen (`if-no-files-found: error`, `retention-days: 1`).
2. `signpath/github-action-submit-signing-request@f6d0478` (`# v3`) stellt die Signieranfrage mit
   `github-artifact-id: ${{ steps.signpath-upload.outputs.artifact-id }}`, `wait-for-completion: true`
   und `output-artifact-directory: signed`. Weil `actions/upload-artifact@v4` das Artefakt immer als
   ZIP ablegt, entpackt die Action das signierte ZIP nach `signed/` (Default `skip-decompress: false`);
   dort liegt dann `signed/prime-photos.exe`.
3. Die signierte Binary ersetzt die unsignierte:
   `Copy-Item -Force signed/prime-photos.exe target/release/prime-photos.exe`.
4. `Get-AuthenticodeSignature` auf `target/release/prime-photos.exe`; bei `Status -ne 'Valid'` bricht
   der Job ab (PowerShell `throw`).

**Eignungsprüfung (SignPath Foundation):** Der Dienst ist für **Open-Source-Projekte** ohne
kommerzielle Absicht gedacht; Voraussetzung sind ein öffentliches Repo, eine freie Lizenz
(hier `MIT OR Apache-2.0`), ein nachvollziehbarer Build im CI und ein Projektverantwortlicher, der
die Bedingungen akzeptiert. Die Freigabe erfolgt durch SignPath, nicht durch dieses Repo.

**Manuelle Schritte zur Registrierung** (einmalig, außerhalb des Repos):

1. **Antrag stellen** auf <https://signpath.org/apply> (Formular der SignPath Foundation): Projekt-URL,
   Lizenz (`MIT OR Apache-2.0`), öffentliches Repo und CI-Build-Workflow benennen. Es gibt **kein**
   Selbstbedienungs-Login und keine GitHub-Anmeldung — die Freigabe erfolgt durch SignPath, der
   Antragsteller wird per E-Mail kontaktiert.
2. **Nach der Freigabe:** Organisation in <https://signpath.io> anlegen, Projekt `prime-photos` und
   eine Signing-Policy (z. B. `release-signing`) erstellen.
3. Das vordefinierte **Trusted Build System `GitHub.com`** mit dem Projekt verknüpfen und die
   **SignPath GitHub App** für dieses Repository installieren. Die App ist empfohlen, weil die
   Policy-Auswertung anhand des Audit-Logs sie voraussetzt; ohne sie braucht der Connector die
   Berechtigungen `actions: read` und `contents: read` des Jobs, die `release.yml` bereits
   gewährt. Dokumentation:
   <https://about.signpath.io/documentation/trusted-build-systems/github>.
4. **Artifact Configuration** anlegen — Wurzelknoten ist das ZIP-Artefakt, darin die zu
   signierende PE-Datei:

   ```xml
   <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
     <zip-file>
       <pe-file path="prime-photos.exe">
         <authenticode-sign/>
       </pe-file>
     </zip-file>
   </artifact-configuration>
   ```

   `actions/upload-artifact@v4` erzeugt immer ein ZIP (es gibt dort keinen `archive`-Input), deshalb
   muss die Wurzel der Konfiguration `zip-file` sein. `archive: false` gäbe es erst mit einer neueren
   `upload-artifact`-Hauptversion und wird mit dieser Änderung bewusst nicht eingeführt.
5. API-Token für den CI-Benutzer erzeugen und als Secret hinterlegen; die Slugs als Variablen.

> **Timeout:** Die Signing-Policy muss **ohne manuelle Freigabe** auskommen. Der Workflow wartet mit
> dem Default der SignPath-Action (`wait-for-completion-timeout-in-seconds: 600`) und schlägt danach
> fehl; ist ein Approval-Gate gewollt, muss der Wert in `release.yml` erhöht werden.

| Name | Art | Inhalt |
|---|---|---|
| `SIGNPATH_API_TOKEN` | Secret | API-Token des CI-Benutzers; sein Vorhandensein schaltet die Signatur ein |
| `SIGNPATH_ORGANIZATION_ID` | Variable | Organisations-ID aus SignPath |
| `SIGNPATH_PROJECT_SLUG` | Variable | Projekt-Slug (z. B. `prime-photos`) |
| `SIGNPATH_SIGNING_POLICY_SLUG` | Variable | Signing-Policy (z. B. `release-signing`) |
| `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG` | Variable | Slug der Artifact Configuration |

**Grenze SmartScreen:** Eine gültige Authenticode-Signatur belegt Urheber und Unverändertheit, baut
aber **kein** SmartScreen-Reputation auf. Der Hinweis „Unbekannter Herausgeber" kann trotz gültiger
Signatur erscheinen, bis genügend Downloads ohne Beanstandung vorliegen.

> **Nicht live verifiziert:** Weder die Signieranfrage noch `Get-AuthenticodeSignature` wurden
> ausgeführt — es existiert noch kein SignPath-Konto/Token für dieses Projekt (offener Punkt,
> `AGENTS.todo.md`). Bis dahin wird Windows **unsigniert** veröffentlicht.

### 3.2 Linux: abgetrennte GPG-Signatur

Ausgeliefert werden **zwei** Linux-Formate: `Prime-Photos-linux-x64.tar.gz` (Archiv) und
`Prime-Photos-linux-x64.deb` (Debian/Ubuntu-Paket, §3.2.1). Es gibt **kein** AppImage, **kein**
Flatpak und **kein** `.rpm`. Bei konfiguriertem `GPG_PRIVATE_KEY` legt der Workflow für **beide**
Dateien eine eigene, abgetrennte ASCII-armored Signatur ab — `Prime-Photos-linux-x64.tar.gz.asc`
und `Prime-Photos-linux-x64.deb.asc` — plus einmal `Prime-Photos-release-key.asc` (öffentlicher
Schlüssel). Das `.deb` selbst ist **nicht** dpkg-signiert: eine Signatur, die der Paketmanager
prüft (`debsig-verify` bzw. eine signierte Repository-/Paketquelle), wäre ein eigener
Vertriebskanal und ist hier ausdrücklich **out of scope**; es entsteht nur die abgetrennte `.asc`.

Im Linux-Bein ruft der Schritt „Sign Linux release artifacts (GPG)“ das Skript **zweimal** auf —
der erste Aufruf exportiert zusätzlich den öffentlichen Schlüssel, der zweite signiert nur:

```sh
bash scripts/sign-linux-release.sh release/Prime-Photos-linux-x64.tar.gz release/Prime-Photos-release-key.asc
bash scripts/sign-linux-release.sh release/Prime-Photos-linux-x64.deb
```

Ablauf in `scripts/sign-linux-release.sh` (vom Linux-Bein aufgerufen, nur wenn `GPG_PRIVATE_KEY`
gesetzt ist):

1. Temporäres `GNUPGHOME` (Modus 700) und eine temporäre Schlüsseldatei anlegen; `trap` räumt beides
   auf (`gpgconf --kill all`, `rm -rf`).
2. Schlüssel importieren (`gpg --batch --import`).
3. Signatur erzeugen: `gpg --batch --yes --pinentry-mode loopback --armor --detach-sign`, mit
   `--local-user "$GPG_KEY_ID"` falls gesetzt; eine nicht-leere `GPG_PASSPHRASE` wird über
   `--passphrase-fd 0` eingespeist, sonst wird ohne Passphrase signiert.
4. Signatur gegen das Artefakt prüfen (`gpg --verify`).
5. Öffentlichen Schlüssel nach `Prime-Photos-release-key.asc` exportieren (mit `$GPG_KEY_ID`, falls
   gesetzt).

**Schlüssel-Einrichtung** (einmalig, lokal — das Schlüsselmaterial gehört **nicht** ins Repo):

```sh
gpg --quick-generate-key "Prime Photos Release <release@example.invalid>" rsa4096 sign 2y
gpg --armor --export-secret-keys <FINGERPRINT>   # -> Secret GPG_PRIVATE_KEY
gpg --armor --export <FINGERPRINT>               # -> öffentlicher Schlüssel (Publikation)
gpg --fingerprint <FINGERPRINT>                  # Fingerprint für die Doku
```

| Name | Art | Inhalt |
|---|---|---|
| `GPG_PRIVATE_KEY` | Secret | ASCII-armored privater Signaturschlüssel; sein Vorhandensein schaltet die Signatur ein |
| `GPG_PASSPHRASE` | Secret | Passphrase des Schlüssels (leer/fehlend = keiner) |
| `GPG_KEY_ID` | Secret | Schlüssel-ID/Fingerprint, falls der Import mehrdeutig ist |

**Fingerprint (Vertrauensanker):** Der Fingerprint des Release-Schlüssels wird nach der
Schlüsselerzeugung **hier eingetragen** — siehe `AGENTS.todo.md`; es gibt ihn noch nicht, und es wird
hier bewusst keiner erfunden:

```
FINGERPRINT: <wird nach der Schlüsselerzeugung hier eingetragen — siehe AGENTS.todo.md>
```

Derselbe Fingerprint gehört zusätzlich in die Release-Notes. Nur über ihn lässt sich der importierte
öffentliche Schlüssel (§7) gegen eine **unabhängige** Quelle prüfen.

**Prüfung durch Nutzer** (nach dem Download; vollständige Reihenfolge in §7):

```sh
gpg --import Prime-Photos-release-key.asc
gpg --fingerprint                     # mit dem oben veröffentlichten Fingerprint vergleichen
gpg --verify Prime-Photos-linux-x64.tar.gz.asc Prime-Photos-linux-x64.tar.gz
gpg --verify Prime-Photos-linux-x64.deb.asc Prime-Photos-linux-x64.deb
```

**Grenze:** Desktop-Umgebungen (GNOME/KDE) validieren eine solche Signatur **nicht** automatisch; sie
ist ein manueller Prüfschritt. Es gibt keine Signatur des Paketmanagers und keine Paketquellen.

> **Nicht live verifiziert:** Der GPG-Schlüssel für dieses Projekt existiert noch nicht (offener
> Punkt, `AGENTS.todo.md`); der Workflow-Schritt wurde daher noch nie mit echten Secrets ausgeführt.
> Das Skript selbst wurde lokal mit einem Wegwerf-Schlüssel in `/tmp` geprüft (Signatur erzeugt,
> `gpg --verify` grün, Public Key exportiert); im Repo liegt kein Schlüsselmaterial.

### 3.2.1 Das Linux-`.deb`

Das Debian-Paket baut `packaging/make-deb.sh` im Linux-Bein direkt nach dem Tarball, aus derselben
Release-Binary und dem im Build erzeugten **vollflächigen** Rastersatz
`target/pp-appicon.iconset`:

```sh
bash packaging/make-deb.sh --binary target/release/prime-photos \
  --iconset target/pp-appicon.iconset --output release
```

`VERSION` kommt aus `github.ref_name` (das führende `v` entfernt das Skript); ohne `VERSION` nimmt
es `version = "…"` aus `Cargo.toml`. Details zum Paketaufbau: `packaging/README.md`.

**Inhalt:**

- `/usr/bin/prime-photos` (0755)
- `/usr/share/applications/prime-photos.desktop` (`Exec=prime-photos`, `Icon=prime-photos`)
- `/usr/share/icons/hicolor/<N>x<N>/apps/prime-photos.png` für 16, 32, 64, 128, 256 und 512 px
  (aus `target/pp-appicon.iconset`, **vollflächig**; der macOS-Satz
  `target/pp-macos.iconset` mit Apple-Rand ist bewusst **nicht** die Quelle, sonst wirkte das
  Linux-Icon ~19,6 % kleiner als das Fenster-Icon `logo.png`, das die App zur Laufzeit zeigt)
- `/usr/share/doc/prime-photos/` mit `copyright`, `LICENSE-MIT` und `LICENSE-APACHE`

**Laufzeit-Abhängigkeiten:** `Depends` erzeugt `dpkg-shlibdeps` aus der ELF-Binary (u. a.
`libwebkit2gtk-4.1-0`, `libgtk-3-0`, `libssl3`). Die Tray-Bibliothek ist **`dlopen`t** und damit
für `dpkg-shlibdeps` unsichtbar; das Skript ergänzt sie deshalb fest als Alternative
`libayatana-appindicator3-1 | libappindicator3-1`. Für den Secret-Service deklariert das Paket
`Recommends: gnome-keyring | kwalletmanager`. Die Versionen stammen aus den Bibliotheken des
**Runners**, nicht aus einer gepflegten Liste: `Depends` kodiert damit eine Mindest-Baseline
(derzeit das `ubuntu-latest`-Image), gegen die ältere Debian-/Ubuntu-Releases **nicht** getestet
sind.

**Architektur:** `amd64` (`dpkg --print-architecture` des Runners). Einen ARM64-Build gibt es
nicht, also auch kein `arm64`-Paket.

**Installation** (nach dem Download, mit dem heruntergeladenen Dateinamen):

```sh
sudo apt install ./Prime-Photos-linux-x64.deb
```

`apt install ./…` löst die deklarierten Abhängigkeiten aus den Paketquellen auf; `dpkg -i` würde
sie nicht nachziehen. Das `.deb` ist **nicht** dpkg-signiert (siehe §3.2) — geprüft wird es über
die abgetrennte `.asc` (§7).

> **Live, Installation offen:** Seit `v0.1.8` (2026-11-01, §9) enthält ein Release ein
> `Prime-Photos-linux-x64.deb`. Das veröffentlichte Asset wurde mit
> `gh release download v0.1.8 -p Prime-Photos-linux-x64.deb` geladen; sein `shasum -a 256` ist
> identisch mit dem GitHub-API-Digest. Geprüft wurde es mit `ar`/`tar`, weil `dpkg-deb` auf macOS
> **nicht** verfügbar ist (`which dpkg-deb` → not found): `ar t` listet `debian-binary`,
> `control.tar.zst` und `data.tar.zst`; die Kontrollfelder lesen `Package: prime-photos`,
> `Version: 0.1.8`, `Architecture: amd64` und
> `Depends: libc6 (>= 2.39), libdbus-1-3 (>= 1.9.14), libgcc-s1 (>= 4.2),
> libgdk-pixbuf-2.0-0 (>= 2.22.0), libglib2.0-0t64 (>= 2.66.0), libgtk-3-0t64 (>= 3.21.5),
> libjavascriptcoregtk-4.1-0, libsoup-3.0-0 (>= 3.0.3), libssl3t64 (>= 3.0.0),
> libwebkit2gtk-4.1-0 (>= 2.35.1), libayatana-appindicator3-1 | libappindicator3-1` sowie
> `Recommends: gnome-keyring | kwalletmanager`. Das Daten-Tarball enthält 32 Einträge
> (21 Verzeichnisse und 11 Dateien aus der Liste oben). Installation, Desktop-Eintrag und Icon auf
> einem Debian/Ubuntu-Rechner sind weiterhin nicht verifiziert (offener Punkt, `AGENTS.todo.md`).

### 3.3 Artifact Attestations (Build-Provenance)

Der `release`-Job erzeugt **GitHub Artifact Attestations** für alle heruntergeladenen
Release-Artefakte (`actions/attest-build-provenance@4d10147`, `# v4.2.2`,
`subject-path: "artifacts/Prime-Photos-*"`). Die Attestation wird **vor** dem Release-Upload erzeugt
und belegt, dass die Dateien aus diesem Repo/Workflow/Commit gebaut wurden (Sigstore/OIDC).

Benötigte Job-Permissions: `id-token: write` (OIDC-Token) und `attestations: write` (Attestation
schreiben); `contents: write` für den Release-Upload, `actions: read` für die Artefakt-Metadaten.

Prüfung durch Nutzer:

```sh
gh attestation verify Prime-Photos-linux-x64.tar.gz --repo reisi007/prime-photos
gh attestation verify Prime-Photos-linux-x64.deb --repo reisi007/prime-photos
gh attestation verify Prime-Photos-windows-x64.zip --repo reisi007/prime-photos
```

> **Live verifiziert (`v0.1.8`, §9):** `gh attestation verify <asset> --repo reisi007/prime-photos`
> war für alle drei workflow-gebauten Assets erfolgreich — `Prime-Photos-linux-x64.tar.gz`,
> `Prime-Photos-linux-x64.deb` und `Prime-Photos-windows-x64.zip`, je Exit 0; die JSON-Ausgabe
> enthält ein Sigstore-Bundle. Das von Hand angehängte macOS-DMG trägt **keine** Attestation — es
> wird nicht vom Workflow gebaut.

### 3.4 Was die Mechanismen belegen

| Mechanismus | Belegt | Belegt **nicht** |
|---|---|---|
| SignPath Authenticode | Urheber (SignPath Foundation), Unverändertheit der `.exe` seit der Signatur | SmartScreen-Reputation, Freiheit von Schadcode, Laufzeitverhalten |
| GPG-Signatur (`.asc`) | dass die Datei mit dem Release-Schlüssel signiert und nicht verändert wurde | Vertrauen in den Schlüssel selbst (Fingerprint-Prüfung nötig), automatische Prüfung durch das OS |
| Artifact Attestation | Herkunft: Repo, Workflow, Commit und Digest des Artefakts | Wer den Commit erstellt hat, Qualität/Laufzeitverhalten |
| macOS-Codesignatur (lokal) | Bundle-Integrität auf dem eigenen Rechner; Signer-Identität nur bei explizit über `CODESIGN_IDENTITY` gewählter Zertifikats-Identität (§4) | Vertrauen auf fremden Macs — keine Notarisierung (§5–§6) |

---

## 4. macOS: lokaler Build

```sh
./packaging/make-app.sh
# Ergebnis: target/dist/Prime Photos.app   (arm64, ad-hoc signiert: codesign --sign -)
```

- Das Skript baut `cargo build --release`, assembliert das Bundle und signiert **ad-hoc**
  (`codesign --sign -`) — das ist der Standard. Eine andere Signatur-Identität, auch eine lokale
  selbstsignierte, wird ausschließlich explizit über `CODESIGN_IDENTITY=<Name>` gewählt: jeder
  nicht-leere Wert wird unverändert an `codesign --sign` übergeben, ohne Angabe (oder leer) gilt
  `-` = ad-hoc. Eine automatische Erkennung im Schlüsselbund gibt es nicht.
- **Warum ad-hoc der Standard ist:** es braucht keine Schlüsselbund-Identität (funktioniert auf
  jedem Rechner, auch ohne selbstsigniertes Zertifikat), `codesign --verify` prüft die
  Bundle-Integrität, und ad-hoc ist der Standard; die Bundles aus 0.1.4–0.1.7 trugen die lokale
  Identität (§9). Bekannter Nachteil:
  bei ad-hoc ist das Designated Requirement der cdhash und ändert sich mit jedem Build — die
  Keychain-ACL des gespeicherten Refresh-Tokens passt nach einem selbst gebauten Update nicht mehr,
  und macOS kann beim Start nach dem Passwort für den Schlüsselbund „Anmeldung" fragen (am
  2026-10-26 live beobachtet). Eine Zertifikats-Identität hält das Designated Requirement (Identifier
  + Zertifikat) über Rebuilds stabil und bleibt als optionale, explizite Wahl über
  `CODESIGN_IDENTITY` verfügbar; dass der Dialog damit dauerhaft ausbleibt, ist die **erwartete**
  Wirkung, aber nicht abgenommen: beim Start des 0.1.4-Bundles mit dieser Identität erschien der
  `SecurityAgent`-Dialog erneut und verschwand nach wenigen Sekunden von selbst, die App meldete
  sich danach normal an (§9, fünfter Lauf). Für **fremde Macs** ändert sich nichts — Gatekeeper
  blockt weiterhin (§6).
- **App-Icon:** das Dock-/Taskbar-Icon wird **im Build** erzeugt, nichts ist eingecheckt —
  `build.rs` rastert `assets/logo.svg` (die SVG-Quelle) in die zehn iconset-Größen nach
  `target/pp-macos.iconset/`, und `make-app.sh` wandelt das Verzeichnis mit
  `iconutil -c icns` in `Contents/Resources/AppIcon.icns` um. `Contents/Info.plist` verweist
  per `CFBundleIconFile = AppIcon` darauf. (`CARGO_TARGET_DIR` wird dabei nicht
  berücksichtigt: das Skript liest das iconset aus `target/`.)
  Das macOS-Icon sitzt auf Apples Raster und ist **nicht** randvoll (#34): das Motiv füllt
  824 von 1024 px, zentriert, der Rest bleibt transparent; die Ecken sind auf Apples
  Radius von ~22,5 % der Motivkante nachgerundet (das SVG zeichnet 19,8 %). Beides passiert
  nur beim Rastern (`APPICON_MOTIF_FRACTION`, `APPICON_CORNER_RADIUS_FRACTION`, `Fit::Centred`);
  `assets/logo.svg` bleibt unverändert, weil dasselbe Motiv Fenster- und Sidebar-Logo
  (`logo.png`, `logo-small.png`) speist.
  Nachgemessen an den erzeugten PNGs: Motivkante 824 px im 1024er Raster (Rand 100 px je
  Seite), 412 px im 512er (Rand 50 px), 206 px im 256er (Rand 25 px) — jeweils 80,47 % der
  Kante; 103/128 sind ebenfalls 80,47 %, bei 16/32/64 px rundet die ganzzahlige Skalierung
  auf 13/16, 26/32 und 52/64 px, also 81,25 %, und der ungerade Rest geht auf eine Seite
  (16er Raster: Rand 2/2/1/1). Eckenradius aus dem Kreis-Fit der Alpha-Kontur: ≈185 px
  (≈22,5 % der Motivkante) im 1024er, ≈92 px (≈22,5 %) im 512er — die Konstante ist
  0,225 × 824 = 185,4 px; der 45°-Scan ab Ecke trifft bei 54 px bzw. 27 px.
  Volltransparenter Anteil 38,0 % im 1024er Raster (vor #34: 3,2 %).
  Das **vollflächige** Pendant `target/pp-appicon.iconset` (dieselben zehn Raster mit
  `Fit::Fill`) gehört dem Linux-`.deb` (§3.2.1), damit dessen Icon so groß wirkt wie das
  Fenster-Icon. Den Sichtvergleich (vollflächig / macOS-Raster / System-Icon bei 512 px)
  erzeugt `python3 scripts/icon-comparison.py` nach `target/icon-comparison.png`; das PNG
  ist nicht eingecheckt, das Skript braucht Python 3 mit Pillow.
- Kein `codesign --deep` (von Apple abgeraten). Details: `packaging/README.md`.
- Das fertige Bundle wird bei Bedarf **manuell** an ein bestehendes GitHub Release gehängt — das ist
  **nicht** automatisierter Teil des Workflows. Ausgeliefert wird **nur das DMG** (Entscheidung
  2026-10-17: für macOS ist das ZIP-Asset redundant); als Asset-Name gilt das Schema
  `Prime-Photos-macos-arm64.dmg`:
  - **DMG** (lokale Quelle war `target/dist/PrimePhotos.dmg`): `gh release upload <tag> <datei>`

  Der **Asset-Name ist der Dateiname** der hochgeladenen Datei. `gh release upload <tag> <datei>#<text>`
  setzt **nur das `label`-Feld**, **nicht** den Asset-Namen: ein Upload von `PrimePhotos.dmg` mit
  `#Prime-Photos-macos-arm64.dmg` hieß danach weiterhin `PrimePhotos.dmg`. Korrekturweg — lokale Datei
  korrekt benennen, dann das falsch benannte Asset löschen und neu hochladen:
  `gh release delete-asset <tag> <falscher-name> --yes`.

### Fixture-/Screenshot-Smoke (Debug-only)

Die Fixtures (`src/rune_fixture.rs`, `src/rune_backup_live/smoke`) werden nur in
Debug-Builds mit `--features rune-ui-spike` kompiliert. Daher entstehen
Fixture-Screenshots ausschließlich aus der Debug-Binary; das für ein Release
gebaute `.app` und `target/release/prime-photos` enthalten keine
Debug-Fixture-Routen. Historische Smoke-Belege in §9 (bis einschließlich
v0.1.11) bleiben unverändert und beschreiben den damaligen Build-Stand; für neue
Releases gilt dieses Verfahren:

```sh
# Visuelle Fixture-Prüfung mit sicheren, synthetischen Daten (kein echtes Konto).
cargo build --locked --features rune-ui-spike
scripts/capture-rune-ui-review.sh
# -> target/rune-ui-review/ (PNG-/JSON-Artefakte)

# Im Release-Build muss jede Fixture-/Tooling-Option vor dem Fensterstart scheitern.
cargo build --release --locked
for flag in --rune-login-fixture --rune-backup-fixture --rune-login \
            --rune-wry-smoke --rune-backup-smoke --snap; do
  if target/release/prime-photos "$flag" >/dev/null 2>target/release-cli-smoke.err; then
    echo "Release accepted fixture-only argument: $flag" >&2
    exit 1
  else
    status=$?
    test "$status" -eq 2 || exit "$status"
  fi
done

# Fixture-specific strings must not be linked into the release executable.
if strings target/release/prime-photos | \
   grep -E 'Fixture-only'; then
  echo "Fixture content found in release binary" >&2
  exit 1
fi
```

Die Release-Fehlermeldung wird vor dem Fensterstart ausgegeben. Bei manueller
Prüfung `target/release-cli-smoke.err` kontrollieren; `strings` muss ohne Treffer
enden. Die Screenshots werden visuell geprüft, der Release-Prozess aber nicht mit
Fixture-Flags gestartet.

### Ablauf beim Release (genau diese Reihenfolge)

Zuerst die `.app` bauen, **dann** das DMG — es entsteht aus **demselben** Bundle. Alle erzeugten
Dateien liegen in `target/dist/`.

1. **Commit-Stempel erzwingen** — `touch` **vor** dem Build aus Schritt 2:

   ```sh
   touch build.rs
   ```

   Grund: `build.rs` läuft bei unverändertem Quellstand **nicht** neu, der eingebettete Stempel
   `PRIME_PHOTOS_GIT_COMMIT` (gesetzt in `build.rs`, für das Über-Fenster) bleibt dann auf einem
   **alten** Commit stehen — beim 0.1.1-Build zeigte er `0a44a37` statt des Tag-Commits; erst
   `touch build.rs` machte `57ca172` daraus. Alternative: `cargo clean -p prime-photos`.

2. **Bundle bauen** (`VERSION=0.4.1`, `BUILD=16`, ad-hoc signiert
   (`codesign --sign -`); eine andere Identität nur explizit über `CODESIGN_IDENTITY`):

   ```sh
   VERSION=0.4.1 BUILD=16 ./packaging/make-app.sh
   # Ergebnis: target/dist/Prime Photos.app
   ```

3. **DMG** — aus demselben Bundle, Volname `Prime Photos`; Quelle und Ergebnis liegen unter
   `target/dist/`:

   ```sh
   hdiutil create -volname "Prime Photos" \
     -srcfolder "target/dist/Prime Photos.app" -ov -format UDZO \
     "target/dist/Prime-Photos-macos-arm64.dmg"
   hdiutil verify "target/dist/Prime-Photos-macos-arm64.dmg"
   ```

   `hdiutil` meldet sich inzwischen selbst als veraltet und verweist auf einen Nachfolger —
   Details siehe der Hinweis am Ende dieses Abschnitts.

4. **App installieren** (vom Repo-Wurzelverzeichnis aus):

   ```sh
   rm -rf "/Applications/Prime Photos.app"
   ditto "target/dist/Prime Photos.app" "/Applications/Prime Photos.app"
   codesign --verify --verbose=1 "/Applications/Prime Photos.app"
   open "/Applications/Prime Photos.app"
   ```

   `ditto` statt `cp -R`, weil es Signatur und Bundle-Struktur erhält. Der Startweg bei
   **nicht notarisierten Downloads** ist §5; das hier lokal installierte Bundle betrifft das nicht.

5. **Ans GitHub-Release hängen:** das DMG hochladen.
   Der **Asset-Name ist der Dateiname** — siehe der vorstehende Aufzählungspunkt.

> **Nicht verifiziert:** die `hdiutil`-Aufrufe (`attach`/`detach`/`create`) warnen inzwischen und
> verweisen auf `diskutil image attach --mountOptions nobrowse --readOnly`, `diskutil eject` bzw.
> `diskutil image create from/blank --volumeName --format`. Ob/wann hier umgestellt wird, ist offen.

---

## 5. Gatekeeper-Workaround (nicht notarisierte macOS-Downloads)

**Funktionsweise:** Das Bundle ist **nicht notarisiert** und **nicht von einer Developer-ID
signiert** (selbstsigniert bzw. ad-hoc). Lädt man es aus dem Netz, setzt macOS die
Quarantäne-Markierung, und **Gatekeeper blockt** den Start. Dann greift einer dieser Wege:

**a) Finder (empfohlen)**

1. Im Finder **Rechtsklick** auf `Prime Photos.app` → **„Öffnen"**.
2. Im Warn-Dialog erscheint „Öffnen" als Option → **nochmals „Öffnen"** klicken.

**b) Terminal (Quarantäne entfernen)**

```sh
xattr -dr com.apple.quarantine "/Applications/Prime Photos.app"
open "/Applications/Prime Photos.app"
```

**c) Systemeinstellungen (falls der Dialog dort angeboten wird)**

*Systemeinstellungen → Datenschutz & Sicherheit* → Abschnitt zur blockierten App →
**„Dennoch öffnen"**.

> **Nicht verifiziert:** ob der Workaround auf jeder macOS-Version/Architektur greift, ist hier
> nicht geprüft. Er ist der übliche Weg für ad-hoc-/selbstsignierte Bundles.

---

## 6. Später optional: signiertes macOS-Bundle

**Nicht eingerichtet.** Nur erwähnt, damit die Voraussetzungen klar sind. Ein Build, den **fremde
Macs** ohne Warnung akzeptieren, bräuchte:

- eine **„Developer ID Application"-Identität** aus dem **Apple Developer Program (99 $/Jahr)**,
- **Notarisierung** (`xcrun notarytool submit … --wait`) und **Stapling** (`xcrun stapler staple`).

Erst Developer-ID-Signatur + Notarisierung hebt die Gatekeeper-Blockade für Dritte auf;
ad-hoc/selbstsigniert ist **nur lokal** vertraut. Wäre macOS später doch im CI, bräuchte es als
GitHub-Secrets: `APPLE_CERTIFICATE` (+ Passwort), `APPLE_SIGNING_IDENTITY`, `APPLE_ID` +
`APPLE_APP_SPECIFIC_PASSWORD` und `APPLE_TEAM_ID`. **Aktuell wird davon nichts verwendet.**

---

## 7. Einen heruntergeladenen Build prüfen

**Linux**

Tarball entpacken:

```sh
tar -xzf Prime-Photos-linux-x64.tar.gz
./prime-photos
```

Oder das Debian-Paket installieren (§3.2.1; `apt` zieht die deklarierten Abhängigkeiten nach):

```sh
sudo apt install ./Prime-Photos-linux-x64.deb
```

Nur wenn GPG konfiguriert war (`.asc` liegt im Release), zusätzlich die Signatur prüfen (§3.2) —
für **beide** Artefakte gilt derselbe Schlüssel:

```sh
gpg --import Prime-Photos-release-key.asc
gpg --fingerprint                                    # Fingerprint notieren
# Mit dem in §3.2 (und in den Release-Notes) veröffentlichten Fingerprint vergleichen.
gpg --verify Prime-Photos-linux-x64.tar.gz.asc Prime-Photos-linux-x64.tar.gz
gpg --verify Prime-Photos-linux-x64.deb.asc Prime-Photos-linux-x64.deb
```

Die Reihenfolge ist entscheidend: Erst nach dem Fingerprint-Vergleich belegt `gpg --verify`, dass die
Datei von **diesem** Schlüssel stammt. Schlüssel und Artefakt aus **derselben** Quelle zu importieren
beweist nur ihre gegenseitige Konsistenz, **nicht** ihre Authentizität — wer das Release manipuliert,
kann beide ersetzen.

**Windows**

```powershell
Expand-Archive Prime-Photos-windows-x64.zip -DestinationPath .
.\prime-photos.exe
# Nur wenn SignPath aktiv war:
Get-AuthenticodeSignature .\prime-photos.exe   # Status "Valid" bei signiert
```

Unsigniert/ohne gültige Signatur ⇒ SmartScreen: „Weitere Informationen" → „Trotzdem ausführen".
Auch **mit** gültiger Signatur kann SmartScreen warnen — Reputation ist davon unabhängig (§3.1).

**Herkunftsnachweis (alle Plattformen, wenn die Attestation vorhanden ist)**

```sh
gh attestation verify Prime-Photos-linux-x64.tar.gz --repo reisi007/prime-photos
gh attestation verify Prime-Photos-linux-x64.deb --repo reisi007/prime-photos
gh attestation verify Prime-Photos-windows-x64.zip --repo reisi007/prime-photos
```

**macOS**

DMG öffnen und **Prime Photos** nach `/Applications` ziehen (Finder-Weg); per Terminal:

```sh
hdiutil attach Prime-Photos-macos-arm64.dmg
ditto "/Volumes/Prime Photos/Prime Photos.app" "/Applications/Prime Photos.app"
codesign --verify --verbose=2 "/Applications/Prime Photos.app"   # gültige Signatur?
codesign -dv "/Applications/Prime Photos.app"                    # Authority / "Signature=adhoc"
spctl -a -vvv --type execute "/Applications/Prime Photos.app"    # Gatekeeper-Bewertung
```

Bei einem ad-hoc-/selbstsignierten Bundle meldet `spctl` „rejected" → Workaround aus §5.

---

## 8. Fork-PRs und Secrets

Secrets werden **nicht** an Läufe aus Forks weitergereicht (GitHub-Verhalten). Ein `pull_request`
aus einem Fork sieht die Signatur-Secrets nicht; Build und Test laufen ohne Secrets, und die CI
(`ci.yml`) verwendet überhaupt keine Secrets. Release-Läufe entstehen ausschließlich durch einen
`push` eines Tags im Haupt-Repo und erhalten die Secrets; die Signaturschritte (SignPath, GPG) sind
damit **tag-only**. Dependabot-PRs laufen wie jeder andere PR ohne Secrets durch die CI; die
Auto-Merge-Workflows (`.github/workflows/dependabot-metadata.yml`,
`.github/workflows/dependabot-auto-merge.yml`) lesen nur Metadaten und führen **keinen** PR-Code aus.

---

## 9. Belegter Stand und offene Punkte

**Durch den ersten echten Lauf belegt (2026-10-17):**

- **Release ausgelöst:** annotierter Tag `v0.1.0` auf Commit `1de3e2b`; GitHub-Release `v0.1.0`,
  veröffentlicht 2026-10-17T09:30:37Z, **nicht** Draft, **nicht** Pre-Release.
- **Run:** GitHub-Actions-Run `39020871814` (`release.yml`, ausgelöst durch den Tag-Push). Jobs
  `Build linux-x64` (5m03s), `Build windows-x64` (7m59s), `Publish GitHub Release` (12s) — alle grün.
  Damit ist auch die Kombination `softprops/action-gh-release@v2` + `actions/download-artifact@v4`
  **durch einen echten Lauf belegt**.
- **Assets** (Name — Bytes — sha256):

  | Asset | Bytes | sha256 |
  |---|---|---|
  | `Prime-Photos-linux-x64.tar.gz` | 12.296.488 | `f9d0a2039f1fd028e98ea78e7edb6e792337245c411a65778f4c17d33570c8e4` |
  | `Prime-Photos-windows-x64.zip` | 8.479.078 | `5233e6e0b72c6e2b9775d022420edcec14a5a97cf3a335870477aaed5cbae4c4` |
  | `Prime-Photos-macos-arm64.dmg` | 9.429.019 | `a2cb9a520ef83ad137f7171758507c8194ab92c6a1ceabdb7127bf4e8ab70843` |

  Das DMG wurde **manuell** angehängt (§4); sein sha256 nach dem Upload war identisch mit der lokalen
  Datei.
- **Release-Notes:** `generate_release_notes: true` erzeugte beim **ersten** Release nur die Zeile
  `**Full Changelog**: https://github.com/reisi007/prime-photos/commits/v0.1.0` (kein Vorgänger-Tag,
  also keine Commit-Liste); die Beschreibung wurde danach von Hand ersetzt. Titel des Releases:
  `v0.1.0`.
- **DMG-Inhalt geprüft:** gemountet → `CFBundleShortVersionString = 0.1.0`, `CFBundleVersion = 1`,
  `CFBundleIdentifier = de.reisinger.prime-photos`; `codesign --verify --deep --strict` auf das
  enthaltene Bundle **ok**; `hdiutil verify` **VALID**.

**Durch den zweiten echten Lauf belegt (2026-10-17):**

- **Release ausgelöst:** annotierter Tag `v0.1.1` auf Commit `57ca172`; GitHub-Release `v0.1.1`,
  veröffentlicht 2026-10-17T17:03:56Z, **nicht** Draft, **nicht** Pre-Release.
- **Run:** GitHub-Actions-Run `39051515118` (`release.yml`, ausgelöst durch den Tag-Push). Jobs
  `Build windows-x64` (8m9s), `Build linux-x64` (7m12s), `Publish GitHub Release` (12s) — alle grün.
- **Assets** (Name — Bytes — sha256):

  | Asset | Bytes | sha256 |
  |---|---|---|
  | `Prime-Photos-linux-x64.tar.gz` | 12.308.405 | `4ccf24e687c3537a5e78e8302ff87132583928d3440e9264dd2afb8673fea1be` |
  | `Prime-Photos-macos-arm64.dmg` | 9.426.818 | `51a4f9425be8a461c381eefa48aca892f816fcd77039ff48fb81573dd1249446` |
  | `Prime-Photos-macos-arm64.zip` | 8.489.069 | `7a18cb9a3851762b9c94458d90f7e407d1e380f55fa27118156981ce0cb83b7b` |
  | `Prime-Photos-windows-x64.zip` | 8.579.930 | `ca02d28cc4561b1a465606db683dce26cdf7e6bfbd546fbf476e16fcc073e4b7` |

  Die Tabelle ist der **historische** Beleg des Release-Stands vom 2026-10-17. Das ZIP-Asset
  `Prime-Photos-macos-arm64.zip` wurde **am 2026-10-17 nachträglich entfernt** (Entscheidung:
  für macOS wird nur noch das DMG ausgeliefert) — `v0.1.1` trägt seither genau drei Assets
  (`linux-x64.tar.gz`, `macos-arm64.dmg`, `windows-x64.zip`); `v0.1.0` war ohnehin DMG-only.

  Zip und DMG wurden **manuell** ans Release gehängt (§4) — der Workflow baut nur Windows/Linux.
  Der `sha256` des DMG war nach dem Upload identisch mit der lokalen Datei (`shasum -a 256`).
- **macOS-Bundle (lokal aus dem Tag gebaut, §4):** `./packaging/make-app.sh` mit `VERSION=0.1.1`,
  `BUILD=2`, ad-hoc signiert, Volname `Prime Photos`; `CFBundleShortVersionString = 0.1.1`,
  `CFBundleVersion = 2`, `CFBundleIdentifier = de.reisinger.prime-photos`; der Commit-Stempel im
  Über-Fenster steht dank `touch build.rs` auf `57ca172`; `hdiutil verify` auf dem DMG: **VALID**.
- **Windows unsigniert:** die Authenticode-Schritte des Workflows wurden ohne Secrets übersprungen
  (§3) — dieselbe Lage wie bei v0.1.0.
- **Release-Notes:** `generate_release_notes: true` erzeugte diesmal eine echte Commit-Liste —
  `**Full Changelog**: https://github.com/reisi007/prime-photos/compare/v0.1.0...v0.1.1`.
  Titel des Releases: `v0.1.1`.
- **Noch nicht live abgenommen:** die beiden 0.1.1-Verhaltensänderungen — Ordner *während* eines
  Laufs hinzufügen; Laufwerk abziehen/anklemmen → Vollscan + Wiederanlauf — sind noch nicht an
  einem echten Laufwerk bestätigt (im Ledger als offener Punkt geführt).

**Durch den dritten echten Lauf belegt (2026-10-17):**

- **Release ausgelöst:** annotierter Tag `v0.1.2` (Tag-Objekt `ca2d140e…`) auf Commit `1aceb25`;
  GitHub-Release `v0.1.2`, veröffentlicht 2026-10-17T18:59:31Z, **nicht** Draft, **nicht**
  Pre-Release.
- **Run:** GitHub-Actions-Run `39059880076` (`release.yml`, ausgelöst durch den Tag-Push,
  `headSha = 1aceb25`). Jobs `Build linux-x64` (4m45s), `Build windows-x64` (8m38s),
  `Publish GitHub Release` (10s) — alle grün.
- **Assets** (Name — Bytes — sha256):

  | Asset | Bytes | sha256 |
  |---|---|---|
  | `Prime-Photos-linux-x64.tar.gz` | 12.318.616 | `eaf7f67f7f8d916d7d654bb63035b568c43d378a1f0da99c943e18931eaedd20` |
  | `Prime-Photos-macos-arm64.dmg` | 9.441.910 | `dcf1ae910738d990bda524669f17f263cc64d7fa67fb0dda8fd9ec3fcf425f7b` |
  | `Prime-Photos-windows-x64.zip` | 8.588.756 | `538a1d0c22a413164f09387ad375e72219cac238fe3b6f37d1c119b4c5a41adc` |

  `v0.1.2` trägt damit von Anfang an nur **drei** Assets (das macOS-ZIP entfällt seit der
  Asset-Entscheidung vom 2026-10-17, §4). Das DMG wurde **manuell** ans Release gehängt (§4) — der
  Workflow baut nur Windows/Linux; seine sha256 wurde gegen die lokale Datei geprüft.
- **macOS-Bundle (lokal aus dem Tag gebaut, §4):** `./packaging/make-app.sh` mit `VERSION=0.1.2`,
  `BUILD=2`, ad-hoc signiert, Volname `Prime Photos`; `CFBundleShortVersionString = 0.1.2`,
  `CFBundleVersion = 2`, `CFBundleIdentifier = de.reisinger.prime-photos` (identisch im lokalen
  `target/dist`-Bundle und im installierten `/Applications`-Bundle, per `plutil -p` geprüft); der
  Commit-Stempel im Über-Fenster steht dank `touch build.rs` auf `1aceb25`; `hdiutil verify` auf dem
  DMG: **VALID**.
- **Windows unsigniert:** die Authenticode-Schritte des Workflows wurden ohne Secrets übersprungen
  (§3) — dieselbe Lage wie bei v0.1.0 und v0.1.1.
- **Release-Notes:** `generate_release_notes: true` erzeugte die Commit-Liste
  `**Full Changelog**: https://github.com/reisi007/prime-photos/compare/v0.1.1...v0.1.2`.
- **Inhalt dieses Releases:** das neue **Hintergrund-Verhalten** — das X versteckt nur das Fenster,
  die App läuft weiter; **zum damaligen Stand blieb das Dock-Icon** beim versteckten Fenster sichtbar
  (durch den 0.1.3-Fix inzwischen überholt: das Dock-Icon folgt der Fenstersichtbarkeit, und beim
  stillen Login-Item-Start wird die erste AppKit-Aktivierung ignoriert); zurück kommt man per
  App-Neustart oder Tray-Eintrag, und es läuft **immer nur eine Instanz** (macOS `LSMultipleInstancesProhibited` plus
  Socket-Wächter). Dazu die README-Aktualisierung (jetzt versionsfrei, Regel in `AGENTS.md`) und die
  macOS-Asset-Policy (nur DMG).
- **Live abgenommen:** der User hat das Hintergrund-Verhalten am 0.1.2-Build am 2026-10-17 manuell
  abgenommen („manuell ok").
- **Weiterhin offen (kein 0.1.2-Defekt):** Windows/Linux werden weiterhin nur **kompiliert**, nicht
  laufen getestet; die Live-Abnahme der **Laufwerk-Rückkehr** aus einem älteren Befund steht noch
  aus (eigener Ledger-Punkt).

**Durch den vierten echten Lauf belegt (2026-10-19):**

- **Release ausgelöst:** annotierter Tag `v0.1.3` (Tag-Objekt `dafed2d…`) auf Commit `bb8b54c`;
  GitHub-Release `v0.1.3`, veröffentlicht 2026-10-19T09:02:52Z, **nicht** Draft, **nicht** Pre-Release.
- **Runs:** Push-CI `39225782646` und Release-Workflow `39226119742` (`release.yml`, ausgelöst durch
  den Tag-Push); Linux (7m03s), Windows (8m06s) und `Publish GitHub Release` (11s) — alle grün.
- **Assets** (Name — Bytes — sha256):

  | Asset | Bytes | sha256 |
  |---|---|---|
  | `Prime-Photos-linux-x64.tar.gz` | 12.319.483 | `fbefabd6ae3243372557e7a967c4e1430b66b9bc38411c5d5a894938efce160b` |
  | `Prime-Photos-macos-arm64.dmg` | 9.441.494 | `98250242b6b43c14aac0cbd047ab84182456274b2d0afa2dbe966feb62542117` |
  | `Prime-Photos-windows-x64.zip` | 8.587.250 | `a80bf168a0d6c364ffa3c7a131feafd5ad05cb445ec218adc2e508ed6b0f8ea0` |

  `v0.1.3` trägt drei Assets. Das macOS-DMG wurde **manuell** angehängt (§4); sein SHA-256-Digest
  stimmt mit der lokalen Datei überein.
- **macOS-Bundle (lokal aus dem Release-Commit gebaut, §4):** `VERSION=0.1.3`, `BUILD=3`, ad-hoc
  signiert, Volname `Prime Photos`; `CFBundleShortVersionString = 0.1.3`, `CFBundleVersion = 3`,
  `CFBundleIdentifier = de.reisinger.prime-photos`; Commit-Stempel `bb8b54c`. `codesign --verify`
  auf Bundle und `hdiutil verify` auf DMG: **gültig**. Das Bundle wurde in `/Applications` installiert.
- **Windows unsigniert:** Authenticode-Schritte wurden mangels Secrets übersprungen (§3).
- **Release-Notes:** `generate_release_notes: true` erzeugte
  `**Full Changelog**: https://github.com/reisi007/prime-photos/compare/v0.1.2...v0.1.3`.
- **Inhalt dieses Releases:** stiller Login-Item-Start ohne Fenster oder Dock-Icon. Die erste
  `NSApplicationDidBecomeActiveNotification` wird beim stillen Start als Launch-Aktivierung behandelt,
  nicht als Fenster-öffnen-Anfrage. Der Nutzer bestätigte das Verhalten nach echtem Ab-/Anmelden.

**Weiterhin offen / nicht verifiziert:**

- **SignPath (§3.1) nicht live:** Registrierung/Freigabe durch die SignPath Foundation steht aus,
  ebenso `SIGNPATH_API_TOKEN` und die vier Slugs; bis dahin wird Windows **unsigniert**
  veröffentlicht. Der Signaturschritt (`Get-AuthenticodeSignature`) wurde nie ausgeführt.
- **GPG (§3.2) nicht live:** Release-Schlüssel, `GPG_PRIVATE_KEY`/`GPG_PASSPHRASE`/`GPG_KEY_ID` und
  der Fingerprint in der Doku stehen aus; bis dahin wird Linux **unsigniert** veröffentlicht. Das
  Skript ist nur lokal mit einem Wegwerf-Schlüssel geprüft.
- **Linux-`.deb` (§3.2.1) nicht live:** Es ist noch kein Release mit einem `.deb` erschienen; das
  Paket wurde nur lokal gebaut und mit `dpkg-deb -I`/`dpkg-deb -c` geprüft (Inhalt und
  `Depends` inkl. der `dlopen`ten AppIndicator-Alternative). Installation auf einem
  Debian/Ubuntu-Rechner, Desktop-Eintrag und Icon in der Anwendungsübersicht sind **nicht**
  abgenommen.
- macOS-Notarisierung/Stapling (§6) nicht eingerichtet und nicht geprüft.
- Keine SHA256-Prüfsummen-**Dateien** im Release (nicht implementiert); die GitHub-API liefert je
  Asset aber ein `sha256`-Digest (§2).
- **Artifact Attestations (§3.3) nicht live verifiziert:** Sie entstehen erst ab dem ersten mit
  diesem Workflow gebauten Release; `gh attestation verify` wurde gegen noch kein Release ausgeführt.
- **Dependabot-Auto-Merge nicht live verifiziert:** der erste echte Dependabot-PR muss zeigen,
  dass das Label `automerge` bei Patch/Minor gesetzt und der Merge erst nach grünem `CI`-Lauf
  ausgeführt wird; Major-Updates dürfen kein Label erhalten.
- **Beobachtung (nicht Teil dieses Stands):** beide Job-Arten melden `Node.js 20 is deprecated` für
  `actions/checkout@v4`, `actions/upload-artifact@v4`, `actions/download-artifact@v4` (werden auf
  Node.js 24 gezwungen); außerdem der Hinweis, dass `ubuntu-latest` ab 2026-10-19 auf Ubuntu 26
  migriert. Die Anhebung ist eine eigene, spätere Welle.

**Durch den fünften echten Lauf belegt (2026-10-26):**

- **Release ausgelöst:** annotierter Tag `v0.1.4` (Tag-Objekt `e0146a7…`) auf Commit `34b0f05`;
  GitHub-Release `v0.1.4`, veröffentlicht 2026-10-26T06:53:04Z, **nicht** Draft, **nicht**
  Pre-Release. Titel des Releases: `v0.1.4`.
- **Runs:** Push-CI `40281685970` (`ci.yml`, Linux build & test) grün; Release-Workflow `40281848886`
  (`release.yml`, ausgelöst durch den Tag-Push) — Jobs `Build linux-x64` (5m27s),
  `Build windows-x64` (5m42s), `Publish GitHub Release` (12s), alle grün.
- **Ratchet-Gate in der CI:** der Push-CI-Lauf enthält den Schritt `Ratchet quality gates`
  (`ratchet-cli`, Modus `validate`) als grünen Schritt; der Release-Workflow `release.yml` hat diesen
  Schritt weiterhin **nicht**.
- **Assets** (Name — Bytes — sha256):

  | Asset | Bytes | sha256 |
  |---|---|---|
  | `Prime-Photos-linux-x64.tar.gz` | 12.332.746 | `343ae18da13bd2e6e4173f76282b4f631561af3349ede9a3a9afde4f728233fd` |
  | `Prime-Photos-macos-arm64.dmg` | 9.563.611 | `21439fc923800cadb12ac4d19cff83b2d9087bc9d1390e426c206e9bcc8ee667` |
  | `Prime-Photos-windows-x64.zip` | 8.600.210 | `0ad58f4b6458ed03e27125f254ce91655b7ebb5e4471595e97189613514ca072` |

  `v0.1.4` trägt drei Assets. Das DMG wurde **manuell** ans Release gehängt (§4); sein über die
  GitHub-API gemeldeter `sha256`-Digest ist identisch mit dem der lokalen Datei
  (`shasum -a 256`).
- **macOS-Bundle (lokal gebaut, §4):** `VERSION=0.1.4`, `BUILD=4`, erstmals mit dem neuen
  Signatur-Default — Identität `Prime Photos Local Signer` statt ad-hoc (`d360174`); Commit-Stempel
  `34b0f05` dank `touch build.rs`; `CFBundleShortVersionString = 0.1.4`, `CFBundleVersion = 4`,
  `CFBundleIdentifier = de.reisinger.prime-photos`, `LSUIElement = true`; `codesign --verify --strict`
  gültig; `hdiutil verify` auf dem DMG: **VALID**. Volname `Prime Photos`; Installation nach
  `/Applications` mit `ditto`.
- **Live abgenommen (Dock-Icon, am 0.1.4-Build, zwei volle Zyklen):** Beobachtung am **laufenden**
  Build — aus den Artefakten nicht reproduzierbar (die belegen Endzustand, Commit-Stempel und
  Signatur, nicht das Laufzeitverhalten). Fenster mit dem roten X schließen ⇒ `lsappinfo` wechselt
  auf `type="UIElement"`, die **Dock-Kachel verschwindet innerhalb von 1–2 s**, die App läuft weiter;
  erneutes Öffnen (`open`) ⇒ `type="Foreground"`, Dock-Kachel und Fenster sind zurück. Geprüft über
  `lsappinfo info -app de.reisinger.prime-photos` und die Dock-Kachel-Liste per System Events.
- **Signatur-Default (§4), Wirkung noch nicht abgenommen:** erwartet war, dass der
  Schlüsselbund-Dialog nach einem selbst gebauten Update ausbleibt, weil das Designated Requirement
  über Rebuilds stabil ist. Beim Start des 0.1.4-Bundles erschien das `SecurityAgent`-Fenster
  („Prime Photos möchte deine vertraulichen Informationen verwenden …") erneut und verschwand nach
  wenigen Sekunden von selbst; die App meldete sich danach normal an. Der Default bleibt die richtige
  Wahl (stabiles Designated Requirement statt cdhash pro Build) — belegt ist die Wirkung damit
  weiterhin nicht, dieselbe Einordnung wie in §4 und `packaging/README.md`.
- **Windows unsigniert:** Authenticode-Schritte mangels Secrets übersprungen (§3).
- **Release-Notes:** `generate_release_notes: true` erzeugte
  `**Full Changelog**: https://github.com/reisi007/prime-photos/compare/v0.1.3...v0.1.4`.
- **Inhalt dieses Releases:** Fortschritt/ETA zählen nur noch den **aktuellen** Upload (Skips
  erscheinen nur in der Ergebniszeile, Plan-Zeit-Filter); das Dock-Icon folgt der Fenstersichtbarkeit
  (verschwindet beim Schließen, kommt beim Öffnen zurück); Ratchet-Qualitätsgates in der CI; dazu der
  Signatur-Default für **lokale** Bundles (ad-hoc nur noch als Rückfall). Das Wurzel-README bleibt
  versionsfrei.

**Durch den sechsten echten Lauf belegt (2026-10-26):**

- **Release ausgelöst:** annotierter Tag `v0.1.5` auf Commit `2e179fe` (`chore(release): prepare
  v0.1.5`); GitHub-Release `v0.1.5`, veröffentlicht 2026-10-26T22:06:41Z, **nicht** Draft, **nicht**
  Pre-Release — https://github.com/reisi007/prime-photos/releases/tag/v0.1.5
- **Runs:** Push-CI `40405073604` (`ci.yml`: Ratchet-Gate + `cargo build`/`cargo test`) grün;
  Release-Workflow `40408805334` (`release.yml`, ausgelöst durch den Tag-Push) — Jobs
  `Build linux-x64` (5m21s), `Build windows-x64` (7m41s), `Publish GitHub Release` (13s), alle grün.
- **Assets** (Name — Bytes — sha256):

  | Asset | Bytes | sha256 |
  |---|---|---|
  | `Prime-Photos-linux-x64.tar.gz` | 12.335.506 | `a3f9ce0a61c59fa5b0155e8413c491caea9adf474240c32ac6ab64fb9ae96ed3` |
  | `Prime-Photos-macos-arm64.dmg` | 9.564.117 | `b1a4edb50a53d72bcff3e5abbff352932f2ffa404bd03e363abb34f44c2d6739` |
  | `Prime-Photos-windows-x64.zip` | 8.603.858 | `518729cf34a4a48821d52babb7af5ca3aef372ffb0f09407042cea11a3947c4b` |

  `v0.1.5` trägt drei Assets. Der über die GitHub-API gemeldete `sha256`-Digest des DMG ist identisch
  mit dem der lokalen Datei.
- **macOS-Bundle (lokal gebaut, §4):** Version `0.1.5`/Build `5`, mit der Identität
  `Prime Photos Local Signer` signiert; Commit-Stempel `2e179fe`; `codesign --verify` gültig,
  `hdiutil verify` auf dem DMG: **VALID**. Das Bundle wurde in diesem Lauf **nicht** nach
  `/Applications` installiert und **nicht** gestartet; an Amazon-Kontodaten wurde nichts geändert.
- **Release-Notes:** vom Workflow erzeugt (`generate_release_notes: true`), Vergleichsbereich
  `v0.1.4...v0.1.5`.
- **Nicht abgenommen in diesem Lauf:** Windows/Linux werden weiterhin nur **kompiliert**, nicht
  laufen getestet; eine Live-Abnahme eines echten Amazon-Uploads ist mit diesem Lauf **nicht**
  belegt.

**Durch den siebten echten Lauf belegt (2026-10-28):**

- **Release ausgelöst:** annotierter Tag `v0.1.6` auf Commit `0c35621` (`chore(release): prepare
  v0.1.6`); GitHub-Release `v0.1.6`, veröffentlicht `2026-10-28T09:23:37Z`, **nicht** Draft,
  **nicht** Pre-Release — https://github.com/reisi007/prime-photos/releases/tag/v0.1.6
- **Runs:** Push-CI `40662445684` (`ci.yml`: Ratchet-Gate + `cargo build`/`cargo test`) grün;
  Release-Workflow `40662710132` (`release.yml`, ausgelöst durch den Tag-Push) — Jobs
  `Build linux-x64` (5m01s), `Build windows-x64` (8m48s), `Publish GitHub Release` (11s), alle grün.
  Die Windows-Certificate-Prep- und Signaturschritte wurden mangels Secrets übersprungen (§3).
- **Assets** (Name — Bytes — sha256):

  | Asset | Bytes | sha256 |
  |---|---:|---|
  | `Prime-Photos-linux-x64.tar.gz` | 12.385.185 | `02231f8853dcfd509e1c7319ed6081a682f3c447b1d570d612ff9ba0092fc832` |
  | `Prime-Photos-macos-arm64.dmg` | 9.614.426 | `ba4773532e005b52c4fd6b87d3abec2e386bf4048d6de1267323f2525b196acd` |
  | `Prime-Photos-windows-x64.zip` | 8.659.727 | `70de4f35844a3581544135c36dd984e1717c06b641d99bd12e0a4a6c26202c73` |

  Das DMG wurde **lokal** erstellt und manuell ans Release gehängt (§4); sein lokaler SHA-256-Digest
  stimmt mit dem von GitHub gemeldeten Asset-Digest überein.
- **macOS-Bundle (lokal aus dem Release-Commit gebaut, §4):** `VERSION=0.1.6`, `BUILD=6`, mit
  `Prime Photos Local Signer` signiert; About-Commit-Stempel `0c35621`. Das Bundle wurde nach
  `/Applications/Prime Photos.app` installiert; `codesign --verify` war erfolgreich. Das lokal
  erstellte DMG bestand `hdiutil verify` (**VALID**). `hdiutil` gab die bereits in §4 dokumentierte
  Deprecation-Warnung aus; ein Ersatzwerkzeug wurde nicht verwendet. Das installierte Bundle wurde
  **nicht gestartet**.
- **Release-Notes:** vom Workflow erzeugt (`generate_release_notes: true`), Vergleichsbereich
  `v0.1.5...v0.1.6`.
- **Inhalt dieses Releases:** Upload-Ziele spiegeln den Quellpfad sowohl für konfigurierte als auch
  für einmalige Uploads; dazu kommen Empty-/Dedup-Preflight und fail-closed Behandlung des
  Upload-Ziels. Mit diesem Release-Build wurde **kein Live-Upload zu Amazon** durchgeführt.
- **Verifikationsgrenze:** Windows und Linux wurden im Release-CI kompiliert; Laufzeittests oder
  plattformübergreifende Verifikation sind damit nicht belegt.

**Durch den achten echten Lauf belegt (2026-10-29):**

- **Release ausgelöst:** annotierter Tag `v0.1.7` auf Commit
  `7f91ec1ef1787b2231ddcdd7d29cd79f6e2cb48b`; GitHub-Release `v0.1.7`, veröffentlicht
  `2026-10-29T07:44:35Z`, **nicht** Draft, **nicht** Pre-Release —
  [GitHub Release v0.1.7](https://github.com/reisi007/prime-photos/releases/tag/v0.1.7).
  Paketversion `0.1.7`, macOS-Build `7`.
- **Runs:** [Push-CI `40836108085`](https://github.com/reisi007/prime-photos/actions/runs/40836108085)
  (Ratchet-Gate sowie Linux-Build und -Tests) grün; [Release-Workflow `40836346965`](https://github.com/reisi007/prime-photos/actions/runs/40836346965)
  (`release.yml`, ausgelöst durch den Tag-Push) grün — `Build linux-x64` (6m34s),
  `Build windows-x64` (9m22s), `Publish GitHub Release` (13s). Die Windows-Signaturschritte wurden
  mangels Signatur-Secrets übersprungen. Die Linux- und Windows-Jobs kompilieren; daraus sind keine
  Laufzeittests auf diesen Plattformen belegt.
- **Assets** (Name — Bytes — SHA-256-Digest laut GitHub-API):

  | Asset | Bytes | sha256 |
  |---|---:|---|
  | `Prime-Photos-linux-x64.tar.gz` | 12.389.730 | `85e0cffcee49f25bba0ba2e18dff415a00a0a5b45b28fe7d437f209ffa7ac0a3` |
  | `Prime-Photos-macos-arm64.dmg` | 9.619.748 | `b815c3451d068cee1b015ef61980f4d624ddf04121ee417eeffb88ec38d7abbc` |
  | `Prime-Photos-windows-x64.zip` | 8.663.128 | `3af4b67dedc666c7e8a33f1dc86e8c8e410edb562f702835752c5d4477c691fe` |

  Das GitHub-Release enthält genau diese drei Assets. Das DMG wurde lokal erstellt; sein lokaler
  SHA-256-Digest (`shasum -a 256`) stimmt mit dem von GitHub gemeldeten Asset-Digest überein.
- **macOS-Bundle (lokal aus dem Tag-Commit gebaut, §4):** `VERSION=0.1.7`, `BUILD=7`; vor dem Build
  wurde `touch build.rs` ausgeführt. Mit `Prime Photos Local Signer` signiert; Commit-Stempel im
  Release-Binary `7f91ec1`. `Info.plist`: Version `0.1.7`, Build `7`, Identifier
  `de.reisinger.prime-photos`. `codesign --verify --strict --verbose=2` war erfolgreich. Das DMG
  trägt den Volume-Namen `Prime Photos`; `hdiutil verify` meldete **checksum VALID** (zusätzlich
  erschien die in §4 dokumentierte Deprecation-Warnung).
- **Installation und Hintergrundstart:** Das Bundle wurde mit `ditto` nach
  `/Applications/Prime Photos.app` installiert; Codesignatur und `Info.plist`-Werte wurden dort
  erneut geprüft. Anschließend wurde es mit `open -j` verborgen gestartet. `lsappinfo info -app
  de.reisinger.prime-photos` zeigte den Executable-Pfad unter `/Applications/Prime Photos.app`,
  `type="UIElement"`, ARM64, `Version="7"` und PID `98264`. Die Login-Item-Einstellung wurde nicht
  geändert.
- **Lokale Prüfbelege (Befehle → beobachtetes Ergebnis):** Die ersten sechs Befehle liefen mit
  Arbeitsverzeichnis `target/dist-v0.1.7`; die dort angegebenen Pfade `Prime Photos.app` und
  `Prime-Photos-macos-arm64.dmg` sind relativ zu diesem Verzeichnis. Die anschließenden Prüfungen
  am installierten Bundle richten sich gegen `/Applications/Prime Photos.app` und verwenden dort
  absolute Pfade; die `lsappinfo`-Abfrage adressiert die laufende App stattdessen über die
  Bundle-ID `de.reisinger.prime-photos`, nicht über einen Pfad.

  | Befehl (cwd `target/dist-v0.1.7`) | Ergebnis |
  |---|---|
  | `codesign --verify --strict --verbose=2 "Prime Photos.app"` | erfolgreich |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "Prime Photos.app/Contents/Info.plist"` | `0.1.7` |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "Prime Photos.app/Contents/Info.plist"` | `7` |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "Prime Photos.app/Contents/Info.plist"` | `de.reisinger.prime-photos` |
  | `hdiutil verify "Prime-Photos-macos-arm64.dmg"` | `checksum VALID` |
  | `shasum -a 256 "Prime-Photos-macos-arm64.dmg"` | `b815c3451d068cee1b015ef61980f4d624ddf04121ee417eeffb88ec38d7abbc`, identisch mit dem GitHub-API-Digest oben |

  | Befehl (installiertes Bundle) | Ergebnis |
  |---|---|
  | `codesign --verify --strict --verbose=2 "/Applications/Prime Photos.app"` | erfolgreich |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "/Applications/Prime Photos.app/Contents/Info.plist"` | `0.1.7` |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "/Applications/Prime Photos.app/Contents/Info.plist"` | `7` |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "/Applications/Prime Photos.app/Contents/Info.plist"` | `de.reisinger.prime-photos` |
  | `lsappinfo info -app de.reisinger.prime-photos` | `type="UIElement"`, ARM64, `Version="7"`; Executable unter `/Applications/Prime Photos.app` |
- **Manueller UI-Smoke-Test:** Bei isolierten Debug-Starts wurden die nativen macOS-Menülabels unter
  „App“ und „Edit“ auf Deutsch und Englisch geprüft. Dass der Tray vor der Anmeldung nicht vorhanden
  war, war erwartet. Es wurden weder Live-Anmeldung noch ein manuell initiierter Upload verifiziert.
  Die nativen Menüs werden hier als
  Prime-Photos-UI geprüft, nicht aus einem Amazon-Verhalten abgeleitet.
- **Inhalt dieses Releases:** die sechs Audit-Fixes #3, #4, #5, #6, #7 und #8.
- **Release-Notes:** vom Workflow erzeugt (`generate_release_notes: true`):
  `**Full Changelog**: https://github.com/reisi007/prime-photos/compare/v0.1.6...v0.1.7`.

**Durch den neunten echten Lauf belegt (2026-11-01):**

- **Release ausgelöst:** annotierter Tag `v0.1.8` (Tag-Objekt `f5425f9d…`) auf Commit
  `b2f895e29b05c0f551a194447fcbd207a7f5e691`; GitHub-Release `v0.1.8`, veröffentlicht
  `2026-11-01T09:20:29Z`, **nicht** Draft, **nicht** Pre-Release —
  [GitHub Release v0.1.8](https://github.com/reisi007/prime-photos/releases/tag/v0.1.8).
  Paketversion `0.1.8`, macOS-Build `8`.
- **Runs:** [Push-CI `41292136726`](https://github.com/reisi007/prime-photos/actions/runs/41292136726)
  grün; [Release-Workflow `41292138270`](https://github.com/reisi007/prime-photos/actions/runs/41292138270)
  (`release.yml`, ausgelöst durch den Tag-Push) grün — `Build linux-x64` (431 s),
  `Build windows-x64` (408 s), `Publish GitHub Release` (15 s). Die SignPath-Schritte (Upload
  unsigned Windows binary / Submit SignPath signing request / Replace / Verify) und
  `Sign Linux release artifacts (GPG)` wurden übersprungen; `Attest build provenance` war
  **success**. Damit ist das Windows-`.zip` unsigniert, und es gibt keine `.asc`.
- **Attestations (live geprüft):** `gh attestation verify <asset> --repo reisi007/prime-photos`
  endete für `Prime-Photos-linux-x64.tar.gz`, `Prime-Photos-linux-x64.deb` und
  `Prime-Photos-windows-x64.zip` mit Exit 0; die JSON-Ausgabe enthält je ein Sigstore-Bundle. Das
  macOS-DMG ist **nicht** attestiert (manuell angehängt, nicht workflow-gebaut).
- **Assets** (Name — Bytes — SHA-256-Digest laut GitHub-API):

  | Asset | Bytes | sha256 |
  |---|---:|---|
  | `Prime-Photos-linux-x64.deb` | 10.432.474 | `ed823f4d26c927845e8462b126bde8b33f7d9d4bfa101006fd3dee5cfdb31457` |
  | `Prime-Photos-linux-x64.tar.gz` | 14.079.216 | `eb90af9ccd0810443c7f3b93e6b5177f7248d590885126e61922b1da03da9a7c` |
  | `Prime-Photos-macos-arm64.dmg` | 9.635.451 | `b9270bd918a8fee54c13462ec5a2bb0c64225adad6c1bee9ede78906a197b51e` |
  | `Prime-Photos-windows-x64.zip` | 8.772.878 | `442c86e3ca46c47ba522a708ff04486d7e7f391e66107d8e49163843ca05ae3b` |

  `v0.1.8` trägt vier Assets — **erstmals** mit einem `.deb` (`v0.1.7` hatte nur tar.gz, dmg und
  zip). Das DMG wurde lokal gebaut und nachträglich von Hand hochgeladen; sein lokaler
  `shasum -a 256`-Digest stimmt mit dem von GitHub gemeldeten Asset-Digest überein.
- **macOS-Bundle (lokal aus dem Tag-Commit gebaut, §4):** `VERSION=0.1.8`, `BUILD=8`; vor dem Build
  wurde `touch build.rs` ausgeführt. **Ad-hoc signiert** (`codesign --sign -`) — erstes Release mit
  dem neuen ad-hoc-Standard (§4). `codesign -dv --verbose=2`: `Signature=adhoc`,
  `flags=0x10002(adhoc,runtime)`, `TeamIdentifier=not set`, `Identifier=de.reisinger.prime-photos`.
  `codesign --verify --strict --verbose=2` war erfolgreich („valid on disk“, „satisfies its
  Designated Requirement“). Commit-Stempel im Release-Binary: `b2f895e`. `Info.plist`:
  `CFBundleShortVersionString 0.1.8`, `CFBundleVersion 8`,
  `CFBundleIdentifier de.reisinger.prime-photos`. `lipo -archs`: `arm64`. Das DMG trägt den
  Volume-Namen `Prime Photos`; `hdiutil verify` meldete **checksum VALID** (zusätzlich erschien die
  in §4 dokumentierte Deprecation-Warnung).
- **Installation und Hintergrundstart:** Das Bundle wurde mit `ditto` nach
  `/Applications/Prime Photos.app` installiert; `codesign --verify` war dort erfolgreich
  (`Signature=adhoc`), Version `0.1.8`, Build `8`. Gestartet mit
  `open -a "/Applications/Prime Photos.app"`; `lsappinfo info -app de.reisinger.prime-photos`
  zeigte `bundle path="/Applications/Prime Photos.app"`,
  `executable path="/Applications/Prime Photos.app/Contents/MacOS/prime-photos"`,
  `type="Foreground"`, `Version="8"`, `Arch=ARM64` und PID `31803`.
- **Lokale Prüfbelege (Befehle → beobachtetes Ergebnis):** Die Befehle am lokalen Bundle liefen im
  Build-Ausgabeverzeichnis aus §4 (`target/dist`); die dort angegebenen Pfade `Prime Photos.app`
  und `Prime-Photos-macos-arm64.dmg` sind relativ zu diesem Verzeichnis.

  | Befehl (cwd `target/dist`) | Ergebnis |
  |---|---|
  | `codesign --verify --strict --verbose=2 "Prime Photos.app"` | erfolgreich („valid on disk“, „satisfies its Designated Requirement“) |
  | `codesign -dv --verbose=2 "Prime Photos.app"` | `Signature=adhoc`, `flags=0x10002(adhoc,runtime)`, `TeamIdentifier=not set`, `Identifier=de.reisinger.prime-photos` |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "Prime Photos.app/Contents/Info.plist"` | `0.1.8` |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "Prime Photos.app/Contents/Info.plist"` | `8` |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "Prime Photos.app/Contents/Info.plist"` | `de.reisinger.prime-photos` |
  | `lipo -archs "Prime Photos.app/Contents/MacOS/prime-photos"` | `arm64` |
  | `hdiutil verify "Prime-Photos-macos-arm64.dmg"` | `checksum VALID` |
  | `shasum -a 256 "Prime-Photos-macos-arm64.dmg"` | `b9270bd918a8fee54c13462ec5a2bb0c64225adad6c1bee9ede78906a197b51e`, identisch mit dem GitHub-API-Digest oben |

  | Befehl (gemountetes DMG) | Ergebnis |
  |---|---|
  | `hdiutil attach -nobrowse -readonly "Prime-Photos-macos-arm64.dmg"` | gemountet unter `/Volumes/Prime Photos`; das Volume enthält genau `Prime Photos.app` |
  | `codesign --verify --verbose=2 "/Volumes/Prime Photos/Prime Photos.app"` | erfolgreich |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "/Volumes/Prime Photos/Prime Photos.app/Contents/Info.plist"` | `0.1.8` |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "/Volumes/Prime Photos/Prime Photos.app/Contents/Info.plist"` | `8` |
  | `hdiutil detach "/Volumes/Prime Photos"` | ausgeworfen |

  | Befehl (installiertes Bundle) | Ergebnis |
  |---|---|
  | `codesign --verify "/Applications/Prime Photos.app"` | erfolgreich, `Signature=adhoc` |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "/Applications/Prime Photos.app/Contents/Info.plist"` | `0.1.8` |
  | `/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "/Applications/Prime Photos.app/Contents/Info.plist"` | `8` |
  | `open -a "/Applications/Prime Photos.app"` | gestartet |
  | `lsappinfo info -app de.reisinger.prime-photos` | `bundle path="/Applications/Prime Photos.app"`, `executable path="/Applications/Prime Photos.app/Contents/MacOS/prime-photos"`, `type="Foreground"`, `Version="8"`, `Arch=ARM64`, PID `31803` |
- **Manueller UI-Smoke-Test:** Das installierte Bundle wurde mit
  `--demo --screenshot <pfad> --size 1400x900` gestartet; der Screenshot wurde erzeugt und visuell
  geprüft (Queue-Tabelle, Ordner-Karten, Statusfarben, Kontoblock in der Seitenleiste — wie im
  verifizierten 0.1.8-Screenshot-Satz).
- **Verifikationsgrenze:** Mit diesem Release-Build wurde **kein** Live-Upload zu Amazon
  durchgeführt. Ob Benachrichtigungen und `SMAppService`-Autostart mit einem ad-hoc signierten
  Bundle funktionieren, ist weiterhin **nicht** verifiziert. Das `.deb`-Asset wurde heruntergeladen
  (Digest identisch mit dem GitHub-API-Digest) und mit `ar`/`tar` geprüft (Kontrollfelder, 32
  Einträge — 21 Verzeichnisse und 11 Dateien); `dpkg-deb` ist auf macOS nicht verfügbar, und auf
  einem Debian/Ubuntu-Rechner ist es weiterhin nicht installiert (offener Punkt,
  `AGENTS.todo.md`). Windows und Linux wurden im Release-CI nur kompiliert.

**Durch den zehnten echten Lauf belegt (2026-11-02):**

- **Release ausgelöst:** annotierter Tag `v0.1.9` (Tag-Objekt
  `ae3e68cc0999c9f8c094b5cf9eec0a3c72b94dd9`) auf Commit
  `e195abfaf435dcbc33734d4ad1ed785f6898b4d1`; GitHub-Release `v0.1.9`, veröffentlicht
  `2026-11-02T19:21:58Z`, **nicht** Draft, **nicht** Pre-Release —
  [GitHub Release v0.1.9](https://github.com/reisi007/prime-photos/releases/tag/v0.1.9).
  Paketversion `0.1.9`, macOS-Build `9`.
- **Release-CI:** [Workflow-Lauf `41508062172`](https://github.com/reisi007/prime-photos/actions/runs/41508062172)
  erfolgreich — `Build windows-x64` (5m43s), `Build linux-x64` (7m9s), `Publish GitHub Release`
  (24s). Die Windows-SignPath-Schritte und `Sign Linux release artifacts (GPG)` wurden übersprungen;
  `Attest build provenance` war erfolgreich. Eine manuelle `gh attestation verify`-Prüfung wurde
  nicht ausgeführt; das manuell angehängte macOS-DMG ist nicht workflow-attestiert. Die automatisch
  erzeugten Release-Notes verweisen auf den Full Changelog `v0.1.8...v0.1.9`.
- **Assets** (Name — Bytes — SHA-256-Digest laut GitHub-API):

  | Asset | Bytes | sha256 |
  |---|---:|---|
  | `Prime-Photos-linux-x64.deb` | 10.487.482 | `63ff9c8a7f1afb7a6c6dd146e552b36489c157c89eb25329241796667ac62b01` |
  | `Prime-Photos-linux-x64.tar.gz` | 14.205.381 | `a6511c2198ba016656f89614f9a953d6095f56223bfdcffff412e55eaae2183f` |
  | `Prime-Photos-macos-arm64.dmg` | 9.815.442 | `5f1ea3651a1622ba10c37ccf3b0d3d8a515e6354c5dbaf0ebd73b4a63168c40a` |
  | `Prime-Photos-windows-x64.zip` | 8.788.339 | `77e9b3681699c84c3f347f775af74419dbfb98cd459016ee382cce8650adde43` |

  Die Release enthält vier Assets; der lokale `shasum -a 256`-Digest des DMG stimmt mit dem
  GitHub-API-Digest überein.
- **macOS-Bundle und DMG (lokal aus dem Tag-Commit gebaut, §4):** Nach `touch build.rs` lief
  `VERSION=0.1.9 BUILD=9 CODESIGN_IDENTITY=- ./packaging/make-app.sh`. Das Bundle ist ad-hoc
  signiert (`Signature=adhoc`, `flags=0x10002(adhoc,runtime)`, `TeamIdentifier=not set`), hat die
  Kennung `de.reisinger.prime-photos` und Architektur `arm64`; `codesign --verify --strict
  --verbose=2` war erfolgreich. `Info.plist` nennt Version `0.1.9` und Build `9`, der Commit-Stempel
  `e195abf` wurde im Binary gefunden. Das DMG wurde aus `target/dist/Prime Photos.app` mit Volume-
  Namen `Prime Photos` erstellt; `hdiutil verify` meldete **checksum VALID**. Read-only gemountet
  waren Plist-Werte und `codesign`-Prüfung der App erfolgreich; anschließend wurde es ausgeworfen.
- **Installation und UI-Smoke:** Nach Bestätigung wurde `/Applications/Prime Photos.app` durch den
  Kandidaten ersetzt. Installierte Plist-Werte: Version `0.1.9`, Build `9`; Binary `arm64`, ad-hoc
  signiert, `codesign --verify` erfolgreich. Ein normaler App-Start wurde nicht geprüft. Der direkte
  Aufruf des installierten Executables im sicheren Demo-Modus
  `--demo=uploading --screenshot="$PWD/target/dist/Prime-Photos-v0.1.9-smoke.png" --size=1400x900`
  erzeugte einen visuell geprüften Screenshot. Dieser Demo-Modus führt keinen echten Upload aus und
  erzeugt keine Tray-Animation; ein Live-Upload zu Amazon wurde nicht durchgeführt.

**Durch den elften echten Lauf belegt (2026-11-04):**

- **Release ausgelöst:** Lightweight-Tag `v0.1.10` auf Commit
  `83faa2f2855f328884e1070eb6ebadaf3bbd3d61`; GitHub-Release `v0.1.10`, veröffentlicht
  `2026-11-04T07:33:28Z`, **nicht** Draft, **nicht** Pre-Release —
  [GitHub Release v0.1.10](https://github.com/reisi007/prime-photos/releases/tag/v0.1.10).
  Paketversion `0.1.10`, macOS-Build `10`.
- **Release-CI:** [Workflow-Lauf `41792040005`](https://github.com/reisi007/prime-photos/actions/runs/41792040005)
  erfolgreich — `Build windows-x64` (8m44s), `Build linux-x64` (6m10s),
  `Publish GitHub Release` (18s). `Attest build provenance` war erfolgreich. Die Windows-
  SignPath-Schritte und `Sign Linux release artifacts (GPG)` wurden übersprungen. Die reguläre
  [CI `41792021226`](https://github.com/reisi007/prime-photos/actions/runs/41792021226) war ebenfalls
  erfolgreich. Die automatisch erzeugten Release-Notes verweisen auf den Full Changelog
  `v0.1.9...v0.1.10`.
- **Assets** (Name — Bytes — SHA-256-Digest laut GitHub-API):

  | Asset | Bytes | sha256 |
  |---|---:|---|
  | `Prime-Photos-linux-x64.deb` | 10.475.454 | `1b7f949682f5b645b0ed075feafa9b91d7847412cef4add8c7634bfb7e0638f2` |
  | `Prime-Photos-linux-x64.tar.gz` | 14.209.173 | `d7dcebf203fe1fe5d41c8a6111773532796fd6f552bf48c2df0bc1282f3098c0` |
  | `Prime-Photos-macos-arm64.dmg` | 9.766.054 | `28f7c6e2a5b61519f96f7ac794d7c4562e083764ae4b71371464bde30caed5c9` |
  | `Prime-Photos-windows-x64.zip` | 8.793.838 | `5cfcbdca394dc93a751dcae2ae953213ec9443ea4b0901947ffd5528ce872ce1` |

  Die Release enthält vier Assets. Der lokale `shasum -a 256`-Digest des DMG stimmt mit dem
  GitHub-API-Digest überein; das manuell angehängte macOS-DMG ist nicht workflow-attestiert.
- **macOS-Bundle und DMG (lokal aus dem Tag-Commit gebaut, §4):** Nach `touch build.rs` lief
  `./packaging/make-app.sh` mit den Standardwerten `VERSION=0.1.10`, `BUILD=10` und ad-hoc
  Signatur. Das Bundle ist `arm64`, `Signature=adhoc`, `TeamIdentifier=not set`; `codesign --verify
  --strict --verbose=2` war erfolgreich. `Info.plist` nennt Version `0.1.10`, Build `10`,
  `CFBundleIdentifier de.reisinger.prime-photos`, `CFBundleIconFile AppIcon`; der Commit-Stempel
  `83faa2f` wurde im Binary gefunden. SHA-256 des Bundle-Binarys:
  `7af56b6286fca8d79bb21c8cba6ffc102e91ddde062624a00feadfb169e8c3f8`.
  Das DMG wurde aus `target/dist/Prime Photos.app` mit Volume-Namen `Prime Photos` erstellt;
  `hdiutil verify` meldete **checksum VALID**. SHA-256:
  `28f7c6e2a5b61519f96f7ac794d7c4562e083764ae4b71371464bde30caed5c9`. Read-only gemountet
  enthielt das Volume genau `Prime Photos.app`; Plist, `codesign`-Prüfung und Binary-Hash stimmten
  mit dem Bundle überein, danach wurde es ausgeworfen.
- **Lokale Gates und Screenshot-Smoke:** `cargo build --release --locked` erfolgreich,
  `cargo test` **315 passed**, `ratchet check` **COHERENT — 8 of 8 gates passed**,
  `git diff --check` erfolgreich; zusätzlich 6 Python-Tests bestanden. Der Demo-Screenshot
  `target/dist/Prime-Photos-v0.1.10-smoke.png` wurde erstellt und visuell geprüft
  (SHA-256 `be5bccec598f4351b0058f9a4d57fdf920ebc2166a9490c516cb0a53e21650ce`). Es gab keinen
  normalen Installations-/UI-Test des finalen Release-Bundles und keinen Live-Upload zu Amazon.
  Ad-hoc-Signatur und fehlende Notarisierung bleiben die in §4–§6 dokumentierten Grenzen.

**Durch den zwölften echten Lauf belegt (2026-11-05):**

- **Release ausgelöst:** Lightweight-Tag `v0.1.11` auf Commit
  `8f8f13938ad9bfd9203e37bc25112c169588b460`; GitHub-Release `v0.1.11`, veröffentlicht
  `2026-11-05T16:52:28Z`, **nicht** Draft, **nicht** Pre-Release —
  [GitHub Release v0.1.11](https://github.com/reisi007/prime-photos/releases/tag/v0.1.11).
  Paketversion `0.1.11`, macOS-Build `11`.
- **Release-CI:** [Workflow-Lauf `42067029432`](https://github.com/reisi007/prime-photos/actions/runs/42067029432)
  erfolgreich — `Build windows-x64` (10m37s), `Build linux-x64` (5m49s),
  `Publish GitHub Release` (16s). `Attest build provenance` war erfolgreich. Die Windows-
  SignPath-Schritte und `Sign Linux release artifacts (GPG)` wurden übersprungen. Die reguläre
  [CI `42066568918`](https://github.com/reisi007/prime-photos/actions/runs/42066568918) und die
  [Agent gates `42066568883`](https://github.com/reisi007/prime-photos/actions/runs/42066568883)
  waren ebenfalls erfolgreich.
- **Assets** (Name — Bytes — SHA-256-Digest laut GitHub-API):

  | Asset | Bytes | sha256 |
  |---|---:|---|
  | `Prime-Photos-linux-x64.deb` | 10.536.762 | `f07ffc5d900aa04ce290156a06ff0765a759d2a5c2d186bb01c854929dc774fb` |
  | `Prime-Photos-linux-x64.tar.gz` | 14.278.507 | `df12060381c6af5e465312b19ac65bf099471fbe4e164d5710bf8805b0b1da9a` |
  | `Prime-Photos-macos-arm64.dmg` | 9.817.423 | `a84d3f1bc84d66e27f3e19500cac71e30a43b5c6b4d9e84ed0b984fd827e4a3b` |
  | `Prime-Photos-windows-x64.zip` | 8.815.270 | `02681913d993e9247ee413673f78430ae060e77904736cef2a5219fe34f26958` |

  Die Release enthält vier Assets. Der lokale `shasum -a 256`-Digest des DMG stimmt mit dem
  GitHub-API-Digest überein; das manuell angehängte macOS-DMG ist nicht workflow-attestiert.
- **Attestations live geprüft:** `gh attestation verify <asset> --repo reisi007/prime-photos`
  war für alle drei workflow-gebauten Assets erfolgreich (`Prime-Photos-linux-x64.tar.gz`,
  `Prime-Photos-linux-x64.deb`, `Prime-Photos-windows-x64.zip`, je Exit 0).
- **macOS-Bundle und DMG (lokal aus dem Tag-Commit gebaut, §4):** Nach `touch build.rs` lief
  `DIST_DIR=target/dist-v0.1.11 VERSION=0.1.11 BUILD=11 ./packaging/make-app.sh` mit ad-hoc
  Signatur. Das Bundle ist `arm64`, `Signature=adhoc`, `TeamIdentifier=not set`; `codesign --verify
  --strict --verbose=2` war erfolgreich. `Info.plist` nennt Version `0.1.11`, Build `11`,
  `CFBundleIdentifier de.reisinger.prime-photos`, `CFBundleIconFile AppIcon`. SHA-256 des
  Bundle-Binarys: `810f6705135d8f37c7a442bc2650f957e96cae487efcb6951f8968ee786e0219`.
  Das DMG wurde aus `target/dist-v0.1.11/Prime Photos.app` mit Volume-Namen `Prime Photos`
  erstellt; `hdiutil verify` meldete **checksum VALID**. Read-only gemountet enthielt das Volume
  genau `Prime Photos.app`; Plist (`0.1.11`/`11`), `codesign`-Prüfung und Signaturstatus
  (`adhoc`) stimmten mit dem Bundle überein, danach wurde es ausgeworfen.
- **Installation und Screenshot-Smoke:** Die laufende Vorversion (`0.1.9`, PID 865) wurde vom
  Benutzer normal beendet; es gab keinen Force-Quit. Das bestehende Bundle wurde nach
  `target/Prime Photos.app.previous-0.1.9` gesichert, `0.1.11` per `ditto` nach
  `/Applications/Prime Photos.app` kopiert und dort geprüft: `plutil -lint` OK, Version `0.1.11`,
  Build `11`, `codesign --verify --strict --verbose=2` erfolgreich, `Signature=adhoc`.
  Der Demo-Screenshot `target/dist-v0.1.11/Prime-Photos-v0.1.11-smoke.png` wurde aus dem
  installierten Bundle erzeugt und visuell geprüft (SHA-256
  `bb6979a4cf27c4d3ea68c754966c1758e59cdbfacc00f793bc893a9a381aff19`). Es gab keinen
  Live-Upload zu Amazon. Ad-hoc-Signatur und fehlende Notarisierung bleiben die in §4–§6
  dokumentierten Grenzen.

**Release v0.2.0 (veröffentlicht):**

- Die manuelle Freigabe durch den User in der UI wurde erteilt. Der Debug-Upload-Screenshot
  `target/Prime-Photos-0.2.0-smoke.png` wurde visuell geprüft.
- **Finaler Quellstand:** Commit `6407bb3`. Der Cargo-Build meldete `prime-photos v0.2.0`.
- **Finales Bundle:** erstellt unter
  `target/dist-0.2.0-final/Prime Photos.app`; Version `0.2.0`, Build `2`, ad-hoc signiert,
  Codesignatur gültig.
- **DMG:** `target/dist-0.2.0-final/Prime-Photos-macos-arm64.dmg`; `hdiutil verify` meldete
  **VALID**. SHA-256:
  `4b3352b2569ff70c90c4fcc4407b226ec94041c7b5b8f151d16cb83e2a7ac838`.
- **Installation und Start:** Die finale App wurde nach `/Applications/Prime Photos.app`
  installiert. `codesign --verify --strict` war erfolgreich; die installierte App meldete Version
  `0.2.0`, Build `2`. Der Prozess mit PID `36380` wurde gestartet.
- **Binary-Identität:** SHA-256 des Binaries
  `5ccaf35b42047f718311479e352786adb97968645b870803d6682f4928419edc`; identisch im finalen
  Bundle.
- **GitHub-Release:** [v0.2.0](https://github.com/reisi007/prime-photos/releases/tag/v0.2.0),
  veröffentlicht, **nicht** Draft und **nicht** Pre-Release.
- **Release-CI:** [Actions-Lauf `42314387407`](https://github.com/reisi007/prime-photos/actions/runs/42314387407)
  erfolgreich — `Build linux-x64`, `Build windows-x64` und `Publish GitHub Release`. Die SignPath-
  und GPG-Schritte wurden übersprungen; es wurden keine SignPath- bzw. GPG-Signaturen erzeugt.
- **Assets** (Name — Bytes — SHA-256-Digest laut GitHub):

  | Asset | Bytes | sha256 |
  |---|---:|---|
  | `Prime-Photos-linux-x64.deb` | 9.462.716 | `1a55a6af120b5edbccf496f2067ca48fc376b434368322c9d4123e7dafc2539e` |
  | `Prime-Photos-linux-x64.tar.gz` | 12.602.574 | `a96cc358879378069544096d66adee0e987b038408058f76d7ccfbc08efab20b` |
  | `Prime-Photos-macos-arm64.dmg` | 9.616.581 | `4b3352b2569ff70c90c4fcc4407b226ec94041c7b5b8f151d16cb83e2a7ac838` |
  | `Prime-Photos-windows-x64.zip` | 8.720.631 | `1eb1520b91a2473aa5ecc3f434123f1abb8e05d0c2b5cbdda318f8adb83aa3c2` |

  Der GitHub-Digest des macOS-DMG stimmt mit dem lokalen SHA-256 aus der obigen Prüfung überein.

**Release v0.3.0 (veröffentlicht):**

- **Freigabe, Tag und Release:** Nutzerfreigabe am 2026-11-11. Der annotierte Tag `v0.3.0` zeigt
  auf Commit `36ac9b6db13af87054c1ee9c1b4948e2c7a7f17b`. Der GitHub-Release
  [v0.3.0](https://github.com/reisi007/prime-photos/releases/tag/v0.3.0) wurde am
  `2026-11-11T07:45:45Z` veröffentlicht, **nicht** als Draft und **nicht** als Pre-Release.
  Vorausgehende Release-Arbeit: `4679913` (Belege), `c695d16` (Rune-Pin), `af3bb26` (Konto-Block
  ohne Layout-Sprung), `ef8868a` (eframe/egui entfernt), `a9a9e8b` (CI ohne Feature-Gate).
- **Release-CI:** [Actions-Lauf `42980388580`](https://github.com/reisi007/prime-photos/actions/runs/42980388580)
  erfolgreich (`07:33:44Z`–`07:45:48Z`): `Build windows-x64` bis `07:45:30Z`, `Build linux-x64`
  bis `07:42:53Z` und `Publish GitHub Release` von `07:45:33Z` bis `07:45:47Z`. `Attest build
  provenance` war erfolgreich. Die SignPath-Schritte und `Sign Linux release artifacts (GPG)` wurden
  übersprungen; es wurden keine Signaturen erzeugt. CI und Agent gates für `36ac9b6` waren
  erfolgreich.
- **Assets** (Bytes und SHA-256-Digest laut GitHub-API; lokal mit `shasum -a 256` identisch):

  | Asset | Bytes | sha256 |
  |---|---:|---|
  | `Prime-Photos-linux-x64.deb` | 17.554.120 | `f257cacb443afd65f872f2e522cf4309d44483a6e57022d173318d10eddddc4d` |
  | `Prime-Photos-linux-x64.tar.gz` | 23.429.406 | `12a248a4eb010974be0724d71ac98994ca46d656c846ba4276ac0d7074a8e7a3` |
  | `Prime-Photos-macos-arm64.dmg` | 19.557.057 | `db8ebf56caa97428c419391c97762c3c047adb1d9e50b530e79ffb1b087ed523` |
  | `Prime-Photos-windows-x64.zip` | 17.783.257 | `16b915f79a67a9cb35951ccf81dcc89655d2e583fd2e17c1644d87f8fe4da5cc` |

  Die Release enthält vier Assets. Das manuell angehängte macOS-DMG ist nicht workflow-attestiert;
  sein lokaler SHA-256-Digest stimmt mit dem GitHub-Digest überein.
- **Attestations live geprüft:** `gh attestation verify <asset> --repo reisi007/prime-photos`
  endete für `Prime-Photos-linux-x64.tar.gz`, `Prime-Photos-linux-x64.deb` und
  `Prime-Photos-windows-x64.zip` jeweils mit Exit 0.
- **Inhalt v0.3.0:** eframe/egui samt Feature und Abhängigkeit wurden vollständig entfernt
  (30 Dateien, −16.400 Zeilen); `grep -rn 'eframe\|egui' src Cargo.toml` ergab 0 Treffer,
  `Cargo.lock` sank von 861 auf 764 Pakete. Rune ist nicht optional und auf den Upstream-HEAD
  `c92e462e9b0acfe6aab191a062bd33b1fcd25823` gepinnt (keine Tags, keine crates.io-Veröffentlichung;
  `crates.io rune` ist die Skriptsprache, die README verlangt eine Dev-Revision). Eine API-Anpassung
  war nicht nötig; das Lockfile ergänzt transitiv nur `yeslogic-fontconfig-sys 6.0.1`. Die
  Laufzeitmenüs sind lokalisiert (`src/app_menu/rune_standard.rs`), und die Rune-MIT-Notice steht im
  Lizenztext.
- **Konto-Block ohne Layout-Sprung:** Vor dem Fix wuchs der Sidebar-Block bei kurzem Namen um 4 pt
  (Überschrift) bzw. 2 pt (Avatar), bei langem Namen um 52 pt bzw. 26 pt. Der ungeladene Zustand
  rendert „Angemeldet als:“ und „Wird geladen …“; der Name bleibt einzeilig und wird bei Bedarf
  gekürzt. Regressionstests: `production_sidebar_account_block_does_not_jump_when_the_identity_arrives`
  und `production_sidebar_avatar_swap_keeps_the_same_size_and_radius`.
- **Bundle (lokal, §4):** Nach `touch build.rs` erzeugte `VERSION=0.3.0 BUILD=7
  ./packaging/make-app.sh` `target/dist/Prime Photos.app`. `CFBundleShortVersionString 0.3.0`,
  `CFBundleVersion 7`, Architektur `arm64`, Commit-Stempel `c695d16` im Binary, ad-hoc signiert.
  `codesign --verify --strict --verbose=2` meldete „valid on disk“ und „satisfies its Designated
  Requirement“.
- **DMG (lokal):** `target/dist/Prime-Photos-macos-arm64.dmg`, 19.557.057 Bytes. `hdiutil verify`
  meldete „checksum … is VALID“. SHA-256:
  `db8ebf56caa97428c419391c97762c3c047adb1d9e50b530e79ffb1b087ed523`; das DMG wurde per
  `gh release upload v0.3.0 …` angehängt.
- **Installation und Start:** Die App wurde nach `/Applications/Prime Photos.app` kopiert; die
  Signatur wurde danach geprüft und die App gestartet. Das Log
  `target/rune-macos-native-evidence/installed-build7.log` enthält „Gespeicherte Sitzung gefunden“,
  „Access-Token aufgefrischt (3600 s gültig)“ und „Web-Cookies erneuert“. Der Screenshot
  `target/rune-macos-native-evidence/installed-build7.png` zeigt Sidebar und Konto-Block mit Avatar
  und Namen, `amazon.de`, drei Sicherungsziele sowie „0 von 0 Dateien abgeschlossen“. Es gab keinen
  Upload zu Amazon und keine Abmeldung.
- **Tests und Gates:** `cargo test --locked` → **327 bestanden** plus **2** Iconset-Tests;
  `cargo test --locked --features rune-ui-spike` → **372 bestanden** plus **2** Iconset-Tests;
  `cargo build --release --locked` erfolgreich; `ratchet check` **8/8**; `git diff --check` sauber.
- **Grenzen:** Laufzeit ist nur für macOS/arm64 belegt; Windows und Linux wurden gebaut und
  veröffentlicht, aber nicht zur Laufzeit geprüft. Undo/Redo bleiben englisch (AppKit setzt die
  Titel). Das README nutzt Fixture-Screenshots statt Produktionsaufnahmen. Ad-hoc-Signatur und
  fehlende Notarisierung bleiben die in §4–§6 dokumentierten Grenzen; A11y ist nur über Tests belegt.

**Release v0.3.1 (veröffentlicht):**

- **Freigabe, Tag und Release:** Der annotierte Tag `v0.3.1` zeigt auf Commit
  `456ed0d8ba10491e48966b05e37525f7cc87c0e6`; `456ed0d` ist damit der Release-Vorbereitungs-Commit
  und das Ziel des Tags. Nutzerfreigabe am `2026-11-13` („bitte bugfix relase bauen und releasen").
  Der GitHub-Release
  [v0.3.1](https://github.com/reisi007/prime-photos/releases/tag/v0.3.1) wurde am
  `2026-11-13T11:44:59Z` veröffentlicht, **nicht** als Draft und **nicht** als Pre-Release.
  Vorausgehende Commits (neueste zuerst): `746dda3` (Rust-1.100-Kompatibilität des
  Iconset-Test-Layouts) und `a7312c8` (Replace-Upload über eine frische Verbindung).
- **Inhalt v0.3.1:** Ersetzende Uploads senden ihr `PUT` über eine frische Verbindung, wiederholen
  transiente Verbindungsfehler einmal und protokollieren endgültige Fehler.
- **Release-CI:** [Actions-Lauf `43416831469`](https://github.com/reisi007/prime-photos/actions/runs/43416831469)
  war nach einem Rerun (`43416831469/attempts/2`) erfolgreich. Der erste Versuch scheiterte nur beim
  Installieren von Rust stable an einem transienten Download-Timeout zu `static.rust-lang.org`; der
  Retry schloss `Build linux-x64`, `Build windows-x64` und `Publish GitHub Release` erfolgreich ab.
  Der Provenance-Schritt `Attest build provenance` war erfolgreich;
  `gh attestation verify <asset> --repo reisi007/prime-photos` endete für
  `Prime-Photos-linux-x64.deb`, `Prime-Photos-linux-x64.tar.gz` und `Prime-Photos-windows-x64.zip`
  jeweils mit Exit 0 (Commit `456ed0d`, Workflow `43416831469/attempts/2`). Das manuell angehängte
  macOS-DMG ist **nicht** per Workflow attestiert. Die SignPath-Schritte und
  `Sign Linux release artifacts (GPG)` wurden übersprungen; es wurden **keine**
  Windows-Authenticode- und **keine** Linux-GPG-Artefaktsignaturen erzeugt; davon getrennt sind
  die erfolgreichen Sigstore-Provenance-Attestierungen. Main-CI `43416501784` und Agent gates
  `43416501955` waren für `456ed0d` erfolgreich.
- **Assets** (Bytes und SHA-256-Digest laut GitHub-API):

  | Asset | Bytes | sha256 |
  |---|---:|---|
  | `Prime-Photos-linux-x64.deb` | 17.518.056 | `3889d23e5e029d0cb038f4fe09e3bddd283205ad87dfe744d249fe006c14f99c` |
  | `Prime-Photos-linux-x64.tar.gz` | 23.446.861 | `76cd02c4a00aca4b22e0ab2281460fce7b9a79258aca703d806e303546cc843d` |
  | `Prime-Photos-macos-arm64.dmg` | 19.566.089 | `af399fd1bad96839a2fa4ee28d247fa3a68f14d835ddf97ff951797cbd9557eb` |
  | `Prime-Photos-windows-x64.zip` | 17.808.542 | `1baefefa8b9a824d034a048349883620066a5826d83db21e5a0fb93340045ed3` |

  Die Release enthält vier Assets. Das macOS-DMG wurde manuell angehängt; sein GitHub-SHA-256
  stimmt exakt mit dem lokalen `shasum -a 256` überein.
- **Bundle (lokal, §4):** `touch build.rs` und anschließend
  `DIST_DIR=target/dist-v0.3.1-release VERSION=0.3.1 BUILD=8 CODESIGN_IDENTITY=- ./packaging/make-app.sh`
  erzeugten `target/dist-v0.3.1-release/Prime Photos.app`; `touch build.rs` invalidiert und
  wiederholt den Build-Skript-Lauf und lässt das App-Crate neu bauen, damit eingebettete Assets und
  der Git-Commit-Stempel aufgefrischt werden; die verfolgten Quelltextinhalte blieben unverändert.
  `CFBundleShortVersionString 0.3.1`,
  `CFBundleVersion 8`, `CFBundleIdentifier de.reisinger.prime-photos`, Architektur `arm64`; der
  Commit-Stempel im Binary enthält `456ed0d`. Ad-hoc signiert; `codesign --verify --strict
  --verbose=2` meldete „valid on disk“ und „satisfies its Designated Requirement“. SHA-256 des
  Binaries: `4b9ade36c364f3c28776071cf46b92219e7c352da2aee22ef008a0beb660b66c`.
- **DMG (lokal):** `target/dist-v0.3.1-release/Prime-Photos-macos-arm64.dmg`, 19.566.089 Bytes.
  `hdiutil verify` meldete „checksum … is VALID“; der lokale SHA-256 entspricht dem GitHub-Digest.
  Read-only gemountet meldete die enthaltene App Version `0.3.1`/Build `8` und bestand die
  `codesign`-Prüfung.
- **Release-CLI-Smoke:** Die sechs Flags `--rune-login-fixture`, `--rune-backup-fixture`,
  `--rune-login`, `--rune-wry-smoke`, `--rune-backup-smoke` und `--snap` endeten jeweils mit
  Exit 2; das Release-Binary enthält keinen `Fixture-only`-String.
- **Tests und Gates:** `cargo test --locked` → **328** Unit- und **3** Iconset-Integrationstests
  bestanden; `ratchet check` **8/8** auf dem Release-Vorbereitungs-Commit; `cargo build --locked
  --features rune-ui-spike` und `scripts/capture-rune-ui-review.sh` erfolgreich.
- **Synthetischer Screenshot:** `target/rune-ui-review-v0.3.1/backup-uploading-light-1400x900.png`
  wurde visuell geprüft (SHA-256
  `70d964bc6037a13d09a188a0e7fc569e31f22e8b5f003297e48e840593fe6eee`); es ist eine synthetische
  Review-Vorlage, keine Produktionsaufnahme.
- **Grenzen:** Auf macOS/arm64 wurden nur Paket- und CLI-Ebene geprüft: Version und Signatur des
  lokalen Bundles, Integrität und Inhalt des DMG sowie die Ablehnung der Fixture-Flags durch das
  Release-Binary; ein Lauf der Produktions-App wurde nicht durchgeführt, und die visuell geprüfte
  Aufnahme stammt aus dem synthetischen Debug-Fixture. Windows und Linux wurden gebaut und
  veröffentlicht, aber nicht zur Laufzeit geprüft. Ad-hoc-Signatur und fehlende Notarisierung
  bleiben die in §4–§6 dokumentierten Grenzen.

**Release v0.3.2 (veröffentlicht):**

- **Freigabe, Tag und Release:** Der annotierte Tag `v0.3.2` zeigt auf den
  Release-Vorbereitungs-Commit `0915dca`. Der GitHub-Release
  [v0.3.2](https://github.com/reisi007/prime-photos/releases/tag/v0.3.2) wurde am
  `2026-11-19` veröffentlicht, **nicht** als Draft und **nicht** als Pre-Release. Ihm ging
  der Bugfix-Commit `2103eab` voraus.
- **Inhalt v0.3.2:** Zwei Bugfixes aus geschlossenen Issues: #67 meldet die Anzahl
  laufender Uploads über den neuen Zähler `upload-in-flight` (aus `uploads_in_flight`, nur
  Werte > 0), und #68 sortiert den Status der Warteschlange flach und stabil, ohne
  `upload.queue` zu mutieren. Die Issues #67 und #68 sind geschlossen.
- **Release-CI:** Der Push auf `main` war mit `44629268821` (CI success) und `44629268689`
  (Agent gates success) grün. Der Release-Run
  [`44629583700`](https://github.com/reisi007/prime-photos/actions/runs/44629583700)
  schloss `Build windows-x64`, `Build linux-x64` und `Publish GitHub Release` erfolgreich
  ab. Windows-SignPath und die Linux-GPG-Signatur waren in diesem Lauf nicht konfiguriert;
  die entsprechenden Schritte wurden übersprungen und es wurden keine Artefaktsignaturen
  erzeugt. Die Node-20-Deprecation-Warnung besteht weiterhin.
- **Assets** (Bytes laut GitHub-API):

  | Asset | Bytes |
  |---|---:|
  | `Prime-Photos-linux-x64.deb` | 17.697.552 |
  | `Prime-Photos-linux-x64.tar.gz` | 23.635.023 |
  | `Prime-Photos-macos-arm64.dmg` | 19.572.031 |
  | `Prime-Photos-windows-x64.zip` | 17.813.997 |

  Die Release enthält vier Assets. Die drei Nicht-macOS-Assets stammen aus dem
  Release-Workflow, das macOS-DMG wurde manuell hochgeladen. Für das DMG ist der
  SHA-256-Digest lokal und als GitHub-Digest identisch:
  `ec09aeb0665fa0b9cc4570157047953b00145149f58b5fc3657a5ff025eed52a`.
- **Bundle und DMG (lokal, §4):** Nach `touch build.rs` erzeugte
  `VERSION=0.3.2 BUILD=9 ./packaging/make-app.sh` (Standard ad-hoc `codesign --sign -`)
  das Bundle mit `CFBundleShortVersionString 0.3.2` und `CFBundleVersion 9`.
  `codesign --verify --verbose=1` meldete „valid on disk" und „satisfies its
  Designated Requirement". Das DMG wurde mit `hdiutil create … -format UDZO` erstellt;
  `hdiutil verify` meldete „checksum … is VALID".
- **Release-CLI-Smoke:** Die sechs Flags `--rune-login-fixture`, `--rune-backup-fixture`,
  `--rune-login`, `--rune-wry-smoke`, `--rune-backup-smoke` und `--snap` endeten jeweils mit
  Exit 2; das Release-Binary enthält keinen `Fixture-only`-String.
- **Tests und Gates:** `cargo test --locked` → **332** Unit- und **3** Iconset-Tests
  bestanden; `ratchet check --no-ratchet` **8/8**. Review-Runden: 3 Runden für `2103eab`
  (final APPROVED) und 1 Runde für `0915dca` (APPROVED), Gesamtbereich `origin/main...HEAD`
  grün. Die Headless-Fixtures lieferten **55** Artefakte unter `target/rune-ui-review/`,
  Stichproben wurden visuell geprüft.
- **Lokal verifiziert:** Das Bundle wurde nach `/Applications` installiert, die Signatur
  erneut mit `codesign --verify` geprüft und die App gestartet (PID 1580). Das Info.plist
  zeigte Version `0.3.2`/Build `9`; die Backup-Seite mit wiederhergestellter Sitzung war
  sichtbar. Die vorherige App (PID 914) wurde trotz laufendem Sync gestoppt.
- **Grenzen:** Windows und Linux wurden gebaut und veröffentlicht, aber nicht zur Laufzeit
  geprüft (Follow-up #70). Barrierefreiheit wurde nur headless geprüft, ohne
  Screenreader-Test (Follow-up #69). Ein frischer Login mit echtem Konto wurde nicht durch
  den Agenten ausgeführt; beobachtet wurde die Sitzungswiederherstellung. Für das manuell
  hochgeladene macOS-DMG gibt es keinen Build-Provenance-Nachweis (die CI-Attestationen
  betreffen nur die drei CI-Assets). Ad-hoc-Signatur und fehlende Notarisierung bleiben die
  in §4–§6 dokumentierten Grenzen.

**Release v0.3.3 (veröffentlicht):**

- **Freigabe, Tag und Release:** Der annotierte Tag `v0.3.3` (Tag-Objekt `c5d0bb4`) zeigt auf
  den Release-Vorbereitungs-Commit `2b20552`. Der GitHub-Release
  [v0.3.3](https://github.com/reisi007/prime-photos/releases/tag/v0.3.3) wurde am
  `2026-11-23` um 13:27 UTC veröffentlicht, **nicht** als Draft und **nicht** als Pre-Release.
  Auf ausdrückliche Benutzerfreigabe wurde der ursprünglich um 09:33 UTC veröffentlichte
  Release `v0.3.3` (alter Tag `3bc6cd3`) samt Tag gelöscht und aus dem aktuellen `main` neu
  angelegt, damit er den finalen UI-Fix enthält. `v0.3.4`, `v0.3.5` und `v0.3.6` blieben
  unveröffentlicht; ihre Tags existieren nicht.
- **Inhalt v0.3.3:** Bugfixes aus Issue #72: Zielkarten mit fehlendem Quellordner bieten
  keine wirkungslosen Aktionen mehr; die Zielkarte zeigt während eines aktiven Uploads einen
  Spinner; „Aktiviert" ist ein echter Switch; „Entfernen" ist für Ziele im aktiven Lauf
  deaktiviert; „Jetzt sichern" speist neue Dateien in den laufenden Upload ein, statt einen
  zweiten Lauf über denselben Shared State zu starten. Der Abschluss-Fix `76c4c7f` gruppiert
  das „Aktiviert"-Label mit dem rechtsbündigen Switch (8 pt Abstand); deaktivierte Controls
  zeigen kein Hover-Feedback. Issue #73 ersetzte die Smoke-Parallel-UI durch eine Fixture der
  **echten** Produktionsansicht mit synthetischen Daten (Szenen `mixed`, `empty`, `settings`,
  `about`, `licenses`); die Bilder sind im UI explizit als synthetisch gekennzeichnet.
- **Release-CI:** Die Pushes auf `main` waren mit `45182858197`/`45182858143` (Commit
  `5c56926`, CI/Agent gates) und `45183324002`/`45183323903` (Commit `2b20552`, CI/Agent
  gates) grün. Der Release-Run
  [`45183719098`](https://github.com/reisi007/prime-photos/actions/runs/45183719098)
  schloss `Build windows-x64`, `Build linux-x64` und `Publish GitHub Release` erfolgreich
  ab. Windows-SignPath und Linux-GPG-Signatur waren nicht konfiguriert und wurden
  übersprungen; die Node-20-Deprecation-Warnung besteht weiterhin.
- **Assets** (Bytes laut GitHub-API):

  | Asset | Bytes |
  |---|---:|
  | `Prime-Photos-linux-x64.deb` | 17.696.778 |
  | `Prime-Photos-linux-x64.tar.gz` | 23.648.755 |
  | `Prime-Photos-macos-arm64.dmg` | 19.588.119 |
  | `Prime-Photos-windows-x64.zip` | 17.829.516 |

  Die drei Nicht-macOS-Assets stammen aus dem Release-Workflow, das macOS-DMG wurde manuell
  hochgeladen. Für das DMG sind lokaler und GitHub-SHA-256 identisch:
  `ab204b91c0ae2f073aa92b0ee60839e42d1fc6c14b044097f516ec8462e36389`.
- **Bundle und DMG (lokal, §4):** Nach `touch build.rs` erzeugte
  `VERSION=0.3.3 BUILD=14 ./packaging/make-app.sh` (ad-hoc `codesign --sign -`) das Bundle
  mit `CFBundleShortVersionString 0.3.3` und `CFBundleVersion 14`. `codesign --verify
  --verbose=1` meldete „valid on disk" und „satisfies its Designated Requirement",
  `codesign -dv` zeigte `Signature=adhoc` und `Identifier=de.reisinger.prime-photos`.
  `hdiutil create … -format UDZO` plus `hdiutil verify` meldeten „checksum … is VALID".
- **Release-CLI-Smoke:** Die sieben Flags `--rune-login-fixture`, `--rune-backup-fixture`,
  `--rune-login`, `--rune-wry-smoke`, `--rune-backup-smoke`, `--rune-backup-live-fixture` und
  `--snap` endeten im installierten Release-Binary jeweils mit Exit 2; das Binary enthält
  keinen `Fixture-only`-String.
- **Tests und Gates:** `cargo test --locked` → **350** Unit- und **3** Iconset-Tests
  bestanden; mit `--features rune-ui-spike` **393** Unit- und **3** Iconset-Tests.
  `ratchet check --no-ratchet` **8/8**. Reviews: der UI-Fix `76c4c7f` und der Umbau
  `5c56926` wurden jeweils unabhängig mit `APPROVED` ohne Findings freigegeben. Die
  Echte-Ansicht-Fixtures lieferten 18 PNGs + 18 JSON-Trees unter `target/rune-ui-review/`,
  Light/Dark bei 1400×900 sowie 1000×700 und 760×560 für `mixed`/`empty`; Stichproben
  wurden visuell gegen die Checkliste geprüft.
- **Lokal verifiziert:** Das Bundle wurde per `ditto` nach `/Applications/Prime Photos.app`
  installiert, die Signatur erneut mit `codesign --verify` geprüft und die App gestartet. Der
  Screenshot-Smoke zeigt die reale Datensicherungsseite mit wiederhergestellter Sitzung: das
  „Aktiviert"-Label sitzt rechts direkt neben dem Switch, „Ordner nicht gefunden"-Ziele
  haben deaktivierte Aktionen und das eigene Branding ist erhalten. Das Screenshot enthält
  echte Kontodaten und bleibt daher nur lokal; es wurde nicht ins Repo oder Release
  aufgenommen. Ein frischer Login wurde nicht ausgeführt.
- **Grenzen:** Kein frischer Login mit echtem Konto; Windows und Linux wurden gebaut und
  veröffentlicht, aber nicht zur Laufzeit geprüft; Barrierefreiheit nur headless ohne
  Screenreader (Follow-ups #70/#69). Für das manuell hochgeladene DMG gibt es keinen
  Build-Provenance-Nachweis; Ad-hoc-Signatur und fehlende Notarisierung bleiben wie in
  §4–§6 dokumentiert.

**Release v0.4.0 (veröffentlicht):**

- **Freigabe, Tag und Release:** Die ausdrückliche Benutzerfreigabe („Freigabe ist da") erfolgte
  am `2026-12-09` nach Abschluss der UI-Verifikation, des lokalen Builds und der Installation.
  Der annotierte Tag `v0.4.0` (Tag-Objekt `05662f8`) zeigt auf den Commit `3d69324`
  („docs(agents): publish the ad-hoc macOS bundle manually before the release"). Der
  GitHub-Release [v0.4.0](https://github.com/reisi007/prime-photos/releases/tag/v0.4.0)
  wurde am `2026-12-09T23:07:16Z` veröffentlicht, **nicht** als Draft und **nicht** als
  Pre-Release. Zuerst wurde der Draft-Release am Tag-Commit angelegt und das lokal ad-hoc
  signierte DMG **vor** der Veröffentlichung manuell hochgeladen (neue AGENTS-Regel); danach
  erfolgte der Tag-Push, auf den der Release-Workflow die restlichen Assets ergänzte und den
  Release veröffentlichte. Die Release-Notes nennen den UI-Fix und die Dependabot-Updates
  (PRs #75–#86).
- **Inhalt v0.4.0:** Minor-Release aus Issue #90: einheitlicher 8-pt-Rhythmus (`S2`) in der
  Datensicherungs-Live-Ansicht. Leere Platzhalter (Login-Panel, Store-Warnung, Status,
  One-Time-Backupzeile) werden nicht mehr als Flex-Kinder gemountet; die Drop-Zone wanderte
  von y 165 auf y 117; die Sektionsabstände betragen 8/8/8/8 pt, die inneren Kartenabstände
  bleiben 10/4/8 pt. Vier neue Geometrie-/State-Regressionstests. Commits: `cdf4b59` (Fix),
  `c15497e` (Version 0.4.0 / Build 15) und `3d69324` (AGENTS-Regel zum manuellen
  macOS-Upload).
- **Release-CI:** Die Pushes auf `main` waren mit `48424155695` (CI) und `48424155682`
  (Agent gates) grün auf `3d69324`. Der Release-Run
  [`48425114784`](https://github.com/reisi007/prime-photos/actions/runs/48425114784)
  schloss `Build windows-x64`, `Build linux-x64` und `Publish GitHub Release` erfolgreich ab.
  Windows-SignPath und Linux-GPG-Signatur waren nicht konfiguriert und wurden übersprungen;
  die Node-20-Deprecation-Warnung besteht weiterhin.
- **Assets** (Bytes laut GitHub-API):

  | Asset | Bytes |
  |---|---:|
  | `Prime-Photos-linux-x64.deb` | 17.696.636 |
  | `Prime-Photos-linux-x64.tar.gz` | 23.636.693 |
  | `Prime-Photos-macos-arm64.dmg` | 19.603.793 |
  | `Prime-Photos-windows-x64.zip` | 17.836.188 |

  Die drei Nicht-macOS-Assets stammen aus dem Release-Workflow, das macOS-DMG wurde manuell
  hochgeladen. Für das DMG sind lokaler und GitHub-SHA-256 identisch:
  `94bd09d06177741a3e059e76f82bd024197adaf2c8dce1c467d2d3df6ce15037` (per
  `gh release download` erneut geprüft).
- **Bundle und DMG (lokal, §4):** Nach `touch build.rs` erzeugte
  `VERSION=0.4.0 BUILD=15 ./packaging/make-app.sh` (ad-hoc `codesign --sign -`) das Bundle mit
  `CFBundleShortVersionString 0.4.0`, `CFBundleVersion 15`,
  `Identifier=de.reisinger.prime-photos` und `Signature=adhoc`. `codesign --verify --verbose=1`
  meldete „valid on disk" und „satisfies its Designated Requirement". `hdiutil create …
  -format UDZO` und `hdiutil verify` meldeten „checksum … is VALID". Der eingebettete
  Commit-Stempel `3d69324` ist nachweisbar.
- **Release-CLI-Smoke:** Im installierten Release-Binary endeten `--rune-login-fixture`,
  `--rune-backup-fixture` und `--rune-backup-live-fixture` jeweils mit Exit 2; das Binary
  enthält keinen `rune-backup-live-fixture`-String (Debug-Fixtures nicht im Release).
- **Tests und Gates:** `cargo test --locked` → **354** Unit- und **3** Iconset-Tests bestanden;
  mit `--features rune-ui-spike` **397** Unit- und **3** Iconset-Tests. `ratchet check` **8/8**.
  Der UI-Fix `cdf4b59` wurde von einem unabhängigen Verifier über `origin/main...HEAD` mit
  `APPROVED` ohne funktionale Regressionen freigegeben; die Release-Vorbereitung `c15497e`
  und die AGENTS-Regel `3d69324` liegen im selben geprüften Bereich.
- **UI-Verifikation:** 18 PNG- und 18 JSON-Fixture-Captures der echten Live-Ansicht
  (hell/dunkel; 1400×900, 1000×700, 760×560) vor und nach dem Fix mit Sektionsabständen
  8/8/8/8 pt. Zusätzlich ein Live-Screenshot des installierten Bundles mit der
  Datensicherungsseite und den knappen Abständen. Die Live-Screenshots enthalten echte
  Kontodaten und bleiben lokal (nicht im Repo oder Release).
- **Lokal verifiziert:** Das Bundle wurde per `ditto` nach `/Applications/Prime Photos.app`
  installiert, `codesign --verify` erneut grün, die App gestartet und die Ansicht geprüft.
- **Grenzen:** Kein frischer Login mit echtem Konto; Windows und Linux wurden gebaut und
  veröffentlicht, aber nicht zur Laufzeit geprüft; Barrierefreiheit nur headless ohne
  Screenreader (Follow-ups #70/#69). Für das manuell hochgeladene DMG gibt es keinen
  Build-Provenance-Nachweis; Ad-hoc-Signatur und fehlende Notarisierung bleiben wie in
  §4–§6 dokumentiert.

**Release v0.4.1 (veröffentlicht):**

- **Freigabe, Tag und Release:** Ausdrückliche Benutzerfreigabe am `2026-12-22` nach lokaler Abnahme des installierten Bundles (Oberfläche Deutsch, Kontoname in der Seitenleiste, „Jetzt Sichern" ohne direkten Fehler). Der annotierte Tag `v0.4.1` (Tag-Objekt `5304849`) zeigt auf Commit `2d9b9b3`. Der GitHub-Release [v0.4.1](https://github.com/reisi007/prime-photos/releases/tag/v0.4.1) wurde am `2026-12-22T21:59:55Z` veröffentlicht, **nicht** als Draft und **nicht** als Pre-Release. Zuerst lag ein Draft mit dem lokal signierten DMG vor; das DMG wurde vor der Veröffentlichung ersetzt und der Tag auf den finalen Stand verschoben, danach ergänzte der Tag-Push die Linux/Windows-Assets über den Release-Workflow.
- **Inhalt v0.4.1:** Bugfix-Release aus den Issues #103, #104 und #105 sowie einem i18n-Fix: #103 beendet die einmalige Sicherung anhand ihrer eigenen Zähler (Queue verschwindet nach dem Lauf), #104 beendet eine vom Server abgelehnte Sitzung sofort mit klarer Anmelde-Aufforderung statt Endlos-Refresh und macht „Bei Amazon anmelden" nach Neustart/Reset wieder erreichbar, #105 verwendet für die Cookie-Namen den Marktplatz statt des Ländercodes (at/ch → de), und `C`/`POSIX`-Locales zählen nicht mehr als Englisch. Commits: `b9d9acf` (#103), `1ca1167` (#104), `5050e7d` (#105), `2d9b9b3` (i18n).
- **Release-CI:** Die Pushes auf `main` waren grün: CI `51172525509` und Agent gates `51172525841` auf `1ca1167`; CI `51178427758` und Agent gates `51178427604` auf `2d9b9b3`. Der Release-Run `51179209636` (Tag-Push) schloss `Build windows-x64`, `Build linux-x64` und `Publish GitHub Release` erfolgreich ab; SignPath-/GPG-Schritte waren mangels Secrets übersprungen, die Node-20-Deprecation-Warnung besteht weiterhin.
- **Assets** (Bytes und sha256 laut GitHub-API):

  | Asset | Bytes | sha256 |
  |---|---:|---|
  | `Prime-Photos-linux-x64.deb` | 17.713.416 | `41ade2754188f9106a997542efc09ff84a5f347e7571a03edfc9bba207b87724` |
  | `Prime-Photos-linux-x64.tar.gz` | 23.654.083 | `35af883765e9d430c215d16addd26f0a9d8b0d226cb152062c9b03f9db540f41` |
  | `Prime-Photos-macos-arm64.dmg` | 19.618.392 | `3a2030234e7727d9cfa821de796b7343e9314105d99c7a72198f8516dba1e0b5` |
  | `Prime-Photos-windows-x64.zip` | 17.847.827 | `afcc893e6a16839194411cd705e8fa28a9101a6075caedba0700c7a3b9dc385a` |

  Das macOS-DMG wurde manuell hochgeladen; lokaler und GitHub-SHA-256 sind identisch.
- **Bundle und DMG (lokal, §4):** `VERSION=0.4.1 BUILD=18 ./packaging/make-app.sh` mit der stabilen lokalen Identität `Prime Photos Local Signer` (`CODESIGN_IDENTITY`; nicht ad-hoc). `codesign --verify` meldete „valid on disk" und „satisfies its Designated Requirement"; `CFBundleShortVersionString 0.4.1`, `CFBundleVersion 18`, `CFBundleIdentifier de.reisinger.prime-photos`. `hdiutil verify` auf dem DMG: **VALID**; das gemountete DMG enthält dasselbe Bundle (Version/Build/Identifier geprüft, `codesign --verify --deep --strict` grün).
- **Lokal verifiziert:** Das Bundle wurde nach `/Applications/Prime Photos.app` installiert, erneut signaturgeprüft und gestartet; mit Marktplatz „Österreich · amazon.de" wurde die Sitzung ohne HTTP 401 wiederhergestellt (#105), die Oberfläche war Deutsch (Start ohne `LANG`/`LC_*`, `NSLocale` de-AT).
- **Grenzen:** Windows und Linux wurden gebaut und veröffentlicht, aber nicht zur Laufzeit geprüft; keine Notarisierung, die stabile Signatur ist lokal und nicht im Repo hinterlegt; für das manuell hochgeladene DMG gibt es keinen Build-Provenance-Nachweis.

---

## 10. Bekannte Einschränkung: Dependabot-Warnung `glib` (Linux-Backend)

GitHub/Dependabot meldet auf `main` eine **moderate** Schwachstelle in **`glib`**: „Unsoundness in
den `Iterator`/`DoubleEndedIterator`-Impls für `glib::VariantStr`" — betroffen `>= 0.15.0, < 0.20.0`,
Fix wäre `0.20.0`; im Lock steht `glib 0.18.5`.

| Punkt | Stand |
|---|---|
| Herkunft | ausschließlich der **gtk-rs-0.18-Stack im Linux-Backend** (`tray-icon` → `libappindicator 0.9.0`, `muda 0.21.2`, `wry 0.57.0` → `webkit2gtk =2.0.2`) |
| macOS | **nicht betroffen** — diese Crates werden dort nicht kompiliert |
| Fix | derzeit **nicht möglich**: die jeweils neuesten Versionen dieser Crates verlangen weiterhin gtk-rs 0.18, und `gtk 0.18` pinnt `glib ^0.18` — ein isolierter Bump ist damit ausgeschlossen |
| Dependabot-Auto-Update | scheitert deshalb erwartungsgemäß (Job „cargo in `/\.` for glib – Update", Lauf `38542163059`) — kein Konfigurationsfehler |
| Auswirkung | die betroffenen Iterator-APIs ruft die App nicht auf; auflösbar erst, wenn `tray-icon`/`wry`/`muda` auf gtk-rs 0.20 wechseln |

**Regel:** Nicht eigenmächtig patchen. Vendoring oder ein `[patch]` wäre ein neuer, ungeprüfter
Eingriff und auf dem Entwicklungsrechner (macOS) nicht testbar.

---

## 11. Lizenz

Prime Photos steht unter **`MIT OR Apache-2.0`** (Rust-Standard); die beiden Texte liegen als
`LICENSE-MIT` und `LICENSE-APACHE` im Repo-Wurzelverzeichnis, und `Cargo.toml` trägt das Feld
`license = "MIT OR Apache-2.0"`. Die Lizenzen **aller** Abhängigkeiten aus `Cargo.lock`
(inkl. vollständiger Lizenztexte) stehen in `assets/third-party-licenses.txt`; neu erzeugt wird
die Datei mit `packaging/gen-third-party-licenses.sh`.

---

## 12. Referenzen

- `BUILD.md` — System-Voraussetzungen macOS/Windows/Linux.
- `packaging/README.md` — `make-app.sh`, `Info.plist`, Signatur (ad-hoc als Standard, lokale Identität nur über `CODESIGN_IDENTITY`).
- `AGENTS.md` „CI/Release" — die getroffenen Entscheidungen.
- `.github/workflows/ci.yml`, `.github/workflows/release.yml` — die Workflows selbst.
