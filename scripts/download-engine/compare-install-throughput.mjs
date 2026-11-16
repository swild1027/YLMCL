import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { readFile, writeFile } from "node:fs/promises";

const [baseline, candidate, output, baselineCommit, candidateCommit] = process.argv.slice(2);
assert.ok(baseline && candidate && output && baselineCommit && candidateCommit,
  "usage: node compare-install-throughput.mjs <baseline.exe> <candidate.exe> <new-output.json> <baseline-sha> <candidate-sha>");
const evidence = {
  baseline_commit: baselineCommit,
  candidate_commit: candidateCommit,
  fixture: "512 unique known-size SHA-1 artifacts, mixed 4/16/64 KiB; HTTP loopback; cold isolated cache; fixed global/origin/preparation=16; no prefetch; every installed byte checked",
  metric: "install() return after transaction commit; baseline includes inline GC, candidate schedules GC; runtime settles after timing",
  samples: [],
};
await writeFile(output, JSON.stringify(evidence, null, 2), { flag: "wx" });

async function run(binary) {
  let stdout = "", stderr = "", stopped = false;
  const child = spawn(binary, [], { windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
  child.stdout.setEncoding("utf8").on("data", value => stdout += value);
  child.stderr.setEncoding("utf8").on("data", value => stderr += value);
  const timer = setTimeout(() => { stopped = true; child.kill(); }, 120_000);
  const code = await new Promise((resolve, reject) => child.once("error", reject).once("close", resolve))
    .finally(() => clearTimeout(timer));
  assert.equal(stopped, false, "audit watchdog stopped a sample; partial evidence retained");
  assert.equal(code, 0, stderr);
  const row = JSON.parse(stdout.trim().split(/\r?\n/).at(-1));
  assert.equal(row.files, 512);
  assert.equal(row.network_bytes, 14_643_200);
  assert.equal(row.verified, true);
  return row;
}

for (let round = 0; round < 20; round++) {
  for (const arm of round % 2 ? ["candidate", "baseline"] : ["baseline", "candidate"]) {
    evidence.samples.push({ round, arm, ...await run(arm === "baseline" ? baseline : candidate) });
    await writeFile(output, JSON.stringify(evidence, null, 2));
  }
  console.log(JSON.stringify({ round: round + 1, rows: evidence.samples.length }));
}
evidence.summary = ["baseline", "candidate"].map(arm => {
  const times = evidence.samples.filter(row => row.arm === arm).map(row => row.elapsed_ms).sort((a, b) => a - b);
  return { arm, runs: times.length, p50_ms: times[9], p95_ms: times[18], min_ms: times[0], max_ms: times.at(-1) };
});
await writeFile(output, JSON.stringify(evidence, null, 2));
assert.deepEqual(JSON.parse(await readFile(output, "utf8")), evidence);
console.log(JSON.stringify(evidence.summary));
