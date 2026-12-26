#!/usr/bin/env python3
"""target-gc.py — bound Prime Photos' Cargo target/ by evicting disposable Cargo artefacts.

WHY
---
Cargo has no native size limit for target/. Every feature combination, profile,
target triple and rustc version leaves outputs behind. [profile.dev] in
Cargo.toml keeps debug info lean (line-tables-only, none for dependencies);
this script bounds the total by evicting the oldest untouched Cargo build
artefacts whenever target/ grows past the threshold.

SCOPE (allowlist — fail closed)
------------------------------
Prime Photos writes **non-Cargo outputs** into target/: the two app iconsets
(`build.rs` → `packaging/make-app.sh` / `make-deb.sh`), golden failure evidence
(`golden-actual/`, `golden-renders/`), review captures (`rune-ui-review/`),
release assets (`dist/`, `release-assets-check/`, `release-cli-smoke.err`,
`icon-comparison.png`, …). An age-only sweep would delete packaging inputs or
evidence, so GC only considers regular files inside validated Cargo profile
subtrees:

    <target>/<profile>/{deps,build,incremental,.fingerprint,examples,native,*.dSYM}/**
    <target>/<profile>/*.{d,rlib,rmeta,so,dylib,dll,a,pdb,lib,o,bc,wasm}
    <target>/<triple>/<profile>/… (same layout)

The Prime Photos executables at a profile root (`prime-photos`,
`prime-photos.exe`) are protected outputs, not disposable artefacts, and are
never evicted; extensionless profile-root files are likewise out of scope.

Profiles are `debug`, `release` plus every `[profile.<name>]` declared in
Cargo.toml (e.g. `dev-fulldebug`). Profile directories must contain real
`deps/` and `.fingerprint/` directories. Anything else in target/ is untouched.
See docs/dev/TARGET_GC.md for the full audit.

HARDLINK ACCOUNTING
-------------------
Storage is grouped by (device, inode), never by path: one inode's bytes count
once in the target total and can be reported as freed at most once. A group is
evictable only when st_nlink equals the number of links inside target/ (no
external links). Each unlink holds an fd to the inode (O_NOFOLLOW | O_NONBLOCK
on POSIX; CreateFileW with FILE_SHARE_DELETE | FILE_FLAG_OPEN_REPARSE_POINT on
Windows), revalidates inode, mtime and st_nlink before unlink, and claims freed
bytes only when fstat(fd).st_nlink reaches the expected count afterwards.

SAFETY (fail closed)
--------------------
- Target-root validation: real directory (no symlink/junction), carrying Cargo's
  CACHEDIR.TAG signature or `.rustc_info.json`, with a valid Cargo profile
  subtree; never the checkout root, an ancestor of it, `/`, `$HOME`, or a
  directory containing Cargo.toml/.git. Symlinks and reparse points inside
  target/ are never followed or deleted; non-regular files are ignored.
- Active-build guard: if any cargo/rustc/rustdoc/rustup/cargo-* process, Cargo
  build-script process, or shell `-c` command containing a build tool is
  running — including relative-path invocations like `./cargo` or `../rustc` —
  GC refuses to delete anything. If the platform process list cannot be read
  or parsed, GC refuses to delete anything.
- Age guard: only inode groups whose every link is at least --min-age-days old
  are candidates; oldest mtime first; whole inode groups only.
- .target-gc.lock (O_EXCL) prevents overlapping GC runs; an existing lock is
  never reclaimed automatically (manual recovery only).
- On POSIX, traversal and unlinks are anchored to directory fds opened from the
  validated target root with O_DIRECTORY | O_NOFOLLOW via dir_fd, so swapping a
  parent directory to a symlink cannot redirect an unlink. Empty directories
  are never pruned.
- --dry-run changes nothing. GC's own status never masks a caller's exit code.

HONEST LIMITS
-------------
This is a post-build soft threshold, not a hard cap during a build: one cargo
invocation can exceed the limit while it runs; the next GC pass brings it back
down. If all large files are recent, hardlinked outside target/, protected, or
a lock/process guard fires, GC reports that it skipped and leaves them alone.

USAGE
-----
  scripts/target-gc.py [--max-gb N] [--min-age-days N] [--dry-run]
                       [--target-dir DIR]
Defaults: max from $TARGET_GC_MAX_GB or 5 GiB, min-age-days 1,
target from $CARGO_TARGET_DIR or <repo>/target.
"""

from __future__ import annotations

import argparse
import csv
from dataclasses import dataclass
import io
import math
import os
import re
import shlex
import stat
import subprocess
import sys
import time

GIB = 1024 ** 3
DAY_S = 86400
DEFAULT_MAX_GB = 5.0
DEFAULT_MIN_AGE_DAYS = 1.0
LOCK_NAME = ".target-gc.lock"
CACHEDIR_SIGNATURE = "8a477f597d28d172789f06886806bc55"
DEFAULT_PROFILES = frozenset({"debug", "release"})

