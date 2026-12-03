<!--
integrity_schema_version: 1
generated: deterministic_projection_v1
artifact_kind: rendered_adr_markdown
generator_id: adr-projection-markdown
generator_version: 3
hash_algorithm: sha256
source_hash: 42ccbc9ce70105bd07753aed5048f6461ab1efd4f8b2cb6c2f43b08836026abe
rendered_hash: 763ff6256abb9304c973104d9509ad8331b65a422e5e09c215355a04ed756a0e
-->

# ADR-L-0044: Curated Architectural Intent

## Identity / Status

**Type:** logical<br>
**Status:** proposed<br>
**Alias:** ADR-L-0044<br>
**Authoring contract:** authoring v1.5<br>
**Created:** 2026-12-02<br>
**Authors:** ADR-Kit design draft<br>

## Architecture at a Glance

| | |
| --- | --- |
| Logical authority | ADR-L-0044 |
| Status | proposed |
| Decisions | 4 |
| Invariants | 2 |


## Context

Consumers need inspectable, reusable architectural intent and a way to introduce it into their own authoring scope. Foundations teach architectural reasoning. Curated operational entries supply reusable engineering intent. Both use ordinary ADRs.
## Architectural Decisions

| Decision | Choice | Traceability |
| --- | --- | --- |
| DEC-0280 | Distribute one canonical curated corpus through the existing peer-host packages. | — |
| DEC-0281 | Prepare faithful imports as consumer-local proposed revisions with exact provenance. | — |
| DEC-0282 | Authorize bounded and repeatable initialization and installed-baseline restoration. | — |
| DEC-0283 | Use one optional capability-aware guide for retrieval and persistence. | — |

### DEC-0280 — Distribute one canonical curated corpus through the existing peer-host packages.

**Rationale**

Keep curated sources outside the producer's governing ADR corpus. Ship equivalent exact source bytes on both hosts. Support offline discovery, exact retrieval, and verbatim export by source-qualified identity. Index classification and named selections describe the corpus. The SDK is the primary capability surface. Ordinary ADR revision and lifecycle govern changes, and the installed package identifies the available baseline.

### DEC-0281 — Prepare faithful imports as consumer-local proposed revisions with exact provenance.

**Rationale**

Preserve root and unchanged constituent UUIDs and reconcile consumer-local aliases under the applicable allocation authority. Preserve canonical UUID relationships. Retain the exact source namespace, root UUID, revision, source digest and last emitted local digest. These facts support repeatable matching and drift detection without duplicating canonical identifiers or maintaining a separate source history. Local adoption resolves required references in the qualified consumer scope or reports missing dependencies before writing. Dependency adoption is explicit. The consumer's competent governance controls admission under existing authority.

### DEC-0282 — Authorize bounded and repeatable initialization and installed-baseline restoration.

**Rationale**

Check is read-only. Initialization creates only missing artifacts and preserves existing content. Upgrading the package changes available source only. Explicit restore affects only selected provenance-matched foundations. A changed previously accepted working copy may be replaced as proposed when the admitted bytes and their selection remain independently verifiable and unaffected by the apply. Otherwise return a detached candidate for the ordinary consumer workflow. Preserve valid local aliases and check the affected reference closure. Ambiguous identity or a dangling reference blocks writes. Revival of superseded or retired intent follows the consumer's existing revision governance.

### DEC-0283 — Use one optional capability-aware guide for retrieval and persistence.

**Rationale**

Apply existing orientation authority to the consumer scope and its actual host capabilities. Preserve the distinction between upstream source and local candidate or admitted intent. The curated YAML provides the primary conceptual context.





## Invariants

| Invariant | Requirement | Enforcement | Verification |
| --- | --- | --- | --- |
| INV-0331 | Each published curated entry MUST resolve to equivalent exact source bytes in both peer-host packages and allow… | MUST / test | automated |
| INV-0332 | A curated apply MUST preserve the independently selected admitted basis, UUID integrity, and the affected reference… | MUST / design | automated |

### INV-0331

**Statement**

Each published curated entry MUST resolve to equivalent exact source bytes in both peer-host packages and allow offline integrity verification.

**Scope:** curated distribution

**Enforcement:** MUST (test)
**Verification:** automated

**Rationale**

Source identity and exact content are required for repeatable retrieval and adoption.

**Upheld by decisions**
- Distribute one canonical curated corpus through the existing peer-host packages. (DEC-0280)

### INV-0332

**Statement**

A curated apply MUST preserve the independently selected admitted basis, UUID integrity, and the affected reference closure, and MUST apply only the validated, authorized write set as one recoverable change.

**Scope:** consumer curated adoption and restoration

**Enforcement:** MUST (design)
**Verification:** automated

**Rationale**

Candidate persistence must preserve authority, unrelated intent, and reference integrity during failures and retries.

**Upheld by decisions**
- Prepare faithful imports as consumer-local proposed revisions with exact provenance. (DEC-0281)
- Authorize bounded and repeatable initialization and installed-baseline restoration. (DEC-0282)







## Lifecycle / Related Architecture

**Related ADRs**
- [ADR-L-0007](ADR-L-0007-deterministic-documentation-projection.md)
- [ADR-L-0019](ADR-L-0019-canonical-entity-identity.md)
- [ADR-L-0029](ADR-L-0029-semantic-authoring-construction-and-candidate-authority.md)

**References**
- [ADR-L-0007](ADR-L-0007-deterministic-documentation-projection.md)
- [ADR-L-0019](ADR-L-0019-canonical-entity-identity.md)
- [ADR-L-0029](ADR-L-0029-semantic-authoring-construction-and-candidate-authority.md)






---

*Generated from ADR-L-0044 by ADR Architecture Kit (projection v3)*