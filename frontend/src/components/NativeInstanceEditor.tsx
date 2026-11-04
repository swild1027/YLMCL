import { useState } from "react";
import { Wrench } from "lucide-react";
import Dialog from "./Dialog";
import NativeRuntime from "./NativeRuntime";
import { nativeInstanceStore } from "../lib/nativeInstanceStore";
import type {
  InstanceSummary,
  IsolationPolicy,
} from "../lib/nativeInstancesGateway";
import {
  describeEffectiveIsolation,
  describeInstanceSource,
  describeIsolationPolicy,
  ISOLATION_POLICIES,
} from "../lib/instanceDisplay";
import { getErrorMessage } from "../lib/gateway";

export default function NativeInstanceEditor({
  instance,
  onClose,
  onOpenJob,
}: {
  instance: InstanceSummary;
  onClose: () => void;
  onOpenJob: (id: string) => void;
}) {
  const [tab, setTab] = useState<"general" | "install" | "runtime">("general");
  const [name, setName] = useState(instance.name);
  const [player, setPlayer] = useState(instance.identity.name);
  const [java, setJava] = useState(instance.java?.path ?? "");
  const [memory, setMemory] = useState(instance.memory_mb ?? 4096);
  const [policy, setPolicy] = useState<IsolationPolicy | "inherit">(
    instance.isolation_policy ?? "inherit",
  );
  const [loader, setLoader] = useState(
    instance.components.find((part) => part.id !== "game")?.id ?? "",
  );
  const [loaderVersion, setLoaderVersion] = useState(
    instance.components.find((part) => part.id !== "game")?.version ?? "",
  );
  const [installerJava, setInstallerJava] = useState("");
  const [installerSha1, setInstallerSha1] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  async function perform(action: () => Promise<void>, success: string) {
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await action();
      setNotice(success);
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog title={instance.name} onClose={onClose} wide>
      <div className="native-editor">
        <div
          className="native-editor-tabs"
          role="tablist"
          aria-label="实例设置"
        >
          {(
            [
              ["general", "常规"],
              ["install", "组件与安装"],
              ["runtime", "运行记录"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              role="tab"
              aria-selected={tab === id}
              onClick={() => setTab(id)}
            >
              {label}
            </button>
          ))}
        </div>
        <div className="native-editor-content" role="tabpanel">
          {tab === "general" && (
            <>
              <form
                className="form-stack"
                onSubmit={(event) => {
                  event.preventDefault();
                  void perform(async () => {
                    if (name.trim() !== instance.name)
                      await nativeInstanceStore.rename(
                        instance.id,
                        name.trim(),
                      );
                    await nativeInstanceStore.update(
                      instance.id,
                      player.trim(),
                      java.trim(),
                      memory,
                    );
                  }, "实例配置已保存。");
                }}
              >
                <label className="field">
                  显示名称
                  <input
                    required
                    value={name}
                    disabled={busy}
                    onChange={(event) => setName(event.target.value)}
                  />
                </label>
                <label className="field">
                  离线玩家名称
                  <input
                    required
                    value={player}
                    disabled={busy}
                    onChange={(event) => setPlayer(event.target.value)}
                  />
                </label>
                <label className="field">
                  Java 可执行文件绝对路径
                  <input
                    value={java}
                    disabled={busy}
                    onChange={(event) => setJava(event.target.value)}
                    placeholder="留空由服务选择已配置候选"
                  />
                </label>
                <label className="field">
                  内存（MiB）
                  <input
                    type="number"
                    min={256}
                    max={65536}
                    step={256}
                    value={memory}
                    disabled={busy}
                    onChange={(event) => setMemory(Number(event.target.value))}
                  />
                </label>
                <button
                  className="button button-primary native-save"
                  disabled={busy}
                >
                  保存实例配置
                </button>
              </form>
              <form
                className="form-stack native-editor-section"
                onSubmit={(event) => {
                  event.preventDefault();
                  void perform(
                    () =>
                      nativeInstanceStore
                        .setInstanceIsolation(
                          instance.id,
                          policy === "inherit" ? null : policy,
                        )
                        .then(() => {}),
                    "版本隔离策略已保存；已有用户文件不会被自动迁移。",
                  );
                }}
              >
                <h3>版本隔离</h3>
                <label className="field">
                  此实例的策略
                  <select
                    value={policy}
                    disabled={busy}
                    onChange={(event) =>
                      setPolicy(
                        event.target.value as IsolationPolicy | "inherit",
                      )
                    }
                  >
                    <option value="inherit">继承启动器默认</option>
                    {ISOLATION_POLICIES.map((value) => (
                      <option value={value} key={value}>
                        {describeIsolationPolicy(value)}
                      </option>
                    ))}
                  </select>
                </label>
                <p className="secondary-intro">
                  当前生效：
                  {describeEffectiveIsolation(instance.effective_isolation)}
                  。布局变化不会搬移或合并用户文件。
                </p>
                <button className="button native-save" disabled={busy}>
                  保存隔离策略
                </button>
              </form>
            </>
          )}
          {tab === "install" && (
            <>
              <dl className="native-editor-facts">
                <div>
                  <dt>来源</dt>
                  <dd>{describeInstanceSource(instance.source)}</dd>
                </div>
                <div>
                  <dt>安装修订</dt>
                  <dd>{instance.install_revision}</dd>
                </div>
                <div>
                  <dt>安装状态</dt>
                  <dd>{instance.installed ? "已有安装标记" : "尚未安装"}</dd>
                </div>
              </dl>
              <form
                className="form-stack native-editor-section"
                onSubmit={(event) => {
                  event.preventDefault();
                  void perform(async () => {
                    const id = loader.trim();
                    if (id && !loaderVersion.trim())
                      throw new Error("请填写加载器的精确版本。");
                    await nativeInstanceStore.setLoader(
                      instance.id,
                      id ? { id, version: loaderVersion.trim() } : null,
                    );
                  }, "组件声明已保存；安装提交后才替换旧版本标记。");
                }}
              >
                <h3>加载器组件</h3>
                <label className="field">
                  组件 ID
                  <input
                    value={loader}
                    disabled={busy}
                    onChange={(event) => setLoader(event.target.value)}
                    placeholder="留空为原版；例如 fabric"
                  />
                </label>
                <label className="field">
                  精确版本
                  <input
                    value={loaderVersion}
                    disabled={busy || !loader}
                    onChange={(event) => setLoaderVersion(event.target.value)}
                  />
                </label>
                <button className="button native-save" disabled={busy}>
                  保存组件声明
                </button>
              </form>
              <details className="native-editor-section">
                <summary>安装器专用选项</summary>
                <div className="form-stack native-disclosure-body">
                  <label className="field">
                    安装器 Java（可选）
                    <input
                      value={installerJava}
                      onChange={(event) => setInstallerJava(event.target.value)}
                    />
                  </label>
                  <label className="field">
                    安装器 SHA-1（可选）
                    <input
                      value={installerSha1}
                      onChange={(event) => setInstallerSha1(event.target.value)}
                    />
                  </label>
                </div>
              </details>
              <button
                className="button button-primary"
                disabled={busy}
                onClick={() =>
                  void perform(async () => {
                    const result = await nativeInstanceStore.install(
                      instance.id,
                      {
                        ...(installerJava.trim()
                          ? { installer_java: installerJava.trim() }
                          : {}),
                        ...(installerSha1.trim()
                          ? { installer_sha1: installerSha1.trim() }
                          : {}),
                      },
                    );
                    onOpenJob(result.job_id);
                  }, "安装任务已创建。")
                }
              >
                <Wrench size={16} />{" "}
                {instance.installed ? "校验 / 维修" : "安装实例"}
              </button>
            </>
          )}
          {tab === "runtime" && (
            <NativeRuntime
              instance={instance}
              onInstall={() => setTab("install")}
            />
          )}
          {error && (
            <p className="inline-error" role="alert">
              {error}
            </p>
          )}
          {notice && (
            <p className="inline-success" role="status">
              {notice}
            </p>
          )}
        </div>
      </div>
    </Dialog>
  );
}
