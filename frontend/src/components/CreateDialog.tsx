import { useState } from "react";
import { ArrowRight, Check, Plus, Upload } from "lucide-react";
import Dialog from "./Dialog";
import Terrain from "./Terrain";
import { useLauncher } from "../lib/store";
import { getErrorMessage } from "../lib/gateway";
import { gateway } from "../lib/runtimeGateway";
import type { Cover, Loader } from "../lib/types";

export default function CreateDialog({
  onClose,
  onCreated,
  notify,
  importing = false,
}: {
  onClose: () => void;
  onCreated: (id: string) => void;
  notify: (message: string) => void;
  importing?: boolean;
}) {
  const { createInstance } = useLauncher("createInstance");
  const [name, setName] = useState("");
  const [version, setVersion] = useState("1.21.1");
  const [loader, setLoader] = useState<Loader>("Fabric");
  const [cover, setCover] = useState<Cover>("forest");
  const [file, setFile] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [step, setStep] = useState(1);
  const [channel, setChannel] = useState("release");
  const submit = async () => {
    setBusy(true);
    setError("");
    try {
      if (importing)
        await gateway.runOperation("import_instance", { path: file });
      const instance = await createInstance({
        name: name.trim(),
        version,
        loader,
        cover,
      });
      notify(importing ? "已从示例信息创建模拟实例" : "模拟实例已创建");
      onCreated(instance.id);
      onClose();
    } catch (e) {
      setError(getErrorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog title={importing ? "导入整合包" : "创建游戏实例"} onClose={onClose}>
      <div className="dialog-body">
        <div className="step-indicator">
          <span className={step === 1 ? "current" : ""}>
            1 <span>选择版本</span>
          </span>
          <span className="step-line" />
          <span className={step === 2 ? "current" : ""}>
            2 <span>定义你的世界</span>
          </span>
        </div>
        <p className="preview-hint">模拟创建流程，不下载游戏文件。</p>
        {step === 1 ? (
          <div className="form-stack">
            {importing && (
              <label className="field">
                整合包文件
                <input
                  type="file"
                  accept=".zip,.mrpack"
                  onChange={(e) => {
                    setFile(e.target.files?.[0]?.name ?? "");
                    if (!name)
                      setName(
                        e.target.files?.[0]?.name.replace(
                          /\.(zip|mrpack)$/,
                          "",
                        ) ?? "",
                      );
                  }}
                />
                <small>
                  演示仅使用文件名；支持流程：YLMCL、PCL2、Prism、Modrinth。
                </small>
              </label>
            )}
            <label className="field">
              版本通道
              <select
                value={channel}
                onChange={(e) => {
                  setChannel(e.target.value);
                  setVersion(
                    e.target.value === "snapshot" ? "24w40a" : "1.21.1",
                  );
                }}
              >
                <option value="release">正式版</option>
                <option value="snapshot">快照版</option>
                <option value="custom">自定义版本</option>
              </select>
            </label>
            <label className="field">
              Minecraft 版本
              {channel === "custom" ? (
                <input
                  value={version}
                  onChange={(e) => setVersion(e.target.value)}
                  required
                />
              ) : (
                <select
                  value={version}
                  onChange={(e) => setVersion(e.target.value)}
                >
                  {(channel === "snapshot"
                    ? ["24w40a", "24w39a"]
                    : [
                        "1.21.1",
                        "1.21",
                        "1.20.6",
                        "1.20.1",
                        "1.19.2",
                        "1.18.2",
                        "1.16.5",
                        "1.12.2",
                        "1.8.9",
                      ]
                  ).map((v) => (
                    <option key={v}>{v}</option>
                  ))}
                </select>
              )}
              <small>固定示例版本目录，不代表在线最新版本。</small>
            </label>
            <label className="field">
              模组加载器
              <select
                value={loader}
                onChange={(e) => setLoader(e.target.value as Loader)}
              >
                {["Vanilla", "Fabric", "Forge", "NeoForge", "Quilt"].map(
                  (l) => (
                    <option key={l} value={l}>
                      {l === "Vanilla" ? "原版 · 不安装加载器" : l}
                    </option>
                  ),
                )}
              </select>
            </label>
          </div>
        ) : (
          <div className="form-stack">
            <label className="field">
              实例名称
              <input
                autoFocus
                value={name}
                onChange={(e) => setName(e.target.value)}
                maxLength={48}
                placeholder="例如：山野之间"
                required
              />
            </label>
            <div className="field">
              <span>选择群系封面</span>
              <div className="cover-picker">
                {(["forest", "mountain", "cherry", "ocean"] as Cover[]).map(
                  (c) => (
                    <button
                      key={c}
                      className={cover === c ? "selected" : ""}
                      aria-label={
                        {
                          forest: "针叶林",
                          mountain: "雪山",
                          cherry: "樱花",
                          ocean: "海岸",
                        }[c]
                      }
                      aria-pressed={cover === c}
                      onClick={() => setCover(c)}
                    >
                      <Terrain cover={c} />
                      {cover === c && <Check size={16} />}
                    </button>
                  ),
                )}
              </div>
            </div>
            <div className="creation-summary">
              <Plus size={20} />
              <div>
                <strong>{name || "新的世界"}</strong>
                <span>
                  {version} · {loader} · 独立实例
                </span>
              </div>
            </div>
          </div>
        )}
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
      </div>
      <footer className="dialog-footer">
        <button
          className="button"
          onClick={step === 2 ? () => setStep(1) : onClose}
        >
          {step === 2 ? "上一步" : "取消"}
        </button>
        {step === 1 ? (
          <button
            className="button button-primary"
            disabled={!version.trim() || (importing && !file)}
            onClick={() => setStep(2)}
          >
            下一步
            <ArrowRight size={15} />
          </button>
        ) : (
          <button
            className="button button-primary"
            disabled={busy || !name.trim()}
            onClick={() => void submit()}
          >
            {importing ? <Upload size={15} /> : <Plus size={15} />}
            {busy ? "创建中…" : "创建模拟实例"}
          </button>
        )}
      </footer>
    </Dialog>
  );
}
