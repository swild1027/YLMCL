import test from "node:test";
import assert from "node:assert/strict";
import { selectUiProcesses, summarizeSamples } from "../scripts/native-metrics.mjs";
import { isProductionPath } from "../scripts/candidate-fingerprint.mjs";

const rootStart = "2026-10-30T12:00:00Z";
const childStart = "2026-10-30T12:00:01Z";
const row = (pid: number, parentPid: number, name: string, cpuSeconds = 0, startedAt = childStart) => ({ pid, parentPid, name, cpuSeconds, startedAt, workingSetBytes: 100, privateBytes: 80 });

test("UI tree includes nested WebViews while excluding games, unrelated WebViews and stale parents", () => {
  const rows = [
    row(1, 0, "ylmcl-desktop.exe", 0, rootStart),
    row(2, 1, "msedgewebview2.exe"), row(3, 2, "msedgewebview2.exe"),
    row(4, 1, "javaw.exe"), row(5, 4, "msedgewebview2.exe"),
    row(6, 100, "msedgewebview2.exe"),
    row(7, 1, "msedgewebview2.exe", 0, "2026-10-29T12:00:00Z"),
  ];
  assert.deepEqual(selectUiProcesses(rows.reverse(), 1, rootStart).map((p) => p.pid).sort(), [1, 2, 3]);
  assert.deepEqual(selectUiProcesses(rows, 1, "different-process-creation"), []);
  assert.deepEqual(selectUiProcesses([], 1, rootStart), []);
});

test("CPU normalization distinguishes one logical core from whole-machine percent", () => {
  const result = summarizeSamples([
    { elapsedSeconds: 0, processes: [row(1, 0, "ylmcl.exe", 10), row(2, 1, "msedgewebview2.exe", 20)] },
    { elapsedSeconds: 10, processes: [row(1, 0, "ylmcl.exe", 10.5), row(2, 1, "msedgewebview2.exe", 20.5)] },
  ], 32);
  assert.equal(result.singleCorePercent, 10);
  assert.equal(result.machinePercent, 0.3125);
  assert.equal(result.meanWorkingSetBytes, 200);
  assert.equal(result.meanPrivateBytes, 160);
  assert.equal(result.webviewPresentInEverySample, true);
});

test("PID reuse never inherits CPU counters and process churn is explicit", () => {
  const result = summarizeSamples([
    { elapsedSeconds: 0, processes: [row(1, 0, "ylmcl.exe", 100)] },
    { elapsedSeconds: 2, processes: [row(1, 0, "ylmcl.exe", 3, "2026-10-30T12:00:09Z")] },
  ], 8);
  assert.equal(result.cpuSeconds, 0);
  assert.equal(result.unmatchedProcesses, 1);
  assert.equal(result.disappearedProcesses, 1);
  assert.equal(result.webviewPresentInEverySample, false);
});

test("missing durations and invalid counters cannot produce a false CPU pass", () => {
  assert.equal(summarizeSamples([], 8).singleCorePercent, null);
  assert.equal(summarizeSamples([{ elapsedSeconds: 0, processes: [] }], 8).singleCorePercent, null);
  assert.throws(() => summarizeSamples([], 0));
  assert.throws(() => summarizeSamples([{ elapsedSeconds: 1, processes: [] }, { elapsedSeconds: 1, processes: [] }], 8));
  assert.throws(() => summarizeSamples([
    { elapsedSeconds: 0, processes: [row(1, 0, "ylmcl.exe", 5)] },
    { elapsedSeconds: 1, processes: [row(1, 0, "ylmcl.exe", 4)] },
  ], 8));
});

test("production fingerprint includes business/contract/new UI and both locks, excluding generated and private data", () => {
  for (const path of ["Cargo.lock", "frontend/src-tauri/Cargo.lock", "crates/ylmcl-app/src/instance_service.rs", "crates/ylmcl-contract/src/instances.rs", "frontend/src/components/NativeRuntime.tsx", "frontend/src-tauri/capabilities/main-window.json", "frontend/public/skins/steve.png", "frontend/pnpm-lock.yaml"]) assert.equal(isProductionPath(path), true, path);
  for (const path of ["target/m1-evidence/data/instance.json", "frontend/src-tauri/target/out.rs", "frontend/node_modules/lib.js", "frontend/src-tauri/gen/schemas/acl.json", "frontend/test-results/private.json", "frontend/.env", "docs/ROADMAP.md", "crates/ylmcl-app/tests/app_service.rs"]) assert.equal(isProductionPath(path), false, path);
});
