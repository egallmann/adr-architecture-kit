/** Internal host binding for the shared guarded consumer journal executor. */
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

type WriteTarget = Readonly<{ relativePath: string; content: Uint8Array }>;
type Preimages = Readonly<Record<string, Uint8Array | null>>;
type Validation = (scope: string) => void | Promise<void>;
type Event = { event: "staged" | "applied"; path: string };

export async function applyConsumerTransaction(
  executor: string,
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
  await run(executor, root, "apply", plan, [validateStaged, validateApplied]);
}

export async function recoverConsumerTransaction(executor: string, root: string): Promise<void> {
  await run(executor, root, "recover", null, []);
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
}
