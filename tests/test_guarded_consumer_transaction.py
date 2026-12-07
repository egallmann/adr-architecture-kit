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


def test_interrupted_consumer_apply_requires_an_exact_recovery_preimage(tmp_path: Path):
    class Interruption(BaseException):
        pass

    addr = tmp_path / "adrs" / "new.yaml"
    register = tmp_path / ".adr-kit" / "allocation.json"
    journal = tmp_path / ".adr-kit" / "consumer-transaction"
    writes = [
        PlannedWrite("adrs/new.yaml", addr, b"proposed", "create"),
        PlannedWrite(".adr-kit/allocation.json", register, b"register", "create"),
    ]

    def staged(root: Path) -> None:
        assert (root / writes[0].relative_path).read_bytes() == b"proposed"
        assert (root / writes[1].relative_path).read_bytes() == b"register"

    def interrupt(phase: str) -> None:
        if phase == "after_partial_commit":
            raise Interruption

    with pytest.raises(Interruption):
        commit_all_or_none(
            tmp_path,
            writes,
            validate_staged=staged,
            preimages={write.relative_path: None for write in writes},
            journal_root=journal,
            fault=interrupt,
        )
    assert addr.read_bytes() == b"proposed" and not register.exists()
    addr.write_bytes(b"foreign content")
    with pytest.raises(TransactionAborted, match="recovery preimage conflict"):
        recover_interrupted_commit(journal, tmp_path)
    assert addr.read_bytes() == b"foreign content"
    addr.write_bytes(b"proposed")
    recover_interrupted_commit(journal, tmp_path)
    recover_interrupted_commit(journal, tmp_path)
    assert not addr.exists() and not register.exists()
