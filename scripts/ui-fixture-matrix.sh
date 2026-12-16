# Single source of truth for the Rune live-fixture capture matrix.
# Sourced by scripts/capture-rune-ui-review.sh and parsed at runtime by
# tests/golden.rs (which also cross-checks UI_SCENES against the `const
# SCENES` array in src/rune_backup_live/live_fixture.rs). Edit the fixture
# matrix ONLY here; no side effects beyond these variable definitions.
# Format contract (tests/golden.rs relies on it): one `NAME=(...)` array per
# line with space-separated bare tokens; scalars as `NAME=value` per line.
UI_THEMES=(light dark)
UI_SCENES=(mixed empty settings about licenses)
UI_EXTRA_SIZE_SCENES=(mixed empty)
UI_EXTRA_SIZES=(1000x700 760x560)
UI_BASE_SIZE=1400x900
