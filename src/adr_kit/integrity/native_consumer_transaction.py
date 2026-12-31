"""Internal binding for the shared guarded consumer journal executor."""

from __future__ import annotations

import hashlib
import json
import platform
import sys
import subprocess
from contextlib import suppress
from pathlib import Path
from typing import Callable, Mapping, Sequence

from .transaction import PlannedWrite, TransactionAborted


def installed_consumer_executor() -> Path:
    """Select and verify the native executor shipped for this host."""
    architecture = {"amd64": "x64", "x86_64": "x64", "arm64": "arm64", "aarch64": "arm64"}.get(
        platform.machine().lower()
    )
    system = {"win32": "win32", "linux": "linux", "darwin": "darwin"}.get(sys.platform)
    if architecture is None or system is None:
        raise TransactionAborted("no packaged consumer executor for this platform")
    target = f"{system}-{architecture}"
    directory = Path(__file__).with_name("consumer-executors")
    executable = directory / (
        f"adr-kit-consumer-transaction-{target}" + (".exe" if system == "win32" else "")
    )
    try:
        manifest = json.loads((directory / "manifest.json").read_bytes())
        expected = manifest["sha256"][target]
        actual = hashlib.sha256(executable.read_bytes()).hexdigest()
        if type(manifest["protocol"]) is int and manifest["protocol"] == 1 and expected == actual:
            return executable.resolve(strict=True)
    except (OSError, ValueError, TypeError, KeyError) as error:
        raise TransactionAborted(f"packaged consumer executor unavailable for {target}") from error
    raise TransactionAborted(f"packaged consumer executor integrity check failed for {target}")


def apply_consumer_transaction(
    executor: Path | None,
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
    validators = (validate_staged, validate_applied or validate_staged) if writes else ()
    _run(executor or installed_consumer_executor(), root, "apply", plan, validators)


def recover_consumer_transaction(executor: Path | None, root: Path) -> None:
    _run(executor or installed_consumer_executor(), root, "recover", None, ())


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
        validated = 0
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
                validated += 1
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
        if validated != len(validators):
            raise TransactionAborted("guarded transaction skipped required validation")
