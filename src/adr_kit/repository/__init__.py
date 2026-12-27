"""Repository access for architecture discovery artifacts."""

from .architecture_repository import (
    ArchitectureRegistryError,
    ArchitectureRepository,
    ContractBundleView,
    EntityAliasRecord,
)
from .provider_registry import (
    ProviderBinding,
    ProviderRegistry,
    ProviderSourceInputs,
    read_repository_source_inputs,
)

__all__ = [
    "ArchitectureRegistryError",
    "ArchitectureRepository",
    "ContractBundleView",
    "EntityAliasRecord",
    "ProviderBinding",
    "ProviderRegistry",
    "ProviderSourceInputs",
    "read_repository_source_inputs",
]
