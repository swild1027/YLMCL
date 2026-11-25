import { Gamepad2, Server, Settings } from "lucide-react";
import "./workspace-nav.css";

type Props = {
  mode: "client" | "server";
  onClient?(): void;
  onServer(): void;
  onManage(): void;
  managing?: boolean;
  busy?: boolean;
};

export default function WorkspaceNav({
  mode,
  onClient,
  onServer,
  onManage,
  managing,
  busy,
}: Props) {
  return (
    <nav className="workspace-nav" aria-label="工作区模式">
      <button
        type="button"
        aria-current={mode === "client" ? "page" : undefined}
        onClick={onClient}
        disabled={busy}
        title="客户端模式"
      >
        <Gamepad2 size={16} aria-hidden="true" />
        <span>客户端<span className="mode-suffix">模式</span></span>
      </button>
      <button
        type="button"
        aria-current={mode === "server" ? "page" : undefined}
        onClick={onServer}
        disabled={busy}
        title="服主端模式"
      >
        <Server size={16} aria-hidden="true" />
        <span>服主端<span className="mode-suffix">模式</span></span>
      </button>
      <button
        className="workspace-settings"
        type="button"
        aria-label="套件管理"
        title="套件管理"
        aria-pressed={!!managing}
        disabled={busy}
        onClick={onManage}
      >
        <Settings size={15} aria-hidden="true" />
      </button>
    </nav>
  );
}
