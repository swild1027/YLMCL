import EvidenceDetails from "./EvidenceDetails";
import { useEffect, useRef, useState } from "react";
import { actionHint } from "../lib/actionHints";
import { invoke } from "@tauri-apps/api/core";
import { getErrorMessage } from "../lib/gateway";
import Dialog from "./Dialog";

interface Checklist {
  declared_vanilla: boolean;
  unknown_components: number;
  format: number;
  game: string | null;
  loaders: Record<string, string>;
  unknown_files: number;
  mods: {
    id: string;
    version: string | null;
    sha1: string | null;
    client_only: boolean;
    source: string;
  }[];
}
interface Comparison {
  differences: string[];
  client_only: string[];
  unknown: string[];
  matching_mods: number;
}
function Differences({ title, items }: { title: string; items: string[] }) {
  const [limit, setLimit] = useState(30);
  if (!items.length) return null;
  return (
    <section>
      <h4>
        {title}（{items.length}）
      </h4>
      <ul>
        {items.slice(0, limit).map((s) => (
          <li key={s}>{s}</li>
        ))}
      </ul>
      {items.length > limit && (
        <button className="text-button" onClick={() => setLimit(limit + 30)}>
          再看 30 项
        </button>
      )}
    </section>
  );
}

export default function PlayChecklist({
  id,
  name,
  onClose,
}: {
  id: string;
  name: string;
  onClose: () => void;
}) {
  const [list, setList] = useState<Checklist>();
  const [recipe, setRecipe] = useState<{
    index: { files: { path: string }[] };
    manual: { mod_id?: string; sha1: string }[];
    unreadable: number;
    token: string;
  }>();
  const [other, setOther] = useState<File>();
  const [rulesText, setRulesText] = useState("");
  const [serverCheck, setServerCheck] = useState<{
    required_changes: string[];
    declarations_satisfied: string[];
    unknown: string[];
  }>();
  const [comparison, setComparison] = useState<Comparison>();
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const [generation, setGeneration] = useState(0);
  const picker = useRef<HTMLInputElement>(null);
  useEffect(() => {
    let active = true;
    setList(undefined);
    setRecipe(undefined);
    setRulesText("");
    setServerCheck(undefined);
    setError("");
    setComparison(undefined);
    setNotice("");
    void invoke<Checklist>("play_checklist", { instanceId: id }).then(
      (value) => {
        if (active) setList(value);
      },
      (cause) => {
        if (active) setError(getErrorMessage(cause));
      },
    );
    return () => {
      active = false;
    };
  }, [id, generation]);
  useEffect(() => {
    let active = true;
    setComparison(undefined);
    if (!list || !other) return;
    setError("");
    setNotice("");
    if (other.size > 2 * 1024 * 1024) {
      setError("清单超过 2 MiB，请选择对单文件。");
      return;
    }
    void other
      .text()
      .then((text) =>
        invoke<Comparison>("compare_play_checklists", {
          local: JSON.stringify(list),
          other: text,
        }),
      )
      .then(
        (value) => {
          if (active) setComparison(value);
        },
        (cause) => {
          if (active) setError(getErrorMessage(cause));
        },
      );
    return () => {
      active = false;
    };
  }, [other, list]);
  async function save() {
    if (!list) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      if (
        await invoke<boolean>("save_play_checklist", {
          snapshot: JSON.stringify(list),
        })
      )
        setNotice("清单已保存，可以自己发给朋友。");
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog title="开黑前对个单" onClose={onClose} busy={busy}>
      <div className="dialog-body form-stack play-checklist">
        <h3>{name}</h3>
        {list ? (
          <>
            <p>
              Minecraft {list.game ?? "版本未知"} ·{" "}
              {Object.entries(list.loaders)
                .map(([k, v]) => k + " " + v)
                .join("、") ||
                (list.declared_vanilla ? "登记为原版" : "未记录加载器")}{" "}
              · {list.mods.length} 项 Mod
            </p>
            <p>
              与朋友比较已启用 Mod
              的标识、版本和实际文件。不改动任何一方的实例。
            </p>
            <div className="button-group">
              <button
                className="button"
                disabled={busy}
                onClick={() => void save()}
                {...actionHint(
                  "分享的是游戏、加载器和已启用 Mod 的对照清单，不会把 Mod 文件或存档发给朋友。",
                )}
              >
                保存我的清单
              </button>
              <button
                className="button button-primary"
                onClick={() => picker.current?.click()}
                {...actionHint(
                  "和本机实例对照，找出两边缺少或不同的 Mod；不会替你安装、删除或更新。",
                )}
              >
                选择朋友的清单
              </button>
              <input
                ref={picker}
                type="file"
                hidden
                accept=".json,application/json"
                onChange={(e) => {
                  const file = e.target.files?.[0];
                  if (file) setOther(file);
                  e.target.value = "";
                }}
              />
            </div>
            {comparison && (
              <div aria-live="polite">
                <h3>和 {other?.name} 的对单结果</h3>
                <p>
                  两份清单中有 {comparison.matching_mods} 项 Mod
                  的文件校验值一致。
                </p>
                <Differences
                  title="需要一起核对"
                  items={comparison.differences}
                />
                <Differences
                  title="作者声明为客户端专用"
                  items={comparison.client_only}
                />
                <Differences title="还缺少依据" items={comparison.unknown} />
              </div>
            )}
            <div className="checklist-tools">
              <details className="environment-tool">
                <summary>核对服主声明的入服要求</summary>
                <div className="tool-body">
                  <p>
                    粘贴服主发来的声明，只核对其中列出的必需
                    Mod；不会安装或移除任何文件。
                  </p>
                  <label className="field">
                    服主声明 JSON
                    <textarea
                      aria-label="服主声明 JSON"
                      value={rulesText}
                      maxLength={2 * 1024 * 1024}
                      onChange={(e) => {
                        setRulesText(e.target.value);
                        setServerCheck(undefined);
                      }}
                    />
                  </label>
                  <button
                    className="button"
                    disabled={!rulesText.trim() || busy}
                    onClick={async () => {
                      setError("");
                      setBusy(true);
                      setServerCheck(undefined);
                      try {
                        const doc = JSON.parse(rulesText);
                        if (
                          doc.format !== 1 ||
                          doc.source !== "operator_declaration" ||
                          !Array.isArray(doc.requirements)
                        )
                          throw Error("请选择服主确认过的声明，不是磁盘清单。");
                        const r = await invoke<{
                          value: NonNullable<typeof serverCheck>;
                        }>("player_tool", {
                          request: {
                            op: "check_server_requirements",
                            local: JSON.stringify(list),
                            requirements: doc.requirements,
                          },
                        });
                        setServerCheck(r.value);
                      } catch (e) {
                        setError(getErrorMessage(e));
                      } finally {
                        setBusy(false);
                      }
                    }}
                  >
                    按声明核对
                  </button>
                  {serverCheck && (
                    <>
                      <p>
                        满足 {serverCheck.declarations_satisfied.length}{" "}
                        项，不代表已实际连服。
                      </p>
                      <Differences
                        title="需要变更"
                        items={serverCheck.required_changes}
                      />
                      <Differences
                        title="依据不足"
                        items={serverCheck.unknown}
                      />
                    </>
                  )}
                </div>
              </details>
              <details className="environment-tool">
                <summary>导出可导入的环境配方</summary>
                <div className="tool-body">
                  <p>
                    仅导出可核验的公开下载引用；不打包 Mod
                    本体、配置、存档、账号或本机路径。未找到公开来源的条目需由朋友自行取得。
                  </p>
                  <button
                    className="button"
                    disabled={busy}
                    onClick={async () => {
                      setBusy(true);
                      setError("");
                      setRecipe(undefined);
                      try {
                        const r = await invoke<{
                          kind: "recipe";
                          value: NonNullable<typeof recipe>;
                        }>("player_tool", {
                          request: {
                            op: "environment_recipe",
                            instance_id: id,
                          },
                        });
                        setRecipe(r.value);
                      } catch (e) {
                        setError(getErrorMessage(e));
                      } finally {
                        setBusy(false);
                      }
                    }}
                  >
                    核对公开来源
                  </button>
                  {recipe && (
                    <>
                      <p>
                        可下载 {recipe.index.files.length} 项；需手动取得{" "}
                        {recipe.manual.length} 项；读取问题 {recipe.unreadable}{" "}
                        项。
                      </p>
                      <EvidenceDetails
                        title="将分享哪些条目"
                        text={() =>
                          [
                            ...recipe.index.files.map((f) => f.path),
                            ...recipe.manual.map(
                              (m) =>
                                "手动：" +
                                (m.mod_id ?? "未识别") +
                                " · " +
                                m.sha1,
                            ),
                          ].join("\n")
                        }
                      />
                      <button
                        className="button"
                        disabled={busy}
                        onClick={async () => {
                          setBusy(true);
                          setError("");
                          try {
                            if (
                              await invoke("save_environment_recipe", {
                                instanceId: id,
                                token: recipe.token,
                              })
                            )
                              setNotice("公开部分已保存为 .mrpack。");
                          } catch (e) {
                            setError(getErrorMessage(e));
                          } finally {
                            setBusy(false);
                          }
                        }}
                      >
                        保存公开部分 .mrpack
                      </button>
                    </>
                  )}
                </div>
              </details>
              <EvidenceDetails
                className="environment-tool"
                title="预览将要分享的内容"
                hint={
                  <>
                    只包含游戏和加载器版本、Mod
                    标识、版本、文件校验值及其依据。无法核对的文件或读取问题有{" "}
                    {list.unknown_files} 项。
                  </>
                }
                text={() => JSON.stringify(list, null, 2)}
              />
            </div>
          </>
        ) : (
          !error && <p role="status">正在读取这份游戏实际启用的 Mod…</p>
        )}
        {error && (
          <p role="alert" className="inline-error">
            {error}
          </p>
        )}
        {!list && error && (
          <button
            className="button"
            onClick={() => setGeneration(generation + 1)}
          >
            重新读取
          </button>
        )}
        {notice && <p role="status">{notice}</p>}
      </div>
    </Dialog>
  );
}
