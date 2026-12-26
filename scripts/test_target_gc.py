#!/usr/bin/env python3
"""Standard-library tests for scripts/target-gc.py (no Cargo build required).

Run with: python3 scripts/test_target_gc.py
Covers target-root validation, the Cargo-artefact allowlist, Prime Photos
protected outputs, active-build detection (including relative-path and wrapped
invocations), hardlink accounting, age/threshold policy and locking.
"""

from __future__ import annotations

import importlib.util
import os
from pathlib import Path
import stat
import sys
import tempfile
import time
import unittest
from unittest import mock

SCRIPT = Path(__file__).with_name("target-gc.py")
SPEC = importlib.util.spec_from_file_location("prime_target_gc", SCRIPT)
GC = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = GC
SPEC.loader.exec_module(GC)

DAY = 86400
MIB = 1024 ** 2
CLEAN_PS = "  100 /usr/bin/python3 scripts/test_target_gc.py\n"


class TargetGcFixture(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.base = Path(self.tmp.name)
        self.checkout = self.base / "prime-photos"
        self.checkout.mkdir()
        (self.checkout / "Cargo.toml").write_text(
            '[package]\nname = "prime-photos"\n'
            '[profile.dev]\ndebug = "line-tables-only"\n'
            '[profile.dev-fulldebug]\ninherits = "dev"\n',
            encoding="utf-8",
        )
        self.target = self.checkout / "target"
        self.now = time.time()
        self.make_target()

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def make_target(self) -> None:
        self.target.mkdir(exist_ok=True)
        (self.target / "CACHEDIR.TAG").write_text(
            f"Signature: {GC.CACHEDIR_SIGNATURE}\n", encoding="utf-8"
        )
        (self.target / ".rustc_info.json").write_text("{}\n", encoding="utf-8")
        for profile in ("debug", "release"):
            (self.target / profile / "deps").mkdir(parents=True, exist_ok=True)
            (self.target / profile / ".fingerprint").mkdir(parents=True, exist_ok=True)

    def write(
        self,
        path: Path,
        *,
        size: int = 4096,
        age_days: float = 3.0,
        content: bytes | None = None,
    ) -> Path:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content if content is not None else b"\0" * size)
        old = self.now - age_days * DAY
        os.utime(path, (old, old))
        return path

    def artifact(self, rel: str, **kwargs) -> Path:
        return self.write(self.target / rel, **kwargs)

    def gc(self, *, max_bytes: int = 0, min_age_s: float = DAY,
           dry_run: bool = False, ps_output: str = CLEAN_PS, **kwargs) -> GC.GCResult:
        return GC.gc(
            str(self.target),
            max_bytes=max_bytes,
            min_age_s=min_age_s,
            dry_run=dry_run,
            now=self.now,
            ps_output=ps_output,
            checkout_root=str(self.checkout),
            log_fn=lambda _m: None,
            **kwargs,
        )


