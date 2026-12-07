"""All-or-none multi-target authority commit with journaled recovery."""

from __future__ import annotations

import json
import os
import shutil
import tempfile
import uuid
from dataclasses import dataclass
from hashlib import sha256
from pathlib import Path
from typing import Callable, Mapping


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

    inject = fault or (lambda _phase: None)
    root = project_root.resolve()
    if preimages is not None:
        targets = set()
        for item in writes:
            if (
                item.relative_path in targets
                or item.relative_path not in preimages
                or _checked_path(root, item.relative_path) != item.absolute_path
                or item.operation not in {"create", "update"}
                or (item.operation == "create") != (preimages[item.relative_path] is None)
            ):
                raise TransactionAborted(f"invalid guarded write: {item.relative_path}")
            targets.add(item.relative_path)
        _verify_preimages(root, preimages)
    journal = journal_root or (root / ".adr-kit" / journal_kind / uuid.uuid4().hex)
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
                        {"applied_sha256": sha256(item.content).hexdigest()}
                        if preimages is not None
                        else {}
                    ),
                }
            )
        (journal / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
        (journal / "state").write_text("committing", encoding="utf-8")

        temps: list[Path] = []
        replaced: list[PlannedWrite] = []
        try:
            expected = dict(preimages or {})
            for item, staged_path in staged_files:
                inject(f"during_commit:{item.relative_path}")
                if preimages is not None:
                    _verify_preimages(root, expected)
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
                expected[item.relative_path] = item.content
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
                try:
                    recover_interrupted_commit(journal, root)
                finally:
                    for temp_path in temps:
                        temp_path.unlink(missing_ok=True)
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
            (journal / "state").write_text("recovered", encoding="utf-8")
            raise

        for temp_path in temps:
            if temp_path.exists():
                temp_path.unlink()
        (journal / "state").write_text("committed", encoding="utf-8")
    finally:
        # Keep journal on failure for diagnostics; remove on success
        state_file = journal / "state"
        if state_file.is_file() and state_file.read_text(encoding="utf-8").strip() == "committed":
            shutil.rmtree(journal, ignore_errors=True)


def recover_interrupted_commit(journal: Path, project_root: Path) -> None:
    """Restore authority from a committing journal if present."""

    state = (
        (journal / "state").read_text(encoding="utf-8").strip()
        if (journal / "state").exists()
        else ""
    )
    if state not in {"committing", "recovered"}:
        return
    manifest = json.loads((journal / "manifest.json").read_text(encoding="utf-8"))
    root = project_root.resolve()
    guarded = [item for item in manifest if "applied_sha256" in item]
    if guarded:
        if state == "recovered":
            return
        if len(guarded) != len(manifest):
            raise TransactionAborted("inconsistent guarded journal")
        changes: list[tuple[Path, Path | None]] = []
        for item in reversed(guarded):
            absolute = _checked_path(root, item["relative_path"])
            backup = (
                _checked_path(journal.resolve(), item["backup"]) if item.get("backup") else None
            )
            current = _read_preimage(absolute)
            original = None if backup is None else backup.read_bytes()
            if current == original:
                continue
            if current is None or sha256(current).hexdigest() != item["applied_sha256"]:
                raise TransactionAborted(f"recovery preimage conflict: {item['relative_path']}")
            changes.append((absolute, backup))
        for absolute, backup in changes:
            if backup is None:
                absolute.unlink()
            else:
                shutil.copy2(backup, absolute)
        (journal / "state").write_text("recovered", encoding="utf-8")
        return
    for item in reversed(manifest):
        absolute = root / item["relative_path"]
        backup_rel = item.get("backup")
        if backup_rel:
            shutil.copy2(journal / backup_rel, absolute)
        elif item.get("operation") == "create" and absolute.exists():
            absolute.unlink()
    (journal / "state").write_text("recovered", encoding="utf-8")
