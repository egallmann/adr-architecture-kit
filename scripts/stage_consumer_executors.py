"""Stage exact native executor bytes for the existing wheel and npm build."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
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
    parser.add_argument("sources", nargs="*", metavar="TARGET=PATH")
    parser.add_argument("--build-artifacts", type=Path)
    parser.add_argument("--source-commit")
    args = parser.parse_args()
    if args.build_artifacts is not None:
        if args.sources or re.fullmatch(r"[0-9a-f]{40}", args.source_commit or "") is None:
            parser.error("expected --build-artifacts with the exact --source-commit")
        binaries = {}
        for target in sorted(TARGETS):
            suffix = ".exe" if target.startswith("win32-") else ""
            artifact = args.build_artifacts / f"consumer-executor-{args.source_commit}-{target}"
            binaries[target] = (artifact / f"consumer-executor{suffix}").read_bytes()
        stage(args.destination, binaries)
        return
    if args.source_commit or not args.sources:
        parser.error("expected explicit TARGET=PATH assignments or a commit-scoped artifact set")
    binaries = {}
    for source in args.sources:
        target, separator, path = source.partition("=")
        if not separator or target not in TARGETS or target in binaries or not path:
            parser.error(f"expected a unique supported TARGET=PATH, got {source!r}")
        binaries[target] = Path(path).read_bytes()
    stage(args.destination, binaries)


if __name__ == "__main__":
    main()
