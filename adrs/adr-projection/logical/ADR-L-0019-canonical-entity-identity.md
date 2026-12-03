<!--
integrity_schema_version: 1
generated: deterministic_projection_v1
artifact_kind: rendered_adr_markdown
generator_id: adr-projection-markdown
generator_version: 3
hash_algorithm: sha256
source_hash: daaf1ffa1216a8b7bf222fad65d33cc0a51bf9509f8298adaf54466582d257d4
rendered_hash: 195d0e5b8b6d45807bc74e53552e108ae1b08ea0d6c832008abd100e2e3eba02
-->

# ADR-L-0019: Canonical Entity Identity

## Identity / Status

**Type:** logical<br>
**Status:** accepted<br>
**Alias:** ADR-L-0019<br>
**Authoring contract:** authoring v1.5<br>
**Created:** 2026-08-09<br>
**Modified:** 2026-09-05<br>
**Authors:** erik.gallmann<br>

## Architecture at a Glance

| | |
| --- | --- |
| Logical authority | ADR-L-0019 |
| Status | accepted |
| Decisions | 19 |
| Invariants | 18 |


## Context

Earlier ADR Kit work established federation, repository boundaries, schema
v1.2, and a normalized semantic foundation, but canonical identity still
depended on human-oriented, type-prefixed identifiers in roles that also
served machine references, relationship endpoints, and federation. That
coupling made recognition, identity, location, and routing harder to evolve
independently and left alias changes or repository concerns too close to
canonical machine semantics.

Schema v1.3 separates those concerns. Durable architecture entities receive
immutable UUIDv7 canonical machine identities, while existing type-prefixed
identifiers and stable mnemonic names remain governed human-recognition
surfaces. Canonical authored references and relationship endpoints use UUIDs;
aliases do not determine identity or retarget relationships. Provider
authority is represented by architecture_namespace, while workspace
registration remains a local routing concern. Logical entity URIs are derived
resolver keys rather than identity or storage locations.

This ADR establishes the identity-bearing entity boundary and the associated
rules for entity typing, alias semantics, canonical references, relationship
identity, namespace and federation behavior, collision handling, identity
time, migration, semantic parity, and compatibility. It provides the
architectural identity contract required for the provisional v1.3 authoring
line and normalized model 2.0 without coupling canonical identity to
presentation, repository paths, workspace registration, or derived output.

This ADR establishes authority only. Implementation of schema v1.3 and
normalized model 2.0, migration of the existing corpus, and later
transactional-authoring semantics are subsequent embodiment and migration
work.
## Architectural Decisions

| Decision | Choice | Traceability |
| --- | --- | --- |
| DEC-0089 | Every admitted v1.3 identity-bearing record has an authored lowercase RFC 9562 UUIDv7 in `id` before projection | — |
| DEC-0090 | Every normalized identity-bearing entity materializes `entity_type` | — |
| DEC-0091 | Migration preserves the existing type-prefixed identifier as repository-local governed `alias_id` | — |
| DEC-0092 | Every identity-bearing record authors a stable-by-default recognition mnemonic `alias_name` matching `^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$` at 3–96 characters | — |
| DEC-0093 | Keep alias_ref derived and non-authoritative | — |
| DEC-0094 | V1.3 adds no universal authored `title` | — |
| DEC-0095 | Canonical authored entity references contain UUIDs only | — |
| DEC-0096 | V1.3 relationship endpoints are UUIDs | — |
| DEC-0097 | Admit UUID identity only for independently addressable durable entity kinds | — |
| DEC-0098 | V1.3 derives required normalized URI `adr://<architecture_namespace>/entities/<uuid>` as a stable logical entity-resolution key | — |
| DEC-0099 | UUIDv7 mint time begins the v1.3 identity record and is decoded at millisecond precision into derived RFC 3339 UTC `created_at` when needed | — |
| DEC-0100 | Defer canonical entity-level updated_at to transactional authoring | — |
| DEC-0101 | External v1.3 references use provider-authoritative namespace, UUID, kind, and `sha256:<64 lowercase hexadecimal>` fingerprint | — |
| DEC-0102 | Distinct entities claiming one UUID fail closed as integrity corruption | — |
| DEC-0103 | Migration preflights before minting and records a complete authoritative identity map | — |
| DEC-0104 | Migration preserves alias_id and proposes alias_name deterministically from canonical fields | — |
| DEC-0105 | Migration semantic parity requires one-to-one admitted-entity mapping | — |
| DEC-0106 | Keep v1.0 as the stable backward-compatible compatibility line, v1.2 migratable, and v1.3 as a separate provisional authoring line | — |
| DEC-0107 | architecture_namespace is stable provider authority; workspace keys are local routing only | — |

