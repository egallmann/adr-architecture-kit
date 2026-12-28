"""Read-only multi-provider resolution by architecture_namespace."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from types import MappingProxyType
from typing import Mapping, cast

import yaml
from yaml.events import AliasEvent
from yaml.nodes import MappingNode, Node, ScalarNode

from ..decorators import implements_adr
from ..identity import UUIDV7_PATTERN, derive_entity_uri, validate_uuidv7
from ..models.v2_0 import NormalizedEntityV2
from ..pathing import ensure_within_scope
from .architecture_repository import ArchitectureRegistryError, ArchitectureRepository


@dataclass(frozen=True, slots=True)
class ProviderSourceInputs:
    """Exact working bytes acquired before semantic source qualification."""

    architecture_namespace: str
    project_metadata: bytes
    documents: Mapping[str, bytes]


@dataclass(frozen=True, slots=True)
class ProviderBinding:
    """One workspace routing key bound to a loaded architecture repository."""

    workspace_key: str
    architecture_namespace: str
    project_root: Path
    repository: ArchitectureRepository

    def read_source_inputs(self) -> ProviderSourceInputs:
        """Read working sources while checking the previously opened namespace."""
        return _read_repository_source_inputs(self.project_root, self.architecture_namespace)

    @classmethod
    def _load(cls, key: str, root: Path) -> ProviderBinding:
        namespace = _load_architecture_namespace(root)
        repository = ArchitectureRepository(project_root=root)
        repository.load()
        index = repository.architecture_index
        if index is not None and index.architecture_namespace != namespace:
            raise ArchitectureRegistryError(
                "PROJECT.yaml and compiled architecture index disagree on architecture_namespace"
            )
        return cls(key, namespace, root, repository)


@implements_adr("ADR-L-0019", "ADR-L-0012")
class ProviderRegistry:
    """Read-only map of workspace keys â†’ repositories, indexed by namespace.

    Does not mutate provider data or absorb ste-kernel orchestration.
    """

    def __init__(self, bindings: tuple[ProviderBinding, ...]) -> None:
        if not bindings:
            raise ArchitectureRegistryError("Provider registry requires at least one provider")
        by_key: dict[str, ProviderBinding] = {}
        by_namespace: dict[str, ProviderBinding] = {}
        for binding in bindings:
            if binding.workspace_key in by_key:
                raise ArchitectureRegistryError(
                    f"Duplicate workspace routing key: {binding.workspace_key}"
                )
            if binding.architecture_namespace in by_namespace:
                raise ArchitectureRegistryError(
                    "Duplicate architecture_namespace across providers: "
                    f"{binding.architecture_namespace}"
                )
            by_key[binding.workspace_key] = binding
            by_namespace[binding.architecture_namespace] = binding
        self._by_key = by_key
        self._by_namespace = by_namespace
        self._bindings = bindings

    @classmethod
    def from_workspace_roots(
        cls,
        workspace_roots: Mapping[str, str | Path],
    ) -> ProviderRegistry:
        """Open repositories for each workspace key and index by PROJECT.yaml namespace."""

        bindings: list[ProviderBinding] = []
        for key in sorted(workspace_roots):
            root = Path(workspace_roots[key]).expanduser().resolve()
            bindings.append(ProviderBinding._load(key, root))
        return cls(tuple(bindings))

    @staticmethod
    def read_source_inputs(project_root: str | Path) -> ProviderSourceInputs:
        """Read original ADR sources from an explicit project root before compilation."""
        return _read_repository_source_inputs(project_root)

    def list_providers(self) -> tuple[ProviderBinding, ...]:
        """Return deterministic provider bindings."""

        return self._bindings

    def get_repository(self, workspace_key: str) -> ArchitectureRepository:
        """Return the repository for a workspace routing key."""

        binding = self._by_key.get(workspace_key)
        if binding is None:
            raise ArchitectureRegistryError(f"Unknown workspace routing key: {workspace_key}")
        return binding.repository

    def get_repository_by_namespace(self, architecture_namespace: str) -> ArchitectureRepository:
        """Return the repository for a provider architecture_namespace."""

        binding = self._by_namespace.get(architecture_namespace)
        if binding is None:
            raise ArchitectureRegistryError(
                f"Unknown architecture_namespace: {architecture_namespace}"
            )
        return binding.repository

    def resolve_entity(
        self,
        architecture_namespace: str,
        uuid: str,
    ) -> NormalizedEntityV2:
        """Resolve (namespace, UUID) through the owning provider repository."""

        validate_uuidv7(uuid)
        repository = self.get_repository_by_namespace(architecture_namespace)
        entity = repository.find_entity_by_uuid(uuid)
        if entity is None:
            raise ArchitectureRegistryError(
                f"Entity not found for namespace={architecture_namespace!r} uuid={uuid}"
            )
        expected_uri = derive_entity_uri(architecture_namespace, uuid)
        if entity.uri != expected_uri:
            raise ArchitectureRegistryError(
                f"Provider URI mismatch for {uuid}: expected {expected_uri}, got {entity.uri}"
            )
        return cast(NormalizedEntityV2, entity)

    def resolve_uri(self, uri: str) -> NormalizedEntityV2:
        """Resolve an adr:// URI by provider namespace ownership."""

        namespace, uuid = _parse_entity_uri(uri)
        return self.resolve_entity(namespace, uuid)


