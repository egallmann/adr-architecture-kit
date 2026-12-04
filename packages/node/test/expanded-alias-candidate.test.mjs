import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import Ajv from "ajv";

const root = new URL("../../../", import.meta.url);
const load = (relative) => JSON.parse(readFileSync(new URL(relative, root), "utf8"));

test("Node applies the same expanded alias constraints to authored and normalized leaves", () => {
  const { alias_cases: cases } = load(
    "contracts/architecture-interpretation/v1.5/resources/expanded-source-conformance.json",
  );
  const validator = new Ajv();
  const leaves = load("tests/fixtures/expanded-alias-schema-leaves.json");
  for (const [key, pointer, prefix] of leaves) {
    const [family, version, , schemaName] = key.split("/");
    const schema = load(`schema/${family}/v${version}/${schemaName}.json`);
    const leaf = pointer.split("/").slice(1).reduce((value, step) => value[step], schema);
    const valid = validator.compile(leaf);
    for (const [verdict, suffixes] of Object.entries(cases)) {
      for (const suffix of suffixes) {
        const alias = prefix + suffix;
        assert.equal(valid(alias), verdict === "accepted", JSON.stringify(alias));
      }
    }
  }
  const historical = load("schema/authoring/v1.7/adr-logical.schema.json");
  const validHistorical = validator.compile(historical.properties.alias_id);
  assert.equal(validHistorical("ADR-L-9999"), true);
  assert.equal(validHistorical("ADR-L-10000"), false);
});
