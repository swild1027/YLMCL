import { useState } from "react";
import type { VersionTab } from "../components/NativeInstanceEditor";
import NativeRuntime from "../components/NativeRuntime";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import NativeJava from "./NativeJava";
import "./native-product.css";

export default function NativeMaintenance({
  mode,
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
      {mode !== "java" && (
        <header className="native-page-heading">
          <div>
            <h1>运行与诊断</h1>
            <p>查看所选实例的运行状态和最近一次游戏日志。</p>
          </div>
        </header>
      )}
      {store.error && (
        <p className="inline-error" role="alert">
          {store.error}
        </p>
      )}
      {mode === "java" ? (
        <NativeJava />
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
