import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import fs from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";

export async function buildTerminalFixture(java, dir) {
  const home = path.dirname(java);
  const run = promisify(execFile);
  const source = path.join(dir, "TerminalFixture.java");
  await fs.writeFile(
    source,
    String.raw`
import java.io.*;
import java.lang.management.ManagementFactory;
public class TerminalFixture {
  public static void main(String[] args) throws Exception {
    System.out.println("Done (0.1s)! For help, type help");
    System.out.println("JVM Options: " + ManagementFactory.getRuntimeMXBean().getInputArguments());
    System.out.println("Property: " + System.getProperty("fixture.label"));
    System.out.println("[Server/INFO]: <Alex> Hello from test");
    System.err.println("\u001b[31m[Server/WARN]: Colored stderr\u001b[0m");
    var reader = new BufferedReader(new InputStreamReader(System.in));
    for (String line; (line = reader.readLine()) != null;) {
      if (line.equals("stop")) break;
      if (line.equals("list")) System.out.println("[Server/INFO]: There are 2 of a max of 20 players online: Alex, River");
      if (line.equals("flood")) {
        for (int i = 0; i < 10000; ++i) System.out.println("bulk-row-" + i);
      }
      if (line.equals("tps") || line.equals("tps-ok")) {
        String first = line.equals("tps") ? "14.2" : "20.0";
        System.out.println("[Server/INFO]: TPS from last 1m, 5m, 15m: " + first + ", 19.5, 20.0");
      }
    }
    System.err.print("stderr on exit without newline");
  }
}`,
  );
  await run(path.join(home, "javac.exe"), ["-d", dir, source], {
    windowsHide: true,
  });
  const jar = path.join(dir, "terminal-fixture.jar");
  await run(
    path.join(home, "jar.exe"),
    ["cfe", jar, "TerminalFixture", "-C", dir, "TerminalFixture.class"],
    { windowsHide: true },
  );
  return jar;
}

export async function checkJvmEditor({ inFrame, capture }) {
  const toggle = 'document.querySelector(".jvm-toolbar button").click()';
  await inFrame(`${toggle}; const flags = document.querySelector(".jvm-source textarea");
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,'value').set.call(flags,'-Xms256M -Xmx640M "-Dfixture.label=Hello World"'); flags.dispatchEvent(new Event("input",{bubbles:true})); void 0`);
  await capture("jvm-source");
  await inFrame(`${toggle}; void 0`);
  assert.equal(
    await inFrame('document.querySelector("input[type=range]").value'),
    "640",
  );
  await inFrame(`const slider = document.querySelector('input[type=range]');
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(slider,'768'); slider.dispatchEvent(new Event("input",{bubbles:true})); void 0`);
  const checkbox =
    'document.querySelector(".jvm-visual input[type=checkbox]").click()';
  await inFrame(`${checkbox}; ${toggle}; void 0`);
  const getSource = () =>
    inFrame('document.querySelector(".jvm-source textarea").value');
  let source = await getSource();
  assert.match(source, /-Xms768M -Xmx768M -XX:\+UseG1GC/);
  assert.ok(source.includes('"-Dfixture.label=Hello World"'));
  await inFrame(`${toggle}; ${checkbox}; void 0`);
  source = await getSource();
  assert.doesNotMatch(source, /UseG1GC/);
  assert.match(source, /-Xms768M -Xmx768M/);
  assert.ok(source.includes('"-Dfixture.label=Hello World"'));
  await capture("jvm-controls");
}

