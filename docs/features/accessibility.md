# Accessibility (Rune UI)

## Entscheidung (2026-12-28, Issue #69)

Prime Photos nutzt den **nativen AX-Hook von Rune** (`rune` mit Feature
`accessibility`, siehe `Cargo.toml`). Die Rune-Host-Schicht stellt die
AccessKit-Baumstruktur über die jeweilige Plattform-Accessibility-API bereit
(macOS VoiceOver, Windows Narrator, Linux AT-SPI/Orca); die Anwendung selbst
definiert Rollen, Namen und Zustände über die Rune-Elemente
(`.key`, `.role`, `.label`, `.checked`, …).

Es gibt **keine** eigene native Accessibility-Schicht in Prime Photos und keine
akzeptierte Regression gegenüber egui/AccessKit: die in den Tests geprüften
Rollen/Labels bleiben der Regressionsschutz.

## Verifikation

- **Headless (CI):** `runtime.accessibility_json()` prüft Rollen, Namen,
  Zustände und Aktionen für die Backup-Warteschlange (Sortierung,
  Reihenfolge, Zähler `upload-in-flight`) sowie für Sidebar und
  Sicherungsziele. Für Einstellungen, About und Lizenzen prüft
  `live_fixture` nur das Vorhandensein der Routen-Schlüssel; für Anmeldung
  gibt es lediglich Schlüssel-Präsenzchecks (z. B. `login-error`,
  `cancel-login`), keinen login-spezifischen Accessibility-Test und keine
  Aktions-Assertions für diese Routen. Diese Assertions belegen die Struktur,
  nicht die Screenreader-Integration selbst.
- **Manuell (plattformspezifisch, außerhalb der CI):** VoiceOver (macOS),
  Narrator (Windows), Orca (Linux). Mindestens macOS, sofern verfügbar.
  Befunde und Vorgehen werden hier ergänzt, sobald ein Lauf stattfindet.

## Routen im Scope

- Backup-Seite inkl. Warteschlange (Sortierung, Zähler `upload-in-flight`)
- Einstellungen
- Anmeldung
- About/Lizenzen
