/** Exercise two installed SDKs against the same opt-in semantic core build. */
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [staged, python, authorityFile] = process.argv.slice(2).map((path) => resolve(path));
const packageDir = join(staged, "node_modules/@system-of-thought/adr-kit");
const sdk = await import(pathToFileURL(join(packageDir, "dist/node/expanded-alias-qualification.js")).href);
const pythonSite = join(staged, "python");
const paths = new URL("../tests/fixtures/", import.meta.url);
const readJson = async (path) => JSON.parse(await readFile(path, "utf8"));
const authority = await readJson(authorityFile);
const fixture = await readJson(new URL("expanded-alias-snapshots.json", paths));
const proposition = await readJson(new URL("expanded-alias-revision.json", paths));
const constituents = await readJson(new URL("expanded-logical-constituents.json", paths));
const sourceSet = (snapshot) => {
  const result = fixture[snapshot].map(([source_ref, original]) => ({
    source_ref, document: { ...structuredClone(original), schema_version: "1.8" },
  }));
  const [current, prior] = result.map(({ document }) => document);
  Object.assign(current, structuredClone(constituents));
  current.decisions[0].alias_id = "DEC-10000";
  current.invariants[0].alias_id = "INV-10000";
  current.supersedes = [prior.id];
  prior.superseded_by = current.id;
  prior.status = "superseded";
  current.decisions[0].supersedes = [prior.decisions[0].id];
  current.decisions[1].refines = [prior.decisions[0].id];
  current.invariants[0].supersedes = [prior.decisions[0].id];
  return result;
};
const sources = sourceSet("accepted");
const proposed = sourceSet("proposed");
proposed[0].document.normative_propositions.push(proposition);

const pythonHost = String.raw`
import json, sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import adr_kit
from adr_kit.api._expanded_alias_qualification import (
    execute_expanded_alias_qualification, reopen_expanded_alias_qualification,
)
assert Path(adr_kit.__file__).is_relative_to(sys.argv[1])
messages = json.loads(sys.stdin.buffer.read())
results = [
    reopen_expanded_alias_qualification(Path(entry["directory"]), entry["authority"], entry["sources"])
    if "directory" in entry else
    execute_expanded_alias_qualification(entry["operation"], entry["authority"], entry["request"])
    for entry in messages
]
print(json.dumps(results, ensure_ascii=True))
`;

function pythonRequests(requests) {
  const task = spawnSync(python, ["-I", "-c", pythonHost, pythonSite], {
    cwd: staged, input: JSON.stringify(requests), encoding: "utf8", maxBuffer: 16 * 1024 * 1024,
  });
  assert.equal(task.status, 0, task.stderr || String(task.error));
  return JSON.parse(task.stdout);
}

async function both(requests) {
  const results = [];
  for (const entry of requests) {
    results.push(await (entry.directory
      ? sdk.reopenExpandedAliasQualification(entry.directory, entry.authority, entry.sources)
      : sdk.executeExpandedAliasQualification(entry.operation, entry.authority, entry.request)));
  }
  assert.deepEqual(pythonRequests(requests), results);
  return results;
}

async function writeBundle(label, artifacts) {
  const root = join(staged, label, "adrs/index");
  await mkdir(root, { recursive: true });
  for (const file of ["index", "entities", "relationships", "unresolved"]) {
    const name = `expanded-candidate-${file}.json`;
    await writeFile(join(root, name), artifacts[name], "utf8");
  }
  return root;
}

