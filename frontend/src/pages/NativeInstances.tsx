import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import NativeRuntime from "../components/NativeRuntime";
import VirtualList from "../components/VirtualList";
import { scheduleStartupProbe } from "../lib/startupProbe";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeInstances,
  type IsolationPolicy,
  type ListInstancesResponse,
} from "../lib/nativeInstancesGateway";
import {
  describeEffectiveIsolation,
  describeInstanceComponents,
  describeInstanceInstallState,
  describeInstanceJava,
  describeInstanceSource,
  describeIsolationPolicy,
  ISOLATION_POLICIES,
} from "../lib/instanceDisplay";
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
  const [componentId, setComponentId] = useState("");
  const [componentVersion, setComponentVersion] = useState("");
  const [player, setPlayer] = useState("");
  const [java, setJava] = useState("");
  const [rename, setRename] = useState("");
  const [editJava, setEditJava] = useState("");
  const [editPlayer, setEditPlayer] = useState("");
  const [editMemory, setEditMemory] = useState(4096);
  const [instancePolicy, setInstancePolicy] = useState<
    IsolationPolicy | "inherit"
  >("inherit");
  const [launcherPolicy, setLauncherPolicy] = useState<IsolationPolicy>("off");
  const [launcherError, setLauncherError] = useState("");
  const [loaderId, setLoaderId] = useState("");
  const [loaderVersion, setLoaderVersion] = useState("");
  const [installerJava, setInstallerJava] = useState("");
  const [installerSha1, setInstallerSha1] = useState("");
  const [importPath, setImportPath] = useState("");
  const [importName, setImportName] = useState("");
  const [importJava, setImportJava] = useState("");
  const mounted = useRef(true);
  const command = useRef(false);
  const revision = useRef(0);

  useEffect(() => {
    if (result && !busy) return scheduleStartupProbe();
  }, [result, busy]);
  const editorInstance = useRef("");
  const launcherEdited = useRef(false);

  const reload = async () => {
    const current = ++revision.current;
    const [actual, launcher] = await Promise.allSettled([
      nativeInstances.list(),
      nativeInstances.launcherState(),
    ]);
    if (!mounted.current || current !== revision.current) return;
    if (actual.status === "rejected") throw actual.reason;
    setResult(actual.value);
    if (launcher.status === "fulfilled") {
      setLauncherError("");
      if (!launcherEdited.current)
        setLauncherPolicy(launcher.value.isolation_policy);
    } else {
      setLauncherError(
        `启动器默认策略读取失败：${getErrorMessage(launcher.reason)}；可在修复 launcher.json 后刷新重试`,
      );
    }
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
    void Promise.allSettled([
      nativeInstances.list(),
      nativeInstances.launcherState(),
    ])
      .then(([actual, launcher]) => {
        if (!mounted.current || current !== revision.current) return;
        if (actual.status === "rejected") {
          setError(getErrorMessage(actual.reason));
          return;
        }
        setResult(actual.value);
        if (launcher.status === "fulfilled") {
          setLauncherError("");
          if (!launcherEdited.current)
            setLauncherPolicy(launcher.value.isolation_policy);
        } else {
          setLauncherError(
            `启动器默认策略读取失败：${getErrorMessage(launcher.reason)}；可在修复 launcher.json 后刷新重试`,
          );
        }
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
      setInstancePolicy(actual.isolation_policy ?? "inherit");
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
      {launcherError && <p role="status">{launcherError}</p>}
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
                      setInstancePolicy(item.isolation_policy ?? "inherit");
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
                      {describeInstanceComponents(item.components)}
                    </span>
                  </button>
                  <span>{describeInstanceInstallState(item)}</span>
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
          <p style={{ overflowWrap: "anywhere" }}>
            组件：{describeInstanceComponents(instance.components)}
          </p>
          <p style={{ overflowWrap: "anywhere" }}>
            Java：{describeInstanceJava(instance.java)}
          </p>
          <p style={{ overflowWrap: "anywhere" }}>
            来源：{describeInstanceSource(instance.source)}
          </p>
          <p>
            隔离策略：{describeIsolationPolicy(instance.isolation_policy)} · 生效：
            {describeEffectiveIsolation(instance.effective_isolation)}
          </p>
          <p>
            配置 schema：{instance.schema_version} ·{" "}
            {describeInstanceInstallState(instance)}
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
            </div>
          </form>
          <form
            className="form-stack"
            aria-label="安装器选项"
            onSubmit={(event) => {
              event.preventDefault();
              void run(async () => {
                const job = await nativeInstances.install(instance.id, {
                  installer_java: installerJava.trim() || undefined,
                  installer_sha1: installerSha1.trim() || undefined,
                });
                if (mounted.current) onOpenJob(job.job_id);
              });
            }}
          >
            <label className="field">
              安装器 Java 路径（可选）
              <input
                value={installerJava}
                disabled={busy}
                onChange={(event) => setInstallerJava(event.target.value)}
                placeholder="外部安装器专用，例如 C:/Java17/bin/java.exe"
              />
            </label>
            <label className="field">
              安装器 SHA-1（可选）
              <input
                value={installerSha1}
                disabled={busy}
                onChange={(event) => setInstallerSha1(event.target.value)}
                placeholder="仅当来源无法提供 .sha1 时填写"
              />
            </label>
            <p className="secondary-intro">
              安装器 Java 与游戏 Java 分开；留空由服务按已配置候选选择，不会按游戏版本猜测。SHA-1
              仍会校验下载字节。
            </p>
            <button className="button" disabled={busy}>
              安装 / 校验
            </button>
          </form>
          <form
            className="form-stack"
            aria-label="实例组件声明"
            onSubmit={(event) => {
              event.preventDefault();
              void run(async () => {
                const id = loaderId.trim();
                const version = loaderVersion.trim();
                if (!id || !version)
                  throw new Error("组件 ID 与精确版本必须同时填写。");
                await nativeInstances.setLoader({
                  instance_id: instance.id,
                  loader: { id, version },
                });
                setLoaderId("");
                setLoaderVersion("");
                setNotice("组件已声明；安装提交成功后才会替换旧标记。");
                await reload();
              });
            }}
          >
            <label className="field">
              组件 ID
              <input
                value={loaderId}
                disabled={busy}
                onChange={(event) => setLoaderId(event.target.value)}
                placeholder="例如 forge 或 neoforge"
              />
            </label>
            <label className="field">
              组件精确版本
              <input
                value={loaderVersion}
                disabled={busy}
                onChange={(event) => setLoaderVersion(event.target.value)}
                placeholder="例如 47.2.0"
              />
            </label>
            <p className="secondary-intro">
              只声明期望组合与来源记录，不声称已安装；旧安装标记会保留到下一次安装成功提交。是否支持由服务校验，页面不按版本名判断。
            </p>
            <div className="button-group">
              <button
                className="button"
                disabled={busy || !loaderId.trim() || !loaderVersion.trim()}
              >
                声明 / 更新组件
              </button>
              <button
                type="button"
                className="button"
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    await nativeInstances.setLoader({
                      instance_id: instance.id,
                      loader: null,
                    });
                    setNotice("已清除加载器组件；旧安装标记在重新安装前仍保留。");
                    await reload();
                  })
                }
              >
                清除加载器（恢复原版）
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
          <form
            className="form-stack"
            aria-label="实例隔离策略"
            onSubmit={(event) => {
              event.preventDefault();
              void run(async () => {
                const updated = await nativeInstances.setInstanceIsolation({
                  instance_id: instance.id,
                  policy: instancePolicy === "inherit" ? null : instancePolicy,
                });
                setNotice(
                  `隔离策略已保存：${describeIsolationPolicy(updated.isolation_policy)}；生效：${describeEffectiveIsolation(updated.effective_isolation)}。`,
                );
                await reload();
              });
            }}
          >
            <label className="field">
              版本隔离策略
              <select
                value={instancePolicy}
                disabled={busy}
                onChange={(event) =>
                  setInstancePolicy(
                    event.target.value as IsolationPolicy | "inherit",
                  )
                }
              >
                <option value="inherit">{`继承启动器默认（当前 ${describeIsolationPolicy(launcherPolicy)}）`}</option>
                {ISOLATION_POLICIES.map((policy) => (
                  <option key={policy} value={policy}>
                    {describeIsolationPolicy(policy)}
                  </option>
                ))}
              </select>
            </label>
            <p className="secondary-intro">
              隔离只影响世界、mods、config、logs
              等可写目录，libraries、assets 与已校验缓存仍共享。可安装 Mod
              与非正式版由服务的组件关系和版本文档类型判定，页面不按目录或版本名猜测。已有用户文件的实例拒绝自动切换布局；服务拒绝时请新建实例或选择保持当前布局的策略，页面不会搬移或合并文件。
            </p>
            <button className="button" disabled={busy}>
              保存隔离策略
            </button>
          </form>
          <NativeRuntime key={instance.id} instance={instance} />
        </section>
      )}
      <section aria-label="启动器默认隔离策略">
        <h2>启动器默认策略</h2>
        <form
          className="form-stack"
          aria-label="启动器默认隔离策略"
          onSubmit={(event) => {
            event.preventDefault();
            void run(async () => {
              const launcher = await nativeInstances.setLauncherIsolationPolicy(
                { policy: launcherPolicy },
              );
              if (!mounted.current) return;
              launcherEdited.current = false;
              setLauncherPolicy(launcher.isolation_policy);
              setNotice(
                `启动器默认策略已保存：${describeIsolationPolicy(launcher.isolation_policy)}。`,
              );
              await reload();
            });
          }}
        >
          <label className="field">
            默认版本隔离策略
            <select
              value={launcherPolicy}
              disabled={busy || !!launcherError}
              onChange={(event) => {
                launcherEdited.current = true;
                setLauncherPolicy(event.target.value as IsolationPolicy);
              }}
            >
              {ISOLATION_POLICIES.map((policy) => (
                <option key={policy} value={policy}>
                  {describeIsolationPolicy(policy)}
                </option>
              ))}
            </select>
          </label>
          <p className="secondary-intro">
            未显式设置策略的实例继承此默认；已有实例不会因此迁移或改写布局，安装与启动使用同一次有效策略。已有用户文件的实例切换布局会被服务拒绝。
          </p>
          <button className="button" disabled={busy || !!launcherError}>
            保存默认策略
          </button>
        </form>
      </section>
      <details>
        <summary>导入本地 Modrinth 整合包（.mrpack）</summary>
        <form
          className="form-stack"
          aria-label="导入整合包"
          onSubmit={(event) => {
            event.preventDefault();
            void run(async () => {
              const imported = await nativeInstances.importModpack({
                path: importPath.trim(),
                name: importName.trim() || undefined,
                java: importJava.trim() || undefined,
              });
              if (!mounted.current) return;
              setFocused(imported.instance.id);
              setRename(imported.instance.name);
              setImportPath("");
              setImportName("");
              setImportJava("");
              setNotice(
                `已导入 ${imported.instance.name}：${imported.managed_files} 个受管文件，${imported.overrides} 个覆盖文件；安装提交后才能启动。`,
              );
              await reload();
            });
          }}
        >
          <label className="field">
            整合包路径
            <input
              required
              value={importPath}
              disabled={busy}
              onChange={(event) => setImportPath(event.target.value)}
              placeholder="例如 C:/packs/Example.mrpack"
            />
          </label>
          <label className="field">
            实例名称（可留空使用包内名称）
            <input
              value={importName}
              disabled={busy}
              onChange={(event) => setImportName(event.target.value)}
            />
          </label>
          <label className="field">
            Java 路径（可留空）
            <input
              value={importJava}
              disabled={busy}
              onChange={(event) => setImportJava(event.target.value)}
            />
          </label>
          <p className="secondary-intro">
            导入只创建实例并校验包内受管文件，覆盖文件归用户所有；不会自动安装或启动。失败时服务会删除未完成的实例。
          </p>
          <button
            className="button"
            disabled={busy || !importPath.trim()}
          >
            导入整合包
          </button>
        </form>
      </details>
      <details>
        <summary>创建真实实例</summary>
        <form
          className="form-stack"
          aria-label="创建真实实例"
          onSubmit={(event) => {
            event.preventDefault();
            void run(async () => {
              const id = componentId.trim();
              const loaderVersion = componentVersion.trim();
              if ((id && !loaderVersion) || (!id && loaderVersion))
                throw new Error("附加组件 ID 与版本必须同时填写。");
              const created = await nativeInstances.create({
                name,
                version,
                java: java || undefined,
                player_name: player || undefined,
                components:
                  id && loaderVersion
                    ? [{ id, version: loaderVersion }]
                    : undefined,
              });
              if (!mounted.current) return;
              setFocused(created.id);
              setRename(created.name);
              setName("");
              setComponentId("");
              setComponentVersion("");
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
            附加组件 ID（可选）
            <input
              value={componentId}
              disabled={busy}
              onChange={(event) => setComponentId(event.target.value)}
              placeholder="例如 fabric"
            />
          </label>
          <label className="field">
            附加组件精确版本（可选）
            <input
              value={componentVersion}
              disabled={busy}
              onChange={(event) => setComponentVersion(event.target.value)}
              placeholder="例如 0.20.1"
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
            服务负责分配稳定 ID、目录和离线 UUID。附加组件只接受服务已支持的精确 ID
            与版本；留空创建纯原版。创建记录不会自动安装或启动游戏。
          </p>
          <button className="button" disabled={busy || !name || !version}>
            创建实例
          </button>
        </form>
      </details>
    </section>
  );
}