### DEC-0089 — Every admitted v1.3 identity-bearing record has an authored lowercase RFC 9562 UUIDv7 in `id` before projection

**Rationale**

Every admitted v1.3 identity-bearing record has an authored lowercase RFC 9562 UUIDv7 in `id` before projection; that UUID is immutable canonical machine identity, encodes neither type nor location, and its ordering is not alias-ownership authority.

### DEC-0090 — Every normalized identity-bearing entity materializes `entity_type`

**Rationale**

Every normalized identity-bearing entity materializes `entity_type`; polymorphic authored records author it when context is insufficient, monomorphic schema position remains canonical type authority without duplicate authoring, consumers never infer authoritative type from `alias_id`, and ADR documents retain `adr_type` as their subtype discriminator while projecting normalized `entity_type: adr`.

### DEC-0091 — Migration preserves the existing type-prefixed identifier as repository-local governed `alias_id`

**Rationale**

Migration preserves existing repository-local governed aliases and its pinned rules for history and reviewed remaps. Admitted aliases are unique and stable by default. A change to a valid admitted alias requires recorded review. An authorized successor apply enables mechanical repair by default and permits a repair-disabled apply. It may repair missing or malformed aliases, or reallocate an unadmitted claimant under DEC-0102, when qualified evidence establishes a unique disposition. Record repairs in the write set and preserve valid admitted owners and the exact admitted revision. A changed working revision gains no admission from the repair.

### DEC-0092 — Every identity-bearing record authors a stable-by-default recognition mnemonic `alias_name` matching `^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$` at 3–96 characters

**Rationale**

Every identity-bearing record authors a stable-by-default recognition mnemonic `alias_name` matching `^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$` at 3–96 characters; UUID-shaped values fail hard syntax, parsing validates without silent normalization, generators may propose deterministic normalized values, exact entity-type repetition and the versioned reserved generic set including `decision`, `system`, `repository`, and `identity` fail validation, broader semantic fitness is non-mutating lint, presentation changes do not rename it automatically, and no validator or LLM may rename it or treat it as architectural meaning.

### DEC-0093 — Keep alias_ref derived and non-authoritative

**Rationale**

`alias_ref` is derived as `alias_id + ":" + alias_name`, may appear only in normalized or human-facing derived output, is never canonical authored authority, and is never a relationship, foreign-key, authority, or canonical-lookup input.

### DEC-0094 — V1.3 adds no universal authored `title`

**Rationale**

V1.3 adds no universal authored `title`; each entity type retains its existing canonical presentation field, normalized models may derive a common presentation value, and presentation edits do not automatically rename `alias_name`.

### DEC-0095 — Canonical authored entity references contain UUIDs only

**Rationale**

Canonical authored entity references contain UUIDs only; field context or registry resolution supplies type, aliases are resolved only for human presentation, 1.0/1.2 implementation-attribution translation, and reports; v1.5 attribution claims identify targets by UUID; alias reassignment never rewrites canonical references, retargets relationships, or retargets semantic attribution claims.

### DEC-0096 — V1.3 relationship endpoints are UUIDs

**Rationale**

V1.3 relationship endpoints are UUIDs; `relationship_id` is recomputed from relationship type, source UUID, and target UUID, while content-derived `assertion_id` hashes those values plus exactly one canonical source-owner UUID and `source_pointer_or_empty`; validation and migration preflight fail on ambiguous ownership, display text, aliases, paths, and collection order are excluded, and Phase 3 retains multi-source replacement and stale-assertion lifecycle.

### DEC-0097 — Admit UUID identity only for independently addressable durable entity kinds

**Rationale**