# Cargo's generated directories inside a profile directory. Any other
# subdirectory (including non-Cargo outputs) is out of scope.
PROFILE_SUBDIRS = frozenset({
    "deps", "build", "incremental", ".fingerprint", "examples", "native",
})

# Explicitly protected names at the target root. Most are already excluded by
# the profile allowlist; listing them makes the Prime Photos contract explicit
# and defends against a future profile named like an output directory.
PROTECTED_ROOT_NAMES = frozenset({
    "pp-macos.iconset", "pp-appicon.iconset",
    "golden-actual", "golden-renders",
    "rune-ui-review", "dist", "release-assets-check",
    "release-cli-smoke.err", "icon-comparison.png",
    "rune-macos-native-evidence",
    "CACHEDIR.TAG", ".rustc_info.json", ".cargo-lock", LOCK_NAME,
    ".git", "Cargo.toml",
})
PROTECTED_FILENAMES = frozenset({
    "CACHEDIR.TAG", ".rustc_info.json", ".cargo-lock", LOCK_NAME,
})
# Prime Photos' own executables at a profile root are protected outputs
# (used directly by packaging/smoke flows), whatever their suffix.
PROTECTED_PROFILE_ROOT_FILES = frozenset({"prime-photos", "prime-photos.exe"})
# Disposable suffixes for files directly in <profile>/. ".exe" is NOT in
# this set: executables at the profile root stay out of scope (like
# extensionless binaries), so the allowlist cannot evict any binary that
# a packaging or smoke flow might still use.
ARTIFACT_SUFFIXES = frozenset({
    ".d", ".rlib", ".rmeta", ".so", ".dylib", ".dll", ".a", ".pdb",
    ".lib", ".o", ".bc", ".wasm",
})
TRIPLE_RE = re.compile(r"^[a-z0-9_]+-[a-z0-9_]+-[a-z0-9_.-]+$")
PROFILE_HEADER_RE = re.compile(r"^\s*\[profile\.([A-Za-z0-9_-]+)\]", re.MULTILINE)

BUILD_COMMANDS = frozenset({
    "cargo", "rustc", "rustdoc", "rustup", "cargo-nextest",
})
SHELL_COMMANDS = frozenset({"sh", "bash", "zsh", "dash", "fish", "ksh"})
EXEC_WRAPPERS = frozenset({
    "env", "nice", "nohup", "time", "sudo", "xcrun", "ionice", "taskset",
    "stdbuf", "setsid", "command",
})
NON_BUILD_COMMANDS = frozenset({
    "python", "python3", "bash", "sh", "zsh", "fish", "dash", "ksh", "git",
    "node", "bun", "deno", "ruby", "perl", "php", "java", "dotnet", "swift",
    "make", "cmake", "ninja", "rsync", "scp", "ssh", "curl", "wget", "cat",
    "grep", "sed", "awk", "less", "more", "head", "tail", "vim", "nvim",
    "tmux", "screen", "ps", "top", "find", "ls", "cp", "mv", "rm", "mkdir",
})
MAX_PATH_JOIN = 16
WINDOWS_BUILD_COMMANDS = frozenset({
    "cargo.exe", "rustc.exe", "rustdoc.exe", "rustup.exe", "cargo-nextest.exe",
})

# Windows CreateFileW constants (stdlib ctypes, no external dependencies).
WIN_SHARE_READ = 0x00000001
WIN_SHARE_WRITE = 0x00000002
WIN_SHARE_DELETE = 0x00000004
WIN_FILE_READ_ATTRIBUTES = 0x00000080
WIN_OPEN_EXISTING = 3
WIN_FILE_FLAG_OPEN_REPARSE_POINT = 0x00200000
WIN_FILE_ATTRIBUTE_REPARSE_POINT = 0x00000400


def log(msg: str) -> None:
    print(f"[{time.strftime('%F %T')}] target-gc: {msg}", flush=True)


@dataclass(frozen=True)
class InodeGroup:
    key: tuple[int, int]
    size: int
    mtime: float  # newest mtime among all links inside target
    paths: tuple[str, ...]
    nlink: int

    @property
    def exclusive(self) -> bool:
        """True when every link to this inode is inside target/."""
        return self.nlink == len(self.paths)


@dataclass(frozen=True)
class GCResult:
    total_bytes: int
    freed_bytes: int
    removed_files: int
    skipped_external: int = 0

    @property
    def remaining_bytes(self) -> int:
        return self.total_bytes - self.freed_bytes


def repo_root() -> str:
    return os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def profile_names(root: str = "") -> frozenset[str]:
    """Cargo's default profiles plus custom [profile.<name>] in Cargo.toml."""
    manifest = os.path.join(root or repo_root(), "Cargo.toml")
    names = set(DEFAULT_PROFILES)
    try:
        with open(manifest, encoding="utf-8") as handle:
            names.update(PROFILE_HEADER_RE.findall(handle.read()))
    except (OSError, UnicodeError):
        pass
    # Cargo maps [profile.dev] / [profile.test] / [profile.bench] onto debug/.
    names.difference_update({"dev", "test", "bench"})
    return frozenset(names)


