"""Audit accepted System authority shape without claiming provider evidence."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import yaml

from tests.candidate_authority_source import (
    load_semantic_resource_for_qualification as load_semantic_resource,
)
from adr_kit.validators.adr_validator import ADRValidator

ROOT = Path(__file__).resolve().parents[1]
ADR = ROOT / "adrs/logical/ADR-L-0041-qualified-shared-system-scope-and-producer-evidence.yaml"


def document() -> dict[str, Any]:
    return yaml.safe_load(ADR.read_text(encoding="utf-8"))


def policy() -> dict[str, Any]:
    decision = next(d for d in document()["decisions"] if d["alias_id"] == "DEC-9032")
    rationale = decision["rationale"]
    return yaml.safe_load(rationale.split("```yaml\n", 1)[1].split("```", 1)[0])


def test_accepted_system_scope_authority_has_governed_metadata() -> None:
    adr = document()
    result = ADRValidator(project_root=ROOT).validate_file(ADR, mode="complete")
    assert result.valid, result.errors
    assert adr["status"] == "accepted"
    assert adr["governance"]["approved_by"].strip()
    assert adr["governance"]["approved_date"]


def test_scope_design_requires_independent_complete_enumeration_and_reuse_only() -> None:
    p = policy()
    assert p["boundary"] == "reuse_only_no_unit_creation"
    assert p["scope"] == {
        "owner": "independently_authorized_namespace_provider",
        "extent": "entire_authoritative_architecture_source_collection_for_namespace",
        "snapshot": "immutable_complete_content_addressed_object_graph",
        "root_authority": "independently_authenticated_provider_publication_binding",
        "enumeration": "independent_exhaustive_expansion_of_every_committed_child_edge",
        "claims": "all_selected_system_definition_occurrences_including_native_fragments",
        "filters": "none_by_status_path_alias_uuid_or_requested_selection",
        "partial_or_unavailable": "Unavailable",
    }
    assert p["unit"]["identity"] == ["architecture_namespace", "canonical_uuidv7"]
    assert p["unit"]["establishment"] == "preexisting_owning_provider_canonical_unit_binding"
    assert p["unit"]["designation"] == "exactly_one_provider_authorized_defining_source_occurrence"
    assert p["unit"]["creation_during_qualification"] is False
    assert p["unit"]["election"] is False
    assert p["reuse"]["second_unit_or_owner"] is False
    assert (
        p["reuse"]["comparison"] == "all_governed_semantic_values_and_applicable_contextual_facts"
    )
    assert set(p["evidence_bindings"]) == {
        "provider_namespace_and_scope_authorization",
        "authenticated_snapshot_root_and_revision",
        "complete_source_object_membership",
        "original_bytes_digests_and_source_schema_identities",
        "preexisting_typed_unit_and_authorized_defining_occurrence",
        "all_descriptor_claims_and_literal_declaring_context",
        "exact_nm_ai_acc_definitions_resources_and_scfs",
    }


def test_actual_inherited_containment_context_and_candidate_prerequisites() -> None:
    p = policy()
    ownership = load_semantic_resource(p["reuse"]["ownership_resource"])
    row = next(r for r in ownership["rows"] if r["rule_id"] == p["reuse"]["ownership_rule"])
    assert row["shared_system_descriptor"] == p["reuse"]["rule"]
    assert row["source_instance_pattern"] == "/system" == p["unit"]["defining_pointer"]
    assert row["child_semantic_type"] == p["unit"]["semantic_type"]
    assert row["ownership_schema_path"][0]["schema_pointer"] == "/properties/system"
    schema = load_semantic_resource(row["source_schema"]["canonical_resource_key"])
    assert "system" in schema["required"]
    child = load_semantic_resource(row["child_schema"]["canonical_resource_key"])
    assert child["definitions"]["system"]["type"] == "object"
    context = load_semantic_resource("architecture-interpretation/1.3/detached-context")
    assert context["provider_kind"] == "adr-kit-detached-candidate"


def test_forward_scope_outcomes_are_explicit() -> None:
    outcomes = policy()["outcomes"]
    assert outcomes == {
        "unique_qualified_definition": "eligible_for_bounded_execution",
        "compatible_additional_descriptor": "reuse_existing_unit_only",
        "conflicting_canonical_values": "Rejected",
        "conflicting_lifecycle_or_context": "Rejected",
        "competing_authorized_definitions": "Rejected",
        "missing_or_stale_scope": "Unavailable",
        "unqualified_existing_unit": "Unavailable",
        "distinct_canonical_uuids": "distinct_units",
        "partial_or_unsupported_provider": "Unavailable",
        "forged_or_substituted_evidence": "Rejected",
        "stale_result_against_changed_qualified_snapshot": "Rejected",
    }


def test_provider_inventory_and_minimal_request_basis_are_distinct_obligations() -> None:
    # These are accepted requirements for a future membership and completeness verifier.
    s = policy()["source_sets"]
    assert s == {
        "provider_inventory": "complete_authenticated_P_independent_of_request_selection",
        "selected_existing": "E_is_a_qualified_subset_of_P_not_required_equal_P",
        "request_basis": "B_is_operation_selected_minimal_nonoverlapping_roots_not_all_P",
        "existing_member_checks": [
            "source_identity",
            "schema_and_selector",
            "snapshot_revision",
            "exact_original_bytes",
        ],
        "unselected_system_claims": "account_in_complete_P_even_when_outside_B",
        "new_candidates": "C_is_sealed_detached_source_not_prior_provider_membership",
        "new_candidate_comparison": "Unavailable_without_selected_candidate_to_provider_authority_and_evidence",
        "implicit_publication_or_overlay": False,
    }
    adr32 = yaml.safe_load(
        next((ROOT / "adrs/logical").glob("ADR-L-0032-*.yaml")).read_text(encoding="utf-8")
    )
    assert adr32["id"] in document()["related_adrs"]


def test_actual_context_equality_prevents_cross_adr_descriptor_coalescence() -> None:
    p = policy()
    ownership = load_semantic_resource(p["reuse"]["ownership_resource"])
    row = next(r for r in ownership["rows"] if r["rule_id"] == p["reuse"]["ownership_rule"])
    schema = load_semantic_resource(row["source_schema"]["canonical_resource_key"])
    assert "system" in schema["required"]
    assert schema["properties"]["system"]["$ref"].endswith("#/definitions/system")
    assert "items" not in schema["properties"]["system"]
    assert schema["additionalProperties"] is False
    assert row["declaring_adr_identity_selector"] == "/id"
    fact = load_semantic_resource("architecture-interpretation/1.3/contextual-facts")["facts"][0]
    keys = fact["semantic_equality_fields"]
    assert "declaring_adr_id" in keys
    # Hypothetical equality counterexample only: these do not assert live authority,
    # complete scope, an established unit or a successful execution receipt.
    a = {
        "declaring_adr_id": "00000000-0000-7000-8000-000000000001",
        "declaring_adr_semantic_type": row["declaring_adr_semantic_type"],
        "status_semantic_field_key": row["status_semantic_field_key"],
        "ownership_rule.rule_id": row["rule_id"],
    }
    unselected_b = {**a, "declaring_adr_id": "00000000-0000-7000-8000-000000000002"}
    assert tuple(a[k] for k in keys) != tuple(unselected_b[k] for k in keys)
    assert (
        p["source_sets"]["unselected_system_claims"] == "account_in_complete_P_even_when_outside_B"
    )
    assert p["outcomes"]["conflicting_lifecycle_or_context"] == "Rejected"
    assert p["outcomes"]["unqualified_existing_unit"] == "Unavailable"


def test_positive_reference_reuse_is_not_a_second_descriptor_definition() -> None:
    reachability = policy()["reuse"]["reachability"]
    assert reachability == {
        "descriptor_shape": "one_required_direct_system_object_per_physical_system_ADR",
        "distinct_declaring_ADRs_equal_context": False,
        "positive_case": "repeat_reference_or_reverification_same_qualified_unit_no_new_definition",
        "duplicate_definitions_permitted": False,
        "cross_ADR_capability": "human_decision_if_required_not_admitted_here",
    }
    assert policy()["reuse"]["second_unit_or_owner"] is False


def test_authority_shape_does_not_claim_provider_or_rust_implementation() -> None:
    assert policy()["execution_prerequisites"] == [
        "accepted_decision_and_independently_qualified_candidate_authority",
        "implemented_authenticated_complete_provider_snapshot_capability",
        "independently_qualified_prior_System_unit_and_defining_producer",
        "implemented_private_scope_unit_and_output_verifiers",
        "selected_candidate_to_provider_comparison_when_new_candidate_claims_are_involved",
    ]
