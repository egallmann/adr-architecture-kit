/** Host access to the opt-in expanded-alias qualification build. */
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { executeSemanticCoreRequest } from "./core.js";

const profile = "expanded-alias-candidate";
const artifacts = ["index", "entities", "relationships", "unresolved"] as const;
type Operation = "validate_authoring" | "construct_authoring_set" | "compile_architecture" | "open_repository" | "prepare_curated_sources";

export async function executeExpandedAliasQualification(
  operation: Operation,
  authority: Record<string, unknown>,
  request: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const result = await executeSemanticCoreRequest({
    core_contract_version: profile,
    operation,
    authority,
    request,
  });
  if (result.profile !== profile) {
    throw new Error("The installed core does not have the expanded-alias qualification route");
  }
  return result;
}

export async function reopenExpandedAliasQualification(
  directory: string,
  authority: Record<string, unknown>,
  sources: readonly Record<string, unknown>[],
): Promise<Record<string, unknown>> {
  const contents = await Promise.all(artifacts.map(async (name) => {
    const filename = `expanded-candidate-${name}.json`;
    const bytes = await readFile(join(directory, filename));
    return [filename, new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes)];
  }));
  return executeExpandedAliasQualification("open_repository", authority, {
    artifacts: Object.fromEntries(contents),
    sources,
  });
}
