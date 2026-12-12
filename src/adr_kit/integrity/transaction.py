"""All-or-none multi-target authority commit with journaled recovery."""

from __future__ import annotations

import json
import os
import shutil
import sys
import tempfile
import uuid
from contextlib import AbstractContextManager, contextmanager, nullcontext
from dataclasses import dataclass
from hashlib import sha256
from pathlib import Path
from typing import Callable, Iterator, Mapping


@dataclass(frozen=True, slots=True)
class PlannedWrite:
    relative_path: str
    absolute_path: Path
    content: bytes
    operation: str


class TransactionAborted(RuntimeError):
    """Raised when a fault injector or validation aborts the transaction."""


def _write_bytes(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def _read_preimage(path: Path) -> bytes | None:
    try:
        return path.read_bytes()
    except FileNotFoundError:
        return None


def _checked_path(root: Path, relative_path: str) -> Path:
    relative = Path(relative_path)
    target = root / relative
    if (
        relative.is_absolute()
        or relative.drive
        or ".." in relative.parts
        or relative.as_posix() != relative_path
        or target == root
        or target.resolve() != target
    ):
        raise TransactionAborted(f"invalid transaction path: {relative_path}")
    return target


def _verify_preimages(root: Path, preimages: Mapping[str, bytes | None]) -> None:
    for relative_path, expected in preimages.items():
        if _read_preimage(_checked_path(root, relative_path)) != expected:
            raise TransactionAborted(f"stale transaction preimage: {relative_path}")


_GUARDED_JOURNAL = ".adr-kit/guarded-consumer-journal"
_GUARDED_LEASE = ".adr-kit/guarded-consumer.lock"


def _guarded_write_path(root: Path, relative_path: str) -> Path:
    path = _checked_path(root, relative_path)
    components = Path(relative_path).parts
    if sys.platform == "win32":
        if any(":" in part for part in components):
            raise TransactionAborted(f"invalid guarded write path: {relative_path}")
        components = tuple(part.rstrip(" .").casefold() for part in components)
    for infrastructure in (_GUARDED_JOURNAL, _GUARDED_LEASE):
        reserved = Path(infrastructure).parts
        overlap = min(len(components), len(reserved))
        if components[:overlap] == reserved[:overlap]:
            raise TransactionAborted(f"transaction infrastructure is reserved: {relative_path}")
    return path


@contextmanager
def _writer_lease(root: Path) -> Iterator[None]:
    """Coordinate guarded writers and recovery on the local filesystem."""
    path = _checked_path(root, _GUARDED_LEASE)
    path.parent.mkdir(parents=True, exist_ok=True)
    # The lock entry remains in place so every cooperating process locks the same file.
    with path.open("a+b") as lease:
        try:
            if sys.platform == "win32":
                import msvcrt

                lease.seek(0)
                msvcrt.locking(lease.fileno(), msvcrt.LK_NBLCK, 1)
            else:
                import fcntl

                fcntl.flock(lease.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError as exc:
            raise TransactionAborted("another guarded writer or recovery holds the lease") from exc
        # Closing the handle releases the OS lock on both supported branches.
        yield


def _replace_bytes(path: Path, data: bytes, *, staging: Path) -> None:
    temp = None
    try:
        with tempfile.NamedTemporaryFile(dir=staging, delete=False) as stream:
            temp = Path(stream.name)
            stream.write(data)
        os.replace(temp, path)
    finally:
        if temp is not None:
            temp.unlink(missing_ok=True)


def commit_all_or_none(
    project_root: Path,
    writes: list[PlannedWrite],
    *,
    validate_staged: Callable[[Path], None],
    preimages: Mapping[str, bytes | None] | None = None,
    validate_applied: Callable[[Path], None] | None = None,
    fault: Callable[[str], None] | None = None,
    journal_root: Path | None = None,
    journal_kind: str = "authority-journal",
) -> None:
    """Stage → validate complete staged post-state → commit all or recover none.

    ``fault(phase)`` may raise to simulate failures. Phases:
    before_staging, during_staging, after_staging, before_commit,
    during_commit:<relative_path>, after_partial_commit
    """

    root = project_root.resolve()
    if preimages is not None and not writes:
        _verify_preimages(root, preimages)
        return
    lease: AbstractContextManager[None]
    if preimages is None:
        journal = journal_root or (root / ".adr-kit" / journal_kind / uuid.uuid4().hex)
        lease = nullcontext()
    else:
        journal = _checked_path(root, _GUARDED_JOURNAL)
        if journal_root is not None and journal_root.resolve() != journal:
            raise TransactionAborted("guarded writes require the project transaction journal")
        for item in writes:
            _guarded_write_path(root, item.relative_path)
        if validate_applied is None:
            validate_applied = validate_staged
        lease = _writer_lease(root)
    with lease:
        if preimages is not None and journal.exists():
            raise TransactionAborted("guarded transaction requires explicit recovery")
        _commit(
            root,
            writes,
            journal=journal,
            validate_staged=validate_staged,
            validate_applied=validate_applied,
            preimages=preimages,
            fault=fault,
        )


def _commit(
    root: Path,
    writes: list[PlannedWrite],
    *,
    journal: Path,
    validate_staged: Callable[[Path], None],
    validate_applied: Callable[[Path], None] | None,
    preimages: Mapping[str, bytes | None] | None,
    fault: Callable[[str], None] | None,
) -> None:
    inject = fault or (lambda _phase: None)
    guarded = preimages is not None
    state_path = journal / "state"

    def set_state(state: str) -> None:
        if guarded:
            _replace_bytes(state_path, state.encode(), staging=journal)
        else:
            state_path.write_text(state, encoding="utf-8")

    if preimages is not None:
        targets: set[Path] = set()
        for item in writes:
            if (
                item.absolute_path in targets
                or item.relative_path not in preimages
                or _checked_path(root, item.relative_path) != item.absolute_path
                or item.operation not in {"create", "update"}
                or (item.operation == "create") != (preimages[item.relative_path] is None)
            ):
                raise TransactionAborted(f"invalid guarded write: {item.relative_path}")
            targets.add(item.absolute_path)
        _verify_preimages(root, preimages)
    journal.mkdir(parents=True, exist_ok=False)
    staging = journal / "staging"
    backups = journal / "backups"
    staging.mkdir()
    backups.mkdir()

    try:
        inject("before_staging")
        staged_files: list[tuple[PlannedWrite, Path]] = []
        for item in writes:
            inject("during_staging")
            staged_path = staging / item.relative_path
            _write_bytes(staged_path, item.content)
            staged_files.append((item, staged_path))
        inject("after_staging")

        # Build complete staged post-state overlay directory
        overlay = journal / "post-state"
        if overlay.exists():
            shutil.rmtree(overlay)
        # Copy governed authority into overlay then apply staged writes
        overlay.mkdir()
        adrs_src = root / "adrs"
        if adrs_src.is_dir():
            shutil.copytree(adrs_src, overlay / "adrs")
        roadmap = root / "ROADMAP.md"
        if roadmap.is_file():
            shutil.copy2(roadmap, overlay / "ROADMAP.md")
        project_yaml = root / "PROJECT.yaml"
        if project_yaml.is_file():
            shutil.copy2(project_yaml, overlay / "PROJECT.yaml")
        for item, staged_path in staged_files:
            target = overlay / item.relative_path
            if item.operation == "create" and (root / item.relative_path).exists():
                raise TransactionAborted(f"create target exists: {item.relative_path}")
            _write_bytes(target, staged_path.read_bytes())

        validate_staged(overlay)
        inject("before_commit")
        if preimages is not None:
            _verify_preimages(root, preimages)

        # Record backups for existing targets
        manifest = []
        for item, staged_path in staged_files:
            original = root / item.relative_path
            backup_path = None
            prior = preimages[item.relative_path] if preimages is not None else None
            backup_required = original.exists() if preimages is None else prior is not None
            if backup_required:
                backup_path = backups / item.relative_path
                backup_path.parent.mkdir(parents=True, exist_ok=True)
                if prior is None:
                    shutil.copy2(original, backup_path)
                else:
                    backup_path.write_bytes(prior)
            manifest.append(
                {
                    "relative_path": item.relative_path,
                    "operation": item.operation,
                    "backup": (
                        None if backup_path is None else backup_path.relative_to(journal).as_posix()
                    ),
                    "staged": staged_path.relative_to(journal).as_posix(),
                    **(
                        {
                            "applied_sha256": sha256(item.content).hexdigest(),
                            "before_sha256": None if prior is None else sha256(prior).hexdigest(),
                        }
                        if preimages is not None
                        else {}
                    ),
                }
            )
        (journal / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
        set_state("committing")

        temps: list[Path] = []
        replaced: list[PlannedWrite] = []
        try:
            expected = dict(preimages or {})
            for item, staged_path in staged_files:
                inject(f"during_commit:{item.relative_path}")
                if preimages is not None:
                    _verify_preimages(root, expected)
                    item.absolute_path.parent.mkdir(parents=True, exist_ok=True)
                    os.replace(staged_path, item.absolute_path)
                    expected[item.relative_path] = item.content
                    inject("after_partial_commit")
                    continue
                fd, temp_name = tempfile.mkstemp(
                    prefix=f".{Path(item.relative_path).name}.",
                    dir=str(
                        item.absolute_path.parent if item.absolute_path.parent.exists() else root
                    ),
                )
                os.close(fd)
                temp_path = Path(temp_name)
                temps.append(temp_path)
                temp_path.write_bytes(staged_path.read_bytes())
                item.absolute_path.parent.mkdir(parents=True, exist_ok=True)
                os.replace(temp_path, item.absolute_path)
                replaced.append(item)
                inject("after_partial_commit")
            if preimages is not None:
                _verify_preimages(root, expected)
            if validate_applied is not None:
                validate_applied(root)
            if preimages is not None:
                _verify_preimages(root, expected)
        except Exception:
            # Recover to pre-apply authority using backups / delete creates
            if preimages is not None:
                _recover(journal, root, guarded_journal=True)
                raise
            for item in reversed(replaced):
                backup = backups / item.relative_path
                if backup.exists():
                    item.absolute_path.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(backup, item.absolute_path)
                elif item.operation == "create" and item.absolute_path.exists():
                    item.absolute_path.unlink()
            for temp_path in temps:
                if temp_path.exists():
                    temp_path.unlink()
            set_state("recovered")
            raise

        for temp_path in temps:
            if temp_path.exists():
                temp_path.unlink()
        set_state("committed")
    finally:
        # Keep journal on failure for diagnostics; remove on success
        state = state_path.read_text(encoding="utf-8").strip() if state_path.is_file() else ""
        if state == "committed" or (guarded and state in {"", "recovered"}):
            shutil.rmtree(journal, ignore_errors=True)


def recover_interrupted_commit(journal: Path, project_root: Path) -> None:
    """Restore authority from a committing journal if present."""
    root = project_root.resolve()
    if (
        Path(journal.parent.name, journal.name).as_posix() == _GUARDED_JOURNAL
        and journal.parent.parent.resolve() == root
    ):
        journal = _checked_path(root, _GUARDED_JOURNAL)
        with _writer_lease(root):
            if journal.is_dir():
                state_file = journal / "state"
                state = state_file.read_text(encoding="utf-8") if state_file.exists() else None
                if state is not None and state.strip() not in {
                    "committing",
                    "committed",
                    "recovered",
                }:
                    raise TransactionAborted("unrecognized guarded journal state")
                _recover(journal, root, guarded_journal=True)
                shutil.rmtree(journal)
    else:
        _recover(journal, root)


def _recover(journal: Path, root: Path, *, guarded_journal: bool = False) -> None:
    state = (
        (journal / "state").read_text(encoding="utf-8").strip()
        if (journal / "state").exists()
        else ""
    )
    if state not in {"committing", "recovered"}:
        return
    manifest = json.loads((journal / "manifest.json").read_text(encoding="utf-8"))
    guarded = [item for item in manifest if "applied_sha256" in item]
    if guarded_journal and (not guarded or any("before_sha256" not in item for item in guarded)):
        raise TransactionAborted("incomplete guarded journal")
    if guarded:
        if state == "recovered":
            return
        if len(guarded) != len(manifest):
            raise TransactionAborted("inconsistent guarded journal")
        changes: list[tuple[Path, bytes | None]] = []
        for item in reversed(guarded):
            absolute = _guarded_write_path(root, item["relative_path"])
            backup = (
                _checked_path(journal.resolve(), item["backup"]) if item.get("backup") else None
            )
            current = _read_preimage(absolute)
            original = None if backup is None else backup.read_bytes()
            if guarded_journal:
                digest = None if original is None else sha256(original).hexdigest()
                if digest != item["before_sha256"]:
                    raise TransactionAborted(f"recovery backup mismatch: {item['relative_path']}")
            if current == original:
                continue
            if current is None or sha256(current).hexdigest() != item["applied_sha256"]:
                raise TransactionAborted(f"recovery preimage conflict: {item['relative_path']}")
            changes.append((absolute, original))
        for absolute, original in changes:
            if original is None:
                absolute.unlink()
            else:
                _replace_bytes(absolute, original, staging=journal)
        _replace_bytes(journal / "state", b"recovered", staging=journal)
        return
    for item in reversed(manifest):
        absolute = root / item["relative_path"]
        backup_rel = item.get("backup")
        if backup_rel:
            shutil.copy2(journal / backup_rel, absolute)
        elif item.get("operation") == "create" and absolute.exists():
            absolute.unlink()
    (journal / "state").write_text("recovered", encoding="utf-8")
