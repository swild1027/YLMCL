import { useState } from "react";
import Dialog from "../components/Dialog";
import { actionHint } from "../lib/actionHints";
import { reason, type Parts } from "./contract";

export type Confirm = {
  title: string;
  description: string;
  label: string;
  available?: Parts;
  warning?: string;
  run: (parts: Parts) => Promise<void>;
};
export const partLabels = {
  world: "世界与背包",
  pokemon: "宝可梦",
  balance: "余额",
};
export const partKeys = Object.keys(partLabels) as (keyof Parts)[];
export const displayNames = {
  world: "世界与玩家背包",
  pokemon: "宝可梦存储（队伍和盒子）",
  balance: "玩家余额",
};

export function ConfirmPoint({
  spec,
  close,
}: {
  spec: Confirm;
  close: () => void;
}) {
  const [parts, setParts] = useState<Parts>(
    spec.available ?? { world: true, pokemon: false, balance: false },
  );
  const [expand, setExpand] = useState(false),
    [busy, setBusy] = useState(false),
    [error, setError] = useState("");
  const chosen = partKeys.filter((k) => parts[k]);
  const partial =
    spec.available && partKeys.some((k) => spec.available![k] && !parts[k]);
  const message = !chosen.length
    ? "至少选择一项要恢复的内容。"
    : partial
      ? "本次仅恢复：" +
        chosen.map((k) => partLabels[k]).join("、") +
        "。未选项保持现状，背包与交易记录可能不再对应。" +
        (spec.warning ?? "")
      : spec.description;
  return (
    <Dialog
      className="rollback-dialog"
      title={spec.title}
      onClose={close}
      initialFocus="[data-cancel]"
      busy={busy}
    >
      <p role="status">{message}</p>
      {(spec.available?.pokemon || spec.available?.balance) && (
        <>
          <button
            type="button"
            className="point-range-link"
            aria-expanded={expand}
            disabled={busy}
            {...actionHint(
              "默认一起恢复。只有打算保留部分现状时才需要改；没选的内容不会回退。",
            )}
            onClick={() => setExpand(!expand)}
          >
            {expand ? "收起恢复范围" : "调整恢复范围…"}
          </button>
          <fieldset
            hidden={!expand}
            disabled={busy}
            className="point-range-fields"
          >
            <legend>选择要恢复的内容</legend>
            {partKeys
              .filter((k) => spec.available![k])
              .map((k) => (
                <label key={k}>
                  <input
                    type="checkbox"
                    data-part={k}
                    checked={parts[k]}
                    onChange={(e) =>
                      setParts({ ...parts, [k]: e.target.checked })
                    }
                  />
                  {displayNames[k]}
                </label>
              ))}
            {spec.available?.pokemon && (
              <small>图鉴等其他世界进度随世界处理。</small>
            )}
          </fieldset>
        </>
      )}
      {error && <p role="alert">{error}</p>}
      <div className="row">
        <button data-cancel="" disabled={busy} onClick={close}>
          取消
        </button>
        <button
          className="primary"
          disabled={!chosen.length || busy}
          onClick={async () => {
            setBusy(true);
            setError("");
            try {
              await spec.run(parts);
              close();
            } catch (e) {
              setError(reason(e));
              setBusy(false);
            }
          }}
        >
          {busy ? "正在处理…" : partial ? "确认局部恢复" : "确认" + spec.label}
        </button>
      </div>
    </Dialog>
  );
}