Intrinsic UUID identity is admitted only for independently addressable durable canonical ADRs, decisions, capabilities, invariants, boundaries, contracts, components, interfaces, implementation decisions, and systems; physical-system authoring gains exactly one authored system identity record preserving its `SYS-*` alias, while topology records, system-boundary records, constraints, NFRs, gaps, integrations, data flows, evidence expectations, external bindings, unresolved records, relationship assertions, and other derived-only records remain non-admitted; topology IDs remain stable local structural handles until later explicit ontology promotion, and preflight resolves multiple occurrences of one semantic invariant to exactly one canonical identity-bearing definition rather than minting one UUID per occurrence.

### DEC-0098 — V1.3 derives required normalized URI `adr://<architecture_namespace>/entities/<uuid>` as a stable logical entity-resolution key

**Rationale**

V1.3 derives required normalized URI `adr://<architecture_namespace>/entities/<uuid>` as a stable logical entity-resolution key; it is neither authored, identity, a network location, nor a fetch protocol, and `ArchitectureRepository` resolves it provider-authoritatively without binding identity to paths, storage, or workspace routing.

### DEC-0099 — UUIDv7 mint time begins the v1.3 identity record and is decoded at millisecond precision into derived RFC 3339 UTC `created_at` when needed

**Rationale**

UUIDv7 mint time begins the v1.3 identity record and is decoded at millisecond precision into derived RFC 3339 UTC `created_at` when needed; canonical records do not author a duplicate timestamp, and migration does not infer pre-v1.3 creation time from Git.

### DEC-0100 — Defer canonical entity-level updated_at to transactional authoring

**Rationale**

V1.3 does not add canonical entity-level `updated_at` or repository-history freshness; trustworthy update time is deferred to transactional-authoring governance with mutation, base-revision, and history semantics, without weakening existing provenance, ADR `modified_date`, migration timestamps, report fingerprints, or identity stability under regeneration.

This decision records deferral only; it does not activate updated_at freshness constraints in v1.3.

### DEC-0101 — External v1.3 references use provider-authoritative namespace, UUID, kind, and `sha256:<64 lowercase hexadecimal>` fingerprint

**Rationale**

External v1.3 references use provider-authoritative namespace, UUID, kind, and `sha256:<64 lowercase hexadecimal>` fingerprint; the fingerprint is SHA-256 over the provider's complete schema-normalized canonical identity-bearing entity record serialized with RFC 8785 JCS while preserving authored array order and excluding derived `alias_ref`, derived logical URI, projection metadata, and containing-document fields outside the entity record; it is a consistency guard, not identity, and migration rewrites only with an authoritative alias-to-UUID map and the same v1.3 fingerprint contract, otherwise failing or reporting a blocker; machine identity is `(architecture_namespace, UUID)` and human qualification is derived.

### DEC-0102 — Distinct entities claiming one UUID fail closed as integrity corruption

**Rationale**

Distinct entities claiming the same canonical identity within its namespace are an integrity failure. For a local alias conflict, preserve a demonstrable admitted incumbent and reallocate the unadmitted claimant only when repair is authorized and the disposition is unique. Otherwise report the ownership conflict for review under INV-0091. Keep separate namespaces distinct. Apply ADR-L-0016's historical non-reuse guarantee for the selected allocation policy. Preserve UUIDs and UUID endpoints. Read-only checks and released validation never persist repairs.

### DEC-0103 — Migration preflights before minting and records a complete authoritative identity map

**Rationale**

Migration preflights before minting and records a complete authoritative map from authority namespace, repository-relative path, structural pointer, legacy alias, final alias, and entity type to minted UUID; an abandoned unapplied rerun may mint differently, but migration is dry-run-first, inspectable, atomic across its canonical write set, fully validated after apply, and never silently remints recorded v1.3 identities or infers semantic alias ownership.

### DEC-0104 — Migration preserves alias_id and proposes alias_name deterministically from canonical fields

**Rationale**

Migration preserves `alias_id` and proposes `alias_name` deterministically from explicit canonical name, canonical presentation, canonical short description, or explicit review in that order; narrative guessing and generic, rejected, colliding, or normalization-conflicting proposals enter a classified review queue.

### DEC-0105 — Migration semantic parity requires one-to-one admitted-entity mapping

**Rationale**

