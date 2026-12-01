import { lazy, Suspense, useEffect, useState } from "react";
import { ArrowRight, Play } from "lucide-react";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import {
  diagnosticsHash,
  receiptFromResult,
  resourceNextStep,
} from "../lib/playerJourney";
import type { DownloadTaskSnapshot } from "../lib/nativeDownloadTasks";
import Dialog from "./Dialog";
const Runtime = lazy(() => import("./NativeRuntime"));
const Installed = lazy(() =>
  import("../pages/ResourceTools").then((m) => ({
    default: m.InstalledResourceDialog,
  })),
);

export default function TaskResultActions({
  task,
}: {
  task: DownloadTaskSnapshot;
}) {
  const id = task.instance_id!;
  const { instances, refresh, error, loading, refreshing } =
    useNativeInstances();
  const [open, setOpen] = useState<"launch" | "receipt" | null>(null);
  useEffect(() => {
    void refresh().catch(() => {});
  }, [refresh, id, task.task_id]);
  const instance = instances.find((i) => i.id === id);
  const receipt =
    task.kind === "resource" ? receiptFromResult(task.result, id) : null;
  const game = ["install", "pack", "pack_import"].includes(task.kind);
  const ready = !!instance && !error && !loading && !refreshing;
  const detail =
    "#instances?" +
    new URLSearchParams({
      version: id,
      tab: task.kind === "mod_update" ? "mods" : "overview",
      fromTask: task.task_id,
    });
  return (
    <section className="journey-result" aria-label="安装结果">
      <div>
        <small>{receipt ? "安装记录" : "目标实例"}</small>
        <h3>
          {instance?.name ??
            (loading || refreshing ? "正在读取实例…" : "实例不在当前列表")}
        </h3>
        {receipt && <p>{resourceNextStep(receipt.relative_path)}</p>}
        {game && ready && (
          <p>
            {instance.installed
              ? "安装已完成，可以启动这份游戏。"
              : "实例已登记，还需要完成游戏安装。"}
          </p>
        )}
        {error && (
          <p role="alert">
            {error}{" "}
            <button
              className="text-button"
              onClick={() => void refresh().catch(() => {})}
            >
              重新读取
            </button>
          </p>
        )}
      </div>
      <div className="journey-actions">
        {game && ready && instance.installed && (
          <button
            className="button button-primary"
            onClick={() => setOpen("launch")}
          >
            <Play size={15} />
            启动「{instance.name}」
          </button>
        )}
        {receipt && ready && (
          <button
            className="button button-primary"
            onClick={() => setOpen("receipt")}
          >
            核对本次安装
          </button>
        )}
        <a className="button task-result-link" href={detail}>
          查看游戏实例 <ArrowRight size={15} />
        </a>
      </div>
      {open === "launch" && instance && (
        <Dialog title={"启动 · " + instance.name} onClose={() => setOpen(null)}>
          <div className="dialog-body">
            <Suspense fallback={<p role="status">正在读取启动条件…</p>}>
              <Runtime
                key={id}
                instance={instance}
                compact
                autoStart
                onViewDiagnostics={(attempt) => {
                  setOpen(null);
                  location.hash = diagnosticsHash(id, attempt);
                }}
              />
            </Suspense>
          </div>
        </Dialog>
      )}
      {open === "receipt" && receipt && (
        <Suspense fallback={<p role="status">正在读取安装记录…</p>}>
          <Installed
            instanceId={id}
            receiptId={receipt.receipt_id}
            onClose={() => setOpen(null)}
          />
        </Suspense>
      )}
    </section>
  );
}
