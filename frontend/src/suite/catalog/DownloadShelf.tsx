import CatalogArtwork from "../../components/CatalogArtwork";
import { TransferProgress } from "./TransferProgress";
import { useCallback, useState } from "react";
import { FolderOpen } from "lucide-react";
import type { LibraryItem, PageContext } from "../contract";
import {
  Feedback,
  labels,
  canStage,
  useRead,
  type Target,
  type Operate,
} from "./shared";
export function Saved({
  ctx,
  target,
  operate,
  busy,
  revision,
}: {
  ctx: PageContext;
  target: Target;
  operate: Operate;
  busy: boolean;
  revision: number;
}) {
  const [removing, setRemoving] = useState("");
  const load = useCallback(() => ctx.rpc("extensionLibrary"), [ctx]);
  const [data, retry] = useRead(load, revision);
  const [pending, refreshPending] = useRead(
    useCallback(
      () =>
        ctx.id && !ctx.remote ? ctx.rpc("pending") : Promise.resolve(null),
      [ctx],
    ),
    revision,
  );
  const refresh = useCallback(() => {
    retry();
    refreshPending();
  }, [retry, refreshPending]);
  const planned = new Set(
    pending && "value" in pending
      ? pending.value?.changes.flatMap((c) =>
          c.choice && ["install", "modInstall"].includes(c.kind)
            ? [c.choice.sha1]
            : [],
        )
      : [],
  );
  const count = data && "value" in data ? (data.value.active?.length ?? 0) : 0;
  if (!data || "error" in data)
    return (
      <Feedback data={data} retry={retry} waiting="正在读取本机下载记录…" />
    );
  return (
    <section>
      <div className="catalog-file-filter">
        <h2>本机已下载</h2>
        <button onClick={refresh}>刷新</button>
      </div>
      <p className="catalog-caption">
        各台服共用这份下载库。文件在库里，不等于已经装进服务器。
        {(!ctx.id ||
          (!ctx.remote &&
            (!target.kind ||
              target.kind === "Unknown" ||
              !target.version))) && (
          <button onClick={ctx.openServers}>选择或接入服务器</button>
        )}
      </p>
      <TransferProgress
        starting={busy}
        ctx={ctx}
        initial={data.value.active}
        settled={refresh}
      />
      {pending && "error" in pending && (
        <p role="alert">
          未能读取这台服的安装计划：{pending.error}。下载文件仍可管理。
        </p>
      )}
      {data.value.lastFailure && (
        <p role="alert">上次操作未完成：{data.value.lastFailure}</p>
      )}
      {data.value.issues.map((e, i) => (
        <p key={i} role="alert">
          {e}
        </p>
      ))}
      {!busy && !count && !data.value.items.length && (
        <p className="catalog-feedback">
          还没有下载文件。到「发现资源」选择一个发行版即可。
        </p>
      )}
      <ul className="catalog-file-list catalog-saved-list">
        {data.value.items.map((r: LibraryItem) => (
          <li key={r.key}>
            <div>
              <strong className="saved-project-title">
                <CatalogArtwork project={{ source: r.choice.source ?? "modrinth-v2", id: r.choice.project_id, icon: r.iconUrl ?? undefined }}>{null}</CatalogArtwork>
                {r.title}
              </strong>
              <p>{r.choice.file_name}</p>
              <small>
                {r.choice.source === "curseforge-v1" ? "CurseForge" : "Modrinth"} · {labels[r.choice.loader]} · 下载时匹配 Minecraft{" "}
                {r.choice.game_version}
                {r.available === false ? " · 文件已移除" : ""}
                {planned.has(r.choice.sha1) && " · 已列入这台服的安装计划"}
              </small>
            </div>
            {!canStage(target, r.choice.loader, target.version ?? "") && (
              <small className="catalog-suitability">
                {r.choice.loader === "datapack"
                  ? "数据包不会装入插件目录。定位 ZIP 后自行选择目标世界。"
                  : ctx.remote
                    ? "面板服不会从本机自动安装。可定位文件后通过面板上传。"
                    : !ctx.id
                      ? "尚未选择服务器。接入兼容的服务器后，可复用这份下载。"
                      : !target.version ||
                          !target.kind ||
                          target.kind === "Unknown"
                        ? "未识别这台服的核心或游戏版本，不能确认兼容性。可为已接入的兼容服务器准备安装。"
                        : "文件适用的平台与这台服不同，不能在这里安装。"}
              </small>
            )}
            <div className="catalog-actions">
              <button
                disabled={busy || r.available === false}
                onClick={() =>
                  void operate(
                    () => ctx.rpc("extensionReveal", { key: r.key }),
                    { kind: "saved", text: "已在文件管理器中定位下载文件。" },
                  )
                }
              >
                <FolderOpen size={16} />
                定位文件
              </button>
              {r.available === false && (
                <button
                  disabled={busy}
                  onClick={() =>
                    void operate(
                      () => ctx.rpc("extensionAcquire", { choice: r.choice }),
                      {
                        kind: "saved",
                        text: "已重新下载并校验：" + r.choice.file_name,
                      },
                    )
                  }
                >
                  重新下载
                </button>
              )}
              {planned.has(r.choice.sha1) && (
                <button onClick={ctx.openMaintenance}>查看或撤回计划</button>
              )}
              {!planned.has(r.choice.sha1) &&
                canStage(target, r.choice.loader, target.version ?? "") &&
                r.available !== false && (
                  <button
                    disabled={busy}
                    onClick={() =>
                      void operate(
                        () =>
                          ctx.rpc("extensionStage", {
                            key: r.key,
                            game: target.version,
                          }),
                        {
                          kind: "staged",
                          text:
                            "已加入「" +
                            ctx.caption +
                            "」的待执行改动，尚未安装。",
                        },
                      )
                    }
                  >
                    {target.version === r.choice.game_version
                      ? "准备安装"
                      : "核对版本并准备安装"}
                  </button>
                )}
              <button disabled={busy} onClick={() => setRemoving(r.key)}>
                移除下载
              </button>
            </div>
            {removing === r.key && (
              <div className="catalog-remove">
                <span>
                  仅移除本机下载库中的 {r.choice.file_name}
                  。已安装的文件和待安装计划不变。
                </span>
                <div className="catalog-actions">
                  <button onClick={() => setRemoving("")}>保留文件</button>
                  <button
                    disabled={busy}
                    onClick={() => {
                      setRemoving("");
                      void operate(
                        () => ctx.rpc("extensionRemove", { key: r.key }),
                        { kind: "info", text: "已从本机下载库移除。" },
                      );
                    }}
                  >
                    确认移除下载
                  </button>
                </div>
              </div>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}
