import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";

const [binding, suppliedExecutor, root, mode] = process.argv.slice(2);
const executor = suppliedExecutor === "-" ? undefined : suppliedExecutor;
const { applyConsumerTransaction, installedConsumerExecutor, recoverConsumerTransaction } = await import(pathToFileURL(binding));
const relativePath = "adrs/logical/working.yaml";
const content = Buffer.from("node revision\n");
const prior = Buffer.from("python revision\n");
const preimages = { [relativePath]: prior };

async function validate(scope) {
  assert.deepEqual(await readFile(join(scope, relativePath)), content);
  assert.equal(await readFile(join(scope, "PROJECT.yaml"), "utf8"), "name: consumer\n");
  assert.equal(await readFile(join(scope, "adrs/logical/unaffected.yaml"), "utf8"), "unchanged\n");
}

if (mode === "recover") {
  await recoverConsumerTransaction(executor, root);
} else if (mode === "interrupt") {
  // Kill the real executor after it emits its applied barrier, before admission
  // of the post-state. The surviving journal is reopened by the other host.
  const child = spawn(executor ?? await installedConsumerExecutor(), ["apply", root], { stdio: ["pipe", "pipe", "inherit"] });
  const exited = new Promise(resolve => child.on("exit", resolve));
  child.stdin.write(JSON.stringify({
    writes: [{ relative_path: relativePath, content: Array.from(content) }],
    preimages: { [relativePath]: Array.from(prior) },
  }) + "\n");
  for await (const line of createInterface({ input: child.stdout })) {
    const event = JSON.parse(line);
    await validate(event.path);
    if (event.event === "staged") {
      child.stdin.write("staged-valid\n");
    } else {
      assert.equal(event.event, "applied");
      console.log("applied");
      const input = createInterface({ input: process.stdin });
      for await (const command of input) {
        assert.equal(command, "interrupt");
        assert(child.kill());
        break;
      }
      break;
    }
  }
  assert.notEqual(await exited, 0);
} else {
  const after = mode === "reject" ? () => { throw new Error("failed post-apply validation"); } : validate;
  await applyConsumerTransaction(executor, root, [{ relativePath, content }], preimages, validate, after);
}