class TestTargetRootValidation(TargetGcFixture):
    def test_is_safe_target_accepts_real_cargo_target(self) -> None:
        self.assertTrue(GC.is_safe_target(str(self.target), str(self.checkout)))

    def test_refuses_symlinked_root(self) -> None:
        link = self.base / "linked-target"
        os.symlink(self.target, link)
        self.assertFalse(GC.is_safe_target(str(link), str(self.checkout)))
        self.assertEqual(self.gc().freed_bytes, 0)

    def test_refuses_missing_or_wrong_cargo_marker(self) -> None:
        (self.target / "CACHEDIR.TAG").unlink()
        (self.target / ".rustc_info.json").unlink()
        self.assertFalse(GC.is_safe_target(str(self.target), str(self.checkout)))
        (self.target / "CACHEDIR.TAG").write_text("Signature: deadbeef\n", encoding="utf-8")
        self.assertFalse(GC.is_safe_target(str(self.target), str(self.checkout)))
        self.assertEqual(self.gc().freed_bytes, 0)

    def test_accepts_legacy_target_without_cachedir_tag(self) -> None:
        # Prime Photos' existing main checkout target has no CACHEDIR.TAG, but
        # does have .rustc_info.json and real profile subtrees.
        (self.target / "CACHEDIR.TAG").unlink()
        self.artifact("debug/deps/libfoo.rlib")
        self.assertTrue(GC.is_safe_target(str(self.target), str(self.checkout)))
        self.assertGreater(self.gc().freed_bytes, 0)

    def test_refuses_checkout_root_ancestor_and_system_roots(self) -> None:
        for candidate in (self.checkout, self.base, Path(os.path.sep), Path.home()):
            self.assertFalse(GC.is_safe_target(str(candidate), str(self.checkout)), str(candidate))

    def test_refuses_source_checkout_masquerading_as_target(self) -> None:
        # A target dir containing Cargo.toml or .git is never accepted.
        self.write(self.target / "Cargo.toml", content=b"[package]\n")
        self.assertFalse(GC.is_safe_target(str(self.target), str(self.checkout)))
        (self.target / "Cargo.toml").unlink()
        self.write(self.target / ".git", content=b"gitdir: /somewhere\n")
        self.assertFalse(GC.is_safe_target(str(self.target), str(self.checkout)))

    def test_refuses_arbitrary_dir_with_marker_but_no_profile(self) -> None:
        other = self.base / "random-cache"
        other.mkdir()
        (other / "CACHEDIR.TAG").write_text(
            f"Signature: {GC.CACHEDIR_SIGNATURE}\n", encoding="utf-8"
        )
        (other / "debug").mkdir()
        self.assertFalse(GC.is_safe_target(str(other), str(self.checkout)))
        (other / "debug" / "deps").mkdir()
        (other / "debug" / ".fingerprint").mkdir()
        self.assertTrue(GC.is_safe_target(str(other), str(self.checkout)))

    def test_refuses_symlinked_lock_file(self) -> None:
        os.symlink(self.base / "outside.lock", self.target / GC.LOCK_NAME)
        self.assertFalse(GC.is_safe_target(str(self.target), str(self.checkout)))
        self.assertFalse((self.base / "outside.lock").exists())

    def test_custom_cargo_target_dir_outside_checkout_is_accepted(self) -> None:
        custom = self.base / "shared-cargo-target"
        custom.mkdir()
        (custom / "CACHEDIR.TAG").write_text(
            f"Signature: {GC.CACHEDIR_SIGNATURE}\n", encoding="utf-8"
        )
        (custom / "debug" / "deps").mkdir(parents=True)
        (custom / "debug" / ".fingerprint").mkdir(parents=True)
        self.assertTrue(GC.is_safe_target(str(custom), str(self.checkout)))


