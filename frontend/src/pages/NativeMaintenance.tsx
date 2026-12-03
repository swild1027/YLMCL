import { ChevronRight, FolderCog, Terminal } from "lucide-react";
import type { VersionTab } from "../components/NativeInstanceEditor";
import NativeRuntime from "../components/NativeRuntime";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import NativeJava from "./NativeJava";
import "./native-product.css";

export default function NativeMaintenance({
  mode,
  initialInstance,
  initialAttempt,
  savedAttempt,
  onInspectAttempt,
  onSelectInstance,
  onEdit,
  onChooseVersion,
}: {
  mode: "java" | "tools";
  initialInstance: string;
  initialAttempt: string;
  savedAttempt: string;
  onInspectAttempt: (id: string, attempt: string) => void;
  onSelectInstance: (id: string) => void;
  onEdit: (
    id: string,
    tab: VersionTab,
    attempt?: string,
    command?: import("../lib/playerJourney").CommandScope,
  ) => void;
  onChooseVersion: () => void;
}) {
  return mode === "java" ? (
    <NativeJava onEdit={(id) => onEdit(id, "settings")} />
  ) : (
    <Diagnostics
      initialInstance={initialInstance}
      savedAttempt={savedAttempt}
      initialAttempt={initialAttempt}
      onInspectAttempt={onInspectAttempt}
      onSelectInstance={onSelectInstance}
      onEdit={onEdit}
      onChooseVersion={onChooseVersion}
    />
  );
}

function Diagnostics({
  initialInstance,
  initialAttempt,
  savedAttempt,
  onInspectAttempt,
  onSelectInstance,
  onEdit,
  onChooseVersion,
}: {
  initialInstance: string;
  initialAttempt: string;
  savedAttempt: string;
  onInspectAttempt: (id: string, attempt: string) => void;
  onSelectInstance: (id: string) => void;
  onEdit: (
    id: string,
    tab: VersionTab,
    attempt?: string,
    command?: import("../lib/playerJourney").CommandScope,
  ) => void;
  onChooseVersion: () => void;
}) {
  const store = useNativeInstances();
  const focused = initialInstance;
  const readError = store.error || store.launcherError;
  const retry = () => void store.refresh().catch(() => {});
  const target = focused || store.selectedInstanceId;
  const instance = target
    ? store.instances.find((item) => item.id === target)
    : store.instances[0];
  const missingTarget = Boolean(
    target && !instance && !store.loading && !readError,
  );
  const toolbar = instance && (
    <div className="native-diagnostics-toolbar">
      <label className="field native-diagnostics-select">
        选择实例
        <select
          value={instance.id}
          onChange={(event) => onSelectInstance(event.target.value)}
        >
          {store.instances.map((item) => (
            <option value={item.id} key={item.id}>
              {item.name}
            </option>
          ))}
        </select>
      </label>
      <button
        className="button"
        onClick={() =>
          onEdit(instance.id, "settings", initialAttempt || undefined)
        }
      >
        <FolderCog size={16} aria-hidden="true" /> 版本设置
      </button>
    </div>
  );
  return (
    <section className="native-diagnostics" aria-labelledby="diagnostics-title">
      <header className="native-page-heading">
        <div><h1 id="diagnostics-title">运行与诊断</h1><p className="page-purpose">选择游戏，查看上次启动停在哪一步。</p></div>
      </header>
      {readError && (
        <div className="native-error" role="alert">
          <span>{readError}</span>
          <button
            type="button"
            className="text-button"
            onClick={retry}
            disabled={store.refreshing}
          >
            重试读取
          </button>
        </div>
      )}
      {store.issues.length > 0 && (
        <details className="native-record-issues" open={!instance}>
          <summary>{store.issues.length} 条实例记录需要检查</summary>
          <ul>
            {store.issues.map(({ path, message }) => (
              <li key={path + message}>
                <code>{path}</code>
                <p>{message}</p>
              </li>
            ))}
          </ul>
          <div className="button-group">
            <button type="button" className="button" onClick={onChooseVersion}>
              查看游戏实例
            </button>
            {!readError && (
              <button
                type="button"
                className="button"
                onClick={retry}
                disabled={store.refreshing}
              >
                {store.refreshing ? "正在读取…" : "重试读取"}
              </button>
            )}
          </div>
        </details>
      )}
      {instance ? (
        <>
          {initialInstance && initialAttempt ? (
            <details className="diagnostic-target" key={initialInstance}>
              <summary>
                {instance.name}
                <span>切换实例与设置</span>
              </summary>
              {toolbar}
            </details>
          ) : (
            toolbar
          )}
          <NativeRuntime
            savedAttempt={savedAttempt}
            key={instance.id}
            instance={instance}
            onInspectAttempt={(attempt) =>
              onInspectAttempt(instance.id, attempt)
            }
            onRepair={(attempt, command) =>
              onEdit(instance.id, "settings", attempt, command)
            }
            initialAttempt={
              instance.id === initialInstance ? initialAttempt : ""
            }
          />
        </>
      ) : store.loading ? (
        <p className="native-empty-row" role="status">
          正在读取游戏实例…
        </p>
      ) : missingTarget ? (
        <div className="native-empty-row diagnostics-empty">
          <p role="status">
            原来选择的游戏实例已不在库中。请重新选择要查看的游戏。
          </p>
          <label className="field">
            选择实例
            <select
              value=""
              onChange={(event) => onSelectInstance(event.target.value)}
            >
              <option value="" disabled>
                请选择游戏实例
              </option>
              {store.instances.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </select>
          </label>
          <button className="button" onClick={onChooseVersion}>
            前往游戏实例
          </button>
        </div>
      ) : (
        !readError &&
        !store.issues.length && (
          <div className="native-empty-row diagnostics-empty">
            <Terminal size={20} aria-hidden="true" />
            <p>启动一个游戏实例后，这里会显示运行记录和日志。</p>
            <button className="button" onClick={onChooseVersion}>
              前往游戏实例 <ChevronRight size={14} aria-hidden="true" />
            </button>
          </div>
        )
      )}
    </section>
  );
}
