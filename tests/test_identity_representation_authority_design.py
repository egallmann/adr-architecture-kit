"""Check the accepted recipe impact against historical catalog authority."""

from __future__ import annotations

from collections import Counter
from pathlib import Path
from typing import Any

import pytest
import yaml

from adr_kit.semantic_contract import validate_semantic_resource_closure, verify_semantic_contract
from scripts.candidate_contract_assets import historical_resource
from tests.candidate_authority_source import (
    get_semantic_contract_for_qualification as get_semantic_contract,
    load_semantic_resource_for_qualification as load_semantic_resource,
)
from adr_kit.validators.adr_validator import ADRValidator

ROOT = Path(__file__).resolve().parents[1]
ADR = ROOT / "adrs/logical/ADR-L-0039-forward-identity-representation-recipes.yaml"
CATALOG = "architecture-interpretation/1.4/required-output-derivations"
CODES = {
    "/alias_ref": "alias_ref_recipe",
    "/uri": "uri_recipe",
    "/created_at": "created_at_encoding",
}


def document() -> dict[str, Any]:
    return yaml.safe_load(ADR.read_text(encoding="utf-8"))


def test_accepted_recipe_authority_has_governed_metadata() -> None:
    adr = document()
    result = ADRValidator(project_root=ROOT).validate_file(ADR, mode="complete")
    assert result.valid, result.errors
    assert adr["status"] == "accepted"
    assert adr["governance"]["approved_by"].strip()
    assert adr["governance"]["approved_date"]


def test_complete_static_impact_is_not_instance_coverage() -> None:
    decision = next(d for d in document()["decisions"] if d["alias_id"] == "DEC-9021")
    rows = yaml.safe_load(decision["rationale"].split("```yaml\n", 1)[1].split("```", 1)[0])
    catalog = load_semantic_resource(CATALOG)
    source_types = {entry["semantic_type"]: entry for entry in catalog["types"]}
    assert Counter(row["semantic_type"] for row in rows) == dict.fromkeys(source_types, 1)
    assert len(rows) == 27
    for row in rows:
        source = source_types[row["semantic_type"]]
        assert row["output_branch"] == source["output_branch"]
        assert row["source_schema"] == source["source_schema"]
        expected = [
            {
                "destination": output["destination"],
                "blocked_code": output["blocked"]["code"],
                "destination_schema": output["destination_schema"],
            }
            for output in source["outputs"]
            if output["destination"] in CODES
        ]
        assert row["affected_destinations"] == expected
        assert row["root_permission"] == "not_granted_by_recipe"
        prerequisites = set(row["instance_prerequisites"])
        if expected:
            assert {
                "sealed_source_and_exact_source_schema",
                "established_canonical_uuidv7",
                "unique_unit_and_producer_applicability",
                "qualified_interpretation_provider_context",
            } <= prerequisites
        else:
            assert not prerequisites
        if row["semantic_type"] == "entity/system":
            assert "shared_identity_producer_competition_remains_BLOCKED" in prerequisites
        elif row["semantic_type"] == "entity/extension":
            assert {
                "exact_CEC_selection_not_registry_invention",
                "custom_lifecycle_remains_BLOCKED",
            } <= prerequisites
        elif row["semantic_type"] == "entity/normative_proposition":
            assert "lifecycle_prohibited" in prerequisites
    assert Counter(row["output_branch"] for row in rows) == {
        "regular": 17,
        "normative-proposition": 1,
        "canonical-relationship": 1,
        "compatibility-relationship": 6,
        "proposition-owned-value": 1,
        "owner-local-value": 1,
    }
    assert Counter(
        d["blocked_code"] for row in rows for d in row["affected_destinations"]
    ) == dict.fromkeys(CODES.values(), 18)


@pytest.mark.parametrize(
    ("family", "version", "fingerprint", "count"),
    [
        (
            "architecture-interpretation",
            "1.4",
            "5c338d24961946d7f7d4350d5bfbbfb9e3882c56c8be09ba4d242169163acdd7",
            60,
        ),
        (
            "authoring-construction",
            "1.4",
            "19e267c5c77477a594414168bde9f733b1b9e547c06fc6836ad09392a248ea6d",
            108,
        ),
    ],
)
def test_exact_historical_authorities_remain_qualified(
    family: str, version: str, fingerprint: str, count: int
) -> None:
    definition = get_semantic_contract(family, version)
    assert definition.semantic_contract_fingerprint == "scf:v1:sha256:" + fingerprint
    assert verify_semantic_contract(definition).success
    resources = [
        {
            "canonicalResourceKey": member.canonical_resource_key,
            "content": historical_resource(ROOT, member.canonical_resource_key),
        }
        for member in definition.resource_manifest
    ]
    assert len(resources) == count
    assert validate_semantic_resource_closure(definition, resources).closure_valid
    if family == "architecture-interpretation":
        catalog = load_semantic_resource(CATALOG)
        assert Counter(o["status"] for t in catalog["types"] for o in t["outputs"]) == {
            "QUALIFIED": 186,
            "BLOCKED": 269,
        }
        assert len(catalog["blockers"]) == 14
