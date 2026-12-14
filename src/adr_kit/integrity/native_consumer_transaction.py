"""Internal binding for the shared guarded consumer journal executor."""

from __future__ import annotations

import json
import subprocess
from contextlib import suppress
from pathlib import Path
from typing import Callable, Mapping, Sequence

from .transaction import PlannedWrite, TransactionAborted


def apply_consumer_transaction(
    executor: Path,
    root: Path,
    writes: Sequence[PlannedWrite],
    preimages: Mapping[str, bytes | None],
    validate_staged: Callable[[Path], None],
    validate_applied: Callable[[Path], None] | None = None,
) -> None:
    root = root.resolve()
    for item in writes:
        operation = "update" if preimages.get(item.relative_path) is not None else "create"
        if item.absolute_path != root / item.relative_path or item.operation != operation:
            raise TransactionAborted(f"invalid guarded write: {item.relative_path}")
    plan: dict[str, object] = {
        "writes": [
            {"relative_path": write.relative_path, "content": list(write.content)}
            for write in writes
        ],
        "preimages": {
            key: list(value) if value is not None else None for key, value in preimages.items()
        },
    }
    _run(executor, root, "apply", plan, (validate_staged, validate_applied or validate_staged))


def recover_consumer_transaction(executor: Path, root: Path) -> None:
    _run(executor, root, "recover", None, ())


def _run(
    executor: Path,
    root: Path,
    operation: str,
    plan: dict[str, object] | None,
    validators: Sequence[Callable[[Path], None]],
) -> None:
    with subprocess.Popen(
        [executor, operation, root],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
    ) as worker:
        assert worker.stdin and worker.stdout and worker.stderr
        failure: BaseException | None = None
        try:
            if plan is not None:
                worker.stdin.write(json.dumps(plan) + "\n")
                worker.stdin.flush()
            else:
                worker.stdin.close()
            for index, line in enumerate(worker.stdout):
                message = json.loads(line)
                if index >= len(validators) or message["event"] != ("staged", "applied")[index]:
                    raise TransactionAborted("unexpected guarded transaction validation event")
                validators[index](Path(message["path"]))
                worker.stdin.write(message["event"] + "-valid\n")
                worker.stdin.flush()
        except BaseException as error:
            failure = error
        finally:
            with suppress(BrokenPipeError):
                worker.stdin.close()
        diagnostic = worker.stderr.read().strip()
        if worker.wait() != 0:
            raise TransactionAborted(diagnostic or "guarded transaction failed") from failure
        if failure is not None:
            raise failure
