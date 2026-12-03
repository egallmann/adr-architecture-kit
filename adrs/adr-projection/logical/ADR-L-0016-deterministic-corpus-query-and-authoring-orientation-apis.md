<!--
integrity_schema_version: 1
generated: deterministic_projection_v1
artifact_kind: rendered_adr_markdown
generator_id: adr-projection-markdown
generator_version: 3
hash_algorithm: sha256
source_hash: 7edbdcd047d018b3e176a7097614fa61ac74565906ec326a11520ac7d3300162
rendered_hash: 42f6330875e089aeb474ac8191bb9eae08475cf9e7ccf6bc461f92a443dd3322
-->

# ADR-L-0016: Deterministic Corpus Query and Authoring Orientation APIs

## Identity / Status

**Type:** logical<br>
**Status:** accepted<br>
**Alias:** ADR-L-0016<br>
**Authoring contract:** authoring v1.5<br>
**Created:** 2026-04-14<br>
**Authors:** erik.gallmann<br>
**Domains:** repository, discovery, authoring<br>
**Tags:** repository-api, corpus-query, authoring-orientation<br>

## Architecture at a Glance

| | |
| --- | --- |
| Logical authority | ADR-L-0016 |
| Status | accepted |
| Decisions | 4 |
| Capabilities | 1 |
| Invariants | 2 |


## Context

Upstream authoring workflows need deterministic ways to inspect the compiled
corpus, orient themselves within a scope, and allocate governed human-facing
ADR aliases without reparsing registry YAML or hand-implementing directory
scans.

ArchitectureRepository already exposes typed entity and relationship access,
but forward authoring also needs a compact orientation summary,
first-class manifest/index accessors, explicit UUID and alias resolution, and
a supported helper for monotonic ADR alias allocation.

Under v1.3, those allocation helpers govern `alias_id` recognition surfaces;
they do not allocate or replace canonical UUID machine identity.
## Architectural Decisions

| Decision | Choice | Traceability |
| --- | --- | --- |
| DEC-0069 | Extend ArchitectureRepository with deterministic orientation helpers for UUID, alias_id, alias_ref, and URI lookup | — |
| DEC-0070 | Expose corpus summary and relationships through supported CLI commands | — |
| DEC-0073 | Reconcile forward numeric aliases per consumer-qualified family | — |
| DEC-0075 | Use one expandable numeric sequence per supported alias family | — |

### DEC-0069 — Extend ArchitectureRepository with deterministic orientation helpers for UUID, alias_id, alias_ref, and URI lookup

**Rationale**

Repository consumers use one in-process boundary for manifest/index/summary access, entity-reference lookup whose canonical result is UUID, explicit UUID/alias_id/alias_ref/URI resolve paths, alias inventory, and governed alias_id allocation for forward authoring.

**Consequences**

Positive:
- Upstream tools stop duplicating manifest and index loading logic
- Corpus orientation becomes one stable typed API instead of ad hoc YAML reads
- Alias-ID allocation stays scope-aware, deterministic, and monotonic

### DEC-0070 — Expose corpus summary and relationships through supported CLI commands

**Rationale**

Human and script consumers need stable CLI ergonomics that mirror the
repository boundary without treating raw registry files as the user-facing
interface.

**Consequences**

Positive:
- `adr entities summary` provides one deterministic orientation surface
- `adr entities relationships` exposes graph-level inspection without custom parsing
- CLI and Python APIs stay aligned around the same repository boundary

### DEC-0073 — Reconcile forward numeric aliases per consumer-qualified family

**Rationale**

Under the qualified successor, inventory is the default. Set the watermark to the greater of the valid retained watermark and highest valid observed alias. Honor deliberately advanced retained watermarks. An expressly selected observed policy uses the highest valid observed alias alone. Reconstruct an absent register from valid observed occupancy under either policy, using zero for an empty family. Issue the next positive value above the watermark. Report the selected policy and whether recovery relied on observed state alone. The register retains allocation watermarks. Recovery needs no historical traversal solely to restore missing state.

### DEC-0075 — Use one expandable numeric sequence per supported alias family

**Rationale**

Under the qualified successor, order numerically and render each positive value as ASCII decimal with minimum width four and only the leading zeros needed to reach that width. Reject new allocation above 9,007,199,254,740,991, the common exact integer bound for the peer hosts. Former exceptional bands have no special allocation treatment. Keep valid existing aliases, including former band values. Symbolic identifiers and canonical type and UUID rules remain independently governed. Released allocation and pinned historical schema and migration behavior remain fixed.


## Capabilities

### CAP-0045 — Deterministic Corpus Orientation Surface

Provide one supported API and CLI surface for manifest/index/summary access, UUID and alias lookup/resolve paths, alias inventory, and scope-local governed alias_id allocation.

**Acceptance criteria**
- Entity-reference lookup returns UUID as the canonical result
- Explicit UUID, alias_id, alias_ref, and URI resolve paths are available
- Numeric aliases advance according to the selected qualified allocation policy
- Alias allocation never replaces UUIDs or rewrites UUID references




## Invariants

| Invariant | Requirement | Enforcement | Verification |
| --- | --- | --- | --- |
| INV-0069 | Successor allocation MUST advance above the selected reconciled watermark and MUST NOT issue an alias already… | MUST / design | automated |
| INV-0071 | Successor allocation MUST progress across former numeric band boundaries without gap filling, compacting, or… | MUST / design | automated |

### INV-0069

**Statement**

Successor allocation MUST advance above the selected reconciled watermark and MUST NOT issue an alias already occupied in the qualified local scope. Inventory's historical non-reuse guarantee is bounded by valid retained information and observed ownership. Observed policy and recovery without a register do not guarantee non-reuse of deleted, unobservable aliases. Reconciliation MUST preserve UUIDs and UUID endpoints.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

The reachable evidence sets the strength of the historical guarantee.

### INV-0071

**Statement**

Successor allocation MUST progress across former numeric band boundaries without gap filling, compacting, or cosmetically renumbering valid aliases. It MUST preserve pinned historical allocation, schema and migration behavior.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

One sequence preserves stable identifiers while allowing growth past the former bands.







## Lifecycle / Related Architecture

**Related ADRs**
- [ADR-L-0013](ADR-L-0013-architecture-repository-boundary-and-normalized-semantic-model.md)
- [ADR-L-0017](ADR-L-0017-forward-authoring-ergonomics-for-split-physical-adr-types.md)

**References**
- [ADR-L-0013](ADR-L-0013-architecture-repository-boundary-and-normalized-semantic-model.md)
- [ADR-L-0017](ADR-L-0017-forward-authoring-ergonomics-for-split-physical-adr-types.md)






---

*Generated from ADR-L-0016 by ADR Architecture Kit (projection v3)*