class TestScopeAllowlist(TargetGcFixture):
    def test_protects_prime_photos_non_cargo_outputs(self) -> None:
        protected = [
            "pp-macos.iconset/icon_512x512@2x.png",
            "pp-appicon.iconset/icon_512x512@2x.png",
            "golden-actual/live-empty-dark-1400x900.png",
            "golden-renders/live-empty-dark-1400x900.png",
            "rune-ui-review/UI_REVIEW_FINDINGS.md",
            "rune-ui-review/live-production-card.png",
            "dist/Prime Photos.app/Contents/Info.plist",
            "dist/Prime-Photos-macos-arm64.dmg",
            "release-assets-check/Prime-Photos-macos-arm64.dmg",
            "release-cli-smoke.err",
            "icon-comparison.png",
            "rune-macos-native-evidence/installed-build7.png",
            "debug/prime-photos",
            "debug/prime-photos.exe",
            "release/prime-photos",
            "release/prime-photos.exe",
            "aarch64-apple-darwin/release/prime-photos",
            "aarch64-apple-darwin/release/prime-photos.exe",
            "dev-fulldebug/prime-photos",
            # Non-Prime executables at a profile root are likewise out of
            # scope (no ".exe" in the disposable suffix allowlist).
            "debug/other.exe",
            "release/other-tool.exe",
            "CACHEDIR.TAG",
            ".rustc_info.json",
            ".cargo-lock",
        ]
        paths = []
        for rel in protected:
            if rel == "CACHEDIR.TAG":
                # Must keep Cargo's signature, or target validation refuses
                # the whole run and this test proves nothing about the scope.
                paths.append(self.write(
                    self.target / rel,
                    content=f"Signature: {GC.CACHEDIR_SIGNATURE}\n".encode(),
                ))
            elif rel == ".rustc_info.json":
                paths.append(self.write(self.target / rel, content=b"{}\n"))
            else:
                paths.append(self.artifact(rel))
        self.artifact("debug/deps/libstale.rlib", size=MIB)
        self.assertTrue(GC.is_safe_target(str(self.target), str(self.checkout)))
        res = self.gc(max_bytes=0, min_age_s=0)
        self.assertGreater(res.freed_bytes, 0)
        for p in paths:
            self.assertTrue(p.exists(), f"protected output deleted: {p}")

    def test_protects_unknown_root_and_profile_subdirectories(self) -> None:
        unknown = [
            self.artifact("my-custom-evidence/report.json"),
            self.artifact("debug/custom-output/manifest.txt"),
            self.artifact("debug/README.txt"),  # not a Cargo artefact suffix
        ]
        self.artifact("debug/deps/libstale.rlib")
        self.gc(max_bytes=0, min_age_s=0)
        for p in unknown:
            self.assertTrue(p.exists(), f"out-of-scope file deleted: {p}")
        self.assertFalse((self.target / "debug" / "deps" / "libstale.rlib").exists())

    def test_evicts_only_cargo_profile_artefacts(self) -> None:
        allowed = [
            "debug/deps/libfoo-abc.rlib",
            "debug/deps/foo-abc.d",
            "debug/.fingerprint/foo/lib-foo.json",
            "debug/build/prime-photos-abc/out/logo.png",
            "debug/incremental/foo/s-abc/x.o",
            "debug/examples/demo.d",
            "debug/prime-photos.d",
            "debug/prime-photos.dSYM/Contents/Resources/DWARF/prime-photos",
            "release/deps/prime_photos-abc",
            "dev-fulldebug/deps/libfoo.rlib",  # custom profile from Cargo.toml
            "aarch64-apple-darwin/debug/deps/libfoo.rlib",
            "aarch64-apple-darwin/release/deps/libfoo.rlib",
        ]
        paths = [self.artifact(rel) for rel in allowed]
        res = self.gc(max_bytes=0, min_age_s=0)
        self.assertEqual(res.removed_files, len(paths))
        for p in paths:
            self.assertFalse(p.exists(), f"disposable Cargo artefact left: {p}")
        self.assertTrue((self.target / "debug" / "deps").is_dir())
        self.assertTrue((self.target / "debug" / ".fingerprint").is_dir())

    def test_never_follows_or_deletes_symlinks(self) -> None:
        outside = self.write(self.base / "outside.png", content=b"KEEP")
        link = self.target / "debug" / "deps" / "link.png"
        os.symlink(outside, link)
        out_dir = self.base / "outside-dir"
        out_dir.mkdir()
        self.write(out_dir / "keep.bin")
        dir_link = self.target / "debug" / "dir-link"
        os.symlink(out_dir, dir_link)
        self.artifact("debug/deps/libstale.rlib")

        self.gc(max_bytes=0, min_age_s=0)
        self.assertTrue(outside.exists())
        self.assertTrue((out_dir / "keep.bin").exists())
        self.assertTrue(os.path.islink(link))
        self.assertTrue(os.path.islink(dir_link))
        self.assertFalse((self.target / "debug" / "deps" / "libstale.rlib").exists())

    def test_age_guard_protects_recent_artifacts(self) -> None:
        old = self.artifact("debug/deps/old.rlib", age_days=3)
        recent = self.artifact("debug/deps/recent.rlib", age_days=0.1)
        self.gc(max_bytes=0, min_age_s=DAY)
        self.assertFalse(old.exists())
        self.assertTrue(recent.exists())


