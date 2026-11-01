import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import NativeRuntime from "../components/NativeRuntime";
import VirtualList from "../components/VirtualList";
import { scheduleStartupProbe } from "../lib/startupProbe";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeInstances,
  type ListInstancesResponse,
} from "../lib/nativeInstancesGateway";
import "./secondary.css";

export default function NativeInstances({
  onOpenJob,
}: {
  onOpenJob: (id: string) => void;
}) {
  const [result, setResult] = useState<ListInstancesResponse | null>(null);
  const [focused, setFocused] = useState("");
  const [query, setQuery] = useState("");
  const search = useDeferredValue(query);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [name, setName] = useState("");
  const [version, setVersion] = useState("");
  const [player, setPlayer] = useState("");
  const [java, setJava] = useState("");
  const [rename, setRename] = useState("");
  const [editJava, setEditJava] = useState("");
  const [editPlayer, setEditPlayer] = useState("");
  const [editMemory, setEditMemory] = useState(4096);
  const mounted = useRef(true);
  const command = useRef(false);
  const revision = useRef(0);

  useEffect(() => {
    if (result && !busy) return scheduleStartupProbe();
  }, [result, busy]);
  const editorInstance = useRef("");

  const reload = async () => {
    const current = ++revision.current;
    const actual = await nativeInstances.list();
    if (mounted.current && current === revision.current) setResult(actual);
  };
  const run = async (operation: () => Promise<void>) => {
    if (command.current) return;
    command.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await operation();
    } catch (cause) {
      if (mounted.current) setError(getErrorMessage(cause));
    } finally {
      command.current = false;
      if (mounted.current) setBusy(false);
    }
  };
  useEffect(() => {
    mounted.current = true;
    const current = ++revision.current;
    setBusy(true);
    void nativeInstances
      .list()
      .then((actual) => {
        if (mounted.current && current === revision.current) setResult(actual);
      })
      .catch((cause) => {
        if (mounted.current && current === revision.current)
          setError(getErrorMessage(cause));
      })
      .finally(() => {
        if (mounted.current && current === revision.current) setBusy(false);
      });
    return () => {
      mounted.current = false;
      revision.current++;
    };
  }, []);

  const rows = useMemo(
    () =>
      (result?.instances ?? []).filter((item) =>
        `${item.name} ${item.id} ${item.components.map((part) => `${part.id} ${part.version}`).join(" ")}`
          .toLowerCase()
          .includes(search.toLowerCase()),
      ),
    [result, search],
  );
  const instance =
    result?.instances.find((item) => item.id === focused) ?? null;

  useEffect(() => {
    if (!focused && result?.selected_instance_id)
      setFocused(result.selected_instance_id);
  }, [result, focused]);
  useEffect(() => {
    const actual = result?.instances.find((item) => item.id === focused);
    if (actual && editorInstance.current !== focused) {
      editorInstance.current = focused;
      setRename(actual.name);
      setEditJava(actual.java?.path ?? "");
      setEditPlayer(actual.identity.name);
      setEditMemory(actual.memory_mb ?? 4096);
    }
    // Refreshing the list must not discard an in-progress edit of the same instance.
  }, [focused, result]);

  return (
    <section
      className="secondary-page"
      aria-label="真实游戏实例"
      aria-busy={busy}
    >
      <header className="secondary-header">
        <div>
          <h1>游戏实例</h1>
          <p className="secondary-intro">
            真实模式 · 从本地应用服务读取持久记录
          </p>
        </div>
        <button
          className="button"
          disabled={busy}
          onClick={() => void run(reload)}
        >
          刷新
        </button>
      </header>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      {notice && <p role="status">{notice}</p>}
      {result === null ? (
        <p role="status">
          {busy ? "正在读取实例…" : "未能读取实例，请刷新重试。"}
        </p>
      ) : (
        <>
          <label className="field">
            查找实例
            <input
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
          </label>
          <p>
            {result.instances.length} 个真实实例；当前选择：
            {result.selected_instance_id ?? "未选择"}
          </p>
          {rows.length === 0 ? (
            <p>没有匹配的实例。可在下方创建。</p>
          ) : (
            <VirtualList
              items={rows}
              rowHeight={88}
              maxVisibleRows={4}
              ariaLabel="真实实例列表"
              renderItem={(item) => (
                <div className="instance-list-row">
                  <button
                    className="instance-identity"
                    disabled={busy}
                    aria-pressed={focused === item.id}
                    onClick={() => {
                      setFocused(item.id);
                      setRename(item.name);
                      setEditJava(item.java?.path ?? "");
                      setEditPlayer(item.identity.name);
                      setEditMemory(item.memory_mb ?? 4096);
                    }}
                  >
                    <strong>
                      {item.name}
                      {item.selected ? " · 当前实例" : ""}
                    </strong>
                    <span
                      style={{
                        overflow: "hidden",
                        textOverflow: "ellipsis",
                        whiteSpace: "nowrap",
                      }}
                    >
                      {item.components
                        .map((part) => `${part.id}: ${part.version}`)
                        .join(" · ")}
                    </span>
                  </button>
                  <span>
                    {item.installed ? "后端检测到安装标记" : "尚无安装标记"}
                  </span>
                </div>
              )}
            />
          )}
          {!!result.issues?.length && (
            <details>
              <summary>
                {result.issues.length} 条实例记录无法读取（原文件保留）
              </summary>
              <VirtualList
                items={result.issues}
                rowHeight={96}
                ariaLabel="实例记录问题"
                renderItem={(issue) => (
                  <div
                    style={{
                      height: 96,
                      overflow: "auto",
                      overflowWrap: "anywhere",
                    }}
                    tabIndex={0}
                  >
                    <p>{issue.path}</p>
                    <p>{issue.message}</p>
                  </div>
                )}
              />
            </details>
          )}
        </>
      )}
      {instance && (
        <section aria-label={`实例配置 ${instance.name}`}>
          <h2>{instance.name}</h2>
          <p>实例 ID：{instance.id}</p>
          <p style={{ overflowWrap: "anywhere" }}>
            游戏目录：{instance.game_dir}
          </p>
          <p>
            离线玩家：{instance.identity.name} · {instance.identity.uuid}
          </p>
          <p>
            Java：{instance.java?.path ?? "未指定"}
            {instance.java?.major ? ` · 主版本 ${instance.java.major}` : ""}
          </p>
          <p>
            来源：{instance.source.kind} · {instance.source.id}
          </p>
          <p>
            配置 schema：{instance.schema_version} · 安装修订：
            {instance.install_revision}
          </p>
          <form
            className="form-stack"
            onSubmit={(event) => {
              event.preventDefault();
              void run(async () => {
                await nativeInstances.rename({
                  instance_id: instance.id,
                  name: rename,
                });
                await reload();
              });
            }}
          >
            <label className="field">
              显示名称
              <input
                required
                value={rename}
                disabled={busy}
                onChange={(event) => setRename(event.target.value)}
              />
            </label>
            <div className="button-group">
              <button className="button" disabled={busy || !rename}>
                保存名称
              </button>
              <button
                type="button"
                className="button"
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    await nativeInstances.select({ instance_id: instance.id });
                    await reload();
                  })
                }
              >
                设为当前
              </button>
              <button
                type="button"
                className="button"
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    const job = await nativeInstances.install(instance.id);
                    if (mounted.current) onOpenJob(job.job_id);
                  })
                }
              >
                安装 / 校验
              </button>
            </div>
          </form>
          <form
            className="form-stack"
            aria-label="运行配置"
            onSubmit={(event) => {
              event.preventDefault();
              void run(async () => {
                await nativeInstances.update({
                  instance_id: instance.id,
                  java: editJava || undefined,
                  player_name: editPlayer,
                  memory_mb: editMemory,
                });
                await reload();
                setNotice("运行配置已保存");
              });
            }}
          >
            <label className="field">
              Java 可执行文件路径
              <input
                value={editJava}
                disabled={busy}
                onChange={(e) => setEditJava(e.target.value)}
                placeholder="例如 C:/Java/bin/java.exe"
              />
            </label>
            <label className="field">
              离线玩家名称
              <input
                required
                value={editPlayer}
                disabled={busy}
                onChange={(e) => setEditPlayer(e.target.value)}
              />
            </label>
            <label className="field">
              内存（MiB）
              <input
                type="number"
                min={256}
                max={65536}
                step={256}
                value={editMemory}
                disabled={busy}
                onChange={(e) => setEditMemory(Number(e.target.value))}
              />
            </label>
            <button className="button" disabled={busy}>
              保存运行配置
            </button>
          </form>
          <NativeRuntime key={instance.id} instance={instance} />
        </section>
      )}
      <details>
        <summary>创建真实实例</summary>
        <form
          className="form-stack"
          aria-label="创建真实实例"
          onSubmit={(event) => {
            event.preventDefault();
            void run(async () => {
              const created = await nativeInstances.create({
                name,
                version,
                java: java || undefined,
                player_name: player || undefined,
              });
              if (!mounted.current) return;
              setFocused(created.id);
              setRename(created.name);
              setName("");
              setNotice(`已创建 ${created.name}；安装状态以服务记录为准。`);
              await reload();
            });
          }}
        >
          <label className="field">
            实例名称
            <input
              required
              value={name}
              disabled={busy}
              onChange={(event) => setName(event.target.value)}
            />
          </label>
          <label className="field">
            精确游戏版本 ID
            <input
              required
              value={version}
              disabled={busy}
              onChange={(event) => setVersion(event.target.value)}
            />
          </label>
          <label className="field">
            离线玩家名称（可留空使用后端默认）
            <input
              value={player}
              disabled={busy}
              onChange={(event) => setPlayer(event.target.value)}
            />
          </label>
          <label className="field">
            Java 可执行文件绝对路径（可留空）
            <input
              value={java}
              disabled={busy}
              onChange={(event) => setJava(event.target.value)}
            />
          </label>
          <p className="secondary-intro">
            服务负责分配稳定 ID、目录和离线
            UUID。创建记录不会自动安装或启动游戏。
          </p>
          <button className="button" disabled={busy || !name || !version}>
            创建实例
          </button>
        </form>
      </details>
    </section>
  );
}
