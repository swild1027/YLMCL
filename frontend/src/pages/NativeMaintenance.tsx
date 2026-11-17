import { useState } from "react";
import { ChevronRight, FolderCog, Terminal } from "lucide-react";
import type { VersionTab } from "../components/NativeInstanceEditor";
import NativeRuntime from "../components/NativeRuntime";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import NativeJava from "./NativeJava";
import "./native-product.css";

export default function NativeMaintenance({
  mode,
  initialInstance,
  onEdit,
  onChooseVersion,
}: {
  mode: "java" | "tools";
  initialInstance: string;
  onEdit: (id: string, tab: VersionTab) => void;
  onChooseVersion: () => void;
}) {
  return mode === "java" ? (
    <NativeJava onEdit={(id) => onEdit(id, "settings")} />
  ) : (
    <Diagnostics
      initialInstance={initialInstance}
      onEdit={onEdit}
      onChooseVersion={onChooseVersion}
    />
  );
}

function Diagnostics({
  initialInstance,
  onEdit,
  onChooseVersion,
}: {
  initialInstance: string;
  onEdit: (id: string, tab: VersionTab) => void;
  onChooseVersion: () => void;
}) {
  const store = useNativeInstances();
  const [focused, setFocused] = useState(initialInstance);
  const instance =
    store.instances.find(
      (item) => item.id === (focused || store.selectedInstanceId),
    ) ??
    store.instances[0] ??
    null;
  return (
    <section className="native-diagnostics" aria-labelledby="diagnostics-title">
      <header className="native-page-heading">
        <h1 id="diagnostics-title">运行与诊断</h1>
      </header>
      {store.error && (
        <p className="inline-error" role="alert">
          {store.error}
        </p>
      )}
      {instance ? (
        <>
          <div className="native-diagnostics-toolbar">
            <label className="field native-diagnostics-select">
              选择实例
              <select
                value={instance.id}
                onChange={(event) => setFocused(event.target.value)}
              >
                {store.instances.map((item) => (
                  <option value={item.id} key={item.id}>{item.name}</option>
                ))}
              </select>
            </label>
            <button className="button" onClick={() => onEdit(instance.id, "settings")}>
              <FolderCog size={16} aria-hidden="true" /> 版本设置
            </button>
          </div>
          <NativeRuntime key={instance.id} instance={instance} />
        </>
      ) : store.loading ? (
        <p className="native-empty-row" role="status">正在读取游戏实例…</p>
      ) : !store.error && (
        <div className="native-empty-row diagnostics-empty">
          <Terminal size={20} aria-hidden="true" />
          <p>启动一个游戏实例后，这里会显示运行记录和日志。</p>
          <button className="button" onClick={onChooseVersion}>
            前往游戏实例 <ChevronRight size={14} aria-hidden="true" />
          </button>
        </div>
      )}
    </section>
  );
}
