import type { GroupPlan } from "../lib/environmentTypes";
import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getErrorMessage } from "../lib/gateway";

type Plan = { token: string; plan: GroupPlan };
type Run = {
  observation: string;
  exit_code?: number | null;
  session_id?: string | null;
};
async function tool<T>(request: unknown): Promise<T> {
  const r = await invoke<{ value: T }>("player_tool", { request });
  return r.value;
}

export default function ModTrialPanel({ instance }: { instance: string }) {
  const [plan, setPlan] = useState<Plan>(),
    [candidates, setCandidates] = useState<string[]>([]);
  const [runs, setRuns] = useState<Record<string, Run>>({});
  const [busy, setBusy] = useState(false),
    [error, setError] = useState("");
  async function history(token: string) {
    const trials = await tool<
      {
        id: string;
        spec: {
          change?: {
            action: string;
            token?: string;
            group?: number | null;
          } | null;
        };
      }[]
    >({ op: "list_trials", instance_id: instance });
    const matching = trials.filter(
      (t) =>
        t.spec.change?.action === "mod_group" && t.spec.change.token === token,
    );
    const results: Record<string, Run> = {};
    await Promise.all(
      matching.map(async (t) => {
        const samples = await tool<Run[]>({ op: "trial_runs", trial_id: t.id });
        const last = samples.at(-1);
        if (last) results[String(t.spec.change?.group ?? "baseline")] = last;
      }),
    );
    setRuns(results);
  }
  async function refresh() {
    if (!plan) return;
    setBusy(true);
    setError("");
    try {
      await history(plan.token);
    } catch (e) {
      setError(getErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  async function inspect(seeds: string[]) {
    setBusy(true);
    setError("");
    try {
      const p = await tool<Plan>({
        op: "plan_mod_trials",
        instance_id: instance,
        candidates: seeds,
      });
      setPlan(p);
      setCandidates(seeds);
      setRuns({});
      await history(p.token);
    } catch (e) {
      setError(getErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  async function run(group?: number) {
    if (!plan) return;
    setBusy(true);
    setError("");
    try {
      const tag = group === undefined ? "baseline" : String(group);
      const trial = await tool<{ id: string }>({
        op: "create_trial",
        spec: {
          request_id: "group-" + plan.token + "-" + tag,
          instance_id: instance,
          change: {
            action: "mod_group",
            token: plan.token,
            candidates,
            group: group ?? null,
          },
        },
      });
      const sample = await tool<Run>({
        op: "run_trial",
        trial_id: trial.id,
        timeout_ms: 15000,
      });
      setRuns((previous) => ({ ...previous, [tag]: sample }));
    } catch (e) {
      setError(getErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  function status(r?: Run) {
    return r
      ? r.exit_code != null
        ? " · 退出码 " + r.exit_code
        : " · " +
          ({
            starting: "等待启动",
            process_started: "观察期内没有退出回执",
            launch_failed: "启动准备失败",
            ended_without_exit_code: "会话结束但没有退出码",
          }[r.observation] ?? "未能确认结果")
      : "";
  }
  return (
    <details className="environment-tool mod-trials">
      <summary>在独立副本里排查 Mod</summary>
      <p>
        仅复制环境，不带原世界。观察 15
        秒不会自动关闭游戏；请先正常退出副本再试下一组。先复现同一个现象，再比较保留必需前置的分组。两组单独正常而原组合失败，只能说明可能有交互冲突。
      </p>
      <button
        className="button"
        disabled={busy}
        onClick={() => void inspect([])}
      >
        计算建议分组
      </button>
      {plan && (
        <button
          className="text-button"
          disabled={busy}
          onClick={() => void refresh()}
        >
          刷新本轮的真实退出记录
        </button>
      )}
      {plan && (
        <>
          {plan.plan.unresolved.length ? (
            <p role="status">{plan.plan.unresolved.join("；")}</p>
          ) : (
            <>
              <button
                className="button"
                disabled={busy}
                onClick={() => void run()}
              >
                运行完整基线副本{status(runs.baseline)}
              </button>
              {plan.plan.groups.map((g, i) => (
                <details key={i}>
                  <summary>
                    第 {i + 1} 组：保留 {g.active.length}，停用{" "}
                    {g.disabled.length}
                    {status(runs[i])}
                  </summary>
                  <pre>{g.active.join("\n")}</pre>
                  <button
                    className="button"
                    disabled={busy || !g.disabled.length}
                    onClick={() => void run(i)}
                  >
                    运行本组副本
                  </button>
                  <button
                    className="button"
                    disabled={
                      busy ||
                      g.seeds.length < 2 ||
                      g.seeds.length === candidates.length
                    }
                    onClick={() => void inspect(g.seeds)}
                  >
                    这组复现了，继续细分
                  </button>
                </details>
              ))}
            </>
          )}
        </>
      )}
      {busy && <p role="status">正在准备或观察副本…</p>}
      {error && <p role="alert">{error}</p>}
    </details>
  );
}
