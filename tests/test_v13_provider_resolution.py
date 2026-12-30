"""R8 â€” provider registry namespace/URI resolution tests."""

from __future__ import annotations

import json
from datetime import datetime, timezone
from pathlib import Path

import pytest
import yaml

from adr_kit.api import RepositoryError, open_provider_registry
from adr_kit.identity import (
    derive_alias_ref,
    derive_entity_uri,
    entity_fingerprint,
    uuidv7_created_at,
)
from adr_kit.repository import ArchitectureRegistryError, ProviderRegistry

UUID_A = "019109a0-b1c2-7def-8a00-112233445566"
UUID_B = "019109a0-c3d4-7e56-8b00-ffeeddccbbaa"


def _entity(namespace: str, uuid: str, alias_id: str, alias_name: str) -> dict[str, object]:
    return {
        "id": uuid,
        "alias_id": alias_id,
        "alias_name": alias_name,
        "alias_ref": derive_alias_ref(alias_id, alias_name),
        "entity_type": "capability",
        "name": alias_name,
        "summary": alias_name,
        "uri": derive_entity_uri(namespace, uuid),
        "created_at": uuidv7_created_at(uuid),
        "entity_fingerprint": entity_fingerprint(
            {
                "id": uuid,
                "alias_id": alias_id,
                "alias_name": alias_name,
                "entity_type": "capability",
                "name": alias_name,
            }
        ),
        "lifecycle_stage": "active",
        "canonical_source": {
            "source_type": "test",
            "source_ref": alias_id,
            "artifact_path": "adrs/logical/test.yaml",
        },
        "source_refs": [],
        "metadata": {},
        "relationships": {},
        "completeness": {"status": "complete", "missing_fields": []},
        "provenance": {
            "source_type": "test",
            "source_ref": "test",
            "extraction_phase": "test",
            "classification": "explicit",
            "generator": "test",
        },
    }