const [accepted] = await both([{ operation: "validate_authoring", authority, request: { sources } }]);
assert.equal(accepted.success, true, JSON.stringify(accepted));
const request = {
  sources, proposition,
  accepted_digest: accepted.result.source_basis.digest,
  root_id: proposed[0].document.id, context: proposed[0].document.context,
};
const [construction, independent, acceptedCompilation] = await both([
  { operation: "construct_authoring_set", authority, request },
  { operation: "compile_architecture", authority, request: { sources: proposed } },
  { operation: "compile_architecture", authority, request: { sources } },
]);
assert.equal(construction.success, true, JSON.stringify(construction));
assert.equal(independent.success, true, JSON.stringify(independent));
assert.equal(acceptedCompilation.success, true, JSON.stringify(acceptedCompilation));
const output = construction.result;
assert.equal(output.outcome, "Constructed");
assert.equal(output.qualified_destinations, 39);
assert.deepEqual(output.accepted_basis, accepted.result.source_basis);
assert.equal(output.candidate_basis.roots.length, 2);
assert.deepEqual(output.candidate_basis, independent.result.source_basis);
assert.deepEqual(output.artifacts, independent.result.artifacts);
assert.deepEqual(output.model, independent.result.model);
const root = output.model.entities.find(({ id }) => id === request.root_id);
const inserted = output.model.entities.find(({ id }) => id === proposition.id);
assert.equal(root.lifecycle_stage, "proposed");
assert.equal(inserted.declaring_adr.id, root.id);
assert.equal(inserted.alias_ref, `${inserted.alias_id}:${inserted.alias_name}`);
assert.equal(inserted.lifecycle_stage, undefined);
assert.deepEqual(root.metadata.semantic_extensions["adr/logical#/related_adrs"], proposed[0].document.related_adrs);
const predecessor = output.model.entities.find(({ id }) => id === proposed[1].document.id);
assert.deepEqual(root.metadata.semantic_extensions["adr/logical#/supersedes"], [predecessor.id]);
assert.equal(predecessor.metadata.semantic_extensions["adr/logical#/superseded_by"], root.id);
assert.equal(predecessor.lifecycle_stage, "superseded");
const [replacement, refinement] = proposed[0].document.decisions.map(
  ({ id }) => output.model.entities.find((entry) => entry.id === id),
);
assert.deepEqual(replacement.metadata.semantic_extensions["entity/decision#/supersedes"], [proposed[1].document.decisions[0].id]);
assert.deepEqual(refinement.metadata.semantic_extensions["entity/decision#/refines"], [proposed[1].document.decisions[0].id]);
const invariant = output.model.entities.find(({ id }) => id === proposed[0].document.invariants[0].id);
assert.deepEqual(invariant.metadata.semantic_extensions["entity/invariant#/supersedes"], [proposed[1].document.decisions[0].id]);
assert.deepEqual(output.model.relationships, []);
for (const expected of Object.values(constituents).flat()) {
  const observed = output.model.entities.find(({ id }) => id === expected.id);
  assert.equal(observed.alias_id, expected.alias_id);
  assert.equal(observed.alias_ref, `${expected.alias_id}:${expected.alias_name}`);
  assert.equal(observed.lifecycle_stage, "proposed");
  assert.equal(observed.metadata.ai_lifecycle_provenance.declaring_adr_id, root.id);
  const prior = acceptedCompilation.result.model.entities.find(({ id }) => id === expected.id);
  assert.equal(prior.lifecycle_stage, "accepted");
  assert.equal(prior.metadata.ai_lifecycle_provenance.declaring_adr_id, root.id);
}