Migration semantic parity requires one-to-one admitted-entity mapping; preservation of `alias_id`, type, presentation, status/lifecycle, and other non-identity canonical fields except reviewed changes; relationship-multiset equivalence after UUID substitution; no retargeting or new dangling or ambiguous references; unchanged unresolved semantics except reviewed resolutions; changes only to versioned identity, provenance, fingerprints, and regenerated byte representations; and documented authored-system treatment; counts alone are insufficient.

### DEC-0106 — Keep v1.0 as the stable backward-compatible compatibility line, v1.2 migratable, and v1.3 as a separate provisional authoring line

**Rationale**

V1.0 remains the stable backward-compatible and readable compatibility line, v1.2 remains readable and migratable, v1.3 is a separate provisional authoring line, readers continue loading normalized 1.1 bundles, and UUID identity advances v1.3 normalized semantics to model 2.0 with UUID IDs/endpoints, explicit UUID/alias lookups, a bounded deprecated unique-alias lookup shim through 0.4.x, versioned outputs, and no removal before 0.5.0 plus a separate release decision.

### DEC-0107 — architecture_namespace is stable provider authority; workspace keys are local routing only

**Rationale**

`architecture_namespace` is stable provider authority for external identity and logical URI derivation, while a workspace repository key is only local registration/routing; registration resolves the key to the provider namespace, renaming or moving workspace registration never mutates provider UUIDs or namespace, and federation remains provider-authoritative and read-only.





## Invariants

| Invariant | Requirement | Enforcement | Verification |
| --- | --- | --- | --- |
| INV-0094 | Every admitted v1.3 entity's canonical machine identity is a lowercase RFC 9562 UUIDv7. | MUST / design | automated |
| INV-0009 | A canonical entity UUID is immutable for the entity's lifetime. | MUST / design | automated |
| INV-0010 | `alias_id`, `alias_name`, and derived `alias_ref` are human-recognition surfaces, not canonical machine identity. | MUST / design | automated |
| INV-0011 | Canonical authored entity references and normalized relationship endpoints use UUIDs. | MUST / design | automated |
| INV-0012 | An authorized alias change does not change canonical UUID identity. | MUST / design | automated |
| INV-0013 | An alias change never rewrites canonical UUID references or normalized UUID relationship endpoints; only derived… | MUST / design | automated |
| INV-0062 | The derived logical URI is a resolver key and is not entity identity. | MUST / design | automated |
| INV-0063 | Every normalized identity-bearing entity exposes explicit type; a polymorphic authored record authors type when… | MUST / design | automated |
| INV-0084 | `alias_ref` is always derived from `alias_id` and `alias_name` and is never canonical authored data. | MUST / design | automated |
| INV-0085 | `alias_name` provides recognition metadata and never defines or substitutes for architectural meaning. | MUST / design | automated |
| INV-0086 | Derived `created_at` denotes the beginning of the v1.3 identity record at UUIDv7 mint time, not historical… | MUST / design | automated |
| INV-0087 | Derived `created_at` is decoded from the UUIDv7 Unix-millisecond timestamp, leaving no separately authored value to… | MUST / design | automated |
| INV-0088 | The constraint that canonical `updated_at` cannot precede `created_at` is deferred with canonical `updated_at` to… | MAY / design | manual |
| INV-0089 | Regenerating derived artifacts never mutates canonical identity or v1.3 identity time semantics. | MUST / design | automated |
| INV-0090 | Two semantically distinct records claiming one UUID fail closed; ADR Kit does not choose a keeper or mint a… | MUST / design | automated |
| INV-0091 | A duplicate local `alias_id` across distinct UUIDs is a governed allocation conflict; without an admitted incumbent… | MUST / design | automated |
| INV-0092 | Alias recovery or reallocation never replaces an already valid canonical UUID. | MUST / design | automated |
| INV-0093 | Alias recovery or reallocation never rewrites canonical UUID relationship endpoints. | MUST / design | automated |

### INV-0094

**Statement**

Every admitted v1.3 entity's canonical machine identity is a lowercase RFC 9562 UUIDv7.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0009

**Statement**

A canonical entity UUID is immutable for the entity's lifetime.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0010

**Statement**

`alias_id`, `alias_name`, and derived `alias_ref` are human-recognition surfaces, not canonical machine identity.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0011

**Statement**