class TestHardlinkAccounting(TargetGcFixture):
    def test_multiple_internal_links_counted_once_and_freed_once(self) -> None:
        first = self.artifact("debug/deps/libfoo.rlib", size=MIB)
        second = self.target / "release" / "deps" / "libfoo-copy.rlib"
        os.link(first, second)
        old = self.now - 3 * DAY
        os.utime(second, (old, old))

        groups, total = GC.collect_groups(str(self.target), GC.profile_names(str(self.checkout)))
        self.assertEqual(total, MIB)
        self.assertEqual(len(groups), 1)
        self.assertEqual(len(groups[0].paths), 2)
        self.assertTrue(groups[0].exclusive)

        res = self.gc(max_bytes=0, min_age_s=DAY, dry_run=True)
        self.assertEqual(res.total_bytes, MIB)
        self.assertEqual(res.freed_bytes, MIB)
        self.assertTrue(first.exists() and second.exists())  # dry-run is side-effect-free

        res = self.gc(max_bytes=0, min_age_s=DAY)
        self.assertEqual(res.freed_bytes, MIB)
        self.assertFalse(first.exists() or second.exists())

    def test_external_hardlink_prevents_eviction(self) -> None:
        inside = self.artifact("debug/deps/libfoo.rlib", size=MIB)
        outside = self.write(self.base / "external-libfoo.rlib", content=b"EXTERNAL")
        os.unlink(outside)
        os.link(inside, outside)
        res = self.gc(max_bytes=0, min_age_s=DAY)
        self.assertEqual(res.freed_bytes, 0)
        self.assertEqual(res.skipped_external, 1)
        self.assertTrue(inside.exists())
        self.assertTrue(outside.exists())

    def test_external_link_added_in_final_unlink_window_claims_no_freed_bytes(self) -> None:
        first = self.artifact("debug/deps/libfoo.rlib", size=MIB)
        second = self.target / "release" / "deps" / "libfoo-2.rlib"
        os.link(first, second)
        groups, _total = GC.collect_groups(str(self.target), GC.profile_names(str(self.checkout)))
        group = groups[0]
        real_unlink = os.unlink
        calls = []

        def racing_unlink(path, *args, **kwargs):
            if not calls:
                os.link(path, self.base / "late-external.rlib")
                calls.append(path)
            return real_unlink(path, *args, **kwargs)

        with mock.patch.object(GC.os, "unlink", side_effect=racing_unlink):
            claimed, removed = GC.evict_group(
                group, self.now, DAY, lambda _m: None, root=str(self.target), root_fd=None
            )
        self.assertFalse(claimed)
        self.assertEqual(removed, 1)
        self.assertTrue((self.base / "late-external.rlib").exists())

    def test_recent_touch_after_scan_aborts_group(self) -> None:
        first = self.artifact("debug/deps/libfoo.rlib", size=MIB)
        groups, _total = GC.collect_groups(str(self.target), GC.profile_names(str(self.checkout)))
        os.utime(first, (self.now, self.now))  # build touched the file since scan
        claimed, removed = GC.evict_group(
            groups[0], self.now, DAY, lambda _m: None, root=str(self.target), root_fd=None
        )
        self.assertFalse(claimed)
        self.assertEqual(removed, 0)
        self.assertTrue(first.exists())

    @unittest.skipUnless(hasattr(os, "mkfifo"), "mkfifo unavailable")
    def test_fifo_replacement_does_not_hang_and_aborts_group(self) -> None:
        target_file = self.artifact("debug/deps/libfoo.rlib", size=MIB)
        groups, _total = GC.collect_groups(str(self.target), GC.profile_names(str(self.checkout)))
        real_open = os.open
        swapped = []

        def fifo_open(path, flags, *args, **kwargs):
            if os.path.abspath(path) == os.path.abspath(target_file) and not swapped:
                os.unlink(path)
                os.mkfifo(path)
                swapped.append(path)
            return real_open(path, flags, *args, **kwargs)

        with mock.patch.object(GC.os, "open", side_effect=fifo_open):
            claimed, removed = GC.evict_group(
                groups[0], self.now, DAY, lambda _m: None, root=str(self.target), root_fd=None
            )
        self.assertFalse(claimed)
        self.assertEqual(removed, 0)
        self.assertTrue(stat.S_ISFIFO(os.lstat(target_file).st_mode))