def is_reparse_or_link(path: str, st: os.stat_result | None = None) -> bool:
    """True for symlinks and Windows junctions/reparse points (or on lstat error)."""
    if os.path.islink(path):
        return True
    if os.name == "nt":
        if hasattr(os.path, "isjunction") and os.path.isjunction(path):
            return True
        try:
            lst = st if st is not None else os.lstat(path)
        except OSError:
            return True  # fail closed
        return bool(getattr(lst, "st_file_attributes", 0) & WIN_FILE_ATTRIBUTE_REPARSE_POINT)
    return False


def is_real_dir(path: str) -> bool:
    try:
        lst = os.lstat(path)
    except OSError:
        return False
    if is_reparse_or_link(path, lst) or not stat.S_ISDIR(lst.st_mode):
        return False
    if os.name == "nt":
        try:
            st = os.stat(path, follow_symlinks=False)
            if getattr(st, "st_file_attributes", 0) & WIN_FILE_ATTRIBUTE_REPARSE_POINT:
                return False
        except OSError:
            return False
    return True


def has_cargo_marker(root: str) -> bool:
    """Require CACHEDIR.TAG with Cargo's signature or a real .rustc_info.json."""
    tag = os.path.join(root, "CACHEDIR.TAG")
    if os.path.lexists(tag):
        flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
        try:
            lst = os.lstat(tag)
            if is_reparse_or_link(tag, lst) or not stat.S_ISREG(lst.st_mode):
                return False  # a tag with the wrong signature/link shape is a refusal
            fd = os.open(tag, flags)
            try:
                fst = os.fstat(fd)
                if not stat.S_ISREG(fst.st_mode) or (fst.st_dev, fst.st_ino) != (lst.st_dev, lst.st_ino):
                    return False
                with os.fdopen(fd, encoding="utf-8") as handle:
                    fd = -1
                    if handle.readline().strip() != f"Signature: {CACHEDIR_SIGNATURE}":
                        return False
            finally:
                if fd >= 0:
                    os.close(fd)
        except (OSError, UnicodeError):
            return False
        return True
    # Older targets (including Prime Photos' main checkout) predate CACHEDIR.TAG;
    # Cargo's .rustc_info.json plus real profile dirs below still identify it.
    info = os.path.join(root, ".rustc_info.json")
    try:
        lst = os.lstat(info)
        return not is_reparse_or_link(info, lst) and stat.S_ISREG(lst.st_mode)
    except OSError:
        return False


def is_valid_profile_dir(path: str) -> bool:
    """A Cargo profile directory always contains deps/ and .fingerprint/."""
    return (
        is_real_dir(os.path.join(path, "deps"))
        and is_real_dir(os.path.join(path, ".fingerprint"))
    )


def has_profile_subtree(root: str, profiles: frozenset[str]) -> bool:
    try:
        entries = sorted(os.listdir(root))
    except OSError:
        return False
    for name in entries:
        direct = os.path.join(root, name)
        if name in profiles and is_real_dir(direct) and is_valid_profile_dir(direct):
            return True
        if name in PROTECTED_ROOT_NAMES or not is_real_dir(direct):
            continue
        if not TRIPLE_RE.match(name):
            continue
        try:
            nested = sorted(os.listdir(direct))
        except OSError:
            continue
        for profile in nested:
            if profile in profiles and is_real_dir(os.path.join(direct, profile)):
                if is_valid_profile_dir(os.path.join(direct, profile)):
                    return True
    return False


def is_safe_target(target: str, checkout_root: str = "") -> bool:
    """Fail-closed: only real Cargo target directories, never checkouts or roots."""
    root = checkout_root or repo_root()
    target_abs = os.path.abspath(target)
    if is_reparse_or_link(target_abs) or not is_real_dir(target_abs):
        return False
    root_real = os.path.realpath(root)
    target_real = os.path.realpath(target_abs)
    if target_real in (root_real, os.path.sep, os.path.realpath(os.path.expanduser("~"))):
        return False
    try:
        if os.path.commonpath([target_real, root_real]) == target_real:
            return False  # ancestor of the checkout
    except ValueError:  # different drives on Windows
        pass
    if os.path.lexists(os.path.join(target_real, "Cargo.toml")):
        return False  # a source checkout, not an output dir
    if os.path.lexists(os.path.join(target_real, ".git")):
        return False
    lock = os.path.join(target_real, LOCK_NAME)
    if os.path.lexists(lock) and is_reparse_or_link(lock):
        return False
    return has_cargo_marker(target_real) and has_profile_subtree(target_real, profile_names(root))


def profile_index(parts: tuple[str, ...], profiles: frozenset[str]) -> int | None:
    """Return the index of the Cargo profile component, or None if out of scope."""
    if not parts or parts[0] in PROTECTED_ROOT_NAMES:
        return None
    if parts[0] in profiles:
        return 0
    if len(parts) >= 2 and TRIPLE_RE.match(parts[0]) and parts[1] in profiles:
        return 1
    return None


