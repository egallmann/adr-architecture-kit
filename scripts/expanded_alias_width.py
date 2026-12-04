"""Exact schema deltas for the v0.14 expanded-alias candidate."""

from copy import deepcopy
from typing import Any

MAXIMUM = "9007199254740991"
ALIAS_CASES = {
    "accepted": ["0001", "8999", "9000", "9999", "10000", MAXIMUM],
    "rejected": [
        "1",
        "0000",
        "00001",
        "01000",
        "1000a",
        "１０００",
        "١٠٠٠",
        "9007199254740992",
        "10000\n",
        "10000\r\n",
        "10000\r",
        "10000\u0085",
        "10000\u2028",
        "10000\u2029",
        "10000 ",
        "10000\t",
        " 10000",
        "10000\u00a0",
    ],
}
PATHS = {
    "normalized-entity.schema": (
        ("oneOf", 1, "properties", "alias_id", "pattern"),
        ("oneOf", 1, "properties", "declaring_adr", "properties", "alias_id", "pattern"),
    ),
    "relationship-record.schema": (("oneOf", 0, "properties", "alias_id", "pattern"),),
}
AUTHORING_ALIASES = {
    "adr-common.schema": tuple(
        ("definitions", name, "properties", "alias_id", "pattern")
        for name in (
            "normative_proposition",
            "gap",
            "capability",
            "boundary",
            "contract",
            "decision",
            "invariant",
            "interface",
            "component",
            "implementation_decision",
            "system",
            "system_boundary",
            "data_flow",
            "custom_entity",
            "custom_relationship",
        )
    ),
    "adr-logical.schema": (("properties", "alias_id", "pattern"),),
    "adr-physical-base.schema": (),
    "adr-physical-component.schema": (("properties", "alias_id", "pattern"),),
    "adr-physical-system.schema": (("properties", "alias_id", "pattern"),),
    "types.schema": (
        ("definitions", "adr_alias", "pattern"),
        ("definitions", "entity_alias", "pattern"),
    ),
}


def decimal_pattern() -> str:
    alternatives = [r"000[1-9]", r"00[1-9][0-9]", r"0[1-9][0-9]{2}", r"[1-9][0-9]{3,14}"]
    for index, char in enumerate(MAXIMUM):
        upper = int(char) - 1
        lower = 1 if not index else 0
        if upper >= lower:
            digit = str(lower) if lower == upper else f"[{lower}-{upper}]"
            trailing = len(MAXIMUM) - index - 1
            alternatives.append(
                MAXIMUM[:index] + digit + (f"[0-9]{{{trailing}}}" if trailing else "")
            )
    return "(?:" + "|".join([*alternatives, MAXIMUM]) + ")"


def widen_alias_pattern(value: str) -> str:
    if not value.endswith("[0-9]{4}$"):
        raise ValueError("The historical alias constraint differs from the qualified width delta")
    return value[:-9] + decimal_pattern() + "$"


def _widen_alias(node: dict[str, Any]) -> None:
    node["pattern"] = widen_alias_pattern(node["pattern"])
    # Python's `$` accepts before a final LF. Disallow every out-of-alphabet
    # character with a portable Draft-07 constraint on the same string.
    node["not"] = {"pattern": "[^A-Z0-9-]"}


def normalized_width_candidate(key: str, historical: dict[str, Any]) -> dict[str, Any]:
    data = deepcopy(historical)
    for selector in PATHS.get(key.rsplit("/", 1)[-1], ()):
        node: Any = data
        for step in selector[:-1]:
            node = node[step]
        _widen_alias(node)
    return data


def authoring_width_candidate(name: str, historical: dict[str, Any]) -> dict[str, Any]:
    data = deepcopy(historical)
    data["$id"] = data["$id"].replace("/authoring/v1.7/", "/authoring/v1.8/")
    if "schema_version" in data.get("properties", {}):
        data["properties"]["schema_version"]["const"] = "1.8"
    for selector in AUTHORING_ALIASES[name]:
        node: Any = data
        for step in selector[:-1]:
            node = node[step]
        _widen_alias(node)
    return data
