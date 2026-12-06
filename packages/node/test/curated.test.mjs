import assert from "node:assert/strict";
import { mkdtemp, readFile, rm, rmdir } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { exportCuratedSource, getCuratedSource, listCuratedEntries } from "../dist/node/curated.js";

test("offline discovery and export use the canonical curated bytes", async () => {
  const { namespace, entries } = await listCuratedEntries();
  assert.equal(entries.length, 8);
  for (const entry of entries) {
    const canonical = new URL(`../../../src/adr_kit/curated_data/${entry.filename}`, import.meta.url);
    assert.deepEqual(await getCuratedSource(namespace, entry.id), await readFile(canonical));
  }
  const directory = await mkdtemp(join(tmpdir(), "adr-curated-"));
  const output = join(directory, "detached.yaml");
  try {
    const { id } = entries[0];
    await exportCuratedSource(namespace, id, output);
    await assert.rejects(exportCuratedSource(namespace, id, output), { code: "EEXIST" });
    assert.deepEqual(await readFile(output), await getCuratedSource(namespace, id));
    await assert.rejects(getCuratedSource("another-namespace", id), RangeError);
  } finally {
    await rm(output, { force: true });
    await rmdir(directory);
  }
});
