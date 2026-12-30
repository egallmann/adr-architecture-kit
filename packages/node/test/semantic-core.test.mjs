import test from "node:test";
import assert from "node:assert/strict";
import { mkdir, mkdtemp, readFile, rmdir, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { resolve } from "node:path";
import { executeSemanticCoreRequest, openProviderRegistry, validateArchitectureFacts, validateArchitectureReferences, validateContract, validateProjectMetadata } from "../dist/node/core.js";
import { calculateSemanticContractFingerprint, canonicalizeSemanticJson, composeSemanticContractSet, getSemanticContract, listSemanticContracts, loadSemanticResource, validateSemanticResourceClosure, verifySemanticContract } from "../dist/node/semantic-contract.js";
import { validateArchitecture } from "../dist/node/architecture.js";
import { fixtureRepository } from "./fixture-repository.mjs";
import { capabilities } from "../dist/index.js";

const vectorPath = resolve("../../contracts/semantic-core/v1.0/vectors/contract-validation.json");
const metadataVectorPath = resolve("../../contracts/semantic-core/v1.0/vectors/project-metadata-validation.json");
const linkageVectorPath = resolve("../../contracts/semantic-core/v1.0/vectors/embodiment-linkage.json");
const repositoryVectorPath = resolve("../../contracts/semantic-core/v1.0/vectors/repository-validation.json");
const artifactVectorPath = resolve("../../contracts/semantic-core/v1.0/vectors/generated-artifact-classification.json");
const referenceVectorPath = resolve("../../contracts/semantic-core/v1.0/vectors/architecture-reference-validation.json");
const architectureVectorPath = resolve("../../contracts/semantic-core/v1.0/vectors/architecture-validation.json");
const capabilityContractPath = resolve("../../contracts/compatibility/host-capabilities.json");
const semanticContractVectorPath = resolve("../../contracts/semantic-core/v1.0/vectors/semantic-contract.json");

test("Node binding compiles once and isolates concurrent requests in fresh instances", async () => {
  const originalModule = WebAssembly.Module;
  const originalInstance = WebAssembly.Instance;
  let moduleCompilations = 0;
  const instances = [];

  Object.defineProperty(WebAssembly, "Module", {
    configurable: true,
    writable: true,
    value: function CountingModule(bytes) {
      moduleCompilations += 1;
      return new originalModule(bytes);
    },
  });
  Object.defineProperty(WebAssembly, "Instance", {
    configurable: true,
    writable: true,
    value: function FreshInstance(module, imports) {
      const instance = new originalInstance(module, imports);
      instances.push(instance);
      return instance;
    },
  });

  try {
    const requests = [
      {
        core_contract_version: "9.0",
        operation: "validate_contract",
        profile: "greenfield",
        entity_registry: { entities: [] },
      },
      {
        core_contract_version: "1.0",
        operation: "validate_project_metadata",
        project_metadata: null,
      },
    ];
    const interleaved = Array.from({ length: 12 }, (_, index) => requests[index % requests.length]);
    const results = await Promise.all(interleaved.map(executeSemanticCoreRequest));

    assert.equal(moduleCompilations, 1);
    assert.equal(instances.length, interleaved.length);
    assert.equal(new Set(instances).size, interleaved.length);
    assert.notDeepEqual(results[0], results[1]);
    for (let index = 0; index < results.length; index += 1) {
      assert.deepEqual(results[index], results[index % requests.length]);
    }
  } finally {
    Object.defineProperty(WebAssembly, "Module", {
      configurable: true,
      writable: true,
      value: originalModule,
    });
    Object.defineProperty(WebAssembly, "Instance", {
      configurable: true,
      writable: true,
      value: originalInstance,
    });
  }
});

test("Node capability manifest consumes the governed host capability contract", async () => {
  const contract = JSON.parse(await readFile(capabilityContractPath, "utf8"));
  const manifest = capabilities();
  assert.deepEqual(manifest.host_operations, contract.peer_host_operations);
  assert.deepEqual(manifest.pending_host_operations, contract.pending_host_operations);
  assert.deepEqual(manifest.browser_operations, contract.browser_operations);
  assert.deepEqual(manifest.supported_authoring_domain_versions, contract.authoring_domain.supported_versions);
  assert.equal(manifest.preferred_authoring_domain_version, contract.authoring_domain.preferred_version);
  assert.deepEqual(manifest.authoring_capabilities, contract.authoring_domain.capabilities);
});

test("Node binding executes the shared semantic-core conformance vectors", async () => {
  const document = JSON.parse(await readFile(vectorPath, "utf8"));
  for (const vector of document.cases) {
    const result = await executeSemanticCoreRequest(vector.request);
    assert.equal(result.success, vector.expected.success, vector.name);
    assert.equal(result.outcome, vector.expected.outcome, vector.name);
    if ("sentinel_field_count" in vector.expected) assert.equal(result.sentinel_field_count, vector.expected.sentinel_field_count, vector.name);
    if ("non_complete_entity_count" in vector.expected) assert.equal(result.non_complete_entity_count, vector.expected.non_complete_entity_count, vector.name);
    if ("issue_count" in vector.expected) assert.equal(result.issues.length, vector.expected.issue_count, vector.name);
    if ("issue_codes" in vector.expected) assert.deepEqual(result.diagnostics.filter((item) => item.code !== "contract.issue").map((item) => item.code), vector.expected.issue_codes, vector.name);
  }
});

test("Node semantic-contract binding matches the shared vectors", async () => {
  const document = JSON.parse(await readFile(semanticContractVectorPath, "utf8"));
  for (const vector of document.cases) {
    const result = await executeSemanticCoreRequest(vector.request);
    assert.equal(result.success, vector.expected.success, vector.name);
    for (const field of ["canonical_preimage_json", "fingerprint", "semantic_contract_fingerprint", "semantic_contract_set_id"]) {
      if (field in vector.expected) assert.equal(result[field], vector.expected[field], vector.name);
    }
    if (vector.expected.diagnostic_codes) assert.deepEqual(result.diagnostics.map((item) => item.code), vector.expected.diagnostic_codes, vector.name);
    if (vector.expected.diagnostic_paths) assert.deepEqual(result.diagnostics.map((item) => item.path), vector.expected.diagnostic_paths, vector.name);
    if (vector.expected.diagnostic_messages) assert.deepEqual(result.diagnostics.map((item) => item.message), vector.expected.diagnostic_messages, vector.name);
    if (vector.expected.diagnostic_severities) assert.deepEqual(result.diagnostics.map((item) => item.severity), vector.expected.diagnostic_severities, vector.name);
  }
});

test("Node public semantic-contract bindings expose the same immutable closure", async () => {
  const contracts = listSemanticContracts();
  assert.deepEqual(contracts.map((item) => item.semanticContractFamily), ["architecture-interpretation", "normalized-model", "normative-semantics"]);
  const contract = getSemanticContract("normative-semantics", "1.0");
  const fingerprint = await calculateSemanticContractFingerprint(contract);
  assert.equal(fingerprint.semantic_contract_fingerprint, contract.semanticContractFingerprint);
  assert.equal((await verifySemanticContract(contract)).success, true);
  const resources = contract.resourceManifest.map((entry) => ({
    canonicalResourceKey: entry.canonicalResourceKey,
    content: loadSemanticResource(entry.canonicalResourceKey),
  }));
  const closure = await validateSemanticResourceClosure(contract, resources);
  assert.equal(closure.closure_valid, true);
  const set = await composeSemanticContractSet(contracts);
  assert.match(set.semantic_contract_set_id ?? "", /^scs:v1:sha256:[0-9a-f]{64}$/);
  const canonical = await canonicalizeSemanticJson('{"x":1,"x":2}');
  assert.equal(canonical.success, false);
  assert.equal(canonical.diagnostics[0]?.code, "semantic_contract.invalid_json");
});

test("Node semantic-contract selection requires an exact version", () => {
  assert.throws(() => getSemanticContract("normative-semantics"), /Unsupported semantic contract/);
});

test("Node binding matches shared project-metadata vectors", async () => {
  const document = JSON.parse(await readFile(metadataVectorPath, "utf8"));
  for (const vector of document.cases) {
    const result = await executeSemanticCoreRequest(vector.request);
    assert.equal(result.success, vector.expected.success, vector.name);
    assert.equal(result.diagnostics.length, vector.expected.diagnostic_count, vector.name);
    if (vector.expected.paths) assert.deepEqual(result.diagnostics.map((item) => item.path), vector.expected.paths, vector.name);
  }
});

test("Node binding matches shared linkage vectors", async () => {
  const document = JSON.parse(await readFile(linkageVectorPath, "utf8"));
  for (const vector of document.cases) {
    const result = await executeSemanticCoreRequest(vector.request);
    assert.equal(result.success, vector.expected.success, vector.name);
    assert.equal(result.links.length, vector.expected.link_count, vector.name);
    assert.equal(result.rejected_claims.length, vector.expected.rejected_count, vector.name);
    assert.equal(result.error_count, vector.expected.error_count, vector.name);
    assert.equal(result.warning_count, vector.expected.warning_count, vector.name);
  }
});

test("Node binding matches shared repository vectors", async () => {
  const document = JSON.parse(await readFile(repositoryVectorPath, "utf8"));
  for (const vector of document.cases) {
    const result = await executeSemanticCoreRequest(vector.request);
    assert.equal(result.success, vector.expected.success, vector.name);
    assert.equal(result.diagnostics.length, vector.expected.diagnostic_count, vector.name);
    assert.equal(result.entity_count, vector.expected.entity_count, vector.name);
    if (vector.expected.diagnostic_codes) {
      assert.deepEqual(result.diagnostics.map((item) => item.code), vector.expected.diagnostic_codes, vector.name);
    }
  }
});

test("Node binding matches shared generated-artifact vectors", async () => {
  const document = JSON.parse(await readFile(artifactVectorPath, "utf8"));
  for (const vector of document.cases) {
    const result = await executeSemanticCoreRequest(vector.request);
    assert.equal(result.success, vector.expected.success, vector.name);
    assert.equal(result.status, vector.expected.status, vector.name);
    assert.equal(result.reason_code, vector.expected.reason_code, vector.name);
  }
});

test("Node binding matches shared architecture-reference vectors", async () => {
  const document = JSON.parse(await readFile(referenceVectorPath, "utf8"));
  for (const vector of document.cases) {
    const result = await executeSemanticCoreRequest(vector.request);
    assert.equal(result.success, vector.expected.success, vector.name);
    assert.equal(result.error_count, vector.expected.error_count, vector.name);
    assert.equal(result.warning_count, vector.expected.warning_count, vector.name);
    assert.equal(result.diagnostics.length, vector.expected.diagnostic_count, vector.name);
  }
});

test("Node binding matches shared architecture-validation vectors", async () => {
  const document = JSON.parse(await readFile(architectureVectorPath, "utf8"));
  for (const vector of document.cases) {
    const result = await executeSemanticCoreRequest(vector.request);
    assert.equal(result.success, vector.expected.success, vector.name);
    assert.equal(result.error_count, vector.expected.error_count, vector.name);
    assert.equal(result.warning_count, vector.expected.warning_count, vector.name);
    assert.equal(result.diagnostics.length, vector.expected.diagnostic_count, vector.name);
    if (vector.expected.codes) assert.deepEqual(result.diagnostics.map((item) => item.code), vector.expected.codes, vector.name);
  }
});

test("Node normalized architecture adapter delegates business rules", async () => {
  const document = JSON.parse(await readFile(architectureVectorPath, "utf8"));
  const request = document.cases[1].request;
  const result = await validateArchitectureFacts({ records: request.records, mode: request.mode });
  assert.equal(result.success, false);
  assert.equal(result.error_count, 4);
  assert.equal(result.warning_count, 2);
});

test("Node architecture host adapter owns source loading and delegates normalized rules", async () => {
  const root = await mkdtemp(resolve(tmpdir(), "adr-kit-architecture-"));
  await mkdir(resolve(root, "adrs/logical"), { recursive: true });
  await writeFile(resolve(root, "adrs/logical/ADR-L-9999.yaml"), `schema_version: "1.0"
adr_type: logical
id: ADR-L-9999
title: "Minimal Valid Logical ADR"
status: proposed
created_date: "2026-03-07"
authors: ["test.author"]
domains: ["test"]
context: "A conceptual boundary."
decisions:
  - id: DEC-0001
    summary: "Test decision"
    rationale: "A test rationale."
`, "utf8");
  const result = await validateArchitecture({ project_root: root, mode: "complete" });
  assert.equal(result.success, true);
  assert.deepEqual(result.validated_files, ["adrs/logical/ADR-L-9999.yaml"]);
  assert.deepEqual(result.diagnostics, []);
});

test("Node architecture-reference adapter delegates normalized facts", async () => {
  const document = JSON.parse(await readFile(referenceVectorPath, "utf8"));
  const request = document.cases[0].request;
  const result = await validateArchitectureReferences({
    records: request.records,
    reviews: request.reviews,
    overrides: request.overrides,
  });
  assert.equal(result.success, true);
  assert.equal(result.error_count, 0);
  assert.equal(result.warning_count, 0);
});

test("Node host contract validation loads a repository and delegates semantics", async () => {
  const root = await fixtureRepository();
  const result = await validateContract({ project_root: root });
  assert.equal(result.success, false);
  assert.equal(result.outcome, "non_compliant");
  assert.equal(result.issues[0].path, "entities[0].metadata.domains");
  assert.equal(result.api_contract_version, "1.0");
  assert.equal(typeof result.package_version, "string");
});

test("Node host project metadata validation delegates to the shared semantic core", async () => {
  const root = await fixtureRepository();
  await writeFile(resolve(root, "PROJECT.yaml"), [
    'schema_version: "1.0"',
    'type: project_metadata',
    'project:',
    '  name: fixture',
    '  description: fixture project',
    '  type: library',
    'ownership:',
    '  team: architecture',
    'repository:',
    '  url: local',
    '  primary_branch: main',
    'architecture_documentation:',
    '  adr_directory: adrs/',
    '  manifest_path: adrs/manifest.yaml',
    ''
  ].join("\n"), "utf8");
  const valid = await validateProjectMetadata({ project_root: root });
  assert.equal(valid.success, true);
  assert.deepEqual(valid.diagnostics, []);
  assert.equal(valid.api_contract_version, "1.0");
  assert.equal(typeof valid.package_version, "string");

  await writeFile(resolve(root, "PROJECT.yaml"), "project: [malformed\n", "utf8");
  const invalid = await validateProjectMetadata({ project_root: root });
  assert.equal(invalid.success, false);
  assert.equal(invalid.diagnostics[0].path, "PROJECT.yaml");
});

test("Node provider registry requires consistent authored and compiled namespaces", async () => {
  const root = await fixtureRepository();
  const project = resolve(root, "PROJECT.yaml");
  await writeFile(project, "architecture_documentation:\n  architecture_namespace: fixture\n", "utf8");
  const registry = await openProviderRegistry({ fixture: root });
  assert.equal(registry.bindings.length, 1);
  assert.equal(registry.bindings[0].architecture_namespace, "fixture");
  assert.equal(registry.getRepository("fixture").architectureNamespace, "fixture");
  assert.equal(registry.getRepositoryByNamespace("fixture").project_root, root);

  await writeFile(project, "architecture_documentation:\n  architecture_namespace: mismatch\n", "utf8");
  await assert.rejects(openProviderRegistry({ fixture: root }), /compiled architecture index disagree/);
});

test("Node provider reads exact scoped source bytes through the ordinary registry", async () => {
  const root = await fixtureRepository();
  const project = resolve(root, "PROJECT.yaml");
  const metadata = Buffer.from("# layout\r\narchitecture_documentation:\r\n  architecture_namespace: fixture\r\n  adr_directory: records/\r\n");
  await writeFile(project, metadata);
  const logical = resolve(root, "records/logical");
  await mkdir(logical, { recursive: true });
  const authored = Buffer.from("# authored comment\r\nadr_type: logical\r\ntitle: 'Preserve my bytes'\r\n");
  await writeFile(resolve(logical, "ADR-L-0002.yaml"), authored);
  await writeFile(resolve(logical, "ADR-L-0001.yaml"), "---\n{}\n");
  await writeFile(resolve(root, "records/derived.yaml"), "not an ADR source\n");
  const ordinary = await import("../dist/node/index.js");
  const [binding] = (await ordinary.openProviderRegistry({ fixture: root })).bindings;
  const first = await binding.readSourceInputs();
  assert.equal(first.architecture_namespace, "fixture");
  assert.deepEqual(first.project_metadata, metadata);
  assert.deepEqual(Object.keys(first.documents), [
    "records/logical/ADR-L-0001.yaml",
    "records/logical/ADR-L-0002.yaml",
  ]);
  assert.deepEqual(first.documents["records/logical/ADR-L-0002.yaml"], authored);
  assert.deepEqual(await binding.readSourceInputs(), first);
  await writeFile(resolve(logical, "ADR-L-0002.yaml"), Buffer.concat([authored, Buffer.from("# external edit\n")]));
  assert.notDeepEqual((await binding.readSourceInputs()).documents["records/logical/ADR-L-0002.yaml"], authored);
  assert.deepEqual(first.documents["records/logical/ADR-L-0002.yaml"], authored);
  const directorySource = resolve(logical, "ADR-L-0003.yaml");
  await mkdir(directorySource);
  await assert.rejects(binding.readSourceInputs());
  await rmdir(directorySource);
  await writeFile(project, metadata.toString().replace("records/", "../outside/"));
  await assert.rejects(binding.readSourceInputs(), /relative source directory/);
  await writeFile(project, metadata.toString().replace("fixture", "other"));
  await assert.rejects(binding.readSourceInputs(), /namespace differs/);
});

test("Node provider rejects ambiguous PROJECT.yaml scope before reading source inputs", async () => {
  const root = await fixtureRepository();
  const project = resolve(root, "PROJECT.yaml");
  await writeFile(project, "architecture_documentation: {architecture_namespace: fixture}\n");
  const ordinary = await import("../dist/node/index.js");
  const [binding] = (await ordinary.openProviderRegistry({ fixture: root })).bindings;
  const cases = JSON.parse(await readFile(resolve("../../tests/fixtures/provider-project-scope-ambiguity.json"), "utf8"));
  for (const metadata of Object.values(cases)) {
    await writeFile(project, metadata);
    await assert.rejects(ordinary.openProviderRegistry({ fixture: root }), /Ambiguous PROJECT.yaml architecture scope/);
    await assert.rejects(binding.readSourceInputs(), /Ambiguous PROJECT.yaml architecture scope/);
  }
});

test("Node reads working sources before compilation", async () => {
  const root = await mkdtemp(resolve(tmpdir(), "adr-source-inputs-"));
  const project = Buffer.from("architecture_documentation: {architecture_namespace: fixture}\r\n");
  await writeFile(resolve(root, "PROJECT.yaml"), project);
  const { readRepositorySourceInputs } = await import("../dist/node/index.js");
  const initial = await readRepositorySourceInputs(root);
  assert.equal(initial.architecture_namespace, "fixture");
  assert.deepEqual(initial.project_metadata, project);
  assert.deepEqual(initial.documents, {});

  await mkdir(resolve(root, "adrs/logical"), { recursive: true });
  const raw = Buffer.from("# source under repair\r\nalias_id: ADR-L-1\r\n");
  await writeFile(resolve(root, "adrs/logical/ADR-L-repair.yaml"), raw);
  assert.deepEqual((await readRepositorySourceInputs(root)).documents, { "adrs/logical/ADR-L-repair.yaml": raw });
  await assert.rejects(readFile(resolve(root, "adrs/index/architecture-index.yaml")), { code: "ENOENT" });
});
