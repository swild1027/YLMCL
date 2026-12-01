// Local preview controller. No network transport, external plugin edits, or implicit stop.
import fs from "node:fs/promises";
import path from "node:path";
import { randomUUID } from "node:crypto";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { pathToFileURL } from "node:url";
import { setTimeout as sleep } from "node:timers/promises";

export function managerRpc(executable, manager) {
  const exec = promisify(execFile);
  return async (op, args = {}) => {
    const call = exec(executable, ["request", manager], {
      windowsHide: true,
      timeout: 150000,
    });
    call.child.stdin.end(JSON.stringify({ protocol: 1, op, ...args }));
    const response = JSON.parse((await call).stdout);
    if (response.error) throw Error(response.error);
    return response.value;
  };
}

export async function requestView(session) {
  const id = randomUUID().replaceAll("-", "");
  const job = path.join(session, id),
    tmp = path.join(session, id + ".tmp");
  await fs.writeFile(tmp, id, { flag: "wx" });
  try {
    // Atomically publish only if the mailbox is empty. rename can replace another caller's request.
    await fs.link(tmp, path.join(session, "request"));
  } catch (error) {
    if (error.code === "EEXIST")
      throw Error(
        "已有取点请求等待游戏侧领取；未覆盖它，也没有提交第二份。请确认测试服正在使用此会话。",
      );
    throw error;
  } finally {
    await fs.unlink(tmp);
  }
  const end = Date.now() + 30000;
  while (Date.now() < end) {
    const files = await fs.readdir(job).catch((e) => {
      if (e.code !== "ENOENT") throw e;
      return [];
    });
    if (files.includes("failed"))
      throw Error(await fs.readFile(path.join(job, "failed"), "utf8"));
    if (files.includes("ready")) return { id, ready: path.join(job, "ready") };
    await sleep(50);
  }
  throw Error(
    "没有收到固定快照。请确认测试服已加载组件和本次会话参数。任务号：" + id,
  );
}

async function main() {
  const [action, exe, manager, root, existing, destination] =
    process.argv.slice(2);
  if (
    !["prepare", "take", "finish", "list", "restore-copy"].includes(action) ||
    ![exe, manager, root].every((p) => p && path.isAbsolute(p))
  )
    throw Error(
      "用法：node preview.mjs <prepare|take|finish|list|restore-copy> <预览套件exe> <管理目录> <测试服目录> [任务号或回退点ID] [恢复到的新目录]",
    );
  const rpc = managerRpc(exe, manager);
  const { id } = await rpc("register", { root });
  if (action === "list") {
    const list = await rpc("worldPoints", { id });
    console.table(
      list.points.map((p) => ({
        回退点: p.id,
        取点时间: new Date(p.createdAtMs).toLocaleString(),
        文件数: p.fileCount,
        新增打包字节: p.addedPackedBytes,
      })),
    );
    console.log("仓库文件长度合计：" + list.repositoryBytes + " B");
    return;
  }
  if (action === "restore-copy") {
    if (
      !/^[a-f0-9]{32}$/.test(existing ?? "") ||
      !destination ||
      !path.isAbsolute(destination)
    )
      throw Error("请提供回退点 ID 和尚不存在的新目录绝对路径。");
    const restored = await rpc("restoreWorldPoint", {
      id,
      point: existing,
      destination,
      requestId: randomUUID().replaceAll("-", ""),
    });
    console.log("世界副本已恢复，未修改原服：" + restored.destination);
    return;
  }
  const { session } = await rpc("forgeCaptureSession", { id });
  if (action === "prepare") {
    console.log(
      "测试服下次启动时使用 JVM 参数（整个参数用引号包住）：\n-Dylmcl.capture.session=" +
        session,
    );
    return;
  }
  const requestId =
    action === "finish" ? existing : (await requestView(session)).id;
  if (!/^[a-f0-9]{32}$/.test(requestId ?? "")) throw Error("需要有效的任务号");
  console.log("正在入库，任务号：" + requestId);
  console.log(
    JSON.stringify(await rpc("ingestForgePoint", { id, requestId }), null, 2),
  );
}
if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href
)
  main().catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