def scope_dir_ok(parts: tuple[str, ...], profiles: frozenset[str]) -> bool:
    """True when this directory can contain disposable Cargo artefacts."""
    idx = profile_index(parts, profiles)
    if idx is None:
        # A target-triple directory (`<target>/<triple>/<profile>/…`) is an
        # intermediate directory; only its profile children are evictable.
        return (
            len(parts) == 1
            and parts[0] not in PROTECTED_ROOT_NAMES
            and bool(TRIPLE_RE.match(parts[0]))
        )
    if len(parts) == idx + 1:
        return True  # the profile directory itself
    sub = parts[idx + 1]
    return sub in PROFILE_SUBDIRS or sub.endswith(".dSYM")


def is_disposable_file(parts: tuple[str, ...], profiles: frozenset[str]) -> bool:
    """True only for regular files in Cargo's generated profile layout."""
    if parts[-1] in PROTECTED_FILENAMES:
        return False
    idx = profile_index(parts, profiles)
    if idx is None:
        return False
    if len(parts) == idx + 1:
        return False  # the profile directory itself, never a file
    if len(parts) == idx + 2:  # file directly in <profile>/
        name = parts[-1]
        if name in PROTECTED_PROFILE_ROOT_FILES:
            return False
        _, ext = os.path.splitext(name)
        return ext in ARTIFACT_SUFFIXES
    return scope_dir_ok(parts, profiles)


def collect_groups(root: str, profiles: frozenset[str]) -> tuple[list[InodeGroup], int]:
    """Group in-scope regular files by (device, inode); return (groups, total_bytes).

    total_bytes counts each inode's storage once, even with multiple hardlinks
    inside root. Windows junctions are pruned explicitly because os.walk
    follows them even with followlinks=False.
    """
    links: dict[tuple[int, int], list[tuple[float, str]]] = {}
    info: dict[tuple[int, int], tuple[int, int]] = {}
    root_len = len(root.rstrip(os.sep)) + 1
    for dirpath, dirnames, filenames in os.walk(root, followlinks=False):
        rel_dir = os.path.relpath(dirpath, root)
        dir_parts = () if rel_dir == "." else tuple(rel_dir.split(os.sep))
        if dir_parts and not scope_dir_ok(dir_parts, profiles):
            dirnames[:] = []
            continue
        dirnames[:] = [
            d for d in dirnames
            if d not in PROTECTED_ROOT_NAMES
            and not is_reparse_or_link(os.path.join(dirpath, d))
            and scope_dir_ok(dir_parts + (d,), profiles)
        ]
        if not dir_parts:
            continue  # only profile subtrees contain disposable files
        for name in filenames:
            path = os.path.join(dirpath, name)
            parts = tuple(path[root_len:].split(os.sep))
            if parts[0] in PROTECTED_ROOT_NAMES or not is_disposable_file(parts, profiles):
                continue
            try:
                st = os.lstat(path)
            except OSError:
                continue
            if is_reparse_or_link(path, st) or not stat.S_ISREG(st.st_mode):
                continue
            key = (st.st_dev, st.st_ino)
            links.setdefault(key, []).append((st.st_mtime, path))
            info[key] = (st.st_size, st.st_nlink)

    groups = [
        InodeGroup(
            key=key,
            size=info[key][0],
            mtime=max(mtime for mtime, _ in entries),
            paths=tuple(sorted(path for _, path in entries)),
            nlink=info[key][1],
        )
        for key, entries in links.items()
    ]
    groups.sort(key=lambda g: (g.mtime, g.paths))
    return groups, sum(g.size for g in groups)


def choose_evictions(
    groups: list[InodeGroup],
    total_bytes: int,
    max_bytes: int,
    now: float,
    min_age_s: float,
) -> tuple[list[InodeGroup], int]:
    """Pick whole old exclusive inode groups, oldest first, until under max_bytes."""
    remaining = total_bytes
    chosen: list[InodeGroup] = []
    skipped_external = 0
    for group in groups:
        if remaining <= max_bytes:
            break
        if now - group.mtime < min_age_s:
            break  # groups are sorted oldest-first
        if not group.exclusive:
            skipped_external += 1
            continue
        chosen.append(group)
        remaining -= group.size
    return chosen, skipped_external


def _is_build_command(name: str) -> bool:
    return name in BUILD_COMMANDS or name.startswith("cargo-")


def _is_build_script_executable(token: str) -> bool:
    """Detect Cargo build-script binaries even via relative paths."""
    normalized = token.replace("\\", "/").lower()
    if "/target/" not in normalized:
        return False
    base = os.path.basename(normalized)
    return "build-script-build" in base or ("/build/" in normalized and base.endswith("-build"))


