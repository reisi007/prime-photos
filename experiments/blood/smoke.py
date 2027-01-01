"""Read-only native CLI smoke on disposable, valid 1x1 PNG fixtures."""
import hashlib
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zlib


def png():
    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(
            ">I", zlib.crc32(name + data)
        )
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(b"\x00\x11\x22\x33")) + chunk(b"IEND", b""))


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="prime-blood-smoke-") as tmp:
        root = Path(tmp) / "photos"
        nested = root / "nested"
        nested.mkdir(parents=True)
        images = [root / "image.PNG", nested / "Bild.png"]
        for image in images:
            image.write_bytes(png())
        sidecar = nested / "Bild.png.xmp"
        sidecar.write_text("synthetic sidecar", encoding="utf-8")
        (root / "not-a-file.png").mkdir()
        outside = Path(tmp) / "outside.png"
        outside.write_bytes(png())
        # No symlink traversal in the source scanner; Windows may prohibit
        # creating symlinks for an unprivileged user, which is not a failure.
        try:
            (root / "link.png").symlink_to(outside)
        except (OSError, NotImplementedError):
            if sys.platform != "win32":
                raise
        paths = images + [sidecar, outside]
        hashes = {p: hashlib.sha256(p.read_bytes()).digest() for p in paths}
        result = subprocess.run([binary, root], check=True, capture_output=True, text=True)
        expected = sorted(str(p) for p in images) + ["Photos: 2, unreadable folders: 0"]
        assert result.stdout.splitlines() == expected, result
        assert {p: hashlib.sha256(p.read_bytes()).digest() for p in paths} == hashes
        print("PASS: actual PNG scan, nested folder, sidecar/directory/link exclusion, originals unchanged")


if __name__ == "__main__":
    main()
