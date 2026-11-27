import { useState } from "react";
import { CheckCircle2, Play, SquareTerminal } from "lucide-react";
import Dialog from "./Dialog";
import { useLauncher } from "../lib/store";
import { getErrorMessage } from "../lib/gateway";
import type { Instance } from "../lib/types";

export default function LaunchDialog({
  instance,
  onClose,
}: {
  instance: Instance;
  onClose: () => void;
}) {
  const { launchInstance, account } = useLauncher("launchInstance", "account");
  const [status, setStatus] = useState<"ready" | "running" | "done" | "error">(
    "ready",
  );
  const [error, setError] = useState("");
  return (
    <Dialog title="启动预览" onClose={onClose}>
      <div className="dialog-body">
        <div className="launch-preview-icon">
          {status === "done" ? (
            <CheckCircle2 size={32} />
          ) : (
            <SquareTerminal size={32} />
          )}
        </div>
        <h3 className="launch-title">
          {status === "done" ? "一切就绪，准备出发" : instance.name}
        </h3>
        <p className="centered muted">
          {status === "done"
            ? "模拟启动流程已完成，没有创建游戏进程。"
            : "检查这次冒险的运行配置。"}
        </p>
        <div className="launch-facts">
          <div>
            <span>游戏版本</span>
            <strong>
              {instance.version} · {instance.loader}
            </strong>
          </div>
          <div>
            <span>当前玩家</span>
            <strong>{account.name}</strong>
          </div>
          <div>
            <span>分配内存</span>
            <strong>{instance.memoryMb / 1024} GB</strong>
          </div>
          <div>
            <span>Java 环境</span>
            <strong>
              {instance.javaPath ? "独立配置" : "自动选择（模拟）"}
            </strong>
          </div>
        </div>
        {status === "done" && (
          <div className="mock-console">
            <code>
              [mock] 实例配置读取完成
              <br />
              [mock] 运行参数校验完成
              <br />
              [mock] 模拟启动成功 · 未执行 JVM
            </code>
          </div>
        )}
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
        <p className="preview-hint">
          仅演示前端启动状态，真实启动等待第 16 轮契约 v1。
        </p>
      </div>
      <footer className="dialog-footer">
        <button className="button" onClick={onClose}>
          {status === "done" ? "完成" : "取消"}
        </button>
        {status !== "done" && (
          <button
            className="button button-primary"
            disabled={status === "running"}
            onClick={async () => {
              setStatus("running");
              try {
                await launchInstance(instance.id);
                setStatus("done");
              } catch (e) {
                setError(getErrorMessage(e));
                setStatus("error");
              }
            }}
          >
            <Play size={15} />
            {status === "running" ? "模拟启动中…" : "运行启动模拟"}
          </button>
        )}
      </footer>
    </Dialog>
  );
}
