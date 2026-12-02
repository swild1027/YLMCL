import { useEffect, useRef, useState } from "react";
import {
  ConfirmPoint,
  partKeys,
  displayNames,
  partLabels,
  type Confirm,
} from "./PointConfirmation";
import { actionHint } from "../lib/actionHints";
import { createStatusRefresh } from "../lib/statusRefresh";
import {
  intent,
  reason,
  type Activity,
  type Mode,
  type PageContext,
  type Point,
  type Scope,
} from "./contract";
import {
  assetChange,
  backupSize,
  pointAssets,
  pointModeHint,
  presentStorage,
} from "./pointPresentation";

const when = (seconds: number) =>
  new Date(seconds * 1000).toLocaleString("zh-CN");
const active = (job: Activity | null) =>
  job?.phase === "packing" || job?.phase === "capturing";

export function WorldPoints({ ctx }: { ctx: PageContext }) {
  const { rpc } = ctx;
  const [mode, setMode] = useState<Mode>(),
    [job, setJob] = useState<Activity | null>(null);
  const [list, setList] = useState<{
    points: Point[];
    repositoryBytes: number;
  }>();
  const [scope, setScope] = useState<Scope | null>(null),
    [selected, select] = useState("");
  const [sending, send] = useState(false),
    [error, setError] = useState(""),
    [readError, setReadError] = useState("");
  const [spec, confirm] = useState<Confirm | null>(null);
  const name = useRef<HTMLInputElement>(null);
  const [copying,setCopying] = useState(false);
  const refresh = useRef<(reload?: boolean) => void>(() => {});
  const inFlight = useRef<string | null>(null);
  const generation = useRef(0);
  useEffect(() => {
    const ctl = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let listDirty = true,
      previous = "";
    const observer = createStatusRefresh(
      async () => {
        clearTimeout(timer);
        if (document.hidden) return;
        const [receipt, current] = await Promise.all([
          rpc("pointActivity"),
          rpc("onlinePointMode"),
        ]);
        if (ctl.signal.aborted) return;
        setMode(current);
        setJob(receipt);
        setReadError("");
        ctx.stateChanged(current.state);
        const version =
          (receipt?.requestId ?? "") + "/" + (receipt?.phase ?? "");
        if (version !== previous) {
          listDirty = true;
          previous = version;
        }
        if (
          active(receipt) ||
          inFlight.current ||
          current.probing ||
          current.pending ||
          ["starting", "stopping"].includes(current.state)
        )
          timer = setTimeout(
            observer.request,
            active(receipt) || inFlight.current
              ? 750
              : current.slowProbe
                ? 7000
                : 2000,
          );
        if (listDirty && !active(receipt)) {
          listDirty = false;
          try {
            const [points, assets] = await Promise.all([
              rpc("worldPoints"),
              rpc("worldPointAssetSettings").catch(() => null),
            ]);
            if (!ctl.signal.aborted) {
              setList(points);
              setScope(assets);
            }
          } catch (e) {
            listDirty = true;
            throw e;
          }
        }
      },
      (e) => setReadError(reason(e)),
      ctl.signal,
      0,
    );
    refresh.current = (reload = false) => {
      if (reload) listDirty = true;
      observer.request();
    };
    const visible = () => {
      if (!document.hidden) refresh.current(true);
    };
    document.addEventListener("visibilitychange", visible);
    observer.request();
    return () => {
      ctl.abort();
      clearTimeout(timer);
      refresh.current = () => {};
      document.removeEventListener("visibilitychange", visible);
    };
  }, [rpc, ctx]);
  async function create() {
    if (!mode || inFlight.current || active(job)) return;
    const args = mode.pending
      ? { name: mode.pending.name, requestId: mode.pending.requestId }
      : { name: name.current?.value.trim() ?? "", requestId: intent() };
    inFlight.current = args.requestId;
    send(true);
    setError("");
    refresh.current();
    try {
      const result = await rpc(
        mode.pending || mode.active ? "createOnlinePoint" : "createWorldPoint",
        args,
      );
      select(result.id);
      if (name.current) name.current.value = "";
      if (result.stagingRetained)
        ctx.notify("回退点已保存，临时副本仍待清理。");
    } catch (e) {
      setError(reason(e));
    } finally {
      inFlight.current = null;
      send(false);
      refresh.current(true);
    }
  }
  const point = list?.points.find((p) => p.id === selected) ?? list?.points[0];
  async function rollback(p: Point) {
    const turn = ++generation.current;
    try {
      const { current, available } = await rpc("worldPointRestoreOptions", {
        point: p.id,
      });
      if (turn !== generation.current) return;
      const drift = assetChange(p.assetScope, current);
      const notes = [
        drift && drift + "。当前：" + presentStorage(current) + "。",
        !available.pokemon &&
          [p.assetScope?.cobblemon, current.cobblemon].some(
            (x) => x && x !== "none",
          ) &&
          "宝可梦存储未能配对，不能单独恢复。",
        !available.balance &&
          [p.assetScope?.beconomy, current.beconomy].some(
            (x) => x && x !== "none",
          ) &&
          "当前账本不会被替换，余额可能与背包不一致。",
      ]
        .filter(Boolean)
        .join("");
      confirm({
        title: "回退「" + ctx.caption + "」？",
        label: "回退世界",
        available,
        warning: notes,
        description:
          "默认恢复：" +
          partKeys
            .filter((k) => available[k])
            .map((k) => displayNames[k])
            .join("、") +
          "。操作前自动保存当前状态。" +
          notes,
        run: async (parts) => {
          const v = await rpc("applyWorldPoint", {
            point: p.id,
            name: p.name,
            requestId: intent(),
            reviewedAssetSettings: current,
            restoreParts: parts,
          });
          const restored = partKeys
            .filter((k) => v.restoredParts[k])
            .map((k) => partLabels[k])
            .join("、");
          ctx.notify(
            (v.restoredParts.world
              ? "已回退世界：" + restored
              : "已恢复" + restored) + "。操作前的状态已自动留底。",
          );
          refresh.current(true);
        },
      });
    } catch (e) {
      setError(reason(e));
    }
  }
  const stopped = mode && ["stopped", "failed"].includes(mode.state);
  const busy = sending || active(job);
  const phase =
    job?.phase === "capturing"
      ? "正在等待游戏固定世界和玩家数据，可以离开此页。"
      : job?.phase === "packing"
        ? "正在保存新增数据块，可以离开此页。"
        : job?.phase === "saved"
          ? "回退点已保存 · 新增块数据 " + backupSize(job.addedPackedBytes)
          : job?.phase === "failed"
            ? job.error
            : job?.phase === "interrupted"
              ? "上次保存中断。请核对可继续的任务和已保存的回退点。"
              : "";
  return (
    <>
      <article className="worldpoint-create">
        <h2>给当前世界留一个回退点</h2>
        <p>
          一起保存地图、维度和玩家背包。相同的数据块只存一次，不包含服务端程序或外部数据库。
        </p>
        {mode &&
          (mode.supported || mode.enabled || mode.pending || !stopped) && (
            <div className="worldpoint-mode">
              <div>
                <strong>
                  {mode.active
                    ? "在线取点已启用"
                    : mode.enabled
                      ? "已配置在线取点"
                      : mode.supported
                        ? "可启用在线取点"
                        : "仅支持停服取点"}
                </strong>
                <p>{pointModeHint(mode, !!stopped)}</p>
              </div>
              {stopped &&
                !busy &&
                (mode.pending ? (
                  <button
                    onClick={() =>
                      confirm({
                        title: "放弃未完成的取点？",
                        label: "放弃",
                        description:
                          "只清理这次任务的临时文件，不改写世界或已保存的回退点。",
                        run: async () => {
                          await rpc("discardOnlinePoint", {
                            task: mode.pending!.requestId,
                            requestId: intent(),
                          });
                          refresh.current(true);
                        },
                      })
                    }
                  >
                    放弃未完成任务…
                  </button>
                ) : (
                  <>
                    {mode.enabled && !mode.installed && mode.supported && (
                      <button
                        onClick={() =>
                          confirm({
                            title: "补装内置组件？",
                            description: "下次开服时核对在线取点能力。",
                            label: "补装",
                            run: async () => {
                              await rpc("setOnlinePoints", {
                                enabled: true,
                                requestId: intent(),
                              });
                              refresh.current();
                            },
                          })
                        }
                      >
                        补装内置组件
                      </button>
                    )}
                    <button
                      onClick={() =>
                        confirm({
                          title: mode.enabled
                            ? "关闭在线取点？"
                            : "启用在线取点？",
                          label: mode.enabled ? "关闭" : "启用",
                          description: mode.enabled
                            ? "下次启动不加载组件，已有回退点不受影响。"
                            : "下次开服验证保存能力，不改写 mods、plugins 或原备份计划。取点临时需要一份存档空间。",
                          run: async () => {
                            await rpc("setOnlinePoints", {
                              enabled: !mode.enabled,
                              requestId: intent(),
                            });
                            refresh.current();
                          },
                        })
                      }
                    >
                      {mode.enabled ? "关闭在线取点…" : "启用在线取点…"}
                    </button>
                  </>
                ))}
            </div>
          )}
        <label className="field">
          回退点名称（可选）
          <input
            ref={name}
            maxLength={80}
            placeholder="例如：开荒第一周"
            disabled={!!busy || !!mode?.pending}
          />
        </label>
        <button
          className="primary"
          disabled={
            !mode || !!busy || !(stopped || mode.active || mode.pending)
          }
          onClick={() => void create()}
          {...actionHint(
            "给此刻的世界与背包一起留底。不替你停服，也不会开启定时备份。",
          )}
        >
          {busy
            ? "正在保存…"
            : mode?.pending
              ? mode.pending.sealed
                ? "继续保存这次回退点"
                : "继续查看这次取点"
              : mode?.active
                ? "创建在线回退点"
                : "创建世界回退点"}
        </button>
        <p role="status">
          {error ||
            (phase &&
              (!sending || job?.requestId === inFlight.current) &&
              (job?.name ? phase + " · " + job.name : phase)) ||
            (sending ? "请求已提交，正在确认状态。" : "")}
        </p>
      </article>
      {readError && (
        <p role="alert">
          {readError}{" "}
          <button onClick={() => refresh.current(true)}>重新读取</button>
        </p>
      )}
      <article>
        <header className="point-list-heading"><h2>已保存的回退点</h2><button onClick={()=>refresh.current(true)}>刷新</button></header>
        <p>
          {list
            ? list.points.length +
              " 个回退点 · 仓库文件合计 " +
              backupSize(list.repositoryBytes)
            : busy
              ? "保存完成后更新清单。"
              : "正在读取清单…"}
        </p>
        {point ? (
          <div className="backup-panes">
            <div className="point-choices">
              {list!.points.map((p) => (
                <button
                  key={p.id}
                  data-id={p.id}
                  aria-pressed={p.id === point.id}
                  onClick={() => {
                    ++generation.current;
                    select(p.id);
                    setError("");
                  }}
                >
                  <strong>{p.name || "世界回退点"}</strong>
                  <small>{when(p.createdAt)}</small>
                </button>
              ))}
            </div>
            <section className="backup-detail">
              <h3>{point.name || when(point.createdAt)}</h3>
              <p>
                {Object.keys(point.worlds).join("、")} · {point.fileCount}{" "}
                个文件
              </p>
              <dl className="point-sizes">
                <div>
                  <dt>存档原始大小</dt>
                  <dd>{backupSize(point.logicalBytes)}</dd>
                </div>
                <div>
                  <dt>本次新增入库块（含元数据）</dt>
                  <dd>{backupSize(point.addedPackedBytes)}</dd>
                </div>
              </dl>
              {[scope, point.assetScope].some(
                (s) => s && (s.beconomy !== "none" || s.cobblemon !== "none"),
              ) && (
                <small className="worldpoint-asset-note">
                  {[
                    point.assetScopeSource === "stoppedConfig" &&
                      "按停服配置核对",
                    ...pointAssets(point.assetScope),
                    assetChange(point.assetScope, scope),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </small>
              )}
              <p>恢复副本不会改动原服。要让玩家回到这一刻，请停服后再回退。</p>
              <div className="row">
                <button
                  onClick={async () => {
                    setCopying(true);
                    const turn=generation.current;
                    try {
                      const folder = await rpc("pick", { kind: "folder" });
                      if (!folder || !ctx.current() || generation.current !== turn) return;
                      const out = await rpc("restoreWorldPoint", {
                        point: point.id,
                        destination:
                          folder.replace(/[\\/]+$/, "") +
                          "/世界副本-" +
                          point.id.slice(0, 12),
                        requestId: intent(),
                      });
                      ctx.notify("世界副本已恢复到 " + out.destination);
                    } catch (e) {
                      setError(reason(e));
                    }finally{setCopying(false);}
                  }}
                  disabled={copying || !!busy}
                  {...actionHint("在新目录还原一份世界供检查；原服和玩家当前的进度不变。")}
                >
                  {copying ? "正在恢复副本…" : "恢复世界副本…"}
                </button>
                <button
                  data-world-rollback=""
                  {...actionHint("停服并确认后替换当前世界，替换前自动留一份现在的状态。")}
                  className="primary"
                  disabled={!stopped || !!busy}
                  onClick={() => void rollback(point)}
                >
                  回到这个时间点…
                </button>
                <button
                  disabled={!!busy}
                  onClick={() =>
                    confirm({
                      title:
                        "移除「" +
                        (point.name || when(point.createdAt)) +
                        "」？",
                      description:
                        "其他时间点不受影响。整理仓库后才会释放不再引用的数据块。",
                      label: "移除",
                      run: async () => {
                        await rpc("forgetWorldPoint", {
                          point: point.id,
                          requestId: intent(),
                        });
                        refresh.current(true);
                      },
                    })
                  }
                >
                  移除这个回退点…
                </button>
              </div>
            </section>
          </div>
        ) : (
          list && <p>还没有回退点。创建第一个后，就能在这里查看和恢复。</p>
        )}
        <div className="point-storage">
          <div>
            <strong>仓库空间</strong>
            <p>移除旧点后，可收回不再被引用的数据块。</p>
          </div>
          <button
            disabled={!!busy}
            onClick={() =>
              confirm({
                title: "整理仓库空间？",
                description: "清理未被任何回退点引用的数据块，已保存的点不变。",
                label: "整理",
                run: async () => {
                  const v = await rpc("compactWorldPoints", {
                    requestId: intent(),
                  });
                  ctx.notify(
                    "整理完成，本次释放 " + backupSize(v.releasedBytes),
                  );
                  refresh.current(true);
                },
              })
            }
          >
            整理未引用数据…
          </button>
        </div>
      </article>
      {spec && <ConfirmPoint spec={spec} close={() => confirm(null)} />}
    </>
  );
}
