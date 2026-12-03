import { actionHint } from "../lib/actionHints";
import { useRef, useState } from "react";
import { getErrorMessage } from "../lib/gateway";
import {
  chooseDownloadDirectory,
  startUrlDownload,
} from "../lib/nativeTransferActivity";
import Dialog from "./Dialog";
import PathField from "./PathField";

export default function DownloadLinkDialog({
  onClose,
}: {
  onClose: () => void;
}) {
  const [url, setUrl] = useState("");
  const [directory, setDirectory] = useState("");
  const [sha1, setSha1] = useState("");
  const [error, setError] = useState("");
  const [sending, setSending] = useState(false);
  const inFlight = useRef(false);

  async function submit() {
    if (inFlight.current) return;
    inFlight.current = true;
    setSending(true);
    setError("");
    try {
      await startUrlDownload({
        url: url.trim(),
        directory: directory.trim(),
        sha1: sha1.trim() || undefined,
      });
      onClose();
    } catch (cause) {
      setError(getErrorMessage(cause));
      inFlight.current = false;
      setSending(false);
    }
  }

  return (
    <Dialog title="从链接下载" onClose={onClose}>
      <form
        className="dialog-body form-stack"
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        <p className="secondary-intro">
          粘贴文件直链，或 Modrinth 的具体版本、CurseForge
          的具体文件页面。完成后保存到所选文件夹。
        </p>
        <label className="field">
          <span>下载地址</span>
          <input
            type="url"
            autoComplete="off"
            spellCheck={false}
            required
            placeholder="https://…"
            value={url}
            disabled={sending}
            onChange={(event) => setUrl(event.target.value)}
          />
        </label>
        <PathField
          label="保存文件夹"
          value={directory}
          onChange={setDirectory}
          choose={chooseDownloadDirectory}
          required
          disabled={sending}
        />
        <details className="native-job-files">
          <summary {...actionHint("下载后核对文件内容是否与来源公布的一致。没有提供校验码时可以留空。")}>核对文件完整性（可选）</summary>
          <label className="field">
            <span>来源公布的 SHA-1</span>
            <input
              value={sha1}
              disabled={sending}
              pattern="[a-fA-F0-9]{40}"
              spellCheck={false}
              placeholder="40 位十六进制字符"
              onChange={(event) => setSha1(event.target.value)}
            />
          </label>
        </details>
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
        <button
          className="button button-primary"
          type="submit"
          disabled={sending || !url.trim() || !directory.trim()}
        >
          {sending ? "正在创建任务…" : "开始下载"}
        </button>
      </form>
    </Dialog>
  );
}