class TestActiveBuildGuard(TargetGcFixture):
    def test_detects_direct_and_relative_cargo_rustc_invocations(self) -> None:
        blocked = [
            "  500 /usr/bin/cargo build --locked\n",
            "  501 ./cargo build\n",
            "  502 ../.cargo/bin/rustc --crate-name prime_photos\n",
            "  503 /opt/rust/bin/rustdoc --test\n",
            "  504 cargo-nextest run\n",
            "  505 /Users/Jane Doe/.cargo/bin/cargo build\n",
            "  506 /usr/bin/xcrun -sdk macosx cargo build\n",
            "  507 /usr/bin/nice -n 10 cargo test --locked\n",
            "  508 /usr/bin/env -u FOO cargo build\n",
            "  509 sh -c 'cd prime-photos && cargo build --locked'\n",
            "  510 ./target/debug/build/prime-photos-abc/build-script-build\n",
            "  511 /Users/Jane Doe/prime-photos/target/debug/build/x-abc/build-script-build\n",
        ]
        for line in blocked:
            with self.subTest(line=line.strip()):
                self.assertTrue(GC.build_running(line, windows=False), line)
                self.assertEqual(self.gc(ps_output=line).freed_bytes, 0)

    def test_does_not_block_on_non_build_processes(self) -> None:
        clean = (
            "  100 /usr/bin/python3 scripts/test_target_gc.py\n"
            "  101 /usr/bin/git status --short\n"
            "  102 ./target/debug/prime-photos --snap\n"
            "  103 /bin/zsh -il\n"
        )
        self.assertFalse(GC.build_running(clean, windows=False))
        self.artifact("debug/deps/libstale.rlib", size=MIB)
        self.assertGreater(self.gc(ps_output=clean).freed_bytes, 0)

    def test_windows_tasklist_detection_and_fail_closed(self) -> None:
        self.assertTrue(GC.build_running('"cargo.exe","1234","Console","1","50,000 K"\n', windows=True))
        self.assertTrue(GC.build_running('"rustc.exe","1235","Console","1","50,000 K"\n', windows=True))
        # cargo-<plugin>.exe subcommand binaries run as separate processes
        # on Windows; the Unix guard already treats cargo-* as a build.
        self.assertTrue(GC.build_running('"cargo-nextest.exe","1237","Console","1","50,000 K"\n', windows=True))
        self.assertTrue(GC.build_running('"cargo-watch.exe","1238","Console","1","50,000 K"\n', windows=True))
        self.assertTrue(GC.build_running('"CARGO-EXPAND.EXE","1239","Console","1","50,000 K"\n', windows=True))
        self.assertFalse(GC.build_running('"python.exe","1236","Console","1","50,000 K"\n', windows=True))
        self.assertFalse(GC.build_running('"mycargo.exe","1240","Console","1","50,000 K"\n', windows=True))
        self.assertFalse(GC.build_running('"prime-photos.exe","1241","Console","1","50,000 K"\n', windows=True))
        self.assertTrue(GC.build_running("", windows=True))
        self.assertTrue(GC.build_running('"unclosed\n', windows=True))

    def test_fail_closed_on_empty_unparsable_or_missing_process_list(self) -> None:
        self.assertTrue(GC.build_running("", windows=False))
        self.assertTrue(GC.build_running("not a ps line\n", windows=False))
        self.artifact("debug/deps/libstale.rlib", size=MIB)
        # ps_output=None makes gc() consult read_process_list(); the fixture's
        # default CLEAN_PS would bypass the patched reader entirely.
        with mock.patch.object(GC, "read_process_list", return_value=None):
            res = GC.gc(
                str(self.target),
                max_bytes=0,
                min_age_s=DAY,
                dry_run=False,
                now=self.now,
                ps_output=None,
                checkout_root=str(self.checkout),
                log_fn=lambda _m: None,
            )
        self.assertEqual(res.freed_bytes, 0)
        self.assertTrue((self.target / "debug" / "deps" / "libstale.rlib").exists())


class TestPolicyAndLock(TargetGcFixture):
    def test_oldest_first_and_stops_at_threshold(self) -> None:
        a = self.artifact("debug/deps/a.rlib", size=2 * MIB, age_days=5)
        b = self.artifact("debug/deps/b.rlib", size=2 * MIB, age_days=3)
        c = self.artifact("debug/deps/c.rlib", size=2 * MIB, age_days=1.5)
        res = self.gc(max_bytes=4 * MIB, min_age_s=DAY)
        self.assertEqual(res.freed_bytes, 2 * MIB)
        self.assertFalse(a.exists())
        self.assertTrue(b.exists() and c.exists())

    def test_existing_lock_never_reclaimed(self) -> None:
        lock = self.target / GC.LOCK_NAME
        lock.write_text("99999\n", encoding="utf-8")
        self.artifact("debug/deps/libstale.rlib", size=MIB)
        res = self.gc(max_bytes=0, min_age_s=0)
        self.assertEqual(res.freed_bytes, 0)
        self.assertEqual(lock.read_text(encoding="utf-8"), "99999\n")

    def test_lock_released_after_run(self) -> None:
        self.artifact("debug/deps/libstale.rlib", size=MIB)
        self.gc(max_bytes=0, min_age_s=0)
        self.assertFalse((self.target / GC.LOCK_NAME).exists())

    def test_invalid_thresholds_refuse(self) -> None:
        self.artifact("debug/deps/libstale.rlib", size=MIB)
        for bad in (-1, float("nan"), float("inf")):
            self.assertEqual(GC.gc(
                str(self.target), bad, DAY, False, now=self.now, ps_output=CLEAN_PS,
                checkout_root=str(self.checkout), log_fn=lambda _m: None,
            ).freed_bytes, 0)
        self.assertTrue((self.target / "debug" / "deps" / "libstale.rlib").exists())


if __name__ == "__main__":
    unittest.main()
