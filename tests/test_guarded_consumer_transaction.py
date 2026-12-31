import subprocess
import sys
from pathlib import Path

import pytest

from adr_kit.integrity.transaction import (
    PlannedWrite,
    TransactionAborted,
    commit_all_or_none,
    recover_interrupted_commit,
)


def test_consumer_guard_rolls_back_failed_post_apply_and_refuses_stale_input(tmp_path: Path):
    path = tmp_path / "adrs" / "source.yaml"
    path.parent.mkdir()
    path.write_bytes(b"original")
    write = PlannedWrite("adrs/source.yaml", path, b"proposed", "update")

    def validate(root: Path) -> None:
        assert (root / write.relative_path).read_bytes() == b"proposed"

    def reject_applied(root: Path) -> None:
        validate(root)
        raise TransactionAborted("semantic validation failed")

    guarded_paths = {
        ".adr-kit": "transaction infrastructure is reserved",
        ".adr-kit/guarded-consumer.lock": "transaction infrastructure is reserved",
        ".adr-kit/guarded-consumer-journal/state": "transaction infrastructure is reserved",
    }
    if sys.platform == "win32":
        guarded_paths[".adr-kit/guarded-consumer.lock:stream"] = "invalid guarded write path"
    for reserved, reason in guarded_paths.items():
        with pytest.raises(TransactionAborted, match=reason):
            commit_all_or_none(
                tmp_path,
                [PlannedWrite(reserved, tmp_path / reserved, b"forbidden", "create")],
                validate_staged=validate,
                preimages={reserved: None},
            )
    assert not (tmp_path / ".adr-kit").exists()

    duplicate = "adrs/SOURCE.yaml" if sys.platform == "win32" else write.relative_path
    with pytest.raises(TransactionAborted, match="invalid guarded write"):
        commit_all_or_none(
            tmp_path,
            [write, PlannedWrite(duplicate, tmp_path / duplicate, b"different", "update")],
            validate_staged=validate,
            preimages={write.relative_path: b"original", duplicate: b"original"},
        )
    assert path.read_bytes() == b"original"

    with pytest.raises(TransactionAborted, match="semantic validation failed"):
        commit_all_or_none(
            tmp_path,
            [write],
            validate_staged=validate,
            validate_applied=reject_applied,
            preimages={write.relative_path: b"original"},
        )
    assert path.read_bytes() == b"original"

    def competing_write(phase: str) -> None:
        if phase == "before_commit":
            path.write_bytes(b"concurrent")

    with pytest.raises(TransactionAborted, match="stale transaction preimage"):
        commit_all_or_none(
            tmp_path,
            [write],
            validate_staged=validate,
            preimages={write.relative_path: b"original"},
            fault=competing_write,
        )
    assert path.read_bytes() == b"concurrent"

    checked_roots = []

    def validate_both_states(root: Path) -> None:
        validate(root)
        checked_roots.append(root)

    commit_all_or_none(
        tmp_path,
        [write],
        validate_staged=validate_both_states,
        preimages={write.relative_path: b"concurrent"},
    )
    assert checked_roots == [tmp_path / ".adr-kit/guarded-consumer-journal/post-state", tmp_path]


def test_interrupted_consumer_apply_requires_an_exact_recovery_preimage(tmp_path: Path):
    addr = tmp_path / "adrs" / "new.yaml"
    addr.parent.mkdir()
    addr.write_bytes(b"original")
    register = tmp_path / ".adr-kit" / "allocation.json"
    journal = tmp_path / ".adr-kit" / "guarded-consumer-journal"
    writes = [
        PlannedWrite("adrs/new.yaml", addr, b"proposed", "update"),
        PlannedWrite(".adr-kit/allocation.json", register, b"register", "create"),
    ]
    preimages = {writes[0].relative_path: b"original", writes[1].relative_path: None}

    def staged(root: Path) -> None:
        assert (root / writes[0].relative_path).read_bytes() == b"proposed"
        assert (root / writes[1].relative_path).read_bytes() == b"register"

    def rival(operation: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [
                sys.executable,
                "-c",
                """
import os
import sys
from pathlib import Path
from adr_kit.integrity.transaction import PlannedWrite, TransactionAborted, commit_all_or_none, recover_interrupted_commit

root = Path(sys.argv[1])
journal = root / ".adr-kit/guarded-consumer-journal"
operation = sys.argv[2]
try:
    if operation == "recover":
        recover_interrupted_commit(journal, root)
    else:
        def fault(phase):
            if operation == "crash" and phase == "after_partial_commit":
                os._exit(73)
        writes = [
            PlannedWrite("adrs/new.yaml", root / "adrs/new.yaml", b"proposed", "update"),
            PlannedWrite(".adr-kit/allocation.json", root / ".adr-kit/allocation.json", b"register", "create"),
        ]
        commit_all_or_none(root, writes, validate_staged=lambda _: None, fault=fault,
                           preimages={writes[0].relative_path: b"original", writes[1].relative_path: None})
except TransactionAborted as error:
    print(error)
    sys.exit(74)
""",
                str(tmp_path),
                operation,
            ],
            capture_output=True,
            text=True,
            check=False,
        )

    def check_live_writer(phase: str) -> None:
        if phase == "after_partial_commit":
            for operation in ("write", "recover"):
                blocked = rival(operation)
                assert blocked.returncode == 74, blocked.stderr
                assert "holds the lease" in blocked.stdout
            raise TransactionAborted("end competing writer control")

    with pytest.raises(TransactionAborted, match="end competing writer control"):
        commit_all_or_none(
            tmp_path,
            writes,
            validate_staged=staged,
            preimages=preimages,
            journal_root=journal,
            fault=check_live_writer,
        )
    assert addr.read_bytes() == b"original" and not register.exists()
    crashed = rival("crash")
    assert crashed.returncode == 73, crashed.stderr
    assert addr.read_bytes() == b"proposed" and not register.exists()
    blocked = rival("write")
    assert blocked.returncode == 74
    assert "requires explicit recovery" in blocked.stdout
    addr.write_bytes(b"foreign content")
    with pytest.raises(TransactionAborted, match="recovery preimage conflict"):
        recover_interrupted_commit(journal, tmp_path)
    assert addr.read_bytes() == b"foreign content"
    addr.write_bytes(b"proposed")
    backup = journal / "backups" / writes[0].relative_path
    backup.write_bytes(b"corrupt")
    with pytest.raises(TransactionAborted, match="recovery backup mismatch"):
        recover_interrupted_commit(journal, tmp_path)
    assert addr.read_bytes() == b"proposed"
    backup.write_bytes(b"original")
    recover_interrupted_commit(journal, tmp_path)
    recover_interrupted_commit(journal, tmp_path)
    assert addr.read_bytes() == b"original" and not register.exists() and not journal.exists()
