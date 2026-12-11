# Headless-UI-Tests in der Tart-VM

Diese Umgebung startet und prüft das native `Prime Photos.app`-Bundle in einer
headless laufenden macOS-VM. Die Isolation gilt für UI-Automation: Fenster,
Fokus, Maus und Accessibility-Zugriffe bleiben vom Host-Mac getrennt. **Die App
für UI-Tests niemals direkt auf dem Host starten oder dort Screenshots
aufnehmen.** Alle Starts, Accessibility-Abfragen, Aktionen und Screenshots
laufen über [`scripts/vm-test.sh`](../../scripts/vm-test.sh) in der VM.

Headless-Tart-NAT ist **keine vollständige Netzwerkisolation**: Der Gast kann
Dienste des Hosts über das NAT-Gateway erreichen. Nicht vertrauenswürdigen Code
nicht in dieser VM ausführen; dafür wäre ein strengerer Netzwerkmodus nötig.

## Voraussetzungen

- Host: macOS auf Apple Silicon.
- Tart installiert (zum Beispiel `brew install cirruslabs/cli/tart`).
- Das getestete Image
  `ghcr.io/cirruslabs/macos-tahoe-base@sha256:f747a1980f560701c3f91ea5559371df4d12d2ff78a4b0bf34ba2d48135bb51a`
  aus GHCR; die VM hat eine 50-GB-Disk. Genügend freien Speicher für Image und
  Build vorsehen. Den Digest statt eines veränderlichen Tags pinnen.
- Host-Werkzeuge `ssh`, `scp`, `rsync` und `python3` (für die AX-Baumvalidierung
  bei `deploy`) sowie die Projekt-Build-Toolchain.
- In der VM ein SSH-Zugang als `admin` mit dem konfigurierten Schlüssel.

## Einmalige Einrichtung

### VM klonen und starten

```bash
tart clone ghcr.io/cirruslabs/macos-tahoe-base@sha256:f747a1980f560701c3f91ea5559371df4d12d2ff78a4b0bf34ba2d48135bb51a primephotos-vm --concurrency 1
```

Tart 2.43.0 nennt `4` als Standard-Netzwerkkonkurrenz für den OCI-Pull.
Beim Image-Download kann ein GHCR-Netzwerk-Timeout auftreten; der Clone-Befehl
mit `--concurrency 1` ist der vorsichtige Retry-Weg. Ein reproduzierbarer
Timeout-Zeitwert ist nicht festgehalten. Beim Image-Update einen neuen Digest
explizit auswählen, mit ihm eine frische VM klonen und Boot/SSH prüfen, dann
diesen getesteten Digest hier aktualisieren.

### SSH-Bootstrap beim ersten Clone

Zuerst den Host-Schlüssel erstellen; der private Schlüssel bleibt auf dem Host:

```bash
ssh-keygen -t ed25519 -f ~/.ssh/primephotos_vm_ed25519 -C primephotos-vm
```

Vor der Key-Hinterlegung die frisch geklonte VM einmal headless starten und ihre
IP ermitteln:

```bash
nohup tart run --no-graphics primephotos-vm > ~/.primephotos-vm.log 2>&1 < /dev/null &
VM_IP="$(tart ip primephotos-vm)"
cat ~/.ssh/primephotos_vm_ed25519.pub
```

`tart ip` kann während des Bootens zunächst leer sein; erneut auflösen, bis eine
IP erscheint. Dann einmalig interaktiv per Passwort anmelden (Gastkonto
`admin`, Image-Passwort `admin`):

```bash
ssh -o PreferredAuthentications=password -o PubkeyAuthentication=no "admin@$VM_IP"
```

In dieser SSH-Sitzung im Gast das Verzeichnis vorbereiten und den einzeiligen
Public Key aus der vorherigen `cat`-Ausgabe in die markierte Stelle einfügen:

```bash
mkdir -p ~/.ssh
chmod 700 ~/.ssh
cat >> ~/.ssh/authorized_keys <<'KEY'
<eine Zeile aus primephotos_vm_ed25519.pub hier einfügen>
KEY
chmod 600 ~/.ssh/authorized_keys
```

Nach `exit` den Schlüsselzugang im Batch-Modus prüfen. Erst danach die
Schlüssel-Authentifizierung für weitere Befehle verwenden:

