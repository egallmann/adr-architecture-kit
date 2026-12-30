import { constants } from "node:fs";
import { lstat, open, readdir, realpath } from "node:fs/promises";
import { isAbsolute, relative, resolve, sep } from "node:path";
import { isMap, isScalar, parseDocument } from "yaml";
import { fileURLToPath } from "node:url";
import { RepositoryError } from "../errors.js";

export interface ProviderSourceInputs {
  readonly architecture_namespace: string;
  readonly project_metadata: Uint8Array;
  readonly documents: Readonly<Record<string, Uint8Array>>;
}

const sourceKinds = ["logical", "physical", "physical-system", "physical-component"];

function missing(error: unknown): boolean {
  return error instanceof Error && "code" in error && error.code === "ENOENT";
}

async function literalPath(root: string, path: string, optional = false): Promise<boolean> {
  try {
    const actual = await realpath(path);
    const fromRoot = relative(root, actual);
    if (fromRoot === ".." || fromRoot.startsWith(".." + sep) || isAbsolute(fromRoot)) {
      throw new RepositoryError("provider_registry.invalid", "Provider source path must stay in its scope: " + path);
    }
    if (actual !== path) {
      throw new RepositoryError("provider_registry.invalid", "Provider source path must have one literal locator: " + path);
    }
    return true;
  } catch (error) {
    if (optional && missing(error)) {
      try {
        await lstat(path);
      } catch (lookupError) {
        if (missing(lookupError)) return false;
        throw lookupError;
      }
    }
    throw error;
  }
}

const scopeError = () => new RepositoryError("provider_registry.invalid", "Ambiguous PROJECT.yaml architecture scope");

async function readLiteralSource(root: string, path: string): Promise<Uint8Array> {
  const flags = constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0);
  const file = await open(path, flags);
  try {
    const original = await file.stat({ bigint: true });
    const verify = async () => {
      await literalPath(root, path);
      const current = await lstat(path, { bigint: true });
      if (!current.isFile() || !original.isFile() || current.dev !== original.dev ||
          current.ino !== original.ino || current.size !== original.size ||
          current.mtimeNs !== original.mtimeNs || current.ctimeNs !== original.ctimeNs) {
        throw new RepositoryError("provider_registry.invalid", "Provider source changed or is not a regular file: " + path);
      }
    };
    await verify();
    const bytes = await file.readFile();
    await verify();
    return bytes;
  } finally {
    await file.close();
  }
}

export async function readProviderProject(root: string): Promise<Uint8Array> {
  const canonical = await realpath(root);
  return readLiteralSource(canonical, resolve(canonical, "PROJECT.yaml"));
}

function literalMapping(node: unknown): Map<string, unknown> {
  if (!isMap(node) || (node.tag && node.tag !== "tag:yaml.org,2002:map")) throw scopeError();
  const entries = new Map<string, unknown>();
  for (const { key, value } of node.items) {
    if (!isScalar(key) || typeof key.value !== "string" || key.value === "<<" || entries.has(key.value)) {
      throw scopeError();
    }
    entries.set(key.value, value);
  }
  return entries;
}

export function projectArchitectureScope(project: Uint8Array): ReadonlyMap<string, string> {
  const document = parseDocument(new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(project), {
    schema: "yaml-1.1",
    merge: false,
  });
  if (document.errors.length) throw scopeError();
  const architecture = literalMapping(document.contents).get("architecture_documentation");
  const scope = new Map<string, string>();
  if (architecture === undefined) return scope;
  for (const [key, value] of literalMapping(architecture)) {
    if (key !== "architecture_namespace" && key !== "adr_directory") continue;
    if (!isScalar(value) || typeof value.value !== "string" || (value.tag && value.tag !== "tag:yaml.org,2002:str")) {
      throw scopeError();
    }
    scope.set(key, value.value);
  }
  return scope;
}

/** Read original ADR sources from an explicit project root before compilation. */
export async function readRepositorySourceInputs(projectRoot: string | URL): Promise<ProviderSourceInputs> {
  return readProviderSourceInputs(projectRoot);
}

export async function readProviderSourceInputs(
  projectRoot: string | URL,
  expectedNamespace?: string,
): Promise<ProviderSourceInputs> {
  const root = await realpath(projectRoot instanceof URL ? fileURLToPath(projectRoot) : projectRoot);
  const projectPath = resolve(root, "PROJECT.yaml");
  const project_metadata = await readLiteralSource(root, projectPath);
  const architecture = projectArchitectureScope(project_metadata);
  const architecture_namespace = architecture.get("architecture_namespace");
  if (!architecture_namespace) {
    throw new RepositoryError("provider_registry.invalid", "PROJECT.yaml missing architecture_documentation.architecture_namespace");
  }
  if (expectedNamespace !== undefined && architecture_namespace !== expectedNamespace) {
    throw new RepositoryError("provider_registry.invalid", "Working source namespace differs from the opened provider");
  }

  const directory = architecture.get("adr_directory") ?? "adrs";
  const parts = directory.replace(/\/+$/u, "").split("/");
  if (!parts.length || parts.some(part => !part || part === "." || part === ".." || /[\\:]/u.test(part))) {
    throw new RepositoryError("provider_registry.invalid", "Provider adr_directory must be a relative source directory");
  }

  const adrRoot = resolve(root, ...parts);
  await literalPath(root, adrRoot, true);
  const entries: [string, Uint8Array][] = [];
  for (const kind of sourceKinds) {
    const sourceDir = resolve(adrRoot, kind);
    if (!(await literalPath(root, sourceDir, true))) continue;
    for (const name of await readdir(sourceDir)) {
      if (!name.endsWith(".yaml")) continue;
      const path = resolve(sourceDir, name);
      entries.push([relative(root, path).split(sep).join("/"), await readLiteralSource(root, path)]);
    }
  }
  entries.sort(([left], [right]) => Buffer.compare(Buffer.from(left), Buffer.from(right)));
  return Object.freeze({ architecture_namespace, project_metadata, documents: Object.freeze(Object.fromEntries(entries)) });
}
