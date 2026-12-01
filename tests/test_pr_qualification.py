"""Exercise PR qualification against Git objects, including the tested merge tree."""

import subprocess
from pathlib import Path

import pytest

from scripts import classify_pr_feedback as qualification

DOC = Path("docs/contributors/README.md")
CODE = Path("src/engine.py")


def _git(*args: str, data: bytes | None = None) -> str:
    return (
        subprocess.check_output(
            [
                "git",
                "-c",
                "user.name=Qualification Test",
                "-c",
                "user.email=ci@example.test",
                *args,
            ],
            input=data,
        )
        .decode("ascii")
        .strip()
    )


def _snapshot(*parents: str) -> str:
    ancestry = [argument for parent in parents for argument in ("-p", parent)]
    return _git("commit-tree", _git("write-tree"), *ancestry, "-m", "Qualification fixture")


def _write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


@pytest.fixture
def base(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> str:
    monkeypatch.chdir(tmp_path)
    _git("init", "-q")
    _write(DOC, "# Contributor index\n")
    _write(CODE, "DEFAULT = 1\n")
    _write(Path("adrs/adr-projection/authority.md"), "# Architectural authority\n")
    _write(Path("SYSTEM-OVERVIEW.md"), "# Generated overview\n")
    _git("add", ".")
    return _snapshot()


def _pr(base: str, *, merge_edit: Path | None = None) -> tuple[str, str, str]:
    head = _snapshot(base)
    if merge_edit is not None:
        _write(merge_edit, "merge-result change\n")
        _git("add", "--", merge_edit.as_posix())
    source = _snapshot(base, head)
    _git("update-ref", "HEAD", source)
    return base, head, source


def test_documentation_profile_accepts_an_exact_regular_index_edit(base: str) -> None:
    _write(DOC, "# Contributor index\n\nGuide links.\n")
    _git("add", ".")
    # The final inventory includes all commits in the PR.
    first = _snapshot(base)
    _write(DOC, "# Contributor index\n\nUpdated guide links.\n")
    _git("add", ".")
    head = _snapshot(first)
    source = _snapshot(base, head)
    _git("update-ref", "HEAD", source)
    assert qualification.classify(base, head, source) == "documentation"


@pytest.mark.parametrize(
    ("path", "with_doc_edit"),
    [
        ("adrs/adr-projection/authority.md", False),
        ("SYSTEM-OVERVIEW.md", False),
        ("src/engine.py", True),
        ("docs/unknown [name].md", False),
        ("scripts/classify_pr_feedback.py", True),
        (".github/workflows/pr-feedback.yml", True),
        ("tests/test_pr_qualification.py", True),
        (".gitattributes", True),
    ],
)
def test_non_allowlisted_changes_are_full(base: str, path: str, with_doc_edit: bool) -> None:
    if with_doc_edit:
        _write(DOC, "Edit the contributor index.\n")
    _write(Path(path), "Other change.\n")
    _git("add", ".")
    assert qualification.classify(*_pr(base)) == "full"


@pytest.mark.parametrize(
    "change",
    [
        "delete",
        "copy",
        "copy-over-doc",
        "rename-to-doc",
        "rename-from-doc",
        "executable",
        "symlink",
        "gitlink",
    ],
)
def test_other_tree_operations_are_full(base: str, change: str) -> None:
    if change == "delete":
        _git("rm", "-f", "--", DOC.as_posix())
    elif change == "copy":
        _write(Path("docs/copied.md"), DOC.read_text(encoding="utf-8"))
        _git("add", ".")
    elif change == "copy-over-doc":
        _write(DOC, CODE.read_text(encoding="utf-8"))
        _git("add", ".")
    elif change == "rename-to-doc":
        _git("mv", "-f", CODE.as_posix(), DOC.as_posix())
    elif change == "rename-from-doc":
        _git("mv", "-f", DOC.as_posix(), CODE.as_posix())
    elif change == "executable":
        _git("update-index", "--chmod=+x", DOC.as_posix())
    else:
        # Construct the real Git entry even on hosts without symlink privileges.
        mode = "120000" if change == "symlink" else "160000"
        oid = (
            _git("hash-object", "-w", "--stdin", data=b"../src/engine.py")
            if change == "symlink"
            else base
        )
        _git("update-index", "--cacheinfo", f"{mode},{oid},{DOC.as_posix()}")
    assert qualification.classify(*_pr(base)) == "full"


def test_merge_result_changes_are_checked_separately(base: str) -> None:
    _write(DOC, "Edit the contributor index.\n")
    _git("add", ".")
    assert qualification.classify(*_pr(base, merge_edit=CODE)) == "full"


def test_empty_unavailable_and_stale_source_evidence(base: str) -> None:
    _, head, source = _pr(base)
    assert qualification.classify(base, head, source) == "full"
    assert qualification.classify("0" * 40, head, source) == "full"
    assert qualification.classify(base, "invalid", source) == "full"
    with pytest.raises(ValueError, match="exact tested PR source"):
        qualification.classify(base, head, head)


@pytest.mark.parametrize("partial", [True, False])
def test_incomplete_inventory_cannot_select_documentation(
    base: str, monkeypatch: pytest.MonkeyPatch, partial: bool
) -> None:
    _write(DOC, "Edit the contributor index.\n")
    _git("add", ".")
    pr = _pr(base)
    run_git = qualification._git

    def incomplete_diff(*args: str) -> bytes:
        if args[0] == "diff-tree":
            if partial:
                return run_git(*args)[:-1]  # Malformed NUL-delimited inventory.
            raise subprocess.CalledProcessError(1, ["git", *args])
        return run_git(*args)

    monkeypatch.setattr(qualification, "_git", incomplete_diff)
    assert qualification.classify(*pr) == "full"