def _write_provider(root: Path, *, namespace: str, entities: list[dict[str, object]]) -> None:
    root.mkdir(parents=True, exist_ok=True)
    (root / "PROJECT.yaml").write_text(
        "\n".join(
            [
                'schema_version: "1.0"',
                "type: project_metadata",
                "project:",
                f'  name: "{namespace}"',
                "architecture_documentation:",
                '  adr_directory: "adrs/"',
                f'  architecture_namespace: "{namespace}"',
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    index_dir = root / "adrs" / "index"
    index_dir.mkdir(parents=True, exist_ok=True)
    now = datetime(2026, 1, 1, tzinfo=timezone.utc).isoformat().replace("+00:00", "Z")

    def dump(path: Path, payload_entities: list[dict[str, object]]) -> None:
        path.write_text(
            yaml.safe_dump(
                {
                    "schema_version": "2.0",
                    "type": "normalized_entity_registry",
                    "entities": payload_entities,
                },
                sort_keys=False,
            ),
            encoding="utf-8",
        )

    dump(index_dir / "entity-registry.yaml", entities)
    for name in (
        "component-registry.yaml",
        "capability-registry.yaml",
        "decision-registry.yaml",
        "invariant-registry.yaml",
        "system-registry.yaml",
    ):
        subset = [e for e in entities if e["entity_type"] == name.split("-", 1)[0]]
        if name.startswith("capability"):
            subset = [e for e in entities if e["entity_type"] == "capability"]
        elif name.startswith("component"):
            subset = [e for e in entities if e["entity_type"] == "component"]
        elif name.startswith("decision"):
            subset = [e for e in entities if e["entity_type"] == "decision"]
        elif name.startswith("invariant"):
            subset = [e for e in entities if e["entity_type"] == "invariant"]
        elif name.startswith("system"):
            subset = [e for e in entities if e["entity_type"] == "system"]
        dump(index_dir / name, subset)

    (index_dir / "relationship-registry.yaml").write_text(
        yaml.safe_dump(
            {"schema_version": "2.0", "type": "relationship_registry", "relationships": []},
            sort_keys=False,
        ),
        encoding="utf-8",
    )
    (index_dir / "unresolved-registry.yaml").write_text(
        yaml.safe_dump(
            {"schema_version": "2.0", "type": "unresolved_registry", "unresolved": []},
            sort_keys=False,
        ),
        encoding="utf-8",
    )
    (index_dir / "architecture-index.yaml").write_text(
        yaml.safe_dump(
            {
                "schema_version": "1.1",
                "type": "architecture_index",
                "architecture_namespace": namespace,
                "generated_at": now,
                "generator": "test",
                "entity_registry_path": "adrs/index/entity-registry.yaml",
                "relationship_registry_path": "adrs/index/relationship-registry.yaml",
                "unresolved_registry_path": "adrs/index/unresolved-registry.yaml",
                "decision_registry_path": "adrs/index/decision-registry.yaml",
                "capability_registry_path": "adrs/index/capability-registry.yaml",
                "invariant_registry_path": "adrs/index/invariant-registry.yaml",
                "component_registry_path": "adrs/index/component-registry.yaml",
                "system_registry_path": "adrs/index/system-registry.yaml",
                "validation_summary": {
                    "hard_failures": 0,
                    "warnings": 0,
                    "unresolved_entries": 0,
                },
                "source_coverage": {
                    "logical_adrs": 0,
                    "physical_adrs": 0,
                    "physical_system_adrs": 0,
                    "physical_component_adrs": 0,
                    "standalone_invariants": 0,
                },
            },
            sort_keys=False,
        ),
        encoding="utf-8",
    )


def test_provider_registry_routes_by_architecture_namespace(tmp_path: Path) -> None:
    left = tmp_path / "left"
    right = tmp_path / "right"
    _write_provider(
        left,
        namespace="ns-left",
        entities=[_entity("ns-left", UUID_A, "CAP-LEFT", "left-cap")],
    )
    _write_provider(
        right,
        namespace="ns-right",
        entities=[_entity("ns-right", UUID_B, "CAP-RIGHT", "right-cap")],
    )

    registry = ProviderRegistry.from_workspace_roots({"left": left, "right": right})

    assert registry.resolve_entity("ns-left", UUID_A).alias_id == "CAP-LEFT"
    assert registry.resolve_entity("ns-right", UUID_B).alias_id == "CAP-RIGHT"
    assert registry.resolve_uri(derive_entity_uri("ns-left", UUID_A)).id == UUID_A


def test_provider_registry_rejects_duplicate_namespaces(tmp_path: Path) -> None:
    left = tmp_path / "left"
    right = tmp_path / "right"
    _write_provider(
        left, namespace="same-ns", entities=[_entity("same-ns", UUID_A, "CAP-A", "alpha")]
    )
    _write_provider(
        right, namespace="same-ns", entities=[_entity("same-ns", UUID_B, "CAP-B", "bravo")]
    )

    with pytest.raises(ArchitectureRegistryError, match="Duplicate architecture_namespace"):
        ProviderRegistry.from_workspace_roots({"left": left, "right": right})


def test_provider_registry_rejects_wrong_namespace_uri(tmp_path: Path) -> None:
    root = tmp_path / "only"
    _write_provider(root, namespace="ns-a", entities=[_entity("ns-a", UUID_A, "CAP-A", "alpha")])
    registry = ProviderRegistry.from_workspace_roots({"only": root})

    with pytest.raises(ArchitectureRegistryError, match="Unknown architecture_namespace"):
        registry.resolve_uri(derive_entity_uri("ns-other", UUID_A))


def test_public_provider_registry_rejects_inconsistent_namespaces(tmp_path: Path) -> None:
    root = tmp_path / "provider"
    _write_provider(
        root,
        namespace="fixture",
        entities=[_entity("fixture", UUID_A, "CAP-0001", "example-capability")],
    )
    assert (
        open_provider_registry({"fixture": root}).list_providers()[0].architecture_namespace
        == "fixture"
    )
    project = root / "PROJECT.yaml"
    project.write_text(
        project.read_text(encoding="utf-8").replace(
            'architecture_namespace: "fixture"', 'architecture_namespace: "mismatch"'
        ),
        encoding="utf-8",
    )
    with pytest.raises(RepositoryError) as error:
        open_provider_registry({"fixture": root})
    assert "compiled architecture index disagree" in str(error.value.__cause__)


def test_public_provider_reads_exact_bounded_source_inputs(tmp_path: Path) -> None:
    root = tmp_path / "provider"
    _write_provider(
        root,
        namespace="fixture",
        entities=[_entity("fixture", UUID_A, "CAP-0001", "example-capability")],
    )
    project = root / "PROJECT.yaml"
    metadata = (
        b"# layout\r\narchitecture_documentation:\r\n"
        b"  architecture_namespace: fixture\r\n  adr_directory: records/\r\n"
    )
    project.write_bytes(metadata)
    logical = root / "records" / "logical"
    logical.mkdir(parents=True)
    authored = b"# authored comment\r\nadr_type: logical\r\ntitle: 'Preserve my bytes'\r\n"
    (logical / "ADR-L-0002.yaml").write_bytes(authored)
    (logical / "ADR-L-0001.yaml").write_bytes(b"---\n{}\n")
    (root / "records" / "derived.yaml").write_bytes(b"not an ADR source\n")
    binding = open_provider_registry({"fixture": root}).list_providers()[0]
    first = binding.read_source_inputs()
    assert first.architecture_namespace == "fixture"
    assert first.project_metadata == metadata
    assert list(first.documents) == [
        "records/logical/ADR-L-0001.yaml",
        "records/logical/ADR-L-0002.yaml",
    ]
    assert first.documents["records/logical/ADR-L-0002.yaml"] == authored
    assert binding.read_source_inputs() == first
    (logical / "ADR-L-0002.yaml").write_bytes(authored + b"# external edit\n")
    assert binding.read_source_inputs().documents["records/logical/ADR-L-0002.yaml"] != authored
    assert first.documents["records/logical/ADR-L-0002.yaml"] == authored
    directory_source = logical / "ADR-L-0003.yaml"
    directory_source.mkdir()
    with pytest.raises((ArchitectureRegistryError, OSError)):
        binding.read_source_inputs()
    directory_source.rmdir()
    project.write_bytes(metadata.replace(b"records/", b"../outside/"))
    with pytest.raises(ArchitectureRegistryError, match="relative source directory"):
        binding.read_source_inputs()
    project.write_bytes(metadata.replace(b"fixture", b"other"))
    with pytest.raises(ArchitectureRegistryError, match="namespace differs"):
        binding.read_source_inputs()


def test_public_provider_rejects_ambiguous_project_scope(tmp_path: Path) -> None:
    root = tmp_path / "provider"
    _write_provider(
        root,
        namespace="fixture",
        entities=[_entity("fixture", UUID_A, "CAP-0001", "example-capability")],
    )
    binding = open_provider_registry({"fixture": root}).list_providers()[0]
    cases = json.loads(
        (Path(__file__).parent / "fixtures/provider-project-scope-ambiguity.json").read_bytes()
    )
    for metadata in cases.values():
        (root / "PROJECT.yaml").write_text(metadata, encoding="utf-8")
        with pytest.raises(RepositoryError) as error:
            open_provider_registry({"fixture": root})
        assert "Ambiguous PROJECT.yaml architecture scope" in str(error.value.__cause__)
        with pytest.raises(ArchitectureRegistryError, match="Ambiguous PROJECT.yaml"):
            binding.read_source_inputs()


def test_acquire_inputs_before_a_repository_has_any_compiled_artifacts(tmp_path: Path) -> None:
    project = b"architecture_documentation: {architecture_namespace: fixture}\r\n"
    (tmp_path / "PROJECT.yaml").write_bytes(project)
    initial = ProviderRegistry.read_source_inputs(tmp_path)
    assert initial.architecture_namespace == "fixture"
    assert initial.project_metadata == project
    assert not initial.documents

    logical = tmp_path / "adrs" / "logical"
    logical.mkdir(parents=True)
    raw = b"# source under repair\r\nalias_id: ADR-L-1\r\n"
    (logical / "ADR-L-repair.yaml").write_bytes(raw)
    assert ProviderRegistry.read_source_inputs(tmp_path).documents == {
        "adrs/logical/ADR-L-repair.yaml": raw
    }
    assert not (tmp_path / "adrs" / "index").exists()
