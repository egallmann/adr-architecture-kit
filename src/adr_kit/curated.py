"""Read and export the installed, offline ADR-Kit curated corpus."""

from __future__ import annotations

import hashlib
import re
from importlib.resources import files
from pathlib import Path
from typing import TypedDict

import yaml


class CuratedEntry(TypedDict):
    id: str
    key: str
    title: str
    classification: str
    description: str
    filename: str
    digest: str
    source_schema: str


class CuratedCatalog(TypedDict):
    namespace: str
    entries: list[CuratedEntry]
    selections: dict[str, list[str]]


def list_curated_entries() -> CuratedCatalog:
    """Return named selections, the exact source schema, and each byte revision's digest."""
    payload: CuratedCatalog = yaml.safe_load(
        files("adr_kit").joinpath("curated_data", "catalog.yaml").read_text(encoding="utf-8")
    )
    return payload


def get_curated_source(namespace: str, identity: str) -> bytes:
    """Retrieve the verified original bytes by namespace and root UUID."""
    catalog = list_curated_entries()
    matches = [entry for entry in catalog["entries"] if entry["id"] == identity]
    if namespace != catalog["namespace"] or len(matches) != 1:
        raise KeyError(f"Unknown or ambiguous curated entry {namespace}/{identity}")
    entry = matches[0]
    filename = entry["filename"]
    if re.fullmatch(r"ADR-L-[0-9]+-[a-z0-9-]+\.yaml", filename) is None:
        raise ValueError("Invalid curated source filename")
    data = files("adr_kit").joinpath("curated_data", filename).read_bytes()
    if f"sha256:{hashlib.sha256(data).hexdigest()}" != entry["digest"]:
        raise ValueError(f"Curated source digest mismatch for {identity}")
    return data


def export_curated_source(namespace: str, identity: str, destination: Path) -> None:
    """Export verified source bytes to a new file."""
    data = get_curated_source(namespace, identity)
    with destination.open("xb") as output:
        output.write(data)
