"""Exercise both installed-style host bindings against one real consumer directory."""

from __future__ import annotations

import argparse
from collections.abc import Callable
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from adr_kit.integrity.native_consumer_transaction import (
    apply_consumer_transaction,
    recover_consumer_transaction,
)
from adr_kit.integrity.transaction import (
    PlannedWrite,
    TransactionAborted,
    recover_interrupted_commit,
)

REPO = Path(__file__).resolve().parents[1]
RELATIVE = "adrs/logical/working.yaml"
PRIOR = b"python revision\n"
NODE = b"node revision\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executor", type=Path)
    parser.add_argument(
        "--node-binding",
        type=Path,
        default=REPO / "packages/node/dist/node/consumer-transaction.js",
    )
    args = parser.parse_args()
    executor = args.executor.resolve(strict=True)
    binding = args.node_binding.resolve(strict=True)
    with TemporaryDirectory(dir=REPO, prefix=".tx-") as temp:
        root = Path(temp).resolve()
        node = [
            "node",
            str(REPO / "scripts/qualify_consumer_transaction_peer.mjs"),
            str(binding),
            str(executor),
            str(root),
        ]
        journal = root / ".adr-kit/guarded-consumer-journal"
        target = root / RELATIVE
        target.parent.mkdir(parents=True)
        (root / "PROJECT.yaml").write_bytes(b"name: consumer\n")
        unaffected = target.with_name("unaffected.yaml")
        unaffected.write_bytes(b"unchanged\n")
        checked = []

        def validate(scope: Path) -> None:
            assert (scope / RELATIVE).read_bytes() == PRIOR
            assert (scope / "PROJECT.yaml").read_bytes() == b"name: consumer\n"
            assert (scope / unaffected.relative_to(root)).read_bytes() == b"unchanged\n"
            if scope.samefile(root):
                checked.append("applied")
            else:
                assert scope.samefile(journal / "post-state")
                checked.append("staged")

        change = PlannedWrite(RELATIVE, target, PRIOR, "create")
        apply_consumer_transaction(executor, root, [change], {RELATIVE: None}, validate)
        assert checked == ["staged", "applied"]

        subprocess.run([*node, "apply"], check=True, timeout=30)
        assert target.read_bytes() == NODE
        assert not journal.exists()

        stale = subprocess.run([*node, "apply"], capture_output=True, text=True, timeout=30)
        assert stale.returncode and "stale transaction preimage" in stale.stderr
        assert target.read_bytes() == NODE

        target.write_bytes(PRIOR)
        rejected = subprocess.run([*node, "reject"], capture_output=True, text=True, timeout=30)
        assert rejected.returncode and "applied-valid was not supplied" in rejected.stderr
        assert target.read_bytes() == PRIOR and not journal.exists()

        with subprocess.Popen(
            [*node, "interrupt"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
        ) as active:
            assert active.stdout and active.stdin
            assert active.stdout.readline().strip() == "applied"
            assert target.read_bytes() == NODE
            try:
                attempts: tuple[Callable[[], None], ...] = (
                    lambda: recover_consumer_transaction(executor, root),
                    lambda: recover_interrupted_commit(journal, root),
                    lambda: apply_consumer_transaction(
                        executor,
                        root,
                        [PlannedWrite(RELATIVE, target, PRIOR, "update")],
                        {RELATIVE: NODE},
                        validate,
                    ),
                )
                for attempt in attempts:
                    try:
                        attempt()
                    except TransactionAborted as error:
                        assert "holds the lease" in str(error)
                    else:
                        raise AssertionError("Python operation acquired the Node-held lease")
            finally:
                active.stdin.write("interrupt\n")
                active.stdin.close()
            assert active.wait(timeout=30) == 0

        recover_interrupted_commit(journal, root)
        assert target.read_bytes() == PRIOR and not journal.exists()

        with subprocess.Popen(
            [
                sys.executable,
                "-c",
                """
import os
from pathlib import Path
import sys
from adr_kit.integrity.transaction import PlannedWrite, commit_all_or_none
root = Path(sys.argv[1])
relative = 'adrs/logical/working.yaml'
def interrupt(phase):
    if phase == 'after_partial_commit':
        print('applied', flush=True)
        if input() == 'interrupt':
            os._exit(73)
commit_all_or_none(root, [PlannedWrite(relative, root / relative, b'new Python bytes', 'update')],
                   preimages={relative: b'python revision\\n'}, validate_staged=lambda scope: None,
                   fault=interrupt)
""",
                str(root),
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
        ) as active:
            assert active.stdout and active.stdin
            assert active.stdout.readline().strip() == "applied"
            try:
                for operation in ("apply", "recover"):
                    blocked = subprocess.run(
                        [*node, operation], capture_output=True, text=True, timeout=30
                    )
                    assert blocked.returncode and "holds the lease" in blocked.stderr
            finally:
                active.stdin.write("interrupt\n")
                active.stdin.close()
            assert active.wait(timeout=30) == 73
        backup = journal / "backups" / RELATIVE
        backup.write_bytes(b"corrupt backup")
        bad_backup = subprocess.run([*node, "recover"], capture_output=True, text=True, timeout=30)
        assert bad_backup.returncode and "recovery backup mismatch" in bad_backup.stderr
        assert target.read_bytes() == b"new Python bytes"
        backup.write_bytes(PRIOR)
        target.write_bytes(b"foreign")
        conflict = subprocess.run([*node, "recover"], capture_output=True, text=True, timeout=30)
        assert conflict.returncode and "recovery preimage conflict" in conflict.stderr
        assert target.read_bytes() == b"foreign"
        target.write_bytes(b"new Python bytes")
        subprocess.run([*node, "recover"], check=True, timeout=30)
        assert target.read_bytes() == PRIOR and not journal.exists()
        assert unaffected.read_bytes() == b"unchanged\n"
        image = {
            file.relative_to(root): file.read_bytes() for file in root.rglob("*") if file.is_file()
        }
        apply_consumer_transaction(executor, root, [], {RELATIVE: PRIOR}, validate)
        assert image == {
            file.relative_to(root): file.read_bytes() for file in root.rglob("*") if file.is_file()
        }
    print(
        f"{os.name}: Python and Node shared apply, contention, rollback and cross-host journal recovery."
    )


if __name__ == "__main__":
    main()
