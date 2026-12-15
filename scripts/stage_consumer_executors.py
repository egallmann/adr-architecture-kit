"""Stage exact native executor bytes for the existing wheel and npm build."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

TARGETS = {"darwin-arm64", "darwin-x64", "linux-x64", "win32-x64"}


def stage(destination: Path, binaries: dict[str, bytes]) -> None:
    if not binaries or binaries.keys() - TARGETS or not all(binaries.values()):
        raise ValueError("expected nonempty supported native executor binaries")
    destination.mkdir(parents=True, exist_ok=True)
    digests = {}
    for target, data in sorted(binaries.items()):
        suffix = ".exe" if target.startswith("win32-") else ""
        path = destination / f"adr-kit-consumer-transaction-{target}{suffix}"
        path.write_bytes(data)
        path.chmod(0o755)
        digests[target] = hashlib.sha256(data).hexdigest()
    manifest = json.dumps({"protocol": 1, "sha256": digests}, indent=2) + "\n"
    (destination / "manifest.json").write_bytes(manifest.encode("utf-8"))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("sources", nargs="+", metavar="TARGET=PATH")
    args = parser.parse_args()
    binaries: dict[str, bytes] = {}
    for source in args.sources:
        target, separator, path = source.partition("=")
        if not separator or target not in TARGETS or target in binaries or not path:
            parser.error(f"expected a unique supported TARGET=PATH, got {source!r}")
        binaries[target] = Path(path).read_bytes()
    stage(args.destination, binaries)


if __name__ == "__main__":
    main()
