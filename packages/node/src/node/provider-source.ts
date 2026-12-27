import { lstat, readFile, readdir, realpath, stat } from "node:fs/promises";
import { isAbsolute, relative, resolve, sep } from "node:path";
import { parse } from "yaml";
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

export async function readProviderSourceInputs(
  projectRoot: string,
  architecture_namespace: string,
): Promise<ProviderSourceInputs> {
  const root = await realpath(projectRoot);
  const projectPath = resolve(root, "PROJECT.yaml");
  await literalPath(root, projectPath);
  if (!(await stat(projectPath)).isFile()) {
    throw new RepositoryError("provider_registry.invalid", "PROJECT.yaml must be a regular source file");
  }
  const project_metadata = await readFile(projectPath);
  const architecture = parse(new TextDecoder("utf-8", { fatal: true }).decode(project_metadata))?.architecture_documentation;
  if (architecture?.architecture_namespace !== architecture_namespace) {
    throw new RepositoryError("provider_registry.invalid", "Working source namespace differs from the opened provider");
  }

  const directory: unknown = architecture.adr_directory === undefined ? "adrs" : architecture.adr_directory;
  const parts = typeof directory === "string" ? directory.replace(/\/+$/u, "").split("/") : [];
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
      await literalPath(root, path);
      if (!(await stat(path)).isFile()) {
        throw new RepositoryError("provider_registry.invalid", "Provider source is not a regular file: " + path);
      }
      entries.push([relative(root, path).split(sep).join("/"), await readFile(path)]);
    }
  }
  entries.sort(([left], [right]) => Buffer.compare(Buffer.from(left), Buffer.from(right)));
  return Object.freeze({ architecture_namespace, project_metadata, documents: Object.freeze(Object.fromEntries(entries)) });
}
