<!--
integrity_schema_version: 1
generated: deterministic_projection_v1
artifact_kind: rendered_adr_markdown
generator_id: adr-projection-markdown
generator_version: 3
hash_algorithm: sha256
source_hash: fc2756b6dfa85d3fff9016fc6b439b3416b866e167c583a84b919d72ccf81123
rendered_hash: b894e93059b1947e4aefb9ce926a57bc470ba6864db2f7ac95416e5f39290baa
-->

# ADR-L-0017: Forward Authoring Ergonomics for Split Physical ADR Types

## Identity / Status

**Type:** logical<br>
**Status:** accepted<br>
**Alias:** ADR-L-0017<br>
**Authoring contract:** authoring v1.5<br>
**Created:** 2026-04-14<br>
**Authors:** erik.gallmann<br>
**Domains:** authoring, adr-taxonomy<br>
**Tags:** scaffolding, next-id, physical-types<br>

## Architecture at a Glance

| | |
| --- | --- |
| Logical authority | ADR-L-0017 |
| Status | accepted |
| Decisions | 3 |
| Invariants | 2 |


## Context

adr-architecture-kit now supports multiple physical ADR shapes:
legacy `ADR-P-*`, current `ADR-PS-*`, and current `ADR-PC-*`. Upstream
authoring workflows need structured scaffolds, schema discovery, and next-ID
allocation that reinforce the current split physical taxonomy without breaking
existing legacy parsing and validation.

If new ergonomics continue treating legacy `ADR-P-*` as a first-class
creation path, upstream tools will keep steering new authoring toward an
outdated taxonomy even while the repository supports more precise
physical-system and physical-component artifacts.
## Architectural Decisions

| Decision | Choice | Traceability |
| --- | --- | --- |
| DEC-0071 | Provide scaffold and schema-surface ergonomics for logical, physical-system, and physical-component ADRs only | — |
| DEC-0072 | Retain legacy ADR-P parsing and validation but exclude it from new creation ergonomics | — |
| DEC-0074 | Use the general numeric allocation sequence for split ADRs | — |

### DEC-0071 — Provide scaffold and schema-surface ergonomics for logical, physical-system, and physical-component ADRs only

**Rationale**

New authoring ergonomics should reinforce the forward taxonomy and expose
deterministic structured inputs for the ADR types the repository wants new
work to use.

**Consequences**

Positive:
- New workflows are nudged toward `ADR-L-*`, `ADR-PS-*`, and `ADR-PC-*`
- Scaffold and schema discovery stay aligned with the current generator surface

### DEC-0072 — Retain legacy ADR-P parsing and validation but exclude it from new creation ergonomics

**Rationale**

Existing repositories and tests still contain `ADR-P-*` artifacts, so
backward compatibility remains necessary. That compatibility does not
require adding new forward-authoring affordances for the legacy type.

**Consequences**

Positive:
- Existing legacy artifacts remain readable and validatable
- New ergonomic surfaces do not regress the taxonomy split

### DEC-0074 — Use the general numeric allocation sequence for split ADRs

**Rationale**

Apply ADR-L-0016 DEC-0075 to successor authoring for logical, physical-system and physical-component ADRs. Existing exceptional-band aliases remain valid under their applicable authority. Historical allocation retains its pinned behavior.





## Invariants

| Invariant | Requirement | Enforcement | Verification |
| --- | --- | --- | --- |
| INV-0068 | Forward authoring ergonomics in adr-architecture-kit MUST target logical, physical-system, and physical-component… | MUST / design | automated |
| INV-0070 | Successor allocation for supported split ADR types MUST follow the numeric progression and preservation rules of… | MUST / design | automated |

### INV-0068

**Statement**

Forward authoring ergonomics in adr-architecture-kit MUST target logical,
physical-system, and physical-component ADRs, while legacy `ADR-P-*`
support remains compatibility-only.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

The ergonomic surface must preserve the intended ADR taxonomy instead of
accidentally reopening the legacy flat physical path for new authoring.

### INV-0070

**Statement**

Successor allocation for supported split ADR types MUST follow the numeric progression and preservation rules of ADR-L-0016 INV-0071.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

The split ADR taxonomy has no separate successor allocation band.







## Lifecycle / Related Architecture

**Related ADRs**
- [ADR-L-0002](ADR-L-0002-multi-scope-adr-architecture-for-sub-module-development.md)
- [ADR-L-0016](ADR-L-0016-deterministic-corpus-query-and-authoring-orientation-apis.md)

**References**
- [ADR-L-0018](ADR-L-0018-schema-v1-2-and-normalized-semantic-foundation.md)
- [ADR-L-0016](ADR-L-0016-deterministic-corpus-query-and-authoring-orientation-apis.md)
- [ADR-L-0002](ADR-L-0002-multi-scope-adr-architecture-for-sub-module-development.md)
- [ADR-L-0026](ADR-L-0026-authoring-domain-contract-discovery-authority.md)
- [ADR-L-0027](ADR-L-0027-public-binding-construction-and-release-parity.md)
- [ADR-L-0029](ADR-L-0029-semantic-authoring-construction-and-candidate-authority.md)






---

*Generated from ADR-L-0017 by ADR Architecture Kit (projection v3)*