const directory = await writeBundle("constructed", output.artifacts);
const tampered = structuredClone(output.artifacts);
tampered["expanded-candidate-entities.json"] = tampered["expanded-candidate-entities.json"].replace("NP-10001", "NP-10002");
const wrongIndex = structuredClone(output.artifacts);
const index = JSON.parse(wrongIndex["expanded-candidate-index.json"]);
index.authority["normalized-model"] = "scf:v1:sha256:" + "1".repeat(64);
wrongIndex["expanded-candidate-index.json"] = JSON.stringify(index) + "\n";
const changedAuthority = structuredClone(authority);
changedAuthority.normalized_model.definition.semanticContractFingerprint = "scf:v1:sha256:" + "0".repeat(64);
const invalidSource = structuredClone(sources);
invalidSource[0].document.alias_id += "\n";
const missingEndpoint = structuredClone(proposed);
missingEndpoint[0].document.related_adrs = ["019109a0-b1c2-7def-8a00-1122334455ff"];
const incomplete = structuredClone(proposed);
delete incomplete[0].document.evidence_expectations[0].related_entities;
const explicitEmpty = structuredClone(proposed);
explicitEmpty[0].document.evidence_expectations[0].related_entities = [];
function canonical(value) {
  if (Array.isArray(value)) return "[" + value.map(canonical).join(",") + "]";
  if (value !== null && typeof value === "object") {
    return "{" + Object.keys(value).sort().map(key => JSON.stringify(key) + ":" + canonical(value[key])).join(",") + "}";
  }
  return JSON.stringify(value);
}
const digest = (value) => "sha256:" + createHash("sha256").update(canonical(value)).digest("hex");
function rehashEntities(edit) {
  const artifacts = structuredClone(output.artifacts);
  const entities = JSON.parse(artifacts["expanded-candidate-entities.json"]);
  edit(entities.entities.find(({ id }) => id === refinement.id));
  const model = { ...structuredClone(output.model), entities: entities.entities };
  delete model.fingerprint;
  const index = JSON.parse(artifacts["expanded-candidate-index.json"]);
  index.registries.entities = digest(entities);
  index.model.fingerprint = digest(model);
  artifacts["expanded-candidate-index.json"] = canonical(index) + "\n";
  artifacts["expanded-candidate-entities.json"] = canonical(entities) + "\n";
  return artifacts;
}
const inconsistent = rehashEntities((entity) => {
  entity.metadata.semantic_extensions["entity/decision#/refines"] = [predecessor.id];
});
const changedEntity = rehashEntities((entity) => {
  entity.name = "An internally valid but unauthored decision label";
  const fields = ["id", "alias_id", "alias_name", "entity_type", "name", "extension"];
  entity.entity_fingerprint = digest(Object.fromEntries(fields.map((key) => [key, entity[key] ?? null])));
});
const [opened, rejected, mismatched, authorityFailure, invalid, unresolved, unavailable, rehashed, empty, changed] = await both([
  { directory, authority, sources: proposed },
  { directory: await writeBundle("tampered", tampered), authority, sources: proposed },
  { directory: await writeBundle("wrong-authority", wrongIndex), authority, sources: proposed },
  { directory, authority: changedAuthority, sources: proposed },
  { operation: "validate_authoring", authority, request: { sources: invalidSource } },
  { operation: "compile_architecture", authority, request: { sources: missingEndpoint } },
  { operation: "compile_architecture", authority, request: { sources: incomplete } },
  { directory: await writeBundle("rehashed-invalid-reference", inconsistent), authority, sources: proposed },
  { operation: "compile_architecture", authority, request: { sources: explicitEmpty } },
  { directory: await writeBundle("rehashed-unauthored-entity", changedEntity), authority, sources: proposed },
]);
assert.equal(opened.success, true);
assert.deepEqual(opened.result.model, output.model);
assert.equal(rejected.success, false);
assert.match(rejected.message, /registry digest mismatch/);
assert.match(mismatched.message, /profile or exact authority mismatch/);
assert.equal(authorityFailure.success, false);
assert.equal(invalid.outcome, "Rejected");
assert.equal(unresolved.success, false);
assert.equal(unresolved.outcome, "Unresolved");
assert.match(unresolved.message, /absent canonical target/);
assert.equal(unresolved.result, undefined);
assert.equal(unavailable.outcome, "Unavailable");
assert.match(unavailable.message, /required \/related_entity_ids/);
assert.equal(unavailable.result, undefined);
assert.equal(empty.success, true, JSON.stringify(empty));
const emptyExpectation = empty.result.model.entities.find(({ entity_type }) => entity_type === "evidence_expectation");
assert.deepEqual(emptyExpectation.related_entity_ids, []);
assert.equal(rehashed.outcome, "Rejected");
assert.match(rehashed.message, /repository reference closure:.*ineligible type/);
assert.equal(changed.outcome, "Rejected");
assert.match(changed.message, /entities differ from the exact source collection/);
const artifactHashes = Object.fromEntries(Object.entries(output.artifacts).map(([name, body]) =>
  [name, createHash("sha256").update(body).digest("hex")]));
