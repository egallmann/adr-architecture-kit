"""Host access to the opt-in expanded-alias qualification build."""

from pathlib import Path
from typing import Any, Literal

from ..core.semantic_core import execute_semantic_core_request
from ._errors import OperationError

Operation = Literal[
    "validate_authoring",
    "construct_authoring_set",
    "compile_architecture",
    "open_repository",
    "prepare_curated_sources",
]
PROFILE = "expanded-alias-candidate"
_ARTIFACTS = ("index", "entities", "relationships", "unresolved")


def execute_expanded_alias_qualification(
    operation: Operation, authority: dict[str, Any], request: dict[str, Any]
) -> dict[str, Any]:
    """Delegate an exact, explicit qualification request to the installed core."""
    result = execute_semantic_core_request(
        {
            "core_contract_version": PROFILE,
            "operation": operation,
            "authority": authority,
            "request": request,
        }
    )
    if result.get("profile") != PROFILE:
        raise OperationError(
            "The installed core does not have the expanded-alias qualification route"
        )
    return result


def reopen_expanded_alias_qualification(
    directory: Path, authority: dict[str, Any], sources: list[dict[str, Any]]
) -> dict[str, Any]:
    """Load fixed repository artifacts byte for byte and delegate their verification."""
    names = (f"expanded-candidate-{name}.json" for name in _ARTIFACTS)
    return execute_expanded_alias_qualification(
        "open_repository",
        authority,
        {
            "artifacts": {name: (directory / name).read_bytes().decode("utf-8") for name in names},
            "sources": sources,
        },
    )
