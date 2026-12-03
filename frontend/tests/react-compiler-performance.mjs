// Run from frontend/: node tests/react-compiler-performance.mjs
// Same production component, props, browser and updates; only the compiler changes.
import assert from "node:assert/strict";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite";
import react from "@vitejs/plugin-react";
import { chromium } from "playwright";

const root = fileURLToPath(new URL("../", import.meta.url));
const entry = path.join(root, "src", "probe-launch-record.js");
const fixture = `
  import { createElement } from "react";
  import { createRoot } from "react-dom/client";
  import { flushSync } from "react-dom";
  import LaunchRecord from "./components/LaunchRecord";
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  const records = Array.from({length: 64}, (_, i) => ({
    id: "run-" + i, started_unix_ms: 1700000000000 + i * 60000,
    instance_id: "game", finished: true, java_task_id: null, session_id: null, error: null,
  }));
  const props = {instance: {id: "game", name: "Test", components: []},
    records, onSelect() {}, sessions: [], launchButton: null};
  export function render(settingsSaved, index = 0) {
    flushSync(() => root.render(createElement(LaunchRecord, {
      ...props, settingsSaved, selected: records[index],
    })));
  }
`;

async function bundle(optimized) {
  const [result] = await build({
    root, mode: "native", logLevel: "error",
    configFile: optimized ? path.join(root, "vite.config.ts") : false,
    define: { __YLMCL_NATIVE__: "true", "process.env.NODE_ENV": '"production"' },
    plugins: [{
      name: "launch-record-fixture",
      resolveId(id) { if (id === entry) return id; },
      load(id) { if (id === entry) return fixture; },
    }, ...(optimized ? [] : [react()])],
    build: { lib: { entry, name: "Probe", formats: ["iife"] }, target: "es2022", write: false },
  });
  return result.output.find((chunk) => chunk.isEntry).code;
}

const browser = await chromium.launch({ executablePath: process.env.BROWSER_EXECUTABLE });
async function sample(script) {
  const page = await browser.newPage();
  try {
    await page.addScriptTag({content: script});
    return await page.evaluate(() => {
      let calls = 0;
      const original = Date.prototype.toLocaleString;
      Date.prototype.toLocaleString = function (...args) {
        calls++;
        return original.apply(this, args);
      };
      Probe.render(false);
      Probe.render(true);
      calls = 0;
      const start = performance.now();
      for (let i = 0; i < 30; i++) Probe.render(i % 2 === 1);
      const elapsed = performance.now() - start;
      const repeatedCalls = calls;
      Probe.render(false, 1);
      return {
        repeatedCalls, elapsed, selected: document.querySelector("select").value,
        html: document.body.querySelector("div").innerHTML,
      };
    });
  } finally {
    await page.close();
  }
}
try {
  const [off, on] = await Promise.all([bundle(false), bundle(true)]);
  for (const reverse of [false, true, false]) {
    const runs = [];
    for (const script of reverse ? [on, off] : [off, on]) runs.push(await sample(script));
    const [baseline, candidate] = reverse ? runs.reverse() : runs;
    assert.equal(candidate.html, baseline.html);
    assert.equal(candidate.selected, "run-1");
    assert.ok(candidate.repeatedCalls < baseline.repeatedCalls);
    console.log("Unchanged timestamps formatted:", baseline.repeatedCalls, "→", candidate.repeatedCalls,
      "; 30 updates (ms):", baseline.elapsed.toFixed(1), "→", candidate.elapsed.toFixed(1));
  }
} finally {
  await browser.close();
}