def is_build_process(args: str) -> bool:
    """Detect cargo/rustc/… in the leading command, including relative paths.

    Handles quoted args via shlex and unquoted absolute/relative executable
    paths containing spaces by joining up to MAX_PATH_JOIN leading tokens,
    stopping at known non-build executables so later arguments (`python3
    script.py cargo`) are never scanned. Unwraps exec wrappers (`xcrun`, `env`,
    `nice`, `sudo`, …); an ambiguous wrapper prefix fails closed. Shell `-c`
    scripts are inspected recursively.
    """
    try:
        tokens = shlex.split(args)
    except ValueError:  # unbalanced quotes: fail closed
        return True
    if not tokens:
        return False
    index = 0
    saw_wrapper = False
    while index < len(tokens):
        token = tokens[index]
        base = os.path.basename(token.replace("\\", "/"))
        if _is_build_command(base) or _is_build_script_executable(token):
            return True
        if base in SHELL_COMMANDS:
            # `sh -c 'cd … && cargo build'` must be caught even when cargo is
            # inside a nested command string.
            for flag in ("-c", "-lc"):
                if flag in tokens[index + 1:index + 4]:
                    pos = tokens.index(flag, index + 1)
                    if pos + 1 < len(tokens):
                        script = tokens[pos + 1]
                        if is_build_process(script) or re.search(
                            r"(?<![A-Za-z0-9_.-])(?:cargo(?:-[A-Za-z0-9_-]+)?|rustc|rustdoc|rustup)(?![A-Za-z0-9_.-])",
                            script,
                        ):
                            return True
        if base in EXEC_WRAPPERS:
            saw_wrapper = True
            index += 1
            continue
        if "=" in token and not token.startswith("-"):
            index += 1
            continue
        if os.path.isabs(token) or token.startswith((".", "..")):
            joined = token
            for extra in tokens[index + 1:index + MAX_PATH_JOIN]:
                if os.path.basename(joined).lower() in NON_BUILD_COMMANDS:
                    break  # reached a non-build executable; never scan later args
                if extra.startswith("-"):
                    break
                candidate = joined + " " + extra
                cand_base = os.path.basename(candidate.replace("\\", "/"))
                if _is_build_command(cand_base) or _is_build_script_executable(candidate):
                    return True
                if cand_base in EXEC_WRAPPERS:
                    saw_wrapper = True
                elif cand_base in NON_BUILD_COMMANDS:
                    break
                joined = candidate
        return saw_wrapper  # ambiguous wrapper prefix fails closed
    return saw_wrapper


def windows_build_running(tasklist_output: str) -> bool:
    """Detect cargo.exe/rustc.exe/… image names in tasklist CSV rows.

    Any ``cargo-<plugin>.exe`` image counts too (cargo-nextest, cargo-watch,
    custom subcommand binaries), matching the Unix guard's ``cargo-`` prefix
    rule in ``_is_build_command``.
    """
    if not tasklist_output.strip():
        return True  # fail closed
    try:
        saw_row = False
        for row in csv.reader(io.StringIO(tasklist_output), strict=True):
            if not row:
                continue
            saw_row = True
            image = os.path.basename(row[0].strip()).lower()
            if image in WINDOWS_BUILD_COMMANDS or image.startswith("cargo-"):
                return True
        return not saw_row  # fail closed
    except csv.Error:
        return True


def build_running(process_output: str, *, windows: bool | None = None) -> bool:
    """Conservative guard: any build tool process means no GC this run.

    On Windows, parses `tasklist /FO CSV /NH` image names. On Unix, uses
    `ps -axo pid=,args=` so there is no truncated comm column at all.
    """
    if (os.name == "nt") if windows is None else windows:
        return windows_build_running(process_output)
    if not process_output.strip():
        return True  # fail closed on an empty process list
    saw_line = False
    for line in process_output.splitlines():
        match = re.match(r"^\s*(\d+)\s+(.+?)\s*$", line)
        if not match:
            if line.strip():
                return True  # fail closed on unparsable output
            continue
        saw_line = True
        if is_build_process(match.group(2).strip()):
            return True
    return not saw_line  # fail closed


def read_windows_tasklist() -> str | None:
    try:
        result = subprocess.run(
            ["tasklist", "/FO", "CSV", "/NH"],
            capture_output=True,
            text=True,
            errors="replace",
            timeout=10,
        )
    except (OSError, UnicodeError, subprocess.SubprocessError):
        return None
    return result.stdout if result.returncode == 0 else None


def read_build_ps() -> str | None:
    try:
        result = subprocess.run(
            ["ps", "-axo", "pid=,args="],
            capture_output=True,
            text=True,
            errors="replace",
            timeout=10,
        )
    except (OSError, UnicodeError, subprocess.SubprocessError):
        return None  # fail closed: never delete without checking processes
    return result.stdout if result.returncode == 0 else None


def read_process_list() -> str | None:
    return read_windows_tasklist() if os.name == "nt" else read_build_ps()


def lock_path_for(target_abs: str) -> str:
    return os.path.join(target_abs, LOCK_NAME)


