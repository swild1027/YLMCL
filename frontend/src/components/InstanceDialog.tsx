import { useState } from "react";
import {
  Archive,
  Check,
  Copy,
  FolderOpen,
  Package,
  Play,
  ShieldCheck,
  Star,
  Trash2,
  Upload,
} from "lucide-react";
import Dialog from "./Dialog";
import Terrain from "./Terrain";
import { useLauncher } from "../lib/store";
import { getErrorMessage } from "../lib/gateway";
import { gateway } from "../lib/runtimeGateway";
import type { Instance } from "../lib/types";

export default function InstanceDialog({
  instance,
  onClose,
  notify,
  onLaunch,
}: {
  instance: Instance;
  onClose: () => void;
  notify: (message: string) => void;
  onLaunch: (i: Instance) => void;
}) {
  const { updateInstance, deleteInstance, refresh } = useLauncher("updateInstance", "deleteInstance", "refresh");
  const [tab, setTab] = useState("general");
  const [name, setName] = useState(instance.name);
  const [memory, setMemory] = useState(instance.memoryMb);
  const [java, setJava] = useState(instance.javaPath ?? "");
  const [jvm, setJvm] = useState(instance.jvmArgs ?? "");
  const [format, setFormat] = useState("ylmcl");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [success, setSuccess] = useState("");
  const [deleting, setDeleting] = useState(false);
  const [content, setContent] = useState([
    {
      id: "sodium",
      name: "Sodium",
      version: "0.6.13",
      kind: "模组",
      enabled: true,
    },
    {
      id: "iris",
      name: "Iris Shaders",
      version: "1.8.8",
      kind: "模组",
      enabled: true,
    },
    {
      id: "complementary",
      name: "Complementary Reimagined",
      version: "r5.4",
      kind: "光影",
      enabled: false,
    },
    {
      id: "faithful",
      name: "Faithful 32x",
      version: "1.21",
      kind: "资源包",
      enabled: true,
    },
  ]);
  const run = async (
    action: () => Promise<unknown>,
    message: string,
    close = false,
  ) => {
    setBusy(true);
    setError("");
    setSuccess("");
    try {
      await action();
      notify(message);
      setSuccess(message);
      if (close) onClose();
    } catch (e) {
      setError(getErrorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog title="管理实例" wide onClose={onClose}>
      <div className="detail-banner">
        <Terrain cover={instance.cover} />
        <div>
          <h3>{instance.name}</h3>
          <span>
            Minecraft {instance.version} · {instance.loader}
          </span>
        </div>
        <button
          className="icon-button"
          aria-label={instance.favorite ? "取消收藏" : "收藏实例"}
          aria-pressed={instance.favorite}
          onClick={() =>
            void run(
              () =>
                updateInstance(instance.id, { favorite: !instance.favorite }),
              "收藏已更新",
              true,
            )
          }
        >
          <Star size={19} fill={instance.favorite ? "currentColor" : "none"} />
        </button>
      </div>
      <div className="tabs dialog-tabs">
        {[
          ["general", "常规"],
          ["content", "内容管理"],
          ["maintenance", "维护与导出"],
        ].map(([key, label]) => (
          <button
            key={key}
            className={tab === key ? "active" : ""}
            onClick={() => {
              setTab(key);
              setError("");
            }}
          >
            {label}
          </button>
        ))}
      </div>
      <div className="dialog-body">
        <p className="preview-hint">
          模拟工作区 · 这里的更改不会读写真实游戏目录。
        </p>
        {tab === "general" && (
          <div className="form-grid">
            <label className="field">
              实例名称
              <input
                value={name}
                maxLength={48}
                required
                onChange={(e) => setName(e.target.value)}
              />
            </label>
            <label className="field">
              独立 Java 路径
              <input
                value={java}
                onChange={(e) => setJava(e.target.value)}
                placeholder="留空以跟随全局设置"
              />
            </label>
            <label className="field full-field">
              分配内存{" "}
              <span className="range-value">
                {(memory / 1024).toFixed(1)} GB
              </span>
              <input
                type="range"
                min="1024"
                max="16384"
                step="512"
                value={memory}
                onChange={(e) => setMemory(Number(e.target.value))}
              />
              <span className="range-labels">
                <span>1 GB</span>
                <span>16 GB</span>
              </span>
            </label>
            <label className="field full-field">
              额外 JVM 参数
              <textarea
                value={jvm}
                onChange={(e) => setJvm(e.target.value)}
                placeholder="例如 -XX:+UseG1GC"
                rows={2}
              />
              <small>演示参数随本次保存提交到 mock，不会执行。</small>
            </label>
            <div className="full-field button-group">
              <button
                className="button"
                disabled={busy}
                onClick={() =>
                  void run(
                    () =>
                      gateway.runOperation("open_folder", {
                        instanceId: instance.id,
                      }),
                    "已模拟打开实例文件夹",
                  )
                }
              >
                <FolderOpen size={15} />
                打开文件夹
              </button>
              <button
                className="button"
                onClick={() => {
                  onClose();
                  onLaunch(instance);
                }}
              >
                <Play size={15} />
                启动预览
              </button>
            </div>
          </div>
        )}
        {tab === "content" && (
          <>
            <div className="section-heading">
              <div>
                <h3>实例内容</h3>
                <p>示例条目 · 切换开关可预览启停与冲突提示。</p>
              </div>
              <button
                className="button"
                onClick={() =>
                  void run(
                    () =>
                      gateway.runOperation("manage_content", {
                        instanceId: instance.id,
                        action: "import",
                      }),
                    "已模拟选择并导入内容",
                  )
                }
              >
                <Package size={15} />
                导入内容
              </button>
            </div>
            <div className="content-list">
              {content.map((item) => (
                <div className="content-row" key={item.id}>
                  <Package size={18} />
                  <div>
                    <strong>{item.name}</strong>
                    <span>
                      {item.kind} · {item.version}
                    </span>
                  </div>
                  <button
                    className="switch"
                    role="switch"
                    aria-label={`启用 ${item.name}`}
                    aria-checked={item.enabled}
                    onClick={() =>
                      setContent((items) =>
                        items.map((i) =>
                          i.id === item.id ? { ...i, enabled: !i.enabled } : i,
                        ),
                      )
                    }
                  >
                    <i />
                  </button>
                  <button
                    className="icon-button"
                    aria-label={`移除 ${item.name}`}
                    onClick={() => {
                      setContent((items) =>
                        items.filter((i) => i.id !== item.id),
                      );
                      notify(`已移除演示条目 ${item.name}`);
                    }}
                  >
                    <Trash2 size={15} />
                  </button>
                </div>
              ))}
            </div>
            {!content.length && (
              <div className="empty-state">
                没有内容，导入模组或资源包开始。
              </div>
            )}
            <button
              className="text-button"
              onClick={() =>
                void run(
                  () =>
                    gateway.runOperation("manage_content", {
                      action: "check",
                      instanceId: instance.id,
                    }),
                  "模拟检查完成：示例内容没有发现冲突",
                )
              }
            >
              <ShieldCheck size={15} />
              检查冲突与依赖
            </button>
          </>
        )}
        {tab === "maintenance" && (
          <div className="maintenance-list">
            <button
              className="action-row"
              disabled={busy}
              onClick={() =>
                void run(
                  () =>
                    gateway.runOperation("repair_instance", {
                      instanceId: instance.id,
                    }),
                  "模拟校验完成，真实文件未被修改",
                )
              }
            >
              <ShieldCheck size={19} />
              <div>
                <strong>校验与修复</strong>
                <span>检查游戏文件、依赖库和资源完整性</span>
              </div>
            </button>
            <button
              className="action-row"
              disabled={busy}
              onClick={() =>
                void run(
                  async () => {
                    await gateway.runOperation("clone_instance", {
                      instanceId: instance.id,
                    });
                    await refresh();
                  },
                  "已创建模拟实例副本",
                  true,
                )
              }
            >
              <Copy size={19} />
              <div>
                <strong>克隆实例</strong>
                <span>使用相同版本与配置创建独立副本</span>
              </div>
            </button>
            <button
              className="action-row"
              disabled={busy}
              onClick={() =>
                void run(
                  () =>
                    gateway.runOperation("create_backup", {
                      instanceId: instance.id,
                    }),
                  "模拟备份已创建",
                )
              }
            >
              <Archive size={19} />
              <div>
                <strong>立即备份</strong>
                <span>保存存档和配置的当前状态</span>
              </div>
            </button>
            <div className="export-row">
              <label className="field">
                导出格式
                <select
                  value={format}
                  onChange={(e) => setFormat(e.target.value)}
                >
                  <option value="ylmcl">YLMCL 整合包</option>
                  <option value="pcl2">PCL2 整合包</option>
                  <option value="prism">Prism / MultiMC</option>
                </select>
              </label>
              <button
                className="button"
                disabled={busy}
                onClick={() =>
                  void run(
                    () =>
                      gateway.runOperation("export_instance", {
                        instanceId: instance.id,
                        format,
                      }),
                    `已完成 ${format.toUpperCase()} 导出流程模拟`,
                  )
                }
              >
                <Upload size={15} />
                导出实例
              </button>
            </div>
            <div className="danger-zone">
              <div>
                <strong>移除模拟实例</strong>
                <p>仅移除本地演示数据，不会删除磁盘中的游戏。</p>
              </div>
              {!deleting ? (
                <button
                  className="button danger-button"
                  onClick={() => setDeleting(true)}
                >
                  移除实例
                </button>
              ) : (
                <div className="button-group">
                  <button className="button" onClick={() => setDeleting(false)}>
                    保留
                  </button>
                  <button
                    className="button danger-button"
                    disabled={busy}
                    onClick={() =>
                      void run(
                        () => deleteInstance(instance.id),
                        "模拟实例已移除",
                        true,
                      )
                    }
                  >
                    确认移除
                  </button>
                </div>
              )}
            </div>
          </div>
        )}
        {success && (
          <p className="inline-success" role="status">
            {success}
          </p>
        )}
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
      </div>
      <footer className="dialog-footer">
        <button className="button" onClick={onClose}>
          关闭
        </button>
        {tab === "general" && (
          <button
            className="button button-primary"
            disabled={busy || !name.trim()}
            onClick={() =>
              void run(
                () =>
                  updateInstance(instance.id, {
                    name,
                    memoryMb: memory,
                    javaPath: java,
                    jvmArgs: jvm,
                  }),
                "实例配置已保存到模拟工作区",
                true,
              )
            }
          >
            <Check size={15} />
            {busy ? "保存中…" : "保存更改"}
          </button>
        )}
      </footer>
    </Dialog>
  );
}
