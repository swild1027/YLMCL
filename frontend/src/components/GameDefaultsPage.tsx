import { PolicyGroup } from "./PolicyGroup";
import { useEffect, useState } from "react";
import { actionHint } from "../lib/actionHints";
import { launchHints } from "../lib/launchHints";
import {
  Cpu,
  MemoryStick,
  Monitor,
  SlidersHorizontal,
  Undo2,
} from "lucide-react";
import {
  launchDefaults,
  describeMemory,
  describeJava,
  describeWindow,
  type LaunchDefaults,
} from "../lib/launchDefaults";
import { getErrorMessage } from "../lib/gateway";
import { JavaPolicyField, WindowPolicyField } from "./LaunchPreferenceFields";
import FixedMemoryField, {
  memoryInRange,
  MemoryCapacityNote,
} from "./FixedMemoryField";
import {
  nativeVersions,
  type MemoryCapacity,
} from "../lib/nativeVersionsGateway";

// A temporary workspace switch must not persist a private launch command to disk.
let returningDraft: { saved: LaunchDefaults; draft: LaunchDefaults; lastFixed: number } | undefined;

export default function GameDefaultsPage({onRepairReturn}:{onRepairReturn?:()=>void}) {
  const [capacity, setCapacity] = useState<MemoryCapacity>();
  const [capacityError, setCapacityError] = useState("");
  const [capacityRevision, retryCapacity] = useState(0);
  useEffect(() => {
    let active = true;
    nativeVersions.hostMemory().then(
      (value) => {
        if (active) {
          setCapacity(value);
          setCapacityError("");
        }
      },
      (cause) => {
        if (active) {
          setCapacity(undefined);
          setCapacityError(getErrorMessage(cause));
        }
      },
    );
    return () => {
      active = false;
    };
  }, [capacityRevision]);
  const [lastFixed, setLastFixed] = useState(4096);
  const [saved, setSaved] = useState<LaunchDefaults>();
  const [draft, setDraft] = useState<LaunchDefaults>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [revision, reload] = useState(0);
  useEffect(() => {
    let live = true;
    launchDefaults.read().then(
      (result) => {
        if (live) {
          const resume = returningDraft;
          returningDraft = undefined;
          if (resume && JSON.stringify(resume.saved) === JSON.stringify(result)) {
            setDraft(resume.draft);
            setLastFixed(resume.lastFixed);
          } else {
            setDraft(result);
            if (resume) setNotice("默认值已由另一处修改，已重新读取，没有覆盖新设置。");
          }
          setSaved(result);
          setError("");
        }
      },
      (cause) => {
        if (live) setError(getErrorMessage(cause));
      },
    );
    return () => {
      live = false;
    };
  }, [revision]);
  useEffect(() => () => {
    if (location.hash === "#server-console" && saved && draft && JSON.stringify(saved) !== JSON.stringify(draft)) {
      returningDraft = {saved, draft, lastFixed};
    }
  }, [saved, draft, lastFixed]);
  if (!draft || !saved)
    return (
      <p role={error ? "alert" : "status"}>
        {error || "正在读取启动默认值…"}{" "}
        {error && (
          <button className="button" onClick={() => reload((x) => x + 1)}>
            重新读取
          </button>
        )}
      </p>
    );
  const dirty = JSON.stringify(draft) !== JSON.stringify(saved);
  function patch(p: Partial<LaunchDefaults>) {
    setDraft((d) => d && { ...d, ...p });
    setNotice("");
    setError("");
  }
  const fixed = draft.memory !== "auto";
  const fixedMb =
    typeof draft.memory === "object" && draft.memory
      ? draft.memory.fixed.megabytes
      : Math.min(4096, capacity?.max_fixed_mb ?? 4096);
  const invalidMemory = fixed && !memoryInRange(fixedMb, capacity);
  const memorySummary = fixed
    ? describeMemory({ fixed: { megabytes: fixedMb } })
    : describeMemory("auto");
  async function save() {
    if (!draft || !saved || !dirty || busy || invalidMemory) return;
    if (draft.java.kind === "path" && !draft.java.path.trim()) {
      setError("请指定 Java 可执行文件，或切换到自动匹配。");
      return;
    }
    setBusy(true);
    setError("");
    const next = { ...draft };
    for (const key of ["game_arguments", "jvm_arguments"] as const)
      next[key] = next[key]?.filter((x) => x.trim());
    try {
      await launchDefaults.save(next, saved);
      setSaved(next);
      if(onRepairReturn)onRepairReturn();
      setDraft(next);
      setNotice("已保存。跟随这些设置的实例将在下次启动时使用新值。");
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }
  return (
    <form
      className="launch-defaults"
      onInvalidCapture={(event) => {
        const group = (event.target as HTMLElement).closest("details");
        if (group) group.open = true;
      }}
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <header className="launch-defaults-intro">
        <h2>游戏默认值</h2>
        <p>
          这些是下一次启动的默认条件。为某个实例单独设过的项目，仍用它自己的值。
        </p>
      </header>
      <fieldset disabled={busy} className="launch-preferences-body">
        <PolicyGroup
          title="游戏 Java"
          summary={describeJava(draft.java)}
          icon={Cpu}
        >
          <JavaPolicyField
            value={draft.java}
            onChange={(v) => patch({ java: v ?? { kind: "auto" } })}
          />
        </PolicyGroup>
        <PolicyGroup
          title="内存分配"
          summary={memorySummary}
          icon={MemoryStick}
          open
        >
          <div className="launch-control">
            <div
              className="launch-segments"
              role="group"
              aria-label="默认内存策略"
            >
              <button
                type="button"
                aria-pressed={!fixed}
                {...actionHint(launchHints.auto)}
                onClick={() => {
                  if (typeof draft.memory === "object" && draft.memory)
                    setLastFixed(draft.memory.fixed.megabytes);
                  patch({ memory: "auto" });
                }}
              >
                自动估算
              </button>
              <button
                type="button"
                aria-pressed={fixed}
                {...actionHint(launchHints.fixed)}
                disabled={!capacity}
                onClick={() => {
                  if (!fixed)
                    patch({
                      memory: {
                        fixed: {
                          megabytes: Math.min(
                            lastFixed,
                            capacity!.max_fixed_mb,
                          ),
                        },
                      },
                    });
                }}
              >
                固定额度
              </button>
            </div>
          </div>
          {capacity ? (
            <MemoryCapacityNote capacity={capacity} />
          ) : capacityError ? (
            <p role="alert">
              无法读取本机内存。
              <button
                type="button"
                className="text-button"
                onClick={() => retryCapacity((v) => v + 1)}
              >
                重新读取
              </button>
            </p>
          ) : (
            <p role="status">正在读取本机内存…</p>
          )}
          {fixed && capacity && (
            <FixedMemoryField
              label="默认内存（MiB）"
              value={fixedMb}
              capacity={capacity}
              onChange={(megabytes) =>
                patch({ memory: { fixed: { megabytes } } })
              }
            />
          )}
          {!fixed && (
            <p className="launch-help">
              启动时按可用物理内存和实例的 Mod 数量估算，同时给系统预留空间。
            </p>
          )}
        </PolicyGroup>
        <PolicyGroup
          title="游戏窗口"
          summary={describeWindow(draft.window)}
          icon={Monitor}
        >
          <WindowPolicyField
            value={draft.window}
            onChange={(v) => patch({ window: v ?? { mode: "default" } })}
          />
          <label className="launch-control">
            窗口标题
            <input
              value={draft.window_title ?? ""}
              placeholder="使用游戏原标题"
              onChange={(e) =>
                patch({ window_title: e.target.value || undefined })
              }
            />
          </label>
        </PolicyGroup>
        <details className="launch-advanced" open={onRepairReturn?true:undefined}>
          <summary>
            <SlidersHorizontal size={17} />
            高级启动选项
          </summary>
          <div className="launch-section-fields">
            {(["jvm_arguments", "game_arguments"] as const).map((key) => (
              <label className="launch-control" key={key}>
                {key === "jvm_arguments" ? "Java 虚拟机参数" : "游戏参数"}
                <textarea
                  placeholder="每行一个参数；留空使用默认值"
                  value={draft[key]?.join("\n") ?? ""}
                  onChange={(e) =>
                    patch({
                      [key]: e.target.value
                        ? e.target.value.split("\n")
                        : undefined,
                    })
                  }
                />
              </label>
            ))}
            <label className="launch-control">
              垃圾收集策略
              <select
                value={draft.gc ?? "follow_global"}
                {...actionHint(launchHints.gc)}
                onChange={(e) =>
                  patch({ gc: e.target.value as LaunchDefaults["gc"] })
                }
              >
                <option value="follow_global">启动器默认策略</option>
                <option value="standard_g1">标准 G1GC</option>
                <option value="unspecified">
                  不指定，由 JVM 或自定义参数决定
                </option>
              </select>
            </label>
            <label className="launch-control">
              全局启动前命令
              <input autoFocus={!!onRepairReturn}
                placeholder="不执行额外命令"
                value={draft.pre_launch_command ?? ""}
                onChange={(e) =>
                  patch({ pre_launch_command: e.target.value || undefined })
                }
              />
            </label>
            {draft.pre_launch_command && (
              <label>
                <input
                  type="checkbox"
                  checked={draft.pre_launch_wait !== false}
                  onChange={(e) => patch({ pre_launch_wait: e.target.checked })}
                />{" "}
                等待全局命令完成，再执行实例命令与启动游戏
              </label>
            )}
          </div>
        </details>
      </fieldset>
      <footer className="launch-save" data-dirty={dirty}>
        <div>
          <strong>{dirty ? "尚未保存" : "当前默认配置"}</strong>
          <small>
            {describeJava(draft.java)} · {memorySummary} ·{" "}
            {describeWindow(draft.window)}
          </small>
        </div>
        {dirty && (
          <button
            className="text-button"
            type="button"
            disabled={busy}
            onClick={() => {
              setDraft(saved);
              setError("");
              setNotice("");
            }}
          >
            <Undo2 size={15} />
            撤销修改
          </button>
        )}
        <button
          className="button button-primary"
          disabled={!dirty || busy || invalidMemory}
        >
          {busy ? "保存中…" : onRepairReturn?"保存并返回诊断":"保存默认值"}
        </button>
      </footer>
      {error && (
        <p role="alert" className="inline-error">
          {error}{" "}
          <button
            type="button"
            className="text-button"
            onClick={() => reload((x) => x + 1)}
          >
            放弃草稿并重新读取
          </button>
        </p>
      )}
      {notice && (
        <p role="status" className="inline-success">
          {notice}
        </p>
      )}
    </form>
  );
}
