# `@system-of-thought/adr-kit`

The official TypeScript/Node binding for ADR-Kit. Node and Python are peer
hosts over common semantic authority; this package is not a wrapper around a
Python runtime. The package is ESM-only and requires Node 20 or newer.

## Install

```bash
npm install @system-of-thought/adr-kit
```

## Validate a repository

The Node host reads a local project containing `PROJECT.yaml` and `adrs/`, then
returns immutable result data and diagnostics.

```js
import { capabilities } from "@system-of-thought/adr-kit";
import { validateArchitecture } from "@system-of-thought/adr-kit/node/governance";

const projectRoot = process.argv[2] ?? process.cwd();
console.log(capabilities());

const result = await validateArchitecture({
  project_root: projectRoot,
  mode: "complete",
  cross_references: true,
});
for (const diagnostic of result.diagnostics) {
  console.log(diagnostic.severity, diagnostic.code, diagnostic.message);
}
process.exitCode = result.success ? 0 : 1;
```

Other filesystem-backed Node operations are exposed from explicit entry points:

```ts
import { openRepository } from "@system-of-thought/adr-kit/node";
import { validateContract, validateProjectMetadata } from "@system-of-thought/adr-kit/node/governance";
import { materializeArchitecture } from "@system-of-thought/adr-kit/node/materialization";
import { buildEmbodimentLinkage } from "@system-of-thought/adr-kit/node/linkage";
```

## Discover capabilities and authoring contracts

Ask the installed package for its exact current surface:

```ts
import { capabilities } from "@system-of-thought/adr-kit";
import { describeContract, listTypes } from "@system-of-thought/adr-kit/authoring";

const manifest = capabilities();
console.log(manifest.package_version);
console.log(manifest.host_operations);
console.log(manifest.supported_authoring_domain_versions);
console.log(manifest.authoring_capabilities);

const contract = describeContract("1.0");
const entities = listTypes("1.0", "entity");
console.log(contract.definedCapabilities);
console.log(entities.types.map((item) => item.key));
```

ADC 1.0 discovery is descriptive and exact: it lists and describes the
contract's types and policies. It does not construct, compose, mutate, allocate
identity, persist, or write repositories. ACC 1.0 construction is available
through the Node entry point as a detached, read-only candidate operation; its
version is independent of ADR persistence-schema versions.

## Browse and export curated ADRs offline

The Node SDK includes the `foundations` and `operational` selections. Each
entry identifies its source namespace, root UUID, description, and content
digest through the catalog.

```ts
import {
  exportCuratedSource,
  getCuratedSource,
  listCuratedEntries,
} from "@system-of-thought/adr-kit/node/curated";

const catalog = await listCuratedEntries();
const [entryId] = catalog.selections.foundations ?? [];
if (!entryId) throw new Error("The foundations selection is empty");
const source = await getCuratedSource(catalog.namespace, entryId);
await exportCuratedSource(catalog.namespace, entryId, "foundation.yaml");
```

Retrieval returns the verified original YAML as a `Uint8Array`. Export writes
those bytes to a new file and rejects an existing destination with `EEXIST`.
Use your consumer repository's own adoption and approval process for exported ADRs.

## Construct detached authoring candidates

Pass the exact ACC 1.0 payload and qualified basis supplied by the consumer.
The returned result is complete governed output and does not persist files.

```ts
import { constructAuthoringSet } from "@system-of-thought/adr-kit/node";

const result = await constructAuthoringSet({
  contract_family: "authoring_construction",
  contract_version: "1.0",
  operation: "construct_authoring_set",
  request: accRequest,
  basis: qualifiedBasis,
});
console.log(result.outcome);
for (const diagnostic of result.diagnostics) console.log(diagnostic.severity, diagnostic.code);
console.log(result.candidate_artifacts); // detached candidate bytes; no files are written
```

Use `validateAuthoring` with the same request shape and
`operation: "validate_authoring"` for validation. Rejected, unavailable, and
unresolved outcomes are returned values; host/protocol failures are exceptions.

## Browser-safe versus Node entry points

The root, `model`, `schemas`, `validation`, and `authoring` entry points are
browser-safe and framework-neutral. They do not access the filesystem, network,
repository state, or Node-only loaders.

The `node`, `node/governance`, `node/linkage`, `node/materialization`, and
`node/semantic-contract` entry points are explicitly Node-only. Browser-safe
TypeScript is a deliberately constrained execution profile, not a third peer
filesystem host. Use `capabilities().browser_operations` and
`capabilities().node_entrypoints` for the installed qualification.

## Semantic contracts and exact materialization

The binding exposes the same semantic-contract families and canonical operations
as the Python public seam. It also exposes qualified architecture materialization
through `materializeArchitecture`. Materialization requires an exact semantic
contract-set identity and a sealed, caller-supplied source basis; it does not
resolve current pointers or infer source meaning. Results are normalized-model
outputs or bounded rejection/unavailable outcomes. `architecture-materialization@1.0`
remains the current/default profile for authoring 1.5 and 1.6. The qualified
`architecture-materialization@1.1` successor is available only by explicitly
selecting that profile, the retained successor SCS
`scs:v1:sha256:2cf903fe80c50b97443645369b28443c7fa186ed758e2e22d7ce758ccb0d6020`,
and a sealed authoring 1.7 source basis; it routes through semantic-core
protocol 1.3. No latest/current successor is selected implicitly.

Shared semantic-core execution is an implementation detail below these public
seams. The package includes its self-contained WASM artifact; consumers do not
need Rust, serde, Wasmtime, or compiler knowledge to use the supported APIs.

## Qualification from this directory

```bash
npm run typecheck
npm test
npm run browser:check
npm run pack:check
```

The build packages canonical schema mirrors and the semantic-core artifact. The
Node package version follows the Python release lineage. Unsupported contract
versions fail explicitly, and overlapping Python/Node capabilities are checked
through the repository's conformance tests.
