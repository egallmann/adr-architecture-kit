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
const sourceSet = (snapshot) => fixture[snapshot].map(([source_ref, original]) => ({
  source_ref,
  document: { ...original, schema_version: "1.8" },
}));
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
    reopen_expanded_alias_qualification(Path(entry["directory"]), entry["authority"])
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
      ? sdk.reopenExpandedAliasQualification(entry.directory, entry.authority)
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
const [construction, independent] = await both([
  { operation: "construct_authoring_set", authority, request },
  { operation: "compile_architecture", authority, request: { sources: proposed } },
]);
assert.equal(construction.success, true, JSON.stringify(construction));
assert.equal(independent.success, true, JSON.stringify(independent));
const output = construction.result;
assert.equal(output.outcome, "Constructed");
assert.equal(output.qualified_destinations, 19);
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
const [opened, rejected, mismatched, unavailable, invalid, unresolved] = await both([
  { directory, authority },
  { directory: await writeBundle("tampered", tampered), authority },
  { directory: await writeBundle("wrong-authority", wrongIndex), authority },
  { directory, authority: changedAuthority },
  { operation: "validate_authoring", authority, request: { sources: invalidSource } },
  { operation: "compile_architecture", authority, request: { sources: missingEndpoint } },
]);
assert.equal(opened.success, true);
assert.deepEqual(opened.result.model, output.model);
assert.equal(rejected.success, false);
assert.match(rejected.message, /registry digest mismatch/);
assert.match(mismatched.message, /profile or exact authority mismatch/);
assert.equal(unavailable.outcome, "Unavailable");
assert.equal(invalid.outcome, "Rejected");
assert.equal(unresolved.success, false);
assert.match(unresolved.message, /unresolved or ill-typed reference/);
assert.equal(unresolved.result, undefined);
const artifactHashes = Object.fromEntries(Object.entries(output.artifacts).map(([name, body]) =>
  [name, createHash("sha256").update(body).digest("hex")]));
const evidence = {
  ledger_entries: output.equal_semantic_ledger_entries,
  source_roots: output.candidate_basis.roots.length,
  model_fingerprint: output.model.fingerprint,
  artifact_sha256: artifactHashes,
  profile: opened.profile,
};
await writeFile(join(staged, "host-evidence.json"), JSON.stringify(evidence, null, 2) + "\n");
console.log(JSON.stringify(evidence, null, 2));
