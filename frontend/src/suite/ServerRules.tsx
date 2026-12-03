import { useId, useRef, useState } from "react";
import { type PageContext, type ServerRule, reason, intent } from "./contract";

export function ServerRules({ ctx }: { ctx: PageContext }) {
  const [previous, setPrevious] = useState<ServerRule[]>([]);
  const [rules, setRules] = useState<ServerRule[]>(),
    [share, setShare] = useState(""),
    [note, setNote] = useState("");
  const [mod, id] = useState(""),
    [version, ver] = useState(""),
    [hash, sha] = useState("");
  const [busy, setBusy] = useState(false);
  const inputs = useId();
  const receipt = useRef<{ body: string; requestId: string } | null>(null);
  async function load() {
    setBusy(true);
    setNote("");
    try {
      const r = await ctx.rpc("serverRequirements");
      setRules(r?.requirements ?? []);
      setPrevious(r?.requirements ?? []);
    } catch (e) {
      setNote(reason(e));
    } finally {
      setBusy(false);
    }
  }
  function add() {
    const name = mod.trim(),
      v = version.trim(),
      h = hash.trim().toLowerCase();
    if (
      !/^[A-Za-z0-9_.+-]{1,128}$/.test(name) ||
      (v && !/^[A-Za-z0-9_.+-]{1,128}$/.test(v)) ||
      (h && !/^[0-9a-f]{40}$/.test(h))
    ) {
      setNote("请核对 Mod 标识、版本和 40 位 SHA-1；不限定的条件可以留空。");
      return;
    }
    if (rules?.some((r) => r.mod_id === name)) {
      setNote("该 Mod 已在声明中。需修改时先移除再添加。");
      return;
    }
    setRules([
      ...(rules ?? []),
      { mod_id: name, version: v || null, sha1: h || null },
    ]);
    id("");
    ver("");
    sha("");
    setShare("");
    setNote("必需项已加入草稿，尚未保存。");
  }
  async function save() {
    if (!rules) return;
    setBusy(true);
    setNote("");
    setShare("");
    try {
      const body = JSON.stringify([rules, previous]);
      if (receipt.current?.body !== body)
        receipt.current = { body, requestId: intent() };
      const saved = await ctx.rpc("saveServerRequirements", {
        requestId: receipt.current.requestId,
        requirements: rules,
        expected: previous,
      });
      setPrevious(saved.requirements);
      setRules(saved.requirements);
      setShare(
        JSON.stringify(
          {
            format: saved.format,
            source: saved.source,
            requirements: saved.requirements,
          },
          null,
          2,
        ),
      );
      setNote("已保存。把下方声明发给玩家，在玩家的对单窗口粘贴即可核对。");
    } catch (e) {
      setNote(reason(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="env-pane">
      <h3>给玩家的必需 Mod 声明</h3>
      <p>
        只添加你确认客户端也需要的 Mod；服主插件和额外的客户端 Mod
        都不会自动变成入服要求。
      </p>
      {rules === undefined ? (
        <button disabled={busy} onClick={() => void load()}>
          读取这台服的声明
        </button>
      ) : (
        <fieldset disabled={busy}>
          <legend>玩家端必需项</legend>
          {rules.length > 0 && (
            <ul>
              {rules.map((r) => (
                <li key={r.mod_id}>
                  {r.mod_id} · {r.version ?? "不限版本"}{" "}
                  {r.sha1 && <code>{r.sha1}</code>}{" "}
                  <button
                    onClick={() => {
                      setRules(rules.filter((i) => i.mod_id !== r.mod_id));
                      setShare("");
                    }}
                  >
                    移除 {r.mod_id}
                  </button>
                </li>
              ))}
            </ul>
          )}
          <div className="env-rule-fields">
            <label htmlFor={inputs}>
              Mod 标识
              <input
                id={inputs}
                value={mod}
                onChange={(e) => id(e.target.value)}
                placeholder="例如 sodium"
              />
            </label>
            <label>
              限定版本（可选）
              <input value={version} onChange={(e) => ver(e.target.value)} />
            </label>
            <label>
              文件 SHA-1（可选）
              <input value={hash} onChange={(e) => sha(e.target.value)} />
            </label>
          </div>
          <div className="env-actions">
            <button disabled={!mod.trim()} onClick={add}>
              加入必需项
            </button>
            <button
              className="primary"
              disabled={Boolean(mod.trim() || version.trim() || hash.trim())}
              onClick={() => void save()}
            >
              保存并生成分享文本
            </button>{" "}
            <button
              onClick={() => {
                setShare("");
                void load();
              }}
            >
              重新读取已保存声明
            </button>
          </div>
        </fieldset>
      )}
      {share && (
        <label>
          可分享的服主声明
          <textarea
            aria-label="可分享的服主声明"
            value={share}
            readOnly
            onFocus={(e) => e.target.select()}
          />
        </label>
      )}
      {note && <p role="status">{note}</p>}
    </section>
  );
}
