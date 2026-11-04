import { useState } from "react";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import {
  describeIsolationPolicy,
  ISOLATION_POLICIES,
} from "../lib/instanceDisplay";
import type { IsolationPolicy } from "../lib/nativeInstancesGateway";
import { getErrorMessage } from "../lib/gateway";
import "./native-product.css";

export default function NativeSettings() {
  const store = useNativeInstances();
  const [editedPolicy, setEditedPolicy] = useState<IsolationPolicy | null>(
    null,
  );
  const policy = editedPolicy ?? store.launcherPolicy;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  return (
    <section className="native-settings" aria-label="启动器设置">
      <header className="native-page-heading">
        <div>
          <h1>设置</h1>
          <p>启动器级默认策略由本地应用服务持久保存。</p>
        </div>
      </header>
      <form
        className="native-settings-section"
        onSubmit={(event) => {
          event.preventDefault();
          setBusy(true);
          setError("");
          setNotice("");
          void store
            .setLauncherIsolation(policy)
            .then(() => {
              setEditedPolicy(null);
              setNotice("默认隔离策略已保存；已有实例不会被自动迁移。");
            })
            .catch((cause) => setError(getErrorMessage(cause)))
            .finally(() => setBusy(false));
        }}
      >
        <div>
          <h2>默认版本隔离</h2>
          <p>
            未单独设置的实例继承此策略。共享 libraries、assets
            和已校验缓存，不重复下载。
          </p>
        </div>
        <div className="form-stack">
          <label className="field">
            默认策略
            <select
              disabled={busy || Boolean(store.launcherError)}
              value={policy}
              onChange={(event) =>
                setEditedPolicy(event.target.value as IsolationPolicy)
              }
            >
              {ISOLATION_POLICIES.map((value) => (
                <option key={value} value={value}>
                  {describeIsolationPolicy(value)}
                </option>
              ))}
            </select>
          </label>
          <button
            className="button button-primary native-save"
            disabled={busy || Boolean(store.launcherError)}
          >
            保存默认策略
          </button>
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
      </form>
    </section>
  );
}
