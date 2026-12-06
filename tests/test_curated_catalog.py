import json
from pathlib import Path
from uuid import UUID

import pytest
import yaml
from jsonschema import Draft7Validator
from referencing import Registry, Resource

from adr_kit.curated import export_curated_source, get_curated_source, list_curated_entries


@pytest.mark.fast
def test_curated_catalog_validates_and_exports_exact_sources(tmp_path: Path) -> None:
    root = Path(__file__).resolve().parents[1]
    directory = root / "src/adr_kit/curated_data"
    schemas = [
        json.loads(path.read_text(encoding="utf-8"))
        for path in (root / "schema/authoring/v1.7").glob("*.schema.json")
    ]
    registry = Registry().with_resources(
        (schema["$id"], Resource.from_contents(schema)) for schema in schemas
    )
    logical = next(
        schema for schema in schemas if schema["$id"].endswith("/adr-logical.schema.json")
    )
    validator = Draft7Validator(logical, registry=registry)
    catalog = list_curated_entries()
    entries = catalog["entries"]
    assert [entry["classification"] for entry in entries] == ["foundation"] * 4 + [
        "operational"
    ] * 4
    assert sorted(entry["filename"] for entry in entries) == sorted(
        path.name for path in directory.glob("ADR-*.yaml")
    )

    identities = {}
    references = []
    for entry in entries:
        path = directory / entry["filename"]
        data = get_curated_source(catalog["namespace"], entry["id"])
        assert data == path.read_bytes()
        document = yaml.safe_load(data)
        validator.validate(document)
        assert document["status"] == "proposed"
        assert (document["id"], document["alias_name"], document["title"]) == (
            entry["id"],
            entry["key"],
            entry["title"],
        )
        assert entry["description"].strip()
        references.extend((identity, "adr") for identity in document.get("related_adrs", []))
        groups = [
            ("adr", [document]),
            ("decision", document.get("decisions", [])),
            ("invariant", document.get("invariants", [])),
            ("np", document.get("normative_propositions", [])),
        ]
        for kind, members in groups:
            for member in members:
                assert UUID(member["id"]).version == 7 and member["id"] not in identities
                identities[member["id"]] = kind
                references.extend(
                    (identity, "decision") for identity in member.get("upheld_by_decisions", [])
                )
    assert all(identities.get(identity) == kind for identity, kind in references)
    entry = entries[0]
    output = tmp_path / "detached.yaml"
    export_curated_source(catalog["namespace"], entry["id"], output)
    with pytest.raises(FileExistsError):
        export_curated_source(catalog["namespace"], entry["id"], output)
    assert output.read_bytes() == get_curated_source(catalog["namespace"], entry["id"])
    with pytest.raises(KeyError):
        get_curated_source("another-namespace", entry["id"])
