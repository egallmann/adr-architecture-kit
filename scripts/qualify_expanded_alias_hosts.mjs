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
const omitted = structuredClone(proposed);
delete omitted[0].document.evidence_expectations[0].related_entities;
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
function rehashEntities(edit, base = output, target = refinement.id) {
  const artifacts = structuredClone(base.artifacts);
  const entities = JSON.parse(artifacts["expanded-candidate-entities.json"]);
  edit(entities.entities.find(({ id }) => id === target));
  const model = { ...structuredClone(base.model), entities: entities.entities };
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
const [opened, rejected, mismatched, authorityFailure, invalid, unresolved, absent, rehashed, empty, changed] = await both([
  { directory, authority, sources: proposed },
  { directory: await writeBundle("tampered", tampered), authority, sources: proposed },
  { directory: await writeBundle("wrong-authority", wrongIndex), authority, sources: proposed },
  { directory, authority: changedAuthority, sources: proposed },
  { operation: "validate_authoring", authority, request: { sources: invalidSource } },
  { operation: "compile_architecture", authority, request: { sources: missingEndpoint } },
  { operation: "compile_architecture", authority, request: { sources: omitted } },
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
assert.equal(absent.success, true, JSON.stringify(absent));
assert.equal(empty.success, true, JSON.stringify(empty));
const expectationId = omitted[0].document.evidence_expectations[0].id;
const expectation = result => result.model.entities.find(({ id }) => id === expectationId);
assert.equal(Object.hasOwn(expectation(absent.result), "related_entity_ids"), false);
assert.deepEqual(expectation(empty.result).related_entity_ids, []);
assert.deepEqual(expectation(output).related_entity_ids, proposed[0].document.evidence_expectations[0].related_entities);

const absenceBasis = structuredClone(sources);
delete absenceBasis[0].document.evidence_expectations[0].related_entities;
const [qualifiedAbsence] = await both([
  { operation: "validate_authoring", authority, request: { sources: absenceBasis } },
]);
assert.equal(qualifiedAbsence.success, true, JSON.stringify(qualifiedAbsence));
const [absenceConstruction, absenceOpened, emptyOpened, fabricatedEmpty, fabricatedAbsence] = await both([
  { operation: "construct_authoring_set", authority, request: {
    ...request, sources: absenceBasis, accepted_digest: qualifiedAbsence.result.source_basis.digest,
  } },
  { directory: await writeBundle("evidence-omitted", absent.result.artifacts), authority, sources: omitted },
  { directory: await writeBundle("evidence-empty", empty.result.artifacts), authority, sources: explicitEmpty },
  { directory: await writeBundle("rehashed-evidence-empty", rehashEntities(entity => {
    entity.related_entity_ids = [];
  }, absent.result, expectationId)), authority, sources: omitted },
  { directory: await writeBundle("rehashed-evidence-omitted", rehashEntities(entity => {
    delete entity.related_entity_ids;
  }, empty.result, expectationId)), authority, sources: explicitEmpty },
]);
assert.equal(absenceConstruction.result?.outcome, "Constructed", JSON.stringify(absenceConstruction));
assert.equal(absenceConstruction.result.equal_semantic_ledger_entries, output.equal_semantic_ledger_entries - 1);
assert.deepEqual(absenceConstruction.result.accepted_basis, qualifiedAbsence.result.source_basis);
assert.deepEqual(absenceConstruction.result.artifacts, absent.result.artifacts);
assert.deepEqual(absenceOpened.result?.model, absent.result.model);
assert.deepEqual(emptyOpened.result?.model, empty.result.model);
for (const negative of [fabricatedEmpty, fabricatedAbsence]) {
  assert.equal(negative.outcome, "Rejected");
  assert.match(negative.message, /entities differ from the exact source collection/);
}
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
const pendingTopology = structuredClone(physical);
const pendingRoot = pendingTopology[1].document;
const pendingRelationships = pendingRoot.component_topology.relationships;
pendingRelationships.push(structuredClone(pendingRelationships[0]));
pendingRelationships[0].from_key = "TOPO-MISSING";
const topologyRequest = { operation: "compile_architecture", authority, request: { sources: pendingTopology } };
const [pendingBundle, repeatPending] = await both([topologyRequest, topologyRequest]);
assert.equal(pendingBundle.success, true, JSON.stringify(pendingBundle));
assert.deepEqual(repeatPending.result.artifacts, pendingBundle.result.artifacts);
const pendingModel = pendingBundle.result.model;
assert.equal(pendingModel.relationships.length, 1);
assert.equal(pendingModel.relationships[0].source_pointer, "/component_topology/relationships/1");
assert.equal(pendingModel.unresolved.length, 1);
const [pendingRecord] = pendingModel.unresolved;
assert.equal(pendingRecord.code, "topology_key_unresolved");
assert.equal(pendingRecord.subject, pendingRoot.id);
assert.equal(pendingRecord.source_pointer, "/component_topology/relationships/0");
assert.deepEqual(pendingRecord.details.authored, pendingRelationships[0]);
assert.deepEqual(pendingRecord.details.missing_keys, ["TOPO-MISSING"]);

const alternateArtifacts = structuredClone(pendingBundle.result.artifacts);
const alternateRegistry = JSON.parse(alternateArtifacts["expanded-candidate-unresolved.json"]);
const [alternate] = alternateRegistry.unresolved;
alternate.details.missing_keys = ["TOPO-ALTERNATE"];
alternate.details.authored.from_key = "TOPO-ALTERNATE";
alternate.message = "unresolved interpretation: missing TOPO-ALTERNATE";
const alternateModel = { ...structuredClone(pendingModel), unresolved: alternateRegistry.unresolved };
delete alternateModel.fingerprint;
const alternateIndex = JSON.parse(alternateArtifacts["expanded-candidate-index.json"]);
alternateIndex.registries.unresolved = digest(alternateRegistry);
alternateIndex.model.fingerprint = digest(alternateModel);
alternateArtifacts["expanded-candidate-unresolved.json"] = canonical(alternateRegistry) + "\n";
alternateArtifacts["expanded-candidate-index.json"] = canonical(alternateIndex) + "\n";

const [pendingOpened, alternateRejected, pendingConstruction] = await both([
  { directory: await writeBundle("topology-unresolved", pendingBundle.result.artifacts), authority, sources: pendingTopology },
  { directory: await writeBundle("rehashed-unresolved", alternateArtifacts), authority, sources: pendingTopology },
  { operation: "construct_authoring_set", authority, request: {
    sources: pendingTopology, accepted_digest: pendingBundle.result.source_basis.digest,
    root_id: pendingRoot.id, context: pendingRoot.context, system: pendingRoot.system,
  } },
]);
assert.deepEqual(pendingOpened.result?.model, pendingModel);
assert.equal(alternateRejected.outcome, "Rejected");
assert.match(alternateRejected.message, /unresolved differ from the exact source collection/);
assert.equal(pendingConstruction.outcome, "Unresolved");
assert.equal(pendingConstruction.result, undefined);

const registryBytes = await readFile(new URL("custom-entity-v1.0/valid-observation-registry.json", paths));
const [definition, relationshipDefinition] = JSON.parse(registryBytes).definitions;
const qualificationOf = (definition) => Object.fromEntries(["semantic_kind", "semantic_type",
  "consumer_namespace", "contract_version", "contract_fingerprint"].map(key => [key, definition[key]]));
const qualification = qualificationOf(definition);
const relationshipQualification = qualificationOf(relationshipDefinition);
const locator = "consumer/custom-registry.json";
const custom_basis = {
  registry_source: {
    source_ref: locator,
    content_digest: "sha256:" + createHash("sha256").update(registryBytes).digest("hex"),
    source_bytes: registryBytes.toString("base64"),
  },
  selected_definitions: [definition, relationshipDefinition].map((selected, index) => ({
    ...qualificationOf(selected), definition_source: locator + "#/definitions/" + index,
    definition_digest: digest(selected),
  })),
};
const projectVectors = await readJson(new URL("../contracts/semantic-core/v1.0/vectors/project-metadata-validation.json", import.meta.url));
const project_metadata = projectVectors.cases[0].request.project_metadata;
project_metadata.architecture_documentation.architecture_namespace = "example";
const custom = {
  id: "019109a0-b1c2-7def-8a00-11223344ab12", alias_id: "XENT-10000", alias_name: "observation",
  entity_type: "example:observation", qualification, properties: { observation_code: "C01" },
  rationale: "Record the evidence observation.", existence_state: "retired",
};
const cecSources = structuredClone(sources);
cecSources[0].document.extension_entities = [custom];
const cecProposed = structuredClone(proposed);
cecProposed[0].document.extension_entities = [custom];
const relationship = {
  id: "019109a0-b1c2-7def-8a00-11223344ab33", alias_id: "XREL-10002",
  alias_name: "declared-observation", relationship_type: relationshipDefinition.semantic_type,
  qualification: relationshipQualification, from_entity_id: custom.id,
  to_entity_id: cecSources[0].document.capabilities[0].id,
  properties: {}, rationale: "This observation concerns the declared capability.",
};
const alsoObserved = {
  ...relationship, id: "019109a0-b1c2-7def-8a00-11223344ab32", alias_id: "XREL-10001",
  alias_name: "second-observation", rationale: "An independent observation concerns the same capability.",
};
for (const snapshot of [cecSources, cecProposed]) {
  snapshot[0].document.extension_relationships = [relationship, alsoObserved];
}
const cecScope = { project_metadata, custom_basis };
const [cecAccepted, cecIndependent, cecMissing] = await both([
  { operation: "compile_architecture", authority, request: { sources: cecSources, ...cecScope } },
  { operation: "compile_architecture", authority, request: { sources: cecProposed, ...cecScope } },
  { operation: "compile_architecture", authority, request: { sources: cecSources } },
]);
assert.equal(cecAccepted.success, true, JSON.stringify(cecAccepted));
assert.equal(cecIndependent.success, true, JSON.stringify(cecIndependent));
assert.equal(cecMissing.outcome, "Unavailable");
const cecRoot = cecProposed[0].document;
const [cecBuilt] = await both([{ operation: "construct_authoring_set", authority, request: {
  sources: cecSources, ...cecScope, accepted_digest: cecAccepted.result.source_basis.digest,
  root_id: cecRoot.id, proposition, context: cecRoot.context,
} }]);
assert.equal(cecBuilt.result?.outcome, "Constructed", JSON.stringify(cecBuilt));
assert.deepEqual(cecBuilt.result.artifacts, cecIndependent.result.artifacts);
const observation = ({ result }) => result.model.entities.find(({ id }) => id === custom.id);
assert.equal(observation(cecAccepted).lifecycle_stage, "accepted");
assert.equal(observation(cecBuilt).lifecycle_stage, "proposed");
assert.equal(observation(cecBuilt).extension.existence_state, "retired");
assert.equal(observation(cecBuilt).provenance.cec_registry_source.content_digest, custom_basis.registry_source.content_digest);
const cecDir = await writeBundle("constructed-cec", cecBuilt.result.artifacts);
const persistedCecArtifacts = Object.fromEntries(await Promise.all(Object.keys(cecBuilt.result.artifacts).map(async name =>
  [name, await readFile(join(cecDir, name), "utf8")])));
const [cecOpened] = await both([{ operation: "open_repository", authority, request: {
  sources: cecProposed, artifacts: persistedCecArtifacts, ...cecScope,
} }]);
assert.deepEqual(cecOpened.result?.model, cecBuilt.result.model);
const cecRelationships = cecBuilt.result.model.relationships;
assert.deepEqual(cecRelationships.map(record => record.id), [alsoObserved.id, relationship.id]);
assert.deepEqual(cecRelationships.map(record => record.source_pointer),
  ["/extension_relationships/1", "/extension_relationships/0"]);
assert.ok(cecRelationships.every(record => record.record_kind === "canonical"
  && record.source_owner_id === cecRoot.id && record.from_entity_id === custom.id
  && record.to_entity_id === relationship.to_entity_id));
const forgedRelationships = structuredClone(cecBuilt.result.artifacts);
const keys = { index: "expanded-candidate-index.json", relationships: "expanded-candidate-relationships.json",
  entities: "expanded-candidate-entities.json" };
const shortened = JSON.parse(forgedRelationships[keys.relationships]);
shortened.relationships = shortened.relationships.filter(record => record.id !== alsoObserved.id);
const alteredEntities = JSON.parse(forgedRelationships[keys.entities]);
const owner = alteredEntities.entities.find(entity => entity.id === cecRoot.id);
owner.metadata.semantic_extensions["adr/logical#/extension_relationships"] = [relationship.id];
const rewritten = JSON.parse(forgedRelationships[keys.index]);
const forgedModel = { ...cecBuilt.result.model, relationships: shortened.relationships, entities: alteredEntities.entities };
delete forgedModel.fingerprint;
rewritten.model.fingerprint = digest(forgedModel);
rewritten.registries.entities = digest(alteredEntities);
rewritten.registries.relationships = digest(shortened);
forgedRelationships[keys.index] = canonical(rewritten) + "\n";
forgedRelationships[keys.relationships] = canonical(shortened) + "\n";
forgedRelationships[keys.entities] = canonical(alteredEntities) + "\n";
const [cecTruncated] = await both([{ operation: "open_repository", authority, request: {
  sources: cecProposed, artifacts: forgedRelationships, ...cecScope,
} }]);
assert.equal(cecTruncated.outcome, "Rejected");
assert.match(cecTruncated.message, /entities differ from the exact source collection/);


const implementationRegistry = await readFile(new URL(
  "../contracts/custom-entity/registries/adrkit/registry.json", import.meta.url));
const implementationDefinitions = JSON.parse(implementationRegistry).definitions;
const implementationDefinition = (type) => implementationDefinitions.find(item => item.semantic_type === type);
const implementationLocator = "consumer/implementation-registry.json";
const implementationScope = {
  project_metadata: structuredClone(project_metadata),
  custom_basis: {
    registry_source: {
      source_ref: implementationLocator,
      content_digest: "sha256:" + createHash("sha256").update(implementationRegistry).digest("hex"),
      source_bytes: implementationRegistry.toString("base64"),
    },
    selected_definitions: implementationDefinitions.map((selected, index) => ({
      ...qualificationOf(selected), definition_source: implementationLocator + "#/definitions/" + index,
      definition_digest: digest(selected),
    })),
  },
};
implementationScope.project_metadata.architecture_documentation.architecture_namespace = "adrkit";
const implementationSource = structuredClone(physical);
const physicalComponent = implementationSource.find(source => source.document.adr_type === "physical-component").document;
const layoutType = "adrkit:implementation_layout";
const layout = {
  id: "019109a0-b1c2-7def-8a00-11223344ac01", alias_id: "LAYOUT-10001", alias_name: "implementation-layout",
  entity_type: layoutType, qualification: qualificationOf(implementationDefinition(layoutType)),
  properties: { root_path: "src" }, rationale: "Locate the implementation layout.", existence_state: "active",
};
const domainType = "adrkit:implementation_domain";
const domain = {
  id: "019109a0-b1c2-7def-8a00-11223344ac02", alias_id: "DOMAIN-10001", alias_name: "verification-domain",
  entity_type: domainType, qualification: qualificationOf(implementationDefinition(domainType)),
  properties: { relative_path: "verification", responsibility: "Qualify the evidence." },
  rationale: "Keep verified behavior in scope.", existence_state: "active",
};
const containsType = "adrkit:contains_domain";
const containment = {
  id: "019109a0-b1c2-7def-8a00-11223344ac03", alias_id: "REL-10001", alias_name: "contains-verification-domain",
  relationship_type: containsType, qualification: qualificationOf(implementationDefinition(containsType)),
  from_entity_id: layout.id, to_entity_id: domain.id, properties: {}, rationale: "Declare containment explicitly.",
};
physicalComponent.extension_entities = [layout, domain];
physicalComponent.extension_relationships = [containment];
const absentContainment = structuredClone(implementationSource);
delete absentContainment.find(item => item.document.id === physicalComponent.id).document.extension_relationships;
const duplicateContainment = structuredClone(implementationSource);
duplicateContainment.find(item => item.document.id === physicalComponent.id).document.extension_relationships.push({
  ...containment, id: "019109a0-b1c2-7def-8a00-11223344ac04", alias_id: "REL-10002",
});
const implementations = await both([implementationSource, absentContainment, duplicateContainment].map(sources => ({
  operation: "compile_architecture", authority, request: { sources, ...implementationScope },
})));
const [compiledImplementation, missingContainment, extraContainment] = implementations;
assert.equal(compiledImplementation.success, true, JSON.stringify(compiledImplementation));
assert.equal(compiledImplementation.result.model.relationships.filter(record => record.record_kind === "canonical").length, 1);
assert.equal(missingContainment.outcome, "Rejected");
assert.match(missingContainment.message, /CEC participation count violates/);
assert.equal(extraContainment.outcome, "Rejected");
assert.match(extraContainment.message, /Exact inbound CEC participation count violates/);
const [reopenedImplementation] = await both([{ operation: "open_repository", authority, request: {
  sources: implementationSource, artifacts: compiledImplementation.result.artifacts, ...implementationScope,
} }]);
assert.deepEqual(reopenedImplementation.result?.model, compiledImplementation.result.model);

const evidence = {
  custom_entity: {
    independently_equal_ledger_entries: cecBuilt.result.equal_semantic_ledger_entries,
    qualified_destinations: cecBuilt.result.qualified_destinations,
    accepted_declaring_lifecycle: observation(cecAccepted).lifecycle_stage,
    proposed_declaring_lifecycle: observation(cecBuilt).lifecycle_stage,
    preserved_existence: observation(cecBuilt).extension.existence_state,
    selected_registry_digest: custom_basis.registry_source.content_digest,
    intact_bundle_reopened: cecOpened.success,
    canonical_relationships: cecRelationships.length,
    shortened_relationship_collection: cecTruncated.outcome,
    physical_custom_endpoints_reopened: reopenedImplementation.success,
    missing_required_participation: missingContainment.outcome,
    excess_inbound_participation: extraContainment.outcome,
    missing_scope: cecMissing.outcome,
  },
  unresolved_topology: {
    exact_owner: pendingRecord.subject,
    nonempty_registry: pendingModel.unresolved.length,
    resolved_compatibility_records: pendingModel.relationships.length,
    intact_bundle_reopened: pendingOpened.success,
    internally_consistent_unauthored_record: alternateRejected.outcome,
    construction_outcome: pendingConstruction.outcome,
  },
  reference_presence: {
    omitted_destination_is_absent: true,
    explicit_empty_destination: expectation(empty.result).related_entity_ids,
    independently_equal_ledger_entries: absenceConstruction.result.equal_semantic_ledger_entries,
    passed_reopen_cases: ["omitted", "empty"],
    rehashed_fabricated_empty: fabricatedEmpty.outcome,
    rehashed_fabricated_absence: fabricatedAbsence.outcome,
  },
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
    missing_reference: unresolved.outcome,
    rehashed_invalid_reference: rehashed.outcome,
    rehashed_unauthored_entity: changed.outcome },
};
await writeFile(join(staged, "host-evidence.json"), JSON.stringify(evidence, null, 2) + "\n");
console.log(JSON.stringify(evidence, null, 2));
