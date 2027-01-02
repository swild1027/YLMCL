import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { readFile } from "node:fs/promises";
import { createReadStream } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

/** Start a development build of the hidden GPUI fixture, not a running launcher. */
export async function startReplay({ binary, profile, output, onStderr = (data) => process.stderr.write(data) }) {
  if (!["player", "operator"].includes(profile)) throw new Error("Expected player or operator profile");
  const child = spawn(resolve(binary), ["--ui-replay", `agent-${profile}`, resolve(output)], {
    windowsHide: true,
    stdio: ["pipe", "pipe", "pipe"],
  });
  child.stderr.on("data", onStderr);
  const reader = createInterface({ input: child.stdout });
  const pending = new Map();
  let next = 0;
  let shutdown = false;
  let rejectReady, resolveReady;
  const ready = new Promise((ok, reject) => { resolveReady = ok; rejectReady = reject; });
  let resolveExit;
  const exit = new Promise((ok) => { resolveExit = ok; });
  function fail(error) {
    rejectReady(error);
    for (const request of pending.values()) request.reject(error);
    pending.clear();
  }
  child.once("error", (err) => { fail(err); resolveExit({ error: err }); });
  child.stdin.on("error", fail);
  child.once("close", (code, signal) => {
    shutdown = true;
    fail(new Error(`GPUI agent exited: ${code ?? signal}`));
    resolveExit({ code, signal });
  });
  reader.on("line", (line) => {
    try {
      const message = JSON.parse(line);
      if (message.event === "ready") {
        if (message.protocol !== 1 || message.backend !== "gpui") throw new Error("Unsupported GPUI agent protocol");
        resolveReady(message);
      } else if (message.event === "idle_timeout" || message.event === "command_limit") {
        fail(new Error(message.event));
      } else if (message.id == null && !message.ok) {
        fail(new Error(message.error || "Invalid protocol request"));
      } else if (pending.has(message.id)) {
        pending.get(message.id).resolve(message);
        pending.delete(message.id);
      }
    } catch (err) {
      fail(err);
      if (!shutdown) child.kill();
    }
  });
  function guarded(promise, timeoutMs, label) {
    let timer;
    return Promise.race([
      promise,
      new Promise((_, reject) => {
        timer = setTimeout(() => {
          if (!shutdown) child.kill();
          reject(new Error(`Timeout: ${label}`));
        }, timeoutMs);
      }),
    ]).finally(() => clearTimeout(timer));
  }
  let info;
  try {
    info = await guarded(ready, 12_000, "GPUI session start");
  } catch (err) {
    child.stdin.end();
    if (!shutdown) child.kill();
    await exit;
    throw err;
  }
  const session = {
    info,
    exited: exit,
    async send(action) {
      if (shutdown) throw new Error("The GPUI session is closed");
      const id = ++next;
      const line = JSON.stringify({ id, action }) + "\n";
      if (Buffer.byteLength(line) > 16_384) throw new Error("Request exceeds 16 KiB");
      const response = new Promise((resolve, reject) => pending.set(id, { resolve, reject }));
      child.stdin.write(line);
      return guarded(response, 30_000, action.op);
    },
    async close({ exitTimeoutMs = 8_000 } = {}) {
      try {
        if (!shutdown) await session.send({ op: "close" });
      } finally {
        child.stdin.end();
        const result = await guarded(exit, exitTimeoutMs, "GPUI session exit");
        if (result.code !== 0) throw result.error ?? new Error(`GPUI agent exit code: ${result.code ?? result.signal}`);
      }
    },
  };
  return session;
}

async function runInteractive(options) {
  const session = await startReplay(options);
  // Do not print a shell prompt among the JSON replies. Each subsequent input
  // line is one action, so the caller can choose based on the previous reply.
  const input = createInterface({ input: process.stdin, crlfDelay: Infinity, terminal: false });
  session.exited.then(() => input.close());
  console.log(JSON.stringify({...session.info, mode: "interactive", output: resolve(options.output)}));
  try {
    for await (const line of input) {
      if (!line.trim()) continue;
      let action;
      try {
        action = JSON.parse(line);
        if (!action || typeof action.op !== "string") throw new Error("Expected an action object with op");
      } catch (error) {
        console.log(JSON.stringify({ id: null, ok: false, error: error.message }));
        continue;
      }
      if (action.op === "close") break;
      try {
        console.log(JSON.stringify(await session.send(action)));
      } catch (error) {
        console.log(JSON.stringify({ id: null, ok: false, error: error.message }));
      }
    }
  } finally {
    input.close();
    await session.close();
  }
  console.log(JSON.stringify({event: "closed"}));
}

async function readReply(output, requestId) {
  if (!output || (requestId !== undefined && !/^[1-9]\d*$/.test(requestId))) {
    throw new Error("Usage: node scripts/gpui/agent-client.mjs --reply <output directory> [request ID]");
  }
  const input = createReadStream(resolve(output, "agent.ndjson"), { encoding: "utf8" });
  const lines = createInterface({ input, crlfDelay: Infinity });
  let result;
  try {
    for await (const line of lines) {
      if (!line.trim()) continue;
      const reply = JSON.parse(line);
      if (!Number.isInteger(reply.id)) continue;
      if (requestId !== undefined) {
        if (reply.id === Number(requestId)) { result = reply; break; }
      } else if (!reply.result?.closing) {
        result = reply;
      }
    }
  } finally {
    lines.close();
    input.destroy();
  }
  if (!result) throw new Error("No matching reply in agent.ndjson");
  console.log(JSON.stringify(result));
}

async function run() {
  const [binary, profile, output, input, ...extra] = process.argv.slice(2);
  if (binary === "--reply" && !input && !extra.length) return readReply(profile, output);
  if (!binary || !profile || !output || !input || extra.length) {
    throw new Error("Usage: node scripts/gpui/agent-client.mjs <development exe> <player|operator> <new output directory> <--live|actions.json>");
  }
  const options = { binary, profile, output };
  if (input === "--live") return runInteractive(options);
  const actions = JSON.parse(await readFile(input, "utf8"));
  if (!Array.isArray(actions) || actions.length < 1 || actions.length > 499 ||
      actions.some((action) => !action || typeof action.op !== "string" || action.op === "close")) {
    throw new Error("actions.json must contain 1–499 action objects; close is automatic");
  }
  const session = await startReplay(options);
  try {
    for (const action of actions) {
      const message = await session.send(action);
      console.log(JSON.stringify(message));
      if (!message.ok) throw new Error(message.error);
    }
  } finally {
    await session.close();
  }
}
if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  run().catch((error) => { console.error(error.message); process.exitCode = 1; });
}
