/** Internal host binding for the shared guarded consumer journal executor. */
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

type WriteTarget = Readonly<{ relativePath: string; content: Uint8Array }>;
type Preimages = Readonly<Record<string, Uint8Array | null>>;
type Validation = (scope: string) => void | Promise<void>;
type Event = { event: "staged" | "applied"; path: string };

export async function installedConsumerExecutor(): Promise<string> {
  const target = process.platform + "-" + process.arch;
  const directory = new URL("../generated/consumer-executors/", import.meta.url);
  const executable = new URL(
    "adr-kit-consumer-transaction-" + target + (process.platform === "win32" ? ".exe" : ""),
    directory,
  );
  let matches: boolean;
  try {
    const manifest = JSON.parse(await readFile(new URL("manifest.json", directory), "utf8")) as {
      protocol: number;
      sha256: Record<string, string>;
    };
    const actual = createHash("sha256").update(await readFile(executable)).digest("hex");
    matches = manifest.protocol === 1 && manifest.sha256[target] === actual;
  } catch (error) {
    throw new Error("Packaged consumer executor unavailable for " + target, { cause: error });
  }
  if (!matches) throw new Error("Packaged consumer executor integrity check failed for " + target);
  return fileURLToPath(executable);
}

export async function applyConsumerTransaction(
  executor: string | undefined,
  root: string,
  writes: readonly WriteTarget[],
  preimages: Preimages,
  validateStaged: Validation,
  validateApplied: Validation = validateStaged,
): Promise<void> {
  const plan = {
    writes: writes.map(item => ({
      relative_path: item.relativePath,
      content: Array.from(item.content),
    })),
    preimages: Object.fromEntries(Object.entries(preimages).map(([path, bytes]) =>
      [path, bytes === null ? null : Array.from(bytes)])),
  };
  const validators = writes.length ? [validateStaged, validateApplied] : [];
  await run(executor ?? await installedConsumerExecutor(), root, "apply", plan, validators);
}

export async function recoverConsumerTransaction(executor: string | undefined, root: string): Promise<void> {
  await run(executor ?? await installedConsumerExecutor(), root, "recover", null, []);
}

async function run(
  executor: string,
  root: string,
  operation: "apply" | "recover",
  plan: object | null,
  validators: readonly Validation[],
): Promise<void> {
  const worker = spawn(executor, [operation, root], { stdio: ["pipe", "pipe", "pipe"] });
  let reported = "";
  let processError: Error | undefined;
  const exit = new Promise<number | null>(resolve => {
    worker.on("error", error => { processError = error; });
    worker.on("close", resolve);
  });
  worker.stderr.setEncoding("utf8").on("data", (text: string) => { reported += text; });
  worker.stdin.on("error", error => { processError ??= error; });
  if (plan === null) {
    worker.stdin.end();
  } else {
    worker.stdin.write(JSON.stringify(plan) + "\n");
  }
  const lines = createInterface({ input: worker.stdout });
  let index = 0;
  let validationError: unknown;
  try {
    for await (const line of lines) {
      const message = JSON.parse(line) as Event;
      const expected = (["staged", "applied"] as const)[index];
      const validate = validators[index];
      if (message.event !== expected || typeof message.path !== "string" || !validate) {
        throw new Error("Unexpected guarded transaction validation event");
      }
      await validate(message.path);
      index += 1;
      worker.stdin.write(expected + "-valid\n");
    }
  } catch (error) {
    validationError = error;
  } finally {
    lines.close();
    worker.stdin.end();
  }
  const status = await exit;
  if (status !== 0) {
    throw new Error(reported.trim() || processError?.message || "Guarded transaction failed", {
      cause: validationError ?? processError,
    });
  }
  if (validationError) throw validationError;
  if (processError) throw processError;
  if (index !== validators.length) throw new Error("Guarded transaction skipped required validation");
}
