// Compare two CLI builds on two already installed, isolated copies of the
// same instance. Candidate starts with the legacy tree (no receipt).
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs/promises";
import { createInterface } from "node:readline";
import path from "node:path";
import { performance } from "node:perf_hooks";

const [oldCli, newCli, oldProfile, newProfile, cache, id, output] = process.argv.slice(2);
assert.ok(id && [oldCli, newCli, oldProfile, newProfile, cache, output].every((p) => p && path.isAbsolute(p)),
  "Use <baseline exe> <candidate exe> <baseline profile copy> <candidate profile copy> <cache> <instance id> <new output directory>");
assert.notEqual(await fs.realpath(oldProfile), await fs.realpath(newProfile), "isolate the derived trees");
await fs.mkdir(output);
const samples = [];

async function sample(label, binary, profile) {
  const started = performance.now();
  const proc = spawn(binary, ["instance", "install", "--data-dir", profile, "--id", id,
    "--cache", cache, "--concurrency", "low", "--download-source", "auto", "--json"],
    { windowsHide: true, env: { ...process.env, YLMCL_INSTALL_TIMING: "1" } });
  const events = [], stderr = [];
  let terminal, archives = 0, reused;
  const exit = new Promise((resolve, reject) => {
    proc.once("error", reject);
    proc.once("close", (code) => resolve({ code, elapsed: performance.now() - started }));
  });
  proc.stderr.on("data", (bytes) => stderr.push(bytes));
  const stream = createInterface({ input: proc.stdout, crlfDelay: Infinity });
  await Promise.all([exit, (async () => {
    for await (const line of stream) {
      events.push(line);
      try {
        const e = JSON.parse(line);
        if (e.event === "natives_extracted") archives++;
        if (e.event === "natives_reused") reused = { files: e.files, bytes: e.bytes };
        if (e.event === "done") terminal = e.outcome;
      } catch { /* Non-protocol diagnostics are kept in the raw log. */ }
    }
  })()]);
  const { code, elapsed } = await exit;
  const diagnostic = Buffer.concat(stderr).toString("utf8");
  await fs.writeFile(path.join(output, label + ".ndjson"), events.join("\n") + "\n");
  await fs.writeFile(path.join(output, label + ".stderr"), diagnostic);
  assert.equal(code, 0, diagnostic);
  assert.ok(terminal);
  assert.equal(terminal.bytes_downloaded, 0, "not a network comparison");
  assert.equal(terminal.files_installed, 0, "only the derived native node may run");
  const compilerTiming = /ylmcl timing: total=(\d+(?:\.\d+)?)ms[^\r\n]*/.exec(diagnostic);
  const result = {
    label, processMs: +elapsed.toFixed(1), installMs: compilerTiming && Number(compilerTiming[1]),
    // Timing comes from the producer, never from pipe arrival: the CLI can
    // deliver several progress lines in a batch.
    measuredNativeStageMs: Number(/\bnatives=(\d+(?:\.\d+)?)ms/.exec(diagnostic)?.[1]) || null,
    archives, reused: reused ?? null,
  };
  samples.push(result);
  console.log(JSON.stringify(result));
  return result;
}

const first = await sample("candidate-first-publish", newCli, newProfile);
assert.ok(first.archives > 0, "start without the candidate receipt");
for (let i = 0; i < 5; i++) {
  const baseline = async () => {
    const row = await sample(`baseline-${i + 1}`, oldCli, oldProfile);
    assert.equal(row.archives, first.archives);
  };
  const candidate = async () => {
    const row = await sample(`candidate-${i + 1}`, newCli, newProfile);
    assert.equal(row.archives, 0);
    assert.ok(row.reused && row.reused.files > 0);
  };
  for (const run of i % 2 === 0 ? [baseline, candidate] : [candidate, baseline]) await run();
}
await fs.writeFile(path.join(output, "samples.json"), JSON.stringify(samples, null, 2));
