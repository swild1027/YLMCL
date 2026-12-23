// The disposable GPUI profile compiles only the embedded JDK 17 witness.
// The copy button writes to the replay's private clipboard, never the OS.
import { startReplay } from "./agent-client.mjs";
import { mkdir, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import assert from "node:assert/strict";

const [binary, output] = process.argv.slice(2);
assert(binary && output && process.env.YLMCL_COMPAT_JDK);
const root = resolve(output);
await mkdir(root);
const id = id => ({by:"id",id});
const label = name => ({by:"label",name});
for (const variant of ["launch-exit", "launch-invalid", "launch-ok"]) {
  process.env.YLMCL_REPLAY_LIBRARY = variant;
  const app = await startReplay({binary, profile:"player", output:join(root, variant)});
  const send = async (op, args={}) => {
    const response = await app.send({op,...args});
    assert(response.ok, JSON.stringify(response));
    return response.result;
  };
  const snapshots = {};
  const shot = async name => { snapshots[name] = await send("screenshot"); };
  const wait = (target, absent=false) => send("wait_for",{target,absent,timeout_ms:5000});
  const click = target => send("click",{target});
  const inspect = () => send("inspect",{query:"player-stage"});
  try {
    await send("resize", variant==="launch-ok" ? {width:920,height:640}:{width:1280,height:800});
    await wait(id("play"));
    await send("pause",{ms:350});
    const selection = (await inspect()).selected;
    if (variant==="launch-ok") {
      await click(label("游戏库"));
      await wait(id("library-play:"+selection));
      await click(id("library-play:"+selection));
    } else {
      await click(id("play"));
    }
    if (variant!=="launch-invalid") {
      await wait(id("launch-near-action"));
      await send("pause",{ms:1220});
      await shot("running");
    }
    if (variant==="launch-ok") {
      await wait(id("launch-near-action"),true);
      assert.equal((await inspect()).busy,false);
      await send("pause",{ms:400});
      await wait(id("copy-launch-problem"),true);
      await shot("done");
    } else {
      await wait(id("copy-launch-problem"));
      await send("pause",{ms:420});
      await wait(label(variant==="launch-exit"?"复制本次日志":"复制启动信息"));
      await shot("failed");
      await click(id("copy-launch-problem"));
      const copied=(await inspect()).launchCopy;
      assert.equal(copied.masked,true);
      assert.equal(copied.witness,variant==="launch-exit");
      assert.equal(copied.error,variant==="launch-invalid");
      await shot("copied");
      if (variant === "launch-invalid") {
        await wait(id("inspect-launch-game"));
        await click(id("inspect-launch-game"));
        await wait(id("copy-launch-problem"), true);
        await send("pause", {ms:350});
        await wait(id("review-game-files"));
        await shot("target");
        assert.equal((await inspect()).managed, selection);
      } else {
        await click(id("dismiss-launch-problem"));
        await wait(id("copy-launch-problem"),true);
        await wait(id("play"));
      }
    }
    if (variant==="launch-exit") {
      // The overview starts the same instance directly, without a second dialog.
      // Dismissing the first notice must not swallow this failure.
      await click(id("card-manage"));
      await wait(id("play-this-game"));
      await click(id("play-this-game"));
      await wait(id("launch-near-action"));
      await send("pause",{ms:500});
      await shot("overview");
      await wait(id("copy-launch-problem"));
      await send("pause",{ms:380});
      await wait(label("复制本次日志"));
      await shot("again");
      await click(id("dismiss-launch-problem"));
      await wait(id("copy-launch-problem"),true);
      await wait(id("play-this-game"));
      await wait(id("task-launch-state"),true);
    }
    assert.equal((await inspect()).selected,selection);
    console.log("PASS", variant);
  } finally {
    await writeFile(join(root,variant+".json"),JSON.stringify(snapshots,null,2));
    await app.close();
  }
}
