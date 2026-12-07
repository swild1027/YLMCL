import { useEffect, useState } from "react";
import { launchStagePending, useLaunchProgress } from "../lib/launchProgress";
import { nativeInstances, type LaunchStage } from "../lib/nativeInstancesGateway";

export const stageLabels: Record<LaunchStage, string> = {
  checking_identity: "正在检查启动身份",
  resolving_version: "正在读取版本和启动配置",
  selecting_java: "正在检查 Java 运行环境",
  downloading_java: "正在下载并验证 Java",
  preparing_files: "正在准备游戏文件和本机库",
  running_pre_launch_command: "正在执行实例的启动前命令",
  starting_process: "正在创建游戏进程",
  waiting_for_window: "游戏进程已启动，正在等待游戏窗口",
  window_slow: "游戏窗口尚未出现，启动器会继续等待",
  window_ready: "已检测到游戏窗口",
  exited_before_window: "游戏进程在窗口出现前已退出",
  window_detection_unavailable: "游戏进程已启动",
};

export default function LaunchProgressPanel({ instanceId, running, settled }: {
  instanceId: string;
  running: boolean;
  settled: boolean;
}) {
  const progress = useLaunchProgress((state) => state[instanceId]);
  const stage = progress?.stage;
  const pending = !settled && launchStagePending(stage);
  const waiting = !settled && (stage === "waiting_for_window" || stage === "window_slow");
  const exited = stage === "exited_before_window";
  const [now, setNow] = useState(Date.now);
  const [output, setOutput] = useState("");
  useEffect(() => {
    if (!pending) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [pending, progress?.since]);
  useEffect(() => {
    const sessionId = progress?.sessionId;
    if ((!waiting && !exited) || !sessionId) {
      setOutput("");
      return;
    }
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function read() {
      try {
        const log = await nativeInstances.log(instanceId, sessionId);
        const lines = log.trim().split(/\r?\n/).filter((line) => line.trim());
        const start = lines.findIndex((line) => line.startsWith("started_unix_ms: "));
        const end = lines.findIndex((line, index) => index > start && /^ended_unix_ms: \d+$/.test(line));
        const output = lines.slice(start + 1, end >= 0 ? end : undefined).slice(-5);
        if (active) setOutput(output.map((line) => line.slice(0, 480)).join("\n"));
      } catch {
        if (active) setOutput("");
      }
      if (active && waiting) timer = setTimeout(() => void read(), 1500);
    }
    void read();
    return () => { active = false; clearTimeout(timer); };
  }, [instanceId, waiting, exited, progress?.sessionId]);
  if (!progress || (!exited && (settled || (!pending && !running)))) return null;
  const seconds = Math.max(0, Math.floor((now - progress.since) / 1000));
  return (
    <div className="runtime-launch-progress" aria-label="游戏启动进度">
      <div className="runtime-launch-stage">
        <strong role={exited ? "alert" : "status"}>{stageLabels[progress.stage]}</strong>
        {pending && <span>当前阶段 {seconds} 秒</span>}
      </div>
      {stage === "downloading_java" && <p>可在下载任务中查看传输进度。</p>}
      {(waiting || exited) && (output
        ? <pre aria-label="最近启动日志">{output}</pre>
        : waiting && <p>等待游戏输出日志…</p>)}
    </div>
  );
}