const physical = await readJson(new URL("expanded-physical-sources.json", paths));
const [physicalBasis] = await both([
  { operation: "compile_architecture", authority, request: { sources: physical } },
]);
assert.equal(physicalBasis.success, true, JSON.stringify(physicalBasis));
const physicalProposed = structuredClone(physical);
const physicalRoot = physicalProposed[1].document;
physicalRoot.status = "proposed";
physicalRoot.context = "Keep malformed input distinct from a negative verification result.";
physicalRoot.system.alias_name = "verification-service";
const [physicalRevision, independentlyAuthored] = await both([
  { operation: "construct_authoring_set", authority, request: {
    sources: physical, accepted_digest: physicalBasis.result.source_basis.digest,
    root_id: physicalRoot.id, context: physicalRoot.context, system: physicalRoot.system,
  } },
  { operation: "compile_architecture", authority, request: { sources: physicalProposed } },
]);
assert.equal(physicalRevision.success, true, JSON.stringify(physicalRevision));
assert.equal(independentlyAuthored.success, true, JSON.stringify(independentlyAuthored));
const physicalOutput = physicalRevision.result;
assert.equal(physicalOutput.outcome, "Constructed");
assert.deepEqual(physicalOutput.accepted_basis, physicalBasis.result.source_basis);
assert.deepEqual(physicalOutput.candidate_basis, independentlyAuthored.result.source_basis);
assert.deepEqual(physicalOutput.artifacts, independentlyAuthored.result.artifacts);
const [physicalOpened] = await both([
  { directory: await writeBundle("constructed-physical", physicalOutput.artifacts), authority, sources: physicalProposed },
]);
assert.equal(physicalOpened.success, true, JSON.stringify(physicalOpened));
assert.deepEqual(physicalOpened.result.model, physicalOutput.model);
const priorSystem = physicalBasis.result.model.entities.find(({ id }) => id === physicalRoot.system.id);
const revisedSystem = physicalOutput.model.entities.find(({ id }) => id === physicalRoot.system.id);
assert.equal(priorSystem.lifecycle_stage, "accepted");
assert.equal(revisedSystem.lifecycle_stage, "proposed");
assert.equal(revisedSystem.alias_id, physicalRoot.system.alias_id);
assert.equal(revisedSystem.metadata.ai_lifecycle_provenance.declaring_adr_id, physicalRoot.id);
const [topology] = physicalOutput.model.relationships;
const [fromComponent, toComponent] = physicalProposed[2].document.component_specifications;
assert.equal(topology.record_kind, "compatibility");
assert.equal(topology.from_entity_id, fromComponent.id);
assert.equal(topology.to_entity_id, toComponent.id);
assert.equal(topology.relationship_type, "writes_to");
assert.equal(topology.source_owner_id, physicalRoot.id);
assert.deepEqual(topology.evidence, physicalRoot.component_topology.relationships);
const alteredPhysical = structuredClone(physicalOutput.artifacts);
const relationshipRegistry = JSON.parse(alteredPhysical["expanded-candidate-relationships.json"]);
relationshipRegistry.relationships[0].to_entity_id = fromComponent.id;
const physicalIndex = JSON.parse(alteredPhysical["expanded-candidate-index.json"]);
const alteredModel = { ...physicalOutput.model, relationships: relationshipRegistry.relationships };
delete alteredModel.fingerprint;
physicalIndex.model.fingerprint = digest(alteredModel);
physicalIndex.registries.relationships = digest(relationshipRegistry);
alteredPhysical["expanded-candidate-relationships.json"] = canonical(relationshipRegistry) + "\n";
alteredPhysical["expanded-candidate-index.json"] = canonical(physicalIndex) + "\n";
const [invalidTopology] = await both([
  { directory: await writeBundle("rehashed-topology", alteredPhysical), authority, sources: physicalProposed },
]);
assert.equal(invalidTopology.outcome, "Rejected");
assert.match(invalidTopology.message, /topology relationship disagrees with owner, projection or provenance/);
relationshipRegistry.relationships = [];
alteredModel.relationships = [];
physicalIndex.model.fingerprint = digest(alteredModel);
physicalIndex.registries.relationships = digest(relationshipRegistry);
alteredPhysical["expanded-candidate-relationships.json"] = canonical(relationshipRegistry) + "\n";
alteredPhysical["expanded-candidate-index.json"] = canonical(physicalIndex) + "\n";
const [omittedTopology, wrongBasis] = await both([
  { directory: await writeBundle("rehashed-omitted-topology", alteredPhysical), authority, sources: physicalProposed },
  { directory: await writeBundle("wrong-source-basis", physicalOutput.artifacts), authority, sources: physical },
]);
assert.equal(omittedTopology.outcome, "Rejected");
assert.match(omittedTopology.message, /relationships differ from the exact source collection/);
assert.equal(wrongBasis.outcome, "Rejected");
assert.match(wrongBasis.message, /independently supplied source scope/);
const evidence = {
  physical: {
    independently_equal_ledger_entries: physicalOutput.equal_semantic_ledger_entries,
    qualified_destinations: physicalOutput.qualified_destinations,
    entity_types: [...new Set(physicalOutput.model.entities.map(({ entity_type }) => entity_type))],
    source_roots: physicalOutput.candidate_basis.roots.length,
    compatibility_relationships: physicalOutput.model.relationships.length,
    rehashed_wrong_endpoint: invalidTopology.outcome,
    rehashed_omitted_relationships: omittedTopology.outcome,
    wrong_source_basis: wrongBasis.outcome,
    model_fingerprint: physicalOutput.model.fingerprint,
  },
  ledger_entries: output.equal_semantic_ledger_entries,
  qualified_destinations: output.qualified_destinations,
  entity_count: output.model.entities.length,
  covered_types: [...new Set(output.model.entities.map(({ entity_type }) => entity_type))].sort(),
  source_roots: output.candidate_basis.roots.length,
  model_fingerprint: output.model.fingerprint,
  artifact_sha256: artifactHashes,
  profile: opened.profile,
  negative_outcomes: { authority: authorityFailure.outcome, malformed_alias: invalid.outcome,
    missing_reference: unresolved.outcome, missing_producer: unavailable.outcome,
    rehashed_invalid_reference: rehashed.outcome,
    rehashed_unauthored_entity: changed.outcome },
};
await writeFile(join(staged, "host-evidence.json"), JSON.stringify(evidence, null, 2) + "\n");
console.log(JSON.stringify(evidence, null, 2));
