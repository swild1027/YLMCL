import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getErrorMessage } from "../lib/gateway";
import type { VersionOverrides } from "../lib/nativeVersionsGateway";
import Dialog from "./Dialog";

export default function PlayerNote({
  id,
  previous,
  onClose,
  onSave,
}: {
  id: string;
  previous?: string;
  onClose: () => void;
  onSave: (settings: VersionOverrides) => void;
}) {
  const [baseline] = useState(previous);
  const [draft, setDraft] = useState(previous ?? "");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function save() {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      const result = await invoke<{ settings: VersionOverrides }>(
        "set_play_note",
        { instanceId: id, previous: baseline, note: draft.trim() || null },
      );
      onSave(result.settings);
      onClose();
    } catch (e) {
      setError(getErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog
      title="游戏便签"
      onClose={onClose}
      busy={busy}
      initialFocus="textarea"
    >
      <form
        className="dialog-body form-stack"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <label className="field">
          游戏便签
          <textarea
            rows={4}
            value={draft}
            maxLength={1024}
            onChange={(e) => setDraft(e.target.value)}
          />
        </label>
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
        <button className="button button-primary" disabled={busy}>
          保存
        </button>
      </form>
    </Dialog>
  );
}
