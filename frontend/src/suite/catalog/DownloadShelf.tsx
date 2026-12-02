import { TransferProgress } from "./TransferProgress";
import { useCallback } from "react";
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
  const load = useCallback(() => ctx.rpc("extensionLibrary"), [ctx, revision]);
  const [data, retry] = useRead(load);
  const count = data && "value" in data ? (data.value.active?.length ?? 0) : 0;
  if (!data || "error" in data)
    return (
      <Feedback data={data} retry={retry} waiting="正在读取本机下载记录…" />
    );
  return (
    <section>
      <div className="catalog-file-filter">
        <h2>本机已下载</h2>
        <button onClick={retry}>刷新</button>
      </div>
      <p className="catalog-caption">
        各台服共用这份下载库。文件在库里，不等于已经装进服务器。
      </p>
      {!!count && (
        <TransferProgress
          ctx={ctx}
          initial={data.value.active}
          settled={retry}
        />
      )}
      {data.value.lastFailure && (
        <p role="alert">上次操作未完成：{data.value.lastFailure}</p>
      )}
      {data.value.issues.map((e, i) => (
        <p key={i} role="alert">
          {e}
        </p>
      ))}
      {!count && !data.value.items.length && (
        <p className="catalog-feedback">
          还没有下载文件。到「发现资源」选择一个发行版即可。
        </p>
      )}
      <ul className="catalog-file-list">
        {data.value.items.map((r: LibraryItem) => (
          <li key={r.key}>
            <div>
              <strong>{r.title}</strong>
              <p>{r.choice.file_name}</p>
              <small>
                {labels[r.choice.loader]} · Minecraft {r.choice.game_version}
                {r.available === false ? " · 文件已移除" : ""}
              </small>
            </div>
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
              {canStage(target, r.choice.loader, r.choice.game_version) &&
                r.available !== false && (
                  <button
                    disabled={busy}
                    onClick={() =>
                      void operate(
                        () => ctx.rpc("extensionStage", { key: r.key }),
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
                    准备安装
                  </button>
                )}
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}
