import EvidenceDetails from "../components/EvidenceDetails";
import { useState } from "react";
import type {
  FileAction,
  FileDifference,
  GroupPlan,
} from "../lib/environmentTypes";
import { reason, type PageContext } from "./contract";
import { ServerRules } from "./ServerRules";

type Observed = {
  components: [string, string][];
  files: Record<string, string | null>;
};
type Result = { observed: Observed; groups: GroupPlan; share: unknown };
const labels: Record<FileAction, string> = {
  author_added: "包新增",
  author_changed: "包修改",
  author_removed: "包移除",
  player_added: "服主新增",
  player_changed: "服主修改",
  player_removed: "服主移除",
  conflict: "双方冲突",
  unknown: "依据不足",
};
const modes = {
  files: "文件对照",
  trials: "副本排查",
  rules: "入服声明",
} as const;

export function ServerEnvironment({ ctx }: { ctx: PageContext }) {
  const [mode, setMode] = useState<keyof typeof modes>("files");
  const [result, setResult] = useState<Result>();
  const [base, setBase] = useState(""),
    [next, setNext] = useState("");
  const [diff, setDiff] = useState<FileDifference[]>();
  const [busy, setBusy] = useState(false),
    [error, setError] = useState("");
  async function read(compare: boolean) {
    setBusy(true);
    setError("");
    setDiff(undefined);
    try {
      if (compare)
        setDiff(
          await ctx.rpc("compareExtensionEnvironments", {
            base: JSON.parse(base),
            local: result?.observed,
            candidate: JSON.parse(next),
          }),
        );
      else setResult(await ctx.rpc("extensionEnvironment"));
    } catch (cause) {
      setError(reason(cause));
    } finally {
      setBusy(false);
    }
  }
  return (
    <details className="suite-environment">
      <summary>环境对照与副本排查</summary>
      <div className="env-tools">
        <div className="catalog-tabs" role="group" aria-label="环境工具">
          {(Object.keys(modes) as (keyof typeof modes)[]).map((key) => (
            <button
              key={key}
              aria-pressed={key === mode}
              onClick={() => setMode(key)}
            >
              {modes[key]}
            </button>
          ))}
        </div>
        {/* Keep an unsaved declaration when switching tools. */}
        <div hidden={mode !== "rules"}>
          <ServerRules ctx={ctx} />
        </div>
        <section hidden={mode === "rules"} className="env-pane">
          <h3>
            {mode === "trials" ? "在独立测试服排查" : "对照已启用的扩展文件"}
          </h3>
          <p>
            {mode === "trials"
              ? "按依赖建议分组。请在独立测试服复现，不会启停这台服的任何扩展。"
              : "按实际内容比较，不改服务器文件。这份磁盘清单不是玩家的必装清单。"}
          </p>
          <div className="env-actions">
            <button disabled={busy} onClick={() => void read(false)}>
              {busy ? "正在核对…" : "核对当前文件"}
            </button>
            {result && (
              <small role="status">
                已读取 {Object.keys(result.observed.files).length} 项
              </small>
            )}
          </div>
          {result && mode === "files" && (
            <>
              <EvidenceDetails
                title="可分享的身份和摘要"
                copyLabel="服主公开对照清单"
                text={() => JSON.stringify(result.share, null, 2)}
              />
              <details>
                <summary>与原版、候选作三方比较</summary>
                <p>
                  只比较扩展文件，不判断服务核心或版本是否兼容。本机快照含相对文件名。
                </p>
                <EvidenceDetails
                  title="查看本机快照"
                  copyLabel="本机扩展快照"
                  text={() => JSON.stringify(result.observed, null, 2)}
                />
                <div className="env-pair">
                  <label>
                    原版快照
                    <textarea
                      value={base}
                      maxLength={2 * 1024 * 1024}
                      onChange={(e) => {
                        setBase(e.target.value);
                        setDiff(undefined);
                      }}
                    />
                  </label>
                  <label>
                    候选快照
                    <textarea
                      value={next}
                      maxLength={2 * 1024 * 1024}
                      onChange={(e) => {
                        setNext(e.target.value);
                        setDiff(undefined);
                      }}
                    />
                  </label>
                </div>
                <button
                  disabled={busy || !base.trim() || !next.trim()}
                  onClick={() => void read(true)}
                >
                  比较文件内容
                </button>
                {diff && (
                  <pre aria-live="polite">
                    {diff
                      .map((d) => labels[d.action] + " · " + d.path)
                      .join("\n") || "没有需要处理的文件差异。"}
                  </pre>
                )}
              </details>
            </>
          )}
          {result &&
            mode === "trials" &&
            (result.groups.unresolved.length ? (
              <p role="status">{result.groups.unresolved.join("；")}</p>
            ) : result.groups.groups.length ? (
              result.groups.groups.map((g, i) => (
                <details key={i}>
                  <summary>
                    测试组 {i + 1}：保留 {g.active.length}，停用{" "}
                    {g.disabled.length}
                  </summary>
                  <pre>{g.active.join("\n")}</pre>
                </details>
              ))
            ) : (
              <p>没有可分组的已启用扩展。</p>
            ))}
          {error && <p role="alert">{error}</p>}
        </section>
      </div>
    </details>
  );
}