```bash
chmod 600 ~/.ssh/primephotos_vm_ed25519
ssh -i ~/.ssh/primephotos_vm_ed25519 -o IdentitiesOnly=yes -o BatchMode=yes \
  "admin@$VM_IP" true
./scripts/vm-test.sh status
```

Das Skript nutzt für SSH, SCP und rsync `IdentitiesOnly=yes` und
`BatchMode=yes`; es fällt nicht auf Passwort-Login zurück.

### Gast vorbereiten

Schlafmodus nur in der VM deaktivieren (nicht auf dem Host):

```bash
sudo pmset -a sleep 0
pmset -g custom
```

Der Helper muss mit gleichbleibendem Pfad in der VM liegen, damit TCC die
Berechtigungen diesem ausführbaren Programm zuordnet. Nach dem SSH-Setup:

```bash
VM_IP="$(tart ip primephotos-vm)"
scp -i ~/.ssh/primephotos_vm_ed25519 scripts/vm-testing/ax-helper.swift \
  "admin@$VM_IP:/tmp/ax-helper.swift"
ssh -i ~/.ssh/primephotos_vm_ed25519 -o IdentitiesOnly=yes -o BatchMode=yes \
  "admin@$VM_IP" \
  'swiftc /tmp/ax-helper.swift -o "$HOME/ax-helper" && chmod 755 "$HOME/ax-helper"'
```

## Befehle

`vm-test.sh` löst die Tart-IP bei jedem Aufruf frisch auf; die IP gehört nicht
in Konfiguration oder Skript. Beispiele:

```bash
./scripts/vm-test.sh up
./scripts/vm-test.sh status
./scripts/vm-test.sh deploy
./scripts/vm-test.sh deploy --skip-build
./scripts/vm-test.sh ui-tree --max-depth 4
./scripts/vm-test.sh click --query "Anmelden" --role button
./scripts/vm-test.sh type --query "E-Mail" --value "test@example.invalid"
./scripts/vm-test.sh screenshot
./scripts/vm-test.sh screenshot --out .vm-artifacts/verify.png
./scripts/vm-test.sh check
./scripts/vm-test.sh down
```

- `up` startet die VM mit `tart run --no-graphics`, falls sie nicht läuft, und
  wartet auf IP und SSH. Eine bereits laufende VM wird nicht erneut gestartet.
- `status` zeigt den Tart-Eintrag, die aktuelle IP, den SSH-Probe-Status und die
  Accessibility-/Screen-Recording-Ergebnisse des Helpers.
- `deploy` baut mit `packaging/make-app.sh`, ersetzt
  `~/Applications/Prime Photos.app` in der VM und startet die App dort. Mit
  `--skip-build` wird `SKIP_BUILD=1` an das Build-Skript durchgereicht. Der
  Upload geht zuerst in den festen VM-Staging-Pfad
  `~/Applications/.prime-photos-deploy-staging.app`; danach wird er in den
  gewünschten App-Namen umbenannt. Der Start gilt nur als erfolgreich, wenn in
  der VM der Prozess `prime-photos` läuft und der JSON-Baum mindestens ein
  `AXWindow` enthält. Python 3 auf dem Host ist erforderlich und prüft
  JSON-Struktur, Kinder und Fensterrolle; ohne Python 3 bricht `deploy` vor dem
  Build mit einer klaren Fehlermeldung ab.
- `ui-tree` reicht die optionale Tiefengrenze an `ax-helper tree` weiter.
  `click` und `type` rufen `ax-helper action` mit `AXPress` bzw. `setValue` auf.
- `screenshot` schreibt in der VM zunächst nach `/tmp` und kopiert das PNG
  anschließend auf den Host. Ohne `--out` landet es unter
  `.vm-artifacts/screenshot-<Zeitstempel>.png`; `.vm-artifacts/` ist ignoriert.
- `check` gibt die TCC-Prüfung des Helpers aus; `down` stoppt die VM sauber.