def acquire_lock(target_abs: str, log_fn=log, *, windows: bool | None = None) -> int | None:
    """Return an open lock fd, or None when locking is blocked.

    No automatic stale-lock reclamation: a crashed run leaves .target-gc.lock
    behind and requires manual removal after confirming no GC is active.
    """
    lock_path = lock_path_for(target_abs)
    try:
        fd = os.open(lock_path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    except FileExistsError:
        log_fn(
            f"lock {lock_path} exists — skipping (if no GC is running, "
            "remove it manually to recover from a crashed run)"
        )
        return None
    except OSError as exc:
        log_fn(f"cannot create lock {lock_path}: {exc} — refusing to delete")
        return None
    try:
        os.write(fd, f"{os.getpid()}\n".encode())
    except OSError as exc:
        release_lock(fd, target_abs, windows=windows)
        log_fn(f"cannot write lock {lock_path}: {exc} — refusing to delete")
        return None
    return fd


def release_lock(fd: int, target_abs: str, *, windows: bool | None = None) -> None:
    """Only unlink the regular lock file we created, never a replacement."""
    is_windows = (os.name == "nt") if windows is None else windows
    lock_path = lock_path_for(target_abs)
    ours = None
    try:
        ours = os.fstat(fd)
    except OSError:
        pass
    if is_windows:
        try:
            os.close(fd)
        except OSError:
            pass
        fd = -1
    try:
        if ours is not None:
            current = os.lstat(lock_path)
            if stat.S_ISREG(current.st_mode) and (ours.st_dev, ours.st_ino) == (current.st_dev, current.st_ino):
                os.unlink(lock_path)
    except OSError:
        pass
    finally:
        if fd >= 0:
            os.close(fd)


def open_windows_artifact(path: str, *, ctypes_mod=None, msvcrt_mod=None) -> int | None:
    """Open a Windows artifact with FILE_SHARE_DELETE so os.unlink works while held."""
    if ctypes_mod is None:
        import ctypes as ctypes_mod
    if msvcrt_mod is None:
        import msvcrt as msvcrt_mod

    class FileTime(ctypes_mod.Structure):
        _fields_ = [
            ("dwLowDateTime", ctypes_mod.c_uint32),
            ("dwHighDateTime", ctypes_mod.c_uint32),
        ]

    class ByHandleFileInformation(ctypes_mod.Structure):
        _fields_ = [
            ("dwFileAttributes", ctypes_mod.c_uint32),
            ("ftCreationTime", FileTime),
            ("ftLastAccessTime", FileTime),
            ("ftLastWriteTime", FileTime),
            ("dwVolumeSerialNumber", ctypes_mod.c_uint32),
            ("nFileSizeHigh", ctypes_mod.c_uint32),
            ("nFileSizeLow", ctypes_mod.c_uint32),
            ("nNumberOfLinks", ctypes_mod.c_uint32),
            ("nFileIndexHigh", ctypes_mod.c_uint32),
            ("nFileIndexLow", ctypes_mod.c_uint32),
        ]

    kernel32 = ctypes_mod.WinDLL("kernel32", use_last_error=True)
    kernel32.CreateFileW.argtypes = [
        ctypes_mod.c_wchar_p, ctypes_mod.c_uint32, ctypes_mod.c_uint32,
        ctypes_mod.c_void_p, ctypes_mod.c_uint32, ctypes_mod.c_uint32,
        ctypes_mod.c_void_p,
    ]
    kernel32.CreateFileW.restype = ctypes_mod.c_void_p
    kernel32.GetFileInformationByHandle.argtypes = [
        ctypes_mod.c_void_p, ctypes_mod.POINTER(ByHandleFileInformation),
    ]
    kernel32.GetFileInformationByHandle.restype = ctypes_mod.c_int
    kernel32.CloseHandle.argtypes = [ctypes_mod.c_void_p]
    kernel32.CloseHandle.restype = ctypes_mod.c_int

    share = WIN_SHARE_READ | WIN_SHARE_WRITE | WIN_SHARE_DELETE
    win_path = os.path.abspath(path)
    if os.name == "nt" and not win_path.startswith("\\\\?\\"):
        win_path = (
            "\\\\?\\UNC\\" + win_path[2:] if win_path.startswith("\\\\")
            else "\\\\?\\" + win_path
        )
    handle = kernel32.CreateFileW(
        win_path,
        WIN_FILE_READ_ATTRIBUTES,
        share,
        None,
        WIN_OPEN_EXISTING,
        WIN_FILE_FLAG_OPEN_REPARSE_POINT,
        None,
    )
    if not handle or handle == ctypes_mod.c_void_p(-1).value:
        return None
    handed_off = False
    try:
        info = ByHandleFileInformation()
        if not kernel32.GetFileInformationByHandle(handle, ctypes_mod.byref(info)):
            return None
        if info.dwFileAttributes & WIN_FILE_ATTRIBUTE_REPARSE_POINT:
            return None
        fd = msvcrt_mod.open_osfhandle(handle, os.O_RDONLY)
        handed_off = True
        return fd
    except (OSError, ValueError, OverflowError):
        return None
    finally:
        if not handed_off:
            kernel32.CloseHandle(handle)


def supports_dir_fd() -> bool:
    """True when POSIX dir_fd stat/open/unlink can anchor path traversal."""
    return (
        hasattr(os, "O_DIRECTORY")
        and hasattr(os, "supports_dir_fd")
        and hasattr(os, "supports_follow_symlinks")
        and os.stat in os.supports_dir_fd
        and os.stat in os.supports_follow_symlinks
        and os.open in os.supports_dir_fd
        and os.unlink in os.supports_dir_fd
    )


def open_parent_dir(root_fd: int, parts: tuple[str, ...]) -> int | None:
    """Open a real directory under root_fd via dir_fd, refusing symlinks."""
    fd = root_fd
    owned: list[int] = []
    flags = os.O_RDONLY | os.O_DIRECTORY | getattr(os, "O_NOFOLLOW", 0)
    try:
        for part in parts:
            st = os.stat(part, dir_fd=fd, follow_symlinks=False)
            if not stat.S_ISDIR(st.st_mode):
                return None
            nxt = os.open(part, flags, dir_fd=fd)
            owned.append(nxt)
            fd = nxt
        owned.clear()  # ownership transferred to caller (may be root_fd)
        return fd
    except OSError:
        return None
    finally:
        for owned_fd in owned:
            os.close(owned_fd)


def evict_group(
    group: InodeGroup,
    now: float,
    min_age_s: float,
    log_fn=log,
    *,
    root: str | None = None,
    root_fd: int | None = None,
    windows: bool | None = None,
) -> tuple[bool, int]:
    """Remove all links of an exclusive group; return (claimed_freed, removed)."""
    removed = 0
    is_windows = (os.name == "nt") if windows is None else windows
    anchored = root_fd is not None and root is not None
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
    for index, path in enumerate(group.paths):
        parent_fd: int | None = None
        try:
            if anchored:
                parts = os.path.relpath(path, root).split(os.sep)
                name = parts[-1]
                parent_fd = open_parent_dir(root_fd, tuple(parts[:-1]))
                if parent_fd is None:
                    log_fn(f"WARN: {path} parent changed since scan — skipping inode")
                    return False, removed
                open_kw = {"dir_fd": parent_fd}
                unlink_kw = {"dir_fd": parent_fd}
            else:
                name = path
                open_kw = {}
                unlink_kw = {}
            try:
                if is_windows:
                    fd = open_windows_artifact(path)
                    if fd is None:
                        log_fn(f"WARN: cannot open {path} with delete sharing — skipping inode")
                        return False, removed
                else:
                    fd = os.open(name, flags, **open_kw)
            except OSError as exc:
                log_fn(f"WARN: cannot open {path}: {exc}")
                return False, removed
            try:
                st = os.fstat(fd)
                if not stat.S_ISREG(st.st_mode) or (st.st_dev, st.st_ino) != group.key:
                    log_fn(f"WARN: {path} changed since scan — skipping inode")
                    return False, removed
                if now - st.st_mtime < min_age_s:
                    log_fn(f"WARN: {path} mtime became recent — skipping inode")
                    return False, removed
                if st.st_nlink != len(group.paths) - index:
                    log_fn(f"WARN: {path} gained a link outside target/ — skipping inode")
                    return False, removed
                try:
                    if anchored:
                        at_path = os.stat(name, dir_fd=parent_fd, follow_symlinks=False)
                    else:
                        at_path = os.lstat(name)
                except OSError as exc:
                    log_fn(f"WARN: cannot stat {path}: {exc}")
                    return False, removed
                if (
                    not stat.S_ISREG(at_path.st_mode)
                    or (is_windows and is_reparse_or_link(path, at_path))
                    or (at_path.st_dev, at_path.st_ino) != (st.st_dev, st.st_ino)
                    or at_path.st_mtime != st.st_mtime
                    or at_path.st_nlink != st.st_nlink
                ):
                    log_fn(f"WARN: {path} was replaced after open — skipping inode")
                    return False, removed
                os.unlink(name, **unlink_kw)
                removed += 1
                expected_after = len(group.paths) - index - 1
                if os.fstat(fd).st_nlink != expected_after:
                    log_fn(f"WARN: {path} is still linked after unlink — not claiming freed bytes")
                    return False, removed
            except OSError as exc:
                log_fn(f"WARN: cannot remove {path}: {exc}")
                return False, removed
            finally:
                os.close(fd)
        finally:
            if parent_fd is not None and parent_fd != root_fd:
                os.close(parent_fd)
    return True, removed


def gc(
    target: str,
    max_bytes: int,
    min_age_s: float,
    dry_run: bool,
    *,
    now: float | None = None,
    ps_output: str | None = None,
    windows: bool | None = None,
    checkout_root: str = "",
    log_fn=log,
) -> GCResult:
    """Run one GC pass. Never raises on ordinary cleanup failures."""
    empty = GCResult(0, 0, 0)
    try:
        valid = (
            math.isfinite(max_bytes) and math.isfinite(min_age_s)
            and max_bytes >= 0 and min_age_s >= 0
        )
    except (OverflowError, TypeError):
        valid = False
    if not valid:
        log_fn("refusing invalid threshold or min-age values")
        return empty

    root = checkout_root or repo_root()
    if not is_safe_target(target, root):
        log_fn(f"refusing unsafe target dir {os.path.abspath(target)}")
        return empty
    target_real = os.path.realpath(os.path.abspath(target))

    lock_fd = acquire_lock(target_real, log_fn=log_fn, windows=windows)
    if lock_fd is None:
        return empty

    root_fd: int | None = None
    if supports_dir_fd():
        try:
            root_flags = os.O_RDONLY | os.O_DIRECTORY | getattr(os, "O_NOFOLLOW", 0)
            root_fd = os.open(target_real, root_flags)
        except OSError as exc:
            log_fn(f"cannot anchor target root {target_real}: {exc} — refusing to delete")
            release_lock(lock_fd, target_real, windows=windows)
            return empty

    try:
        profiles = profile_names(root)
        groups, total = collect_groups(target_real, profiles)
        npaths = sum(len(g.paths) for g in groups)
        log_fn(
            f"{target_real}: {total / GIB:.2f} GiB of disposable Cargo artefacts "
            f"in {len(groups)} inodes ({npaths} paths), limit {max_bytes / GIB:g} GiB, "
            f"dry_run={dry_run}"
        )
        if total <= max_bytes:
            log_fn("below threshold — nothing to do")
            return GCResult(total, 0, 0)

        ps = read_process_list() if ps_output is None else ps_output
        if ps is None:
            log_fn("cannot inspect running processes — refusing to delete")
            return GCResult(total, 0, 0)
        if build_running(ps, windows=windows):
            log_fn("build process detected or process guard ambiguous — refusing to delete")
            return GCResult(total, 0, 0)

        when = time.time() if now is None else now
        chosen, skipped_external = choose_evictions(groups, total, max_bytes, when, min_age_s)
        freed = 0
        removed = 0
        for group in chosen:
            if dry_run:
                freed += group.size  # one inode, counted once
                removed += len(group.paths)
                continue
            claimed, count = evict_group(
                group, when, min_age_s, log_fn, root=target_real, root_fd=root_fd,
                windows=windows,
            )
            removed += count
            if claimed:
                freed += group.size

        # Empty directories are intentionally left in place: they use negligible
        # space and path-based rmdir would be unsafe under parent swaps.
        remaining = total - freed
        log_fn(
            f"{'would free' if dry_run else 'freed'} {freed / GIB:.2f} GiB "
            f"({removed} files); remaining ~{remaining / GIB:.2f} GiB"
        )
        if remaining > max_bytes:
            log_fn(
                "note: still above threshold — remaining files are recent, "
                "hardlinked outside target/, or protected non-Cargo outputs; rerun later"
            )
        if skipped_external:
            log_fn(f"skipped {skipped_external} inode(s) hardlinked outside target/")
        return GCResult(total, freed, removed, skipped_external)
    finally:
        try:
            if root_fd is not None:
                try:
                    os.close(root_fd)
                except OSError as exc:
                    log_fn(f"WARN: cannot close target root fd: {exc}")
        finally:
            release_lock(lock_fd, target_real, windows=windows)


def nonnegative_float(name: str):
    """argparse type for finite, non-negative numbers (rejects NaN/Inf/negative)."""
    def parse(text: str) -> float:
        try:
            value = float(text)
        except (TypeError, ValueError):
            raise argparse.ArgumentTypeError(
                f"{name} must be a finite non-negative number, got {text!r}"
            )
        if not math.isfinite(value) or value < 0:
            raise argparse.ArgumentTypeError(
                f"{name} must be a finite non-negative number, got {text!r}"
            )
        return value
    return parse


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    try:
        default_max = nonnegative_float("TARGET_GC_MAX_GB")(
            os.environ.get("TARGET_GC_MAX_GB", str(DEFAULT_MAX_GB))
        )
    except argparse.ArgumentTypeError as exc:
        print(f"target-gc: {exc}", file=sys.stderr)
        return 2
    parser.add_argument(
        "--max-gb",
        type=nonnegative_float("--max-gb"),
        default=default_max,
        help="threshold in GiB (default: $TARGET_GC_MAX_GB or 5)",
    )
    parser.add_argument(
        "--min-age-days",
        type=nonnegative_float("--min-age-days"),
        default=DEFAULT_MIN_AGE_DAYS,
        help="never evict files whose mtime is younger (default 1)",
    )
    parser.add_argument(
        "--target-dir",
        default=None,
        help="default: $CARGO_TARGET_DIR or <repo>/target",
    )
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args(argv)

    max_bytes_f = args.max_gb * GIB
    if not math.isfinite(max_bytes_f):
        print("target-gc: --max-gb is too large", file=sys.stderr)
        return 2
    min_age_s = args.min_age_days * DAY_S
    if not math.isfinite(min_age_s):
        print("target-gc: --min-age-days is too large", file=sys.stderr)
        return 2
    root = repo_root()
    target = args.target_dir or os.environ.get("CARGO_TARGET_DIR") or os.path.join(root, "target")
    gc(
        target,
        max_bytes=int(max_bytes_f),
        min_age_s=min_age_s,
        dry_run=args.dry_run,
        checkout_root=root,
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