Canonical authored entity references and normalized relationship endpoints use UUIDs.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0012

**Statement**

An authorized alias change does not change canonical UUID identity.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0013

**Statement**

An alias change never rewrites canonical UUID references or normalized UUID relationship endpoints; only derived alias presentation regenerates.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0062

**Statement**

The derived logical URI is a resolver key and is not entity identity.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0063

**Statement**

Every normalized identity-bearing entity exposes explicit type; a polymorphic authored record authors type when enclosing context is insufficient, while monomorphic authored schema position remains canonical type authority and `alias_id` alone never determines type.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0084

**Statement**

`alias_ref` is always derived from `alias_id` and `alias_name` and is never canonical authored data.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0085

**Statement**

`alias_name` provides recognition metadata and never defines or substitutes for architectural meaning.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0086

**Statement**

Derived `created_at` denotes the beginning of the v1.3 identity record at UUIDv7 mint time, not historical architecture creation time.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0087

**Statement**

Derived `created_at` is decoded from the UUIDv7 Unix-millisecond timestamp, leaving no separately authored value to reconcile.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0088

**Statement**

The constraint that canonical `updated_at` cannot precede `created_at` is deferred with canonical `updated_at` to transactional-authoring governance and is not a v1.3 identity invariant.

**Scope:** global

**Enforcement:** MAY (design)
**Verification:** manual

**Rationale**

Disposition: deferred. This child records that the updated_at ordering constraint is not an active v1.3 identity invariant.

### INV-0089

**Statement**

Regenerating derived artifacts never mutates canonical identity or v1.3 identity time semantics.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0090

**Statement**

Two semantically distinct records claiming one UUID fail closed; ADR Kit does not choose a keeper or mint a replacement automatically.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0091

**Statement**

A duplicate local `alias_id` across distinct UUIDs is a governed allocation conflict; without an admitted incumbent it fails admission pending reviewed allocation, while cross-namespace overlap is not a collision.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0092

**Statement**

Alias recovery or reallocation never replaces an already valid canonical UUID.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.

### INV-0093

**Statement**

Alias recovery or reallocation never rewrites canonical UUID relationship endpoints.

**Scope:** global

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Promoted from Design Journal outcome.







## Lifecycle / Related Architecture

**References**
- [ADR-L-0020](ADR-L-0020-semantic-implementation-attribution-and-cross-layer-architecture-relationships.md)
- [ADR-L-0022](ADR-L-0022-universal-uuidv7-entity-identity.md)
- [ADR-L-0023](ADR-L-0023-consumer-semantic-extension-contract.md)
- [ADR-L-0024](ADR-L-0024-cross-language-consumer-bindings-and-typescript-distribution.md)
- [ADR-L-0026](ADR-L-0026-authoring-domain-contract-discovery-authority.md)
- [ADR-L-0027](ADR-L-0027-public-binding-construction-and-release-parity.md)
- [ADR-L-0028](ADR-L-0028-normative-semantic-authority-and-materialization-foundation.md)
- [ADR-L-0029](ADR-L-0029-semantic-authoring-construction-and-candidate-authority.md)
- [ADR-L-0033](ADR-L-0033-governed-candidate-binding-for-authoring-construction.md)
- [ADR-L-0034](ADR-L-0034-detached-normalized-semantic-equivalence-for-authoring-construction.md)
- [ADR-L-0039](ADR-L-0039-forward-identity-representation-recipes.md)
- [ADR-L-0044](ADR-L-0044-curated-architectural-intent.md)


## Architecture Relationships

| Neighbor | Relationship | Exact Path |
| --- | --- | --- |
| [ADR-L-0039 — Forward Identity Representation Recipes](ADR-L-0039-forward-identity-representation-recipes.md) | refines | `DEC-9017 -[:refines]-> DEC-0099` |



## Known Gaps

### GAP-0019: Canonical entity-level updated_at and updated_at>=created_at invariant remain deferred with transactional authoring

**Context:** Classification: deferred gap. D-12/I-13 are recorded as deferred children and must not be treated as active v1.3 identity constraints.
**Impact:** medium
**Blocking:** false


## Notes

Promoted from Design Journal via adr_kit.api promotion provider.


---

*Generated from ADR-L-0019 by ADR Architecture Kit (projection v3)*