def _read_repository_source_inputs(
    project_root: str | Path, expected_namespace: str | None = None
) -> ProviderSourceInputs:
    root = Path(project_root).expanduser().resolve(strict=True)
    project_path = _require_literal_path(root, root / "PROJECT.yaml")
    metadata, architecture = _read_architecture_metadata(project_path)
    namespace = _architecture_namespace(architecture, project_path)
    if expected_namespace is not None and namespace != expected_namespace:
        raise ArchitectureRegistryError("Working source namespace differs from the opened provider")

    directory = architecture.get("adr_directory", "adrs")
    if not isinstance(directory, str):
        raise ArchitectureRegistryError("Invalid provider adr_directory")
    parts = directory.rstrip("/").split("/")
    if any(part in ("", ".", "..") or "\\" in part or ":" in part for part in parts):
        raise ArchitectureRegistryError(
            "Provider adr_directory must be a relative source directory"
        )

    adr_root = _require_literal_path(root, root.joinpath(*parts))
    documents: dict[str, bytes] = {}
    for kind in ("logical", "physical", "physical-system", "physical-component"):
        source_dir = _require_literal_path(root, adr_root / kind)
        try:
            paths = [path for path in source_dir.iterdir() if path.name.endswith(".yaml")]
        except FileNotFoundError:
            continue
        for path in paths:
            source = _require_literal_path(root, path)
            if not source.is_file():
                raise ArchitectureRegistryError(f"Provider source is not a regular file: {path}")
            documents[source.relative_to(root).as_posix()] = source.read_bytes()
    return ProviderSourceInputs(
        namespace, metadata, MappingProxyType(dict(sorted(documents.items())))
    )


def _require_literal_path(root: Path, path: Path) -> Path:
    try:
        resolved = ensure_within_scope(root, path)
    except (ValueError, OSError, RuntimeError) as exc:
        raise ArchitectureRegistryError(
            f"Provider source path must stay in its scope: {path}"
        ) from exc
    if resolved.as_posix() != path.as_posix():
        raise ArchitectureRegistryError(
            f"Provider source path must have one literal locator: {path}"
        )
    return resolved


_YAML_STRING = "tag:yaml.org,2002:str"
_YAML_MAPPING = "tag:yaml.org,2002:map"
_SCOPE_ERROR = "Ambiguous PROJECT.yaml architecture scope"


class _ProjectScopeLoader(yaml.SafeLoader):
    def compose_node(self, parent: Node | None, index: Node | int | None) -> Node:
        # Retain an alias marker before PyYAML replaces it with the anchor's node.
        alias = self.check_event(AliasEvent)
        # Older PyYAML type stubs only listed a numeric sequence index.
        node = super().compose_node(parent, cast(int, index))
        assert node is not None
        return ScalarNode("!alias", "") if alias else node


def _literal_mapping(node: Node | None) -> Mapping[str, Node]:
    if not isinstance(node, MappingNode) or node.tag != _YAML_MAPPING:
        raise ArchitectureRegistryError(_SCOPE_ERROR)
    entries: dict[str, Node] = {}
    for key, value in node.value:
        if (
            not isinstance(key, ScalarNode)
            or key.tag != _YAML_STRING
            or key.value == "<<"
            or key.value in entries
        ):
            raise ArchitectureRegistryError(_SCOPE_ERROR)
        entries[key.value] = value
    return entries


def _read_architecture_metadata(project_path: Path) -> tuple[bytes, Mapping[str, str]]:
    if not project_path.is_file():
        raise ArchitectureRegistryError(
            f"PROJECT.yaml missing for provider root: {project_path.parent}"
        )
    try:
        raw = project_path.read_bytes()
        document = yaml.compose(raw.decode("utf-8"), Loader=_ProjectScopeLoader)
    except (OSError, UnicodeError, yaml.YAMLError) as exc:
        raise ArchitectureRegistryError(_SCOPE_ERROR) from exc
    architecture = _literal_mapping(document).get("architecture_documentation")
    if architecture is None:
        return raw, {}
    scope: dict[str, str] = {}
    for key, value in _literal_mapping(architecture).items():
        if key not in ("architecture_namespace", "adr_directory"):
            continue
        if not isinstance(value, ScalarNode) or value.tag != _YAML_STRING:
            raise ArchitectureRegistryError(_SCOPE_ERROR)
        scope[key] = value.value
    return raw, scope


def _load_architecture_namespace(project_root: Path) -> str:
    project_path = project_root / "PROJECT.yaml"
    _, architecture = _read_architecture_metadata(project_path)
    return _architecture_namespace(architecture, project_path)


def _architecture_namespace(architecture: Mapping[str, str], project_path: Path) -> str:
    namespace = architecture.get("architecture_namespace")
    if not isinstance(namespace, str) or not namespace:
        raise ArchitectureRegistryError(
            f"PROJECT.yaml missing architecture_documentation.architecture_namespace: {project_path}"
        )
    return namespace


_URI_PATTERN_PREFIX = "adr://"


def _parse_entity_uri(uri: str) -> tuple[str, str]:
    if not isinstance(uri, str) or not uri.startswith(_URI_PATTERN_PREFIX):
        raise ArchitectureRegistryError(f"Not an adr:// entity URI: {uri!r}")
    remainder = uri[len(_URI_PATTERN_PREFIX) :]
    marker = "/entities/"
    if marker not in remainder:
        raise ArchitectureRegistryError(f"Not an adr:// entity URI: {uri!r}")
    namespace, uuid = remainder.split(marker, 1)
    if not namespace or not UUIDV7_PATTERN.match(uuid):
        raise ArchitectureRegistryError(f"Not an adr:// entity URI: {uri!r}")
    return namespace, uuid
