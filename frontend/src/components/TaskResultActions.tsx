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
import FileReceipt from "./FileReceipt";
import { loaderLabel } from "../lib/resourcePresentation";
const Runtime = lazy(() => import("./NativeRuntime"));
export const gameInstallKind = (kind: DownloadTaskSnapshot["kind"]) =>
  ["install", "pack", "pack_import"].includes(kind);

export default function TaskResultActions({
  task,
}: {
  task: DownloadTaskSnapshot;
}) {
  const id = task.instance_id!;
  const { instances, refresh, error, loading, refreshing } =
    useNativeInstances();
  const [open, setOpen] = useState(false);
  useEffect(() => {
    void refresh().catch(() => {});
  }, [refresh, id, task.task_id]);
  const instance = instances.find((i) => i.id === id);
  const receipt =
    task.kind === "resource" ? receiptFromResult(task.result, id) : null;
  const game = gameInstallKind(task.kind);
  const Title = game ? "h2" : "h3";
  const manageMods =
    task.kind === "mod_update" ||
    receipt?.relative_path
      .replaceAll("\\", "/")
      .split("/")
      .at(-2)
      ?.toLowerCase() === "mods";
  const ready = !!instance && !error && !loading && !refreshing;
  const detail =
    "#instances?" +
    new URLSearchParams({
      version: id,
      tab: manageMods ? "mods" : "overview",
      fromTask: task.task_id,
    });
  return (
    <section className="journey-result" aria-label="安装结果">
      <div>
        <Title>
          {instance?.name ??
            (loading || refreshing ? "正在读取实例…" : "实例不在当前列表")}
        </Title>
        {receipt && <p>{resourceNextStep(receipt.relative_path)}</p>}
        {game && ready && (
          <p>
            {instance.components
              .map(
                (c) =>
                  (c.id === "game" || c.id === "minecraft"
                    ? "Minecraft"
                    : loaderLabel(c.id)) +
                  " " +
                  c.version,
              )
              .join(" · ")}
            {!instance.installed && " · 尚需完成游戏安装"}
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
            aria-label={"启动游戏「" + instance.name + "」"}
            onClick={() => setOpen(true)}
          >
            <Play size={15} />
            启动游戏
          </button>
        )}
        <a className="button task-result-link" href={detail}>
          {manageMods ? "打开 Mod 管理" : "查看游戏实例"}{" "}
          <ArrowRight size={15} />
        </a>
      </div>
      {receipt && ready && (
        <FileReceipt key={receipt.receipt_id} receipt={receipt} />
      )}
      {open && instance && (
        <Dialog
          title={"启动 · " + instance.name}
          onClose={() => setOpen(false)}
        >
          <div className="dialog-body">
            <Suspense fallback={<p role="status">正在读取启动条件…</p>}>
              <Runtime
                key={id}
                instance={instance}
                compact
                autoStart
                onViewDiagnostics={(attempt) => {
                  setOpen(false);
                  location.hash = diagnosticsHash(id, attempt);
                }}
              />
            </Suspense>
          </div>
        </Dialog>
      )}
    </section>
  );
}
