import { useState } from "react";
import { Settings2 } from "lucide-react";
import type { VersionTab } from "../components/NativeInstanceEditor";
import NativeRuntime from "../components/NativeRuntime";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import { describeInstanceJava } from "../lib/instanceDisplay";
import "./native-product.css";

export default function NativeMaintenance({
  mode,
  onEdit,
}: {
  mode: "java" | "tools";
  onEdit: (id: string, tab: VersionTab) => void;
}) {
  const store = useNativeInstances();
  const [focused, setFocused] = useState("");
  const instance =
    store.instances.find(
      (item) => item.id === (focused || store.selectedInstanceId),
    ) ??
    store.instances[0] ??
    null;
  return (
    <section aria-label={mode === "java" ? "Java 环境" : "运行与诊断"}>
      <header className="native-page-heading">
        <div>
          <h1>{mode === "java" ? "Java 环境" : "运行与诊断"}</h1>
          <p>
            {mode === "java"
              ? "查看各实例的 Java，或为其中一个实例更换运行环境。"
              : "查看所选实例的运行状态和最近一次游戏日志。"}
          </p>
        </div>
      </header>
      {store.error && (
        <p className="inline-error" role="alert">
          {store.error}
        </p>
      )}
      {mode === "java" ? (
        <div className="native-instance-list">
          {store.instances.map((item) => (
            <div className="native-instance-row" key={item.id}>
              <div className="native-row-select">
                <strong>{item.name}</strong>
                <span>{describeInstanceJava(item.java)}</span>
              </div>
              <button
                className="button"
                onClick={() => onEdit(item.id, "settings")}
              >
                <Settings2 size={15} /> 设置 Java
              </button>
            </div>
          ))}
          {!store.loading && !store.instances.length && (
            <p className="native-empty-row">
              创建实例后，可在这里查看并调整 Java。
            </p>
          )}
        </div>
      ) : (
        <>
          <label className="field native-diagnostics-select">
            选择实例
            <select
              value={instance?.id ?? ""}
              onChange={(event) => setFocused(event.target.value)}
            >
              {!instance && <option value="">暂无实例</option>}
              {store.instances.map((item) => (
                <option value={item.id} key={item.id}>
                  {item.name}
                </option>
              ))}
            </select>
          </label>
          {instance ? (
            <NativeRuntime key={instance.id} instance={instance} />
          ) : (
            <p className="native-empty-row">
              启动实例后，进程状态与日志会显示在这里。
            </p>
          )}
        </>
      )}
    </section>
  );
}
