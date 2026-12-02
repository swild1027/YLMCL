import { randomUUID } from "node:crypto";
import { setTimeout as sleep } from "node:timers/promises";

// The UI returns before a slow disk has necessarily finished the final save.
// Observe that same graceful stop, never terminate the JVM to make the test pass.
export async function stopQaServer(rpc) {
  const status = async () => (await rpc("status")).state;
  const initial = await status();
  if (initial === "stopped" || initial === "failed") return;
  if (initial !== "stopping") {
    try {
      await rpc("stop", { requestId: randomUUID().replaceAll("-", "") });
    } catch (error) {
      if (!error.message.includes("等待正常停服超时")) throw error;
    }
  }
  const deadline = Date.now() + 180000;
  while (Date.now() < deadline) {
    const state = await status();
    if (state === "stopped") return;
    if (state !== "stopping") throw Error("unexpected stop state: " + state);
    await sleep(500);
  }
  throw Error("server did not complete its final save");
}
