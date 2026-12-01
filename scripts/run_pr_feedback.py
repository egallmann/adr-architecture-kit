"""Run the explicit PR semantic/source cases assigned to Python qualification.

This collection is intentionally maintained by semantic responsibility rather
than by a broad filename exclusion.  It exercises the Python public surface,
the contract/schema boundary, repository behavior, and Python/TypeScript
consumer-facing parity early in review.  The complete suite remains an
integration and release assurance responsibility.
"""

from __future__ import annotations

import argparse
import subprocess
import sys
from collections.abc import Sequence
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
ACC_TEST_MODULE = "tests/test_authoring_construction_v15_publication.py"
PR_SELECTIONS = ("complete", "acc", "remaining")

# Keep this list explicit.  A new public or contract-facing subsystem must be
# added here deliberately; silently relying on a naming convention would make
# the PR gate look fast while allowing a semantic surface to go untested.
SEMANTIC_TESTS: tuple[str, ...] = (
    # Current authority, historical evidence, and acceptance.
    "tests/test_system_scope_authority_design.py",
    "tests/test_candidate_schema_selectors.py",
    "tests/test_candidate_lineage_selection.py",
    "tests/test_current_candidate_assets.py",
    ACC_TEST_MODULE,
    "tests/test_release_authority_enforcement.py",
    "tests/test_semantic_contract_lifecycle_design.py",
    "tests/test_architecture_interpretation_v15_publication.py",
    "tests/test_identity_representation_authority_design.py",
    "tests/test_required_output_authority_design.py",
    # Package surfaces and source contract schemas.
    "tests/test_import_namespace.py",
    "tests/test_version_authority.py",
    "tests/test_schema_contract_taxonomy.py",
    "tests/test_schema_validation.py",
    "tests/test_schema_v12.py",
    "tests/test_schema_v13.py",
    "tests/test_kernel_contract_schemas.py",
    "tests/test_kernel_contract_validation.py",
    "tests/test_architecture_interpretation_v12.py",
    # Construction authority and semantic protocol compatibility.
    "tests/test_authoring_construction_v11_contract.py",
    "tests/test_authoring_construction_v12_contract.py",
    "tests/test_authoring_construction_v10_contract.py",
    "tests/test_semantic_core_protocol.py",
    "tests/test_semantic_core_protocol_v12.py",
    "tests/test_semantic_core_execution_routing.py",
    "tests/test_semantic_core_conformance.py",
    # Public host adaptation and Python consumer corpus.
    "tests/test_semantic_adapter.py",
    "tests/test_public_sdk_contract.py",
    "tests/test_public_sdk_materialization.py",
    "tests/test_public_sdk_governance.py",
    "tests/test_public_sdk_operations.py",
    "tests/test_promotion_apply_nonmutation.py",
    "tests/test_host_capability_parity.py",
    "tests/test_consumer_binding_conformance.py",
    "tests/test_consumer_binding_vocabulary_versions.py",
    # Authoring, normalized-model, and packaged resource behavior.
    "tests/test_authoring_v15_contract.py",
    "tests/test_authoring_v15_runtime.py",
    "tests/test_normalized_entity_serialization_conformance.py",
    "tests/test_normalized_model_v2.py",
    "tests/test_normalized_v25_publication.py",
    "tests/test_normalized_v23_contract.py",
    "tests/test_normalized_v24_contract.py",
    "tests/test_semantic_contracts.py",
    "tests/test_semantic_contract_resources.py",
    "tests/test_package_schema_parity.py",
    "tests/test_normalized_v22_runtime.py",
    # Repository behavior, generated artifacts, and release controls.
    "tests/test_architecture_repository.py",
    "tests/test_entity_validator.py",
    "tests/test_adr_validator.py",
    "tests/test_universal_graph_identity.py",
    "tests/test_architecture_ir_publication.py",
    "tests/test_compatibility_controls.py",
    "tests/test_compatibility_resource_parity.py",
    "tests/test_scope_resolver.py",
    "tests/test_canonical_id_normalizer.py",
    "tests/golden/test_current_outputs.py::test_current_outputs_are_fresh_and_deterministic",
    "tests/test_release_controls.py",
    "tests/test_pr_qualification.py",
)


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--collect-only", action="store_true", help="show the selected test cases")
    parser.add_argument(
        "--selection",
        choices=PR_SELECTIONS,
        default="complete",
        help="choose a PR qualification lane",
    )
    args = parser.parse_args(argv)
    if SEMANTIC_TESTS.count(ACC_TEST_MODULE) != 1:
        parser.error("SEMANTIC_TESTS must include the intact ACC 1.5 publication module once")
    selected = SEMANTIC_TESTS
    if args.selection == "acc":
        selected = (ACC_TEST_MODULE,)
    elif args.selection == "remaining":
        selected = tuple(test for test in SEMANTIC_TESTS if test != ACC_TEST_MODULE)
    if not selected:
        parser.error(f"PR semantic qualification selection is empty: {args.selection}")
    command = [
        sys.executable,
        "-m",
        "pytest",
        *selected,
        "-m",
        "not fast",
        "--require-pr-qualification",
        args.selection,
        "--durations=30",
        "-q",
    ]
    if args.collect_only:
        command.append("--collect-only")
    print("+", " ".join(command), flush=True)
    return subprocess.run(command, cwd=REPO_ROOT).returncode


if __name__ == "__main__":
    raise SystemExit(main())
