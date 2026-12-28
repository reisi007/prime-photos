# One-time upload (Drag & drop)

A dropped selection is a **one-off upload**: no watch, no watermark, no
permanent backup. The queue is persisted in SQLite so a restart can resume it,
and it is deleted as soon as the one-time part is complete.

## How it works

- A dropped selection is a **one-off upload**: no watch, no watermark, no
  permanent backup — only the temporary queue until completion.
- The queue is persisted in the same SQLite database as the MD5 dedup index
  (table `one_time_queue`) and is **deleted as soon as the one-time part is
  complete** – not only at the end of the whole run, which may also carry
  background-sync files. The row "Einmalige Sicherung" disappears at the same
  moment; after a restart the queue is resumed only while its source is
  reachable.
- This matches the original, which persists the drop queue
  (`uploads`/`backup`, `schedule_id="ManualUpload"`,
  `../original/SPEC_ONE_TIME_UPLOAD.md` §6).
- **Ausnahme Einmal-Queue (Drag&Drop, User-Entscheidung 2025-10-15):** there
  is **no** folder in `folders.toml` (synthetic index
  `ONE_TIME_IDX = usize::MAX`, `src/platform/app_shared.rs:6`, transient `BackupFolder`).
  The checkbox ("Nicht noch einmal fragen") is effective here **only
  run-wide**; at the next drop the Application Default decides again.
  Deliberately **not** chosen: silently overriding the Application Default
  (it acts globally instead of only for this drop).
  **Unaffected by this:** the 2025-10-14 decision that the drop list
  itself is persisted (SQLite table `one_time_queue`, restored at start,
  deleted as soon as the one-time part is complete) — what is **not** persisted
  here is exclusively the **conflict answer**.
- **Ausnahme Einmal-Queue (Drag&Drop, User-Entscheidung 2025-10-15):**
  Conflict handling in the one-time queue uses the **Application Default**
  (`Config.conflict_resolution_default`, `Config.dedup_default`) — the same
  role as for the folder default.

## Verhalten

- Die Queue wird gelöscht, sobald der Einmal-Teil vollständig abgeschlossen ist
  (keine Fehler) – nicht erst am Ende des Gesamt-Laufs, in den auch Dateien des
  Hintergrund-Syncs einfließen. Die Zeile „Einmalige Sicherung" verschwindet
  sofort.
- Eine wiederhergestellte Queue wird nur automatisch fortgesetzt, wenn die
  Quelle erreichbar ist (z. B. das externe Volume eingehängt ist). Fehlt sie,
  bleiben Queue und Zeile im Wartezustand, statt alle Dateien als Fehler zu
  verbrennen.
- „Entfernen" in der Zeile löscht Queue und Zeile, solange der Upload nicht
  läuft.
- „Fortsetzen" in der Zeile setzt einen wartenden oder fehlgeschlagenen
  Einmal-Lauf fort, sobald die Quelle wieder erreichbar ist.

## Decisions

- **One-Time-Queue (Drag&Drop) wird temporär in SQLite gespeichert**
  (Entscheidung 2026-10-14): die abgelegten Dateien landen in derselben
  SQLite, in der der MD5-Dedup-Index liegt, und werden **gelöscht, sobald
  der Einmal-Teil vollständig abgeschlossen ist**. Damit überlebt die Zeile
  „Einmalige Sicherung" einen Neustart und der Lauf wird fortgesetzt (Guards
  wie Hintergrund-Sync). Das entspricht dem Original, das die Drop-Queue
  persistiert (`uploads`/`backup`, `schedule_id="ManualUpload"`,
  `../original/SPEC_ONE_TIME_UPLOAD.md` §6).
  **Verworfen:** die alte Regel „Drop-Queue ist absichtlich transient/nie
  persistiert" (`../original/SPEC_ONE_TIME_UPLOAD.md` §10.3) — sie galt nur,
  bis der User die Parität verlangte.

- **Ausnahme Einmal-Queue (Drag&Drop, User-Entscheidung 2025-10-15):** dort
  gibt es **keinen** Ordner in `folders.toml` (synthetischer Index
  `ONE_TIME_IDX = usize::MAX`, `src/platform/app_shared.rs:6`, transienter `BackupFolder`).
  Das Häkchen wirkt hier **nur run-weit**; beim nächsten Drop entscheidet
  wieder der Application Default. Bewusst **nicht** gewählt: den
  Application Default still überschreiben (greift global statt nur für
  diesen Drop). **Unberührt davon bleibt die 2025-10-14 getroffene Regel, dass
  die Drop-Liste selbst persistiert wird** (SQLite-Tabelle `one_time_queue`,
  beim Start wiederhergestellt, gelöscht, sobald der Einmal-Teil vollständig
  abgeschlossen ist) — nicht persistiert wird hier ausschließlich die
  **Konflikt-Antwort**.

## Original reference

- `../original/SPEC_ONE_TIME_UPLOAD.md` — One-time upload (drag & drop, queue, persistence).
