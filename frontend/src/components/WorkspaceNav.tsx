import { Gamepad2, Server, Puzzle } from "lucide-react";
import "./workspace-nav.css";

type Props = {
  mode: "client" | "server";
  onClient?(): void;
  onServer?(): void;
  serverInstalled: boolean;
  busy?: boolean;
};

export default function WorkspaceNav({
  mode,
  onClient,
  onServer,
  serverInstalled,
  busy,
}: Props) {
  if (mode === "client" && !serverInstalled) return null;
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
        <span>
          客户端<span className="mode-suffix">模式</span>
        </span>
      </button>
      {serverInstalled && (
        <button
          className="server-tab"
          type="button"
          aria-current={mode === "server" ? "page" : undefined}
          onClick={onServer}
          disabled={busy}
          title="服主端模式"
        >
          <Server size={16} aria-hidden="true" />
          <span>
            服主端<span className="mode-suffix">模式</span>
          </span>
        </button>
      )}
    </nav>
  );
}

export function ExtensionsButton({ onClick }: { onClick(): void }) {
  return (
    <button
      className="command-trigger extension-trigger"
      type="button"
      aria-label="扩展与模块"
      title="扩展与模块"
      aria-haspopup="dialog"
      onClick={onClick}
    >
      <Puzzle size={16} aria-hidden="true" />
      <span>扩展与模块</span>
    </button>
  );
}