export async function checkTerminal({ inFrame, poll, capture, cpuSample }) {
  const click = (text) =>
    inFrame(
      `[...document.querySelectorAll("nav button, #content button")].find(b=>b.textContent===${JSON.stringify(text)}).click();void 0`,
    );
  const output = () =>
    inFrame('document.querySelector(".raw-terminal")?.innerText ?? ""');
  await click("玩家");
  await poll(() => inFrame('!!document.querySelector(".player-response")'), "player page");
  await click("查询在线玩家");
  await poll(() => inFrame('document.querySelector(".player-response")?.innerText.includes("Alex, River")'), "live roster stays with player object");
  await click("运行");
  await poll(() => inFrame('!!document.querySelector(".observation[data-warning]")'), "recent warning");
  await inFrame('document.querySelector(".observation[data-warning]").click();void 0');
  await poll(() => inFrame('document.querySelector(".event-context .selected-line")?.textContent.includes("Colored stderr")'), "exact warning with neighboring output");
  await capture("incident-context");
  await click("返回运行概况");
  await click("终端");
  await poll(
    async () => (await output()).includes("Property: Hello World"),
    "quoted JVM argument reached Java",
  );
  assert.match(await output(), /-Xms768M, -Xmx768M/);
  await click("玩家聊天");
  assert.match(await output(), /<Alex> Hello from test/);
  assert.doesNotMatch(await output(), /Colored stderr/);
  await click("警告与报错");
  await poll(
    async () => (await output()).includes("Colored stderr"),
    "colored stderr warning",
  );
  assert.doesNotMatch(await output(), /<Alex>/);
  assert.equal(
    await inFrame(
      'document.querySelector(".terminal-line > span").style.color',
    ),
    "rgb(249, 117, 131)",
  );
  await click("全部日志");
  const command = (value) =>
    inFrame(`(() => { const commandField = document.querySelector(".terminal-panel input[autocomplete=off]");
    commandField.value = ${JSON.stringify(value)};
    commandField.dispatchEvent(new KeyboardEvent("keydown", {key:"Enter"})); })()`);
  for (let index = 1; index <= 3; ++index) {
    await command("tps");
    await poll(
      async () =>
        (await output()).split("14.2, 19.5, 20.0").length - 1 === index,
      "TPS report " + index,
    );
    assert.equal(
      await inFrame('document.querySelector(".tps-warning").hidden'),
      index < 3,
    );
  }
  await capture("terminal-tps");
  await command("tps-ok");
  await poll(
    () => inFrame('document.querySelector(".tps-warning").hidden'),
    "TPS recovered",
  );
  const recall = await inFrame(`(() => {
    const field = document.querySelector(".terminal-panel input[autocomplete=off]");
    field.dispatchEvent(new KeyboardEvent("keydown", {key:"ArrowUp"}));
    return field.value;
  })()`);
  assert.equal(recall, "tps-ok");
  const cpuBefore = await cpuSample();
  const burstStart = performance.now();
  await command("flood");
  await poll(async () => (await output()).includes("bulk-row-9999"), "latest line after 10,000 records");
  const burstMs = Math.round(performance.now() - burstStart);
  const cpuAfter = await cpuSample();
  if (cpuBefore !== null && cpuAfter !== null) console.log("Terminal renderer task CPU during burst (ms):",Math.round((cpuAfter-cpuBefore)*1000));
  const count = await inFrame('document.querySelectorAll(".terminal-line").length');
  assert.ok(count > 0 && count < 100, "terminal only mounts its viewport");
  const selection = await inFrame(`(() => {
    const out = document.querySelector(".raw-terminal");
    out.dispatchEvent(new Event("pointerdown"));
    const range = document.createRange();
    range.selectNodeContents(document.querySelector(".terminal-rows"));
    const selection = getSelection(); selection.removeAllRanges(); selection.addRange(range);
    const text = selection.toString(); selection.removeAllRanges();
    document.dispatchEvent(new Event("pointerup"));
    return text;
  })()`);
  assert.ok(selection.includes("bulk-row-9000") && selection.includes("bulk-row-9999"), "native multi-row selection includes retained history");
  const old = await inFrame(`(() => {
    const out=document.querySelector(".raw-terminal"); out.dispatchEvent(new Event("pointerdown"));
    const line=[...out.querySelectorAll(".terminal-line")].find(n=>n.textContent.includes("bulk-row-9000"));
    const range=document.createRange();range.selectNodeContents(line);
    const sel=getSelection();sel.removeAllRanges();sel.addRange(range);
    document.dispatchEvent(new Event("pointerup"));window.selectedReceiptNode=line;
    return sel.toString();
  })()`);
  assert.match(old,/bulk-row-9000/);
  const previous=await inFrame('rpc("logTail",{cursor:null}).then(v=>v.cursor.offset)');
  await inFrame('rpc("command",{line:"flood"})');
  await poll(async()=>await inFrame('rpc("logTail",{cursor:null}).then(v=>v.cursor.offset)')>=previous+10000,"second JVM flood finished");
  await poll(()=>inFrame('getSelection().toString().includes("bulk-row-9000") && window.selectedReceiptNode.isConnected'),"native selection survived eviction");
  await inFrame('getSelection().removeAllRanges();void 0');
  await poll(()=>inFrame('!window.selectedReceiptNode.isConnected'),"release reading snapshot");
  console.log("10,000 console messages:", count, "mounted rows;", burstMs, "ms to observe final row (includes test sampling); native selection spans the retained 1,000");
}
