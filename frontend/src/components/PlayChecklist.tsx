import EvidenceDetails from "./EvidenceDetails";
import { useEffect, useRef, useState } from "react";
import { actionHint } from "../lib/actionHints";
import { invoke } from "@tauri-apps/api/core";
import { getErrorMessage } from "../lib/gateway";
import Dialog from "./Dialog";
import "./play-checklist.css";

interface Checklist {
  declared_vanilla: boolean;
  unknown_components: number;
  format: number;
  game: string | null;
  loaders: Record<string, string>;
  unknown_files: number;
  fingerprint_only?: { file_name?: string; sha1: string }[];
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
  matching_files: number;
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
  const [rulesError, setRulesError] = useState("");
  const [purpose, setPurpose] = useState<"friends" | "rules" | "recipe">(
    "friends",
  );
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
    setOther(undefined);
    setRulesText("");
    setRulesError("");
    setPurpose("friends");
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
  const fingerprintOnly = list?.fingerprint_only?.length ?? 0;
  const comparableFiles =
    (list?.mods.filter((mod) => mod.sha1).length ?? 0) + fingerprintOnly;
  return (
    <Dialog
      title="开黑前对个单"
      className="checklist-dialog"
      onClose={onClose}
      busy={busy}
    >
      <div className="dialog-body form-stack play-checklist">
        <header className="checklist-identity">
          <h3>{name}</h3>
          {list && (
            <p>
              Minecraft {list.game ?? "版本未知"} ·{" "}
              {Object.entries(list.loaders)
                .map(([k, v]) => k + " " + v)
                .join("、") ||
                (list.declared_vanilla ? "登记为原版" : "未记录加载器")}{" "}
              · {comparableFiles} 个已启用文件可直接比对
            </p>
          )}
        </header>
        {list ? (
          <>
            {(list.unknown_files > 0 || list.unknown_components > 0) && (
              <p className="checklist-incomplete">
                <strong>这些项目暂时比不了</strong>
                {list.unknown_files > 0 && (
                  <>有 {list.unknown_files} 处文件或目录记录未能读取。</>
                )}
                {list.unknown_components > 0 && (
                  <>有 {list.unknown_components} 项游戏组件未识别。</>
                )}
                其余已读取的文件仍会正常比对。
              </p>
            )}
            <div
              className="checklist-switch"
              role="group"
              aria-label="选择要做的事"
            >
              {(
                [
                  [
                    "friends",
                    "和朋友对比",
                    "保存自己的清单，或打开朋友发来的清单逐项比较。",
                  ],
                  [
                    "rules",
                    "核对入服要求",
                    "按服主列出的必需模组检查这份游戏，不会替你安装或删除文件。",
                  ],
                  [
                    "recipe",
                    "分享下载清单",
                    "整理能从公开来源下载的模组，让朋友导入；不会打包存档或账号。",
                  ],
                ] as const
              ).map(([key, label, hint]) => (
                <button
                  key={key}
                  type="button"
                  aria-pressed={purpose === key}
                  disabled={busy}
                  onClick={() => {
                    setPurpose(key);
                    setNotice("");
                    setError("");
                  }}
                  {...actionHint(hint)}
                >
                  {label}
                </button>
              ))}
            </div>
            <section
              className="checklist-pane"
              hidden={purpose !== "friends"}
              aria-label="和朋友对比"
            >
              <p>
                打开朋友的清单，查看你们差在哪。保存时会分享启用的模组文件名和指纹，不包含路径、模组文件本体或存档。
              </p>
              <div className="button-group">
                <button
                  className="button"
                  disabled={busy}
                  onClick={() => void save()}
                  {...actionHint(
                    "保存游戏、加载器、启用的模组文件名和校验信息，不包含本机目录、模组文件本体或存档。",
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
              {fingerprintOnly > 0 && (
                <p className="secondary-intro">
                  其中 {fingerprintOnly}{" "}
                  个文件没有可用的模组标识，仍按文件内容比较。
                </p>
              )}
              {comparison && (
                <div aria-live="polite" className="checklist-result">
                  <h3>
                    {comparison.differences.length
                      ? "发现需要核对的差异"
                      : comparison.unknown.length
                        ? "还有项目无法确定"
                        : comparison.client_only.length
                          ? "只有客户端专用模组不同"
                          : "两份清单中的游戏版本、加载器与模组文件未发现差异"}
                  </h3>
                  <p>
                    对比「{other?.name}」：{comparison.matching_files}{" "}
                    个文件内容一致。核对范围是 Mod 管理中启用的 JAR，不包括配置、存档或实际进服结果。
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
              <EvidenceDetails
                className="environment-tool"
                title="查看清单里会分享哪些信息"
                hint={
                  <>
                    包含游戏和加载器版本、已启用模组的文件名、Mod
                    标识、版本、文件校验值及其依据。未能读取的文件或目录记录有{" "}
                    {list.unknown_files} 项。
                  </>
                }
                text={() => JSON.stringify(list, null, 2)}
              />
            </section>
            <section
              className="checklist-pane"
              hidden={purpose !== "rules"}
              aria-label="核对入服要求"
            >
              <p>
                让服主在「模组插件 →
                入服声明」中复制分享文本，完整粘贴到这里。只核对清单中列出的必需模组。
              </p>
              <label className="field">
                服主发来的入服要求
                <textarea
                  aria-label="服主发来的入服要求"
                  aria-invalid={!!rulesError}
                  aria-describedby={
                    rulesError ? "rules-input-error" : undefined
                  }
                  placeholder="在此粘贴完整的入服声明（JSON）"
                  disabled={busy}
                  value={rulesText}
                  maxLength={2 * 1024 * 1024}
                  onChange={(e) => {
                    setRulesText(e.target.value);
                    setRulesError("");
                    setServerCheck(undefined);
                  }}
                />
              </label>
              {rulesError && (
                <p id="rules-input-error" role="alert" className="inline-error">
                  {rulesError}
                </p>
              )}
              <button
                className="button"
                disabled={!rulesText.trim() || busy}
                onClick={async () => {
                  setRulesError("");
                  setBusy(true);
                  setServerCheck(undefined);
                  try {
                    const doc = JSON.parse(rulesText);
                    if (
                      !doc ||
                      doc.format !== 1 ||
                      doc.source !== "operator_declaration" ||
                      !Array.isArray(doc.requirements)
                    )
                      throw Error(
                        "这不是服主的入服声明。请复制「入服声明」的分享文本，而不是朋友的对比清单。",
                      );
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
                    setRulesError(
                      e instanceof SyntaxError
                        ? "未读到完整的入服声明。请让服主重新复制分享文本，再粘贴到这里。"
                        : getErrorMessage(e),
                    );
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                核对这份游戏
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
                  <Differences title="依据不足" items={serverCheck.unknown} />
                </>
              )}
            </section>
            <section
              className="checklist-pane"
              hidden={purpose !== "recipe"}
              aria-label="分享下载清单"
            >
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
                查找可分享的下载来源
              </button>
              {recipe && (
                <>
                  <p>
                    可下载 {recipe.index.files.length} 项；需手动取得{" "}
                    {recipe.manual.length} 项；读取问题 {recipe.unreadable} 项。
                  </p>
                  <EvidenceDetails
                    title="将分享哪些条目"
                    text={() =>
                      [
                        ...recipe.index.files.map((f) => f.path),
                        ...recipe.manual.map(
                          (m) =>
                            "手动：" + (m.mod_id ?? "未识别") + " · " + m.sha1,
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
                    保存为可导入的清单（.mrpack）
                  </button>
                </>
              )}
            </section>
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
