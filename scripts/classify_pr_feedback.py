"""Select PR qualification from verified Git trees."""

from __future__ import annotations

import argparse
import re
import subprocess

_SHA = re.compile(r"[0-9a-f]{40}")
# This hand-written contributor index only points readers to existing guides.
# Allow one in-place edit of the regular, non-executable file. Every other raw
# tree entry (including both sides of moves) makes the entire inventory full.
_DOC_EDIT = re.compile(
    rb":100644 100644 [0-9a-f]{40} ([0-9a-f]{40}) M\0docs/contributors/README\.md\0"
)


def _git(*args: str) -> bytes:
    return subprocess.check_output(["git", "--no-replace-objects", *args])


def classify(base: str, head: str, source: str) -> str:
    if (
        not _SHA.fullmatch(source)
        or _git("rev-parse", "--verify", "HEAD").strip() != source.encode()
    ):
        raise ValueError("Checkout does not match the exact tested PR source")
    if not _SHA.fullmatch(base) or not _SHA.fullmatch(head):
        return "full"

    try:
        parents = _git("show", "-s", "--format=%P", source).split()
        if parents != [base.encode(), head.encode()]:
            return "full"
        forks = _git("merge-base", "--all", base, head).split()
        if len(forks) != 1:
            return "full"
        for start, end in ((forks[0].decode("ascii"), head), (base, source)):
            inventory = _git(
                "diff-tree",
                "--raw",
                "-r",
                "-z",
                "--no-abbrev",
                "--no-commit-id",
                "--no-renames",
                "--ignore-submodules=none",
                start,
                end,
            )
            edit = _DOC_EDIT.fullmatch(inventory)
            if edit is None:
                return "full"
            # An exact copy over the existing index can appear as a modification.
            if _git("ls-tree", "-r", "--object-only", end).split().count(edit[1]) != 1:
                return "full"
    except OSError, subprocess.CalledProcessError, UnicodeError:
        return "full"
    return "documentation"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base")
    parser.add_argument("head")
    parser.add_argument("source")
    args = parser.parse_args()
    print(classify(args.base, args.head, args.source))


if __name__ == "__main__":
    main()
