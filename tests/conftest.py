"""Shared pytest fixtures and collection checks."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import uuid
from pathlib import Path

import pytest

from scripts.run_pr_feedback import ACC_TEST_MODULE, PR_SELECTIONS

_ASSURANCE_LAYERS = {"fast", "integration", "governance", "crosshost", "benchmark"}

# Representative behaviors from required PR qualification families.
_REQUIRED_PR_CHECKS = {
    "test_acc11_binds_exact_ai12_and_full_immutable_dependency_closures": "construction compatibility",
    "test_validate_architecture_cross_references_delegate_to_shared_core": "Python SDK adaptation",
    "test_current_canonical_inputs_reproduce_their_qualified_definition": "active candidates",
    "test_active_qualification_rejects_invalid_historical_snapshot": "historical integrity",
    "test_repository_design_is_bound_and_authenticates_before_activation": "architectural acceptance",
    "test_actual_authority_cohort_and_owner_environment_path": "packaged authority",
    "test_normalized_model_fixture_is_schema_valid_and_semantically_preserved": "consumer corpus",
    "test_attribution_vocabulary_is_selected_by_evidence_version": "consumer vocabulary",
    "test_current_outputs_are_fresh_and_deterministic": "generated output",
    "test_pr_and_integration_require_native_rust_and_source_built_wasm": "workflow assurance",
}


def pytest_addoption(parser: pytest.Parser) -> None:
    parser.addoption(
        "--require-pr-qualification",
        choices=PR_SELECTIONS,
        help="require the selected PR qualification families without repeating the fast suite",
    )


def pytest_collection_finish(session: pytest.Session) -> None:
    selection = session.config.getoption("--require-pr-qualification")
    if selection is None:
        return
    if not session.items:
        raise pytest.UsageError("PR semantic qualification collected no tests")
    if any(item.get_closest_marker("fast") is not None for item in session.items):
        raise pytest.UsageError("PR semantic qualification repeats developer fast tests")
    acc_items = [
        item for item in session.items if item.nodeid.partition("::")[0] == ACC_TEST_MODULE
    ]
    if selection == "remaining" and acc_items:
        raise pytest.UsageError("remaining PR qualification repeats ACC 1.5 publication tests")
    if selection != "remaining" and not any(
        item.name == "test_exact_authority_and_independently_derived_inventory"
        for item in acc_items
    ):
        raise pytest.UsageError("PR semantic qualification is missing: ACC 1.5 publication")
    if selection == "acc":
        if len(acc_items) != len(session.items):
            raise pytest.UsageError("ACC 1.5 PR qualification includes tests outside its module")
        return
    selected = {item.name.partition("[")[0] for item in session.items}
    missing = sorted(label for name, label in _REQUIRED_PR_CHECKS.items() if name not in selected)
    if missing:
        raise pytest.UsageError(f"PR semantic qualification is missing: {', '.join(missing)}")


@pytest.hookimpl(tryfirst=True)
def pytest_collection_modifyitems(items: list[pytest.Item]) -> None:
    """Give every test one lifecycle layer; new tests default to full integration."""

    for item in items:
        selected = {
            marker.name for marker in item.iter_markers() if marker.name in _ASSURANCE_LAYERS
        }
        if not selected:
            item.add_marker(pytest.mark.integration)
        elif len(selected) != 1:
            raise pytest.UsageError(
                f"test must have exactly one assurance-layer marker, found {sorted(selected)}: {item.nodeid}"
            )


@pytest.fixture
def tmp_path(request):
    """Use a repo-owned temp directory to avoid OS temp permission issues."""
    repo_root = Path(__file__).resolve().parent.parent
    base_dir = repo_root / "tests" / ".tmp"
    base_dir.mkdir(parents=True, exist_ok=True)

    safe_name = re.sub(r"[^A-Za-z0-9_.-]+", "-", request.node.nodeid)
    path = base_dir / f"{safe_name[:48]}-{uuid.uuid4().hex[:6]}"
    path.mkdir(parents=True, exist_ok=False)

    try:
        yield path
    finally:
        shutil.rmtree(path, ignore_errors=True)


@pytest.fixture
def publication_workspace(
    tmp_path_factory: pytest.TempPathFactory, monkeypatch: pytest.MonkeyPatch
) -> Path:
    """Give the real publication CLI private files and access to recorded history."""
    source = Path(__file__).resolve().parents[1]
    workspace = tmp_path_factory.mktemp("publication")
    subprocess.run(
        ["git", "clone", "--quiet", "--shared", "--no-checkout", str(source), str(workspace)],
        check=True,
    )
    subprocess.run(["git", "read-tree", "HEAD"], cwd=workspace, check=True)
    tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=source)
    for raw_path in tracked.split(b"\0"):
        if raw_path and (original := source / os.fsdecode(raw_path)).is_file():
            destination = workspace / os.fsdecode(raw_path)
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(original, destination)
    monkeypatch.setenv("PYTHONPATH", os.pathsep.join((str(workspace), str(workspace / "src"))))
    return workspace
