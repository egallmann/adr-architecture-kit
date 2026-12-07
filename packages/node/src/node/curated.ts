/** Read and export the installed, offline ADR-Kit curated corpus. */
import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { parse } from "yaml";

export interface CuratedEntry {
  id: string;
  key: string;
  title: string;
  classification: string;
  description: string;
  filename: string;
  digest: string;
  source_schema: string;
}

export interface CuratedCatalog {
  namespace: string;
  entries: CuratedEntry[];
  selections: Record<string, string[]>;
}

const directory = new URL("../generated/curated/", import.meta.url);

/** Return named selections, exact source schemas, and byte revision digests. */
export async function listCuratedEntries(): Promise<CuratedCatalog> {
  return parse(await readFile(new URL("catalog.yaml", directory), "utf8")) as CuratedCatalog;
}

export async function getCuratedSource(namespace: string, identity: string): Promise<Uint8Array> {
  const catalog = await listCuratedEntries();
  const matches = catalog.entries.filter((entry) => entry.id === identity);
  if (namespace !== catalog.namespace || matches.length !== 1) {
    throw new RangeError(`Unknown or ambiguous curated entry ${namespace}/${identity}`);
  }
  const { filename, digest } = matches[0]!;
  if (!/^ADR-L-[0-9]+-[a-z0-9-]+\.yaml(?![\s\S])/u.test(filename)) {
    throw new Error("Invalid curated source filename");
  }
  const data = await readFile(new URL(filename, directory));
  if (`sha256:${createHash("sha256").update(data).digest("hex")}` !== digest) {
    throw new Error(`Curated source digest mismatch for ${identity}`);
  }
  return data;
}

export async function exportCuratedSource(namespace: string, identity: string, destination: string): Promise<void> {
  const data = await getCuratedSource(namespace, identity);
  await writeFile(destination, data, { flag: "wx" });
}
