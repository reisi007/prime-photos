#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# The fixture matrix (themes/scenes/sizes) lives in exactly one place.
source "$ROOT/scripts/ui-fixture-matrix.sh"
BIN="${RUNE_UI_BIN:-$ROOT/target/debug/prime-photos}"
OUT="${RUNE_UI_REVIEW_OUT:-$ROOT/target/rune-ui-review}"
if [[ "$BIN" != /* ]]; then
  BIN="$ROOT/$BIN"
fi
if [[ "$OUT" != /* ]]; then
  OUT="$ROOT/$OUT"
fi
if [[ ! -x "$BIN" ]]; then
  printf 'Rune review binary not executable: %s\nBuild with: cargo build --locked --features rune-ui-spike\n' "$BIN" >&2
  exit 1
fi

mkdir -p "$OUT"
# Generated artefacts only: drop every capture from an earlier matrix, including
# retired smoke/login/settings/backup-fixture PNGs and JSON trees.
find "$OUT" -maxdepth 1 -type f \( -name '*.png' -o -name '*.json' \) -delete

# The fixture fixes German itself via i18n::set_lang(Lang::De); the locale keeps
# number/date formatting in the captured trees deterministic as well.
export LC_ALL=de_DE.UTF-8

capture_png() {
  local filename="$1"
  shift
  "$BIN" --rune-backup-live-fixture "$@" --scale 1 --snap "$OUT/$filename.png"
}

capture_tree() {
  local filename="$1"
  shift
  "$BIN" --rune-backup-live-fixture "$@" --scale 1 --tree "$OUT/$filename.json"
}

# Real production live_view, rendered from a synthetic LiveState. No login,
# settings or old backup fixture and no retired backup-smoke route.
# Matrix (UI_THEMES/UI_SCENES/UI_EXTRA_SIZE_SCENES/UI_EXTRA_SIZES/UI_BASE_SIZE)
# is sourced from scripts/ui-fixture-matrix.sh above.

capture_all() {
  local theme scene size filename
  for theme in "${UI_THEMES[@]}"; do
    for scene in "${UI_SCENES[@]}"; do
      filename="live-$scene-$theme-$UI_BASE_SIZE"
      capture_png "$filename" --scene "$scene" --theme "$theme" --size "$UI_BASE_SIZE"
      capture_tree "$filename" --scene "$scene" --theme "$theme" --size "$UI_BASE_SIZE"
    done
    for scene in "${UI_EXTRA_SIZE_SCENES[@]}"; do
      for size in "${UI_EXTRA_SIZES[@]}"; do
        filename="live-$scene-$theme-$size"
        capture_png "$filename" --scene "$scene" --theme "$theme" --size "$size"
        capture_tree "$filename" --scene "$scene" --theme "$theme" --size "$size"
      done
    done
  done
}

capture_all
printf 'Live-view UI review captures and trees written to %s\n' "$OUT"
