import assert from "node:assert/strict";
import { mkdtemp, readdir, readFile, rm, rmdir, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { pathToFileURL } from "node:url";

const installedSource = process.env.ADR_KIT_CURATED_SOURCE_DIR;
const binding = installedSource
  ? "@system-of-thought/adr-kit/node/curated"
  : "../dist/node/curated.js";
const { exportCuratedSource, getCuratedSource, listCuratedEntries } = await import(binding);

test("offline discovery and export use the canonical curated bytes", async () => {
  const { namespace, entries, selections } = await listCuratedEntries();
  const sources = installedSource
    ? pathToFileURL(join(installedSource, "/"))
    : new URL("../../../src/adr_kit/curated_data/", import.meta.url);
  const filenames = (await readdir(sources)).filter(name => name.startsWith("ADR-")).sort();
  assert.deepEqual(entries.map(entry => entry.filename).sort(), filenames);
  for (const [selection, classification] of [["foundations", "foundation"], ["operational", "operational"]]) {
    assert.deepEqual([...selections[selection]].sort(), entries
      .filter(entry => entry.classification === classification).map(entry => entry.id).sort());
  }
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
    if (installedSource) {
      const installed = new URL(`../generated/curated/${entries[0].filename}`, import.meta.resolve(binding));
      const original = await readFile(installed);
      const tamperedOutput = join(directory, "tampered.yaml");
      try {
        await writeFile(installed, Buffer.concat([original, Buffer.from("# smoke-test corruption")]));
        await assert.rejects(exportCuratedSource(namespace, id, tamperedOutput), /digest mismatch/);
        await assert.rejects(readFile(tamperedOutput), { code: "ENOENT" });
      } finally {
        await writeFile(installed, original);
      }
    }
  } finally {
    await rm(output, { force: true });
    await rmdir(directory);
  }
});