Umgebungsvariablen überschreiben die Standardwerte:
`VM_NAME` (`primephotos-vm`), `VM_SSH_KEY`
(`~/.ssh/primephotos_vm_ed25519`), `VM_USER` (`admin`),
`VM_BUNDLE_ID` (`de.reisinger.prime-photos`), `VM_APP_NAME` (`Prime Photos`),
`VM_TIMEOUT_SECONDS` (180), `VM_START_TIMEOUT_SECONDS` (30) und
`VM_SSH_CONNECT_TIMEOUT_SECONDS` (5). `VM_APP_NAME` ist auf die Zeichen
`[A-Za-z0-9 ._()-]` beschränkt; Shell-Metazeichen und Pfadtrenner werden
abgewiesen.

## Verifizierte Umgebung und TCC

Stand der gemessenen Einrichtung:

- Tart 2.43.0; `tart run` bietet in dieser Version **keine**
  `--cpu`-, `--memory`- oder `--display`-Option.
- Gast: macOS 26.6.2; headless Tart stellt eine virtuelle Anzeige mit
  1024×768 Pixeln bereit.
- Accessibility und Screen Recording wurden im verwendeten Cirrus-Tahoe-Image
  für `~/ax-helper` als freigegeben gemeldet. Die Screen-Recording-Prüfung ist
  jedoch nur eine Heuristik: Ein erfolgreiches `screencapture` mit lesbarem,
  nicht-leerem PNG kann `true` ergeben, obwohl ein Berechtigungsdialog das Bild
  überlagert.

Falls TCC auf einem neu eingerichteten Image nicht freigegeben ist: die VM
einmalig sichtbar starten, `ax-helper` einmal ausführen und in den
macOS-Datenschutzeinstellungen **Bedienungshilfen (Accessibility)** und
**Bildschirmaufnahme (Screen Recording)** für den Helper erlauben. Danach die
VM wieder headless mit `vm-test.sh up` betreiben. Diese sichtbare Einrichtung
betrifft nur die VM; sie ist kein Grund, die App auf dem Host zu öffnen.

Bei Screenshots über SSH kann zusätzlich der macOS-Dialog
„`com.apple.sshd-session` requesting to bypass the system private window picker
and directly access your screen and audio“ erscheinen und das Bild verdecken.
Dieser Dialog wurde bei einem E2E-Screenshot beobachtet und nicht bedient. Eine
bereits gewährte TCC-Freigabe für den Helper schließt diesen SSH-Dialog-Quirk
nicht aus; sein Auftauchen im Screenshot ist ein eigenes Signal und wird von
der PNG-Heuristik nicht erkannt. **Nicht** die breite
`sshd-session`-Berechtigung in den Systemeinstellungen freigeben. Falls eine
Freigabe nötig ist, nur das Helper-Binary bzw. die dafür vorgesehene Entität
freigeben, nicht `sshd-session`.

## Troubleshooting

- **`tart ip` liefert nichts:** `tart list` prüfen. Bei `running` kann der Gast
  noch booten; `vm-test.sh up` wartet erneut auf IP und SSH. Startfehler stehen
  in `~/.primephotos-vm.log`.
- **SSH nicht erreichbar:** IP frisch mit `tart ip primephotos-vm` ermitteln,
  Key-Pfad und Dateimodus prüfen und sicherstellen, dass der öffentliche Key
  in der VM für `admin` installiert ist. Das Skript nutzt absichtlich keinen
  Passwort- oder Netzwerk-Port-Probe-Fallback.
- **GHCR-Clone läuft in einen Timeout:** den Clone mit
  `--concurrency 1` wiederholen; `tart clone --help` dokumentiert den höheren
  Standardwert. Der genaue Timeout hängt vom Registry-/Netzwerkpfad ab.
- **App startet headless nicht:** `deploy` probiert höchstens zwei Wege und
  meldet beide ehrlich: zuerst SSH → `open -n -a` in der VM, danach
  `launchctl asuser <uid> open -n -a` in der VM. Prüfe Gastprozess, TCC und
  Helper-JSON. Es gibt ausdrücklich keinen Host-Start als Fallback.
- **Prozess läuft, aber der Baum zeigt kein Fenster:** die App ist eine
  LSUIElement-Agent-App; ein Tray-/Login-Zustand kann daher einen anderen bzw.
  keinen Fensterbaum liefern. Den tatsächlich ausgegebenen AX-Baum prüfen,
  statt ein sichtbares Fenster zu unterstellen.
