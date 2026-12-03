import { Fragment, useEffect, useId, useRef, useState } from "react";
import NumericSlider from "../components/NumericSlider";
import PathField from "../components/PathField";
import { actionHint } from "../lib/actionHints";
import {
  aikarFlags,
  aikarKeys,
  aikarSet,
  heapMib,
  jvmTokens,
  optionKey,
  rewriteOptions,
} from "./jvmArguments";
import { reason, type PageContext, type Preferences } from "./contract";

type Capacity = { total_mb: number; available_mb: number };
function HeapEditor({
  source,
  update,
  capacity,
  setValid,
}: {
  source: string;
  update: (s: string) => void;
  capacity?: Capacity;
  setValid: (valid: boolean) => void;
}) {
  const [raw, setRaw] = useState(false);
  const [warning, warn] = useState("");
  const [editing, setEditing] = useState<string | null>(null);
  const mirror = useRef<HTMLPreElement>(null);
  const tokens = jvmTokens(source);
  const values = tokens?.map((t) => t.value) ?? [];
  const last = (prefix: string) =>
    values.filter((v) => v.startsWith(prefix)).at(-1);
  const max = heapMib(last("-Xmx")),
    min = heapMib(last("-Xms"));
  const preset = aikarFlags.every((f) => values.includes(f));
  const limit = capacity?.total_mb ?? 0;
  const fits = (n: number) => Number.isInteger(n) && n >= 256 && n <= limit;
  function changeHeap(value: string) {
    setEditing(value);
    const n = Number(value);
    setValid(fits(n));
    if (!tokens || !fits(n)) return;
    const match = preset || (min !== null && min > n);
    update(
      rewriteOptions(
        source,
        tokens,
        (v) => v.startsWith("-Xmx") || (match && v.startsWith("-Xms")),
        [...(match ? [`-Xms${n}M`] : []), `-Xmx${n}M`],
      ),
    );
    warn("");
    setEditing(null);
  }
  function togglePreset() {
    if (!tokens) return;
    if (preset) {
      update(rewriteOptions(source, tokens, (v) => aikarSet.has(v), []));
      warn("");
      return;
    }
    const conflict = values.find(
      (v) =>
        !aikarSet.has(v) &&
        (aikarKeys.has(optionKey(v)) || /^-XX:\+Use\w+GC$/.test(v)),
    );
    if (conflict) {
      warn("现有参数 " + conflict + " 与预设冲突。原参数未变更。");
      return;
    }
    const n = max ?? Math.min(1024, limit);
    if (!fits(n)) {
      warn("先选择本机可用的最大堆内存。");
      return;
    }
    update(
      rewriteOptions(
        source,
        tokens,
        (v) => /^-Xm[sx]/.test(v) || aikarSet.has(v),
        [`-Xms${n}M`, `-Xmx${n}M`, ...aikarFlags],
      ),
    );
    warn("");
  }
  return (
    <>
      <div className="row jvm-toolbar">
        <strong>JVM 参数</strong>
        <button
          type="button"
          aria-pressed={raw}
          onClick={() => {
            setRaw(!raw);
            setEditing(null);
            setValid(true);
            warn("");
          }}
        >
          {raw ? "返回可视设置" : "原生命令"}
        </button>
      </div>
      <section className="jvm-visual" hidden={raw}>
        <strong>最大堆内存</strong>
        {limit >= 256 ? (
          <NumericSlider
            label="最大堆内存"
            value={editing ?? String(max ?? "")}
            min={256}
            max={limit}
            unit="MiB"
            disabled={!tokens}
            onChange={changeHeap}
          />
        ) : (
          <p>未取得本机可用范围，可以直接编辑 JVM 原命令。</p>
        )}
        <p>
          {capacity
            ? `系统可见 ${(capacity.total_mb / 1024).toLocaleString("zh-CN", { maximumFractionDigits: 1 })} GiB · 读取时可用 ${(capacity.available_mb / 1024).toLocaleString("zh-CN", { maximumFractionDigits: 1 })} GiB`
            : ""}
          {max === null
            ? last("-Xmx")
              ? " · 当前最大堆使用自定义写法，原文保持不变"
              : " · 未指定最大堆，由 JVM 决定"
            : ""}
        </p>
        {editing !== null && !fits(Number(editing)) && (
          <p role="status">请输入 256 至 {limit} MiB；原参数尚未改变。</p>
        )}
        {max !== null && capacity && max > capacity.available_mb && (
          <p role="status">
            原参数为 {max} MiB，超过当前可用内存。没有自动改写。
          </p>
        )}
        <label className="toggle">
          <input
            type="checkbox"
            checked={preset}
            disabled={
              !tokens ||
              (!preset && (!limit || (!!last("-Xmx") && max === null)))
            }
            onChange={togglePreset}
            {...actionHint(
              "不确定时保持关闭。启用后会调整 Java 回收内存的方式，并让初始堆与最大堆相同；下次开服生效。",
            )}
          />{" "}
          Aikar 优化
        </label>
      </section>
      <div className="jvm-source" hidden={!raw}>
        <pre ref={mirror} className="jvm-highlight" aria-hidden="true">
          {tokens?.map((token, i) => (
            <Fragment key={token.start}>
              {source.slice(i ? tokens[i - 1].end : 0, token.start)}
              <span
                className={
                  token.value.startsWith("-Xm")
                    ? "jvm-heap"
                    : token.value.startsWith("-")
                      ? "jvm-flag"
                      : undefined
                }
              >
                {source.slice(token.start, token.end)}
              </span>
            </Fragment>
          ))}
          {source.slice(tokens?.at(-1)?.end ?? 0) + "\n"}
        </pre>
        <textarea
          wrap="off"
          onScroll={(e) =>
            mirror.current?.scrollTo(
              e.currentTarget.scrollLeft,
              e.currentTarget.scrollTop,
            )
          }
          aria-label="JVM 原生命令"
          value={source}
          maxLength={8192}
          onChange={(e) => {
            update(e.target.value);
            warn("");
          }}
          spellCheck={false}
          rows={5}
        />
      </div>
      <p role="status" className="jvm-feedback">
        {!tokens ? "引号未闭合，请在原生命令中补全。" : warning}
      </p>
    </>
  );
}

export function Startup({ ctx }: { ctx: PageContext }) {
  const { rpc } = ctx;
  const [initial, loaded] = useState<{
    prefs: Preferences;
    facts: { launchJar?: string; version?: string; managed?: boolean };
  }>();
  const [capacity, setCapacity] = useState<Capacity>();
  const [javaList, setJavaList] = useState<{ path: string; version: string }[]>(
    [],
  );
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [validHeap, setValidHeap] = useState(true);
  const [, refresh] = useState(0);
  const list = useId();
  const coreHelp = useId();
  useEffect(() => {
    let live = true;
    void Promise.all([rpc("preferences"), rpc("details")])
      .then(([prefs, facts]) => {
        if (live) loaded({ prefs, facts });
      })
      .catch((e) => {
        if (live) setError(reason(e));
      });
    void rpc("localMemoryCapacity")
      .then((v) => {
        if (live) setCapacity(v);
      })
      .catch(() => {});
    void rpc("javaInventory")
      .then((v) => {
        if (live) setJavaList(v);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [rpc]);
  if (!initial) return <p role="status">{error || "正在读取启动设置…"}</p>;
  const { prefs, facts } = initial;
  const java = ctx.draft("java") ?? prefs.java ?? "",
    jar = ctx.draft("launchJar") ?? prefs.jar ?? facts.launchJar ?? "";
  const source =
    ctx.draft("jvmArgs") ?? prefs.jvmArgs ?? `-Xmx${prefs.memoryMib ?? 1024}M`;
  function edit(key: string, value: string) {
    ctx.edit(key, value);
    refresh((revision) => revision + 1);
  }
  async function action(work: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await work();
    } catch (e) {
      setError(reason(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <article>
      <h2>开服使用的程序</h2>
      <p>这些设置在下次开服时生效，不会重启当前服务器。</p>
      <fieldset className="suite-fields" disabled={busy}>
        {!facts.managed && (
          <div className="core-field">
            <label className="field">
              服务端 JAR 文件名
              <input value={jar} autoFocus={ctx.startupFocus === "core"}
                aria-describedby={coreHelp} placeholder="例如 server.jar"
                onChange={(e) => edit("launchJar", e.target.value)} />
            </label>
            <p id={coreHelp}>填写服务器目录里用来开服的 .jar 文件名，不是模组或插件。</p>
          </div>
        )}
        <PathField
          label="Java 可执行文件"
          hint="选择运行这台服的 Java。自动准备只在已识别出游戏版本时可用。"
          focusOnMount={ctx.startupFocus === "java"}
          value={java}
          onChange={(v) => edit("java", v)}
          choose={() => rpc("pick", { kind: "java" })}
          list={list}
        />
        <datalist id={list}>
          {javaList.map((r) => (
            <option key={r.path} value={r.path}>
              {r.version}
            </option>
          ))}
        </datalist>
        {facts.version && (
          <button
            type="button"
            onClick={() =>
              void action(async () => {
                const value = await rpc("prepareJava", {
                  version: facts.version!,
                });
                if (!ctx.current()) return;
                edit("java", value);
                ctx.notify("Java 已就绪。保存启动设置以使用此路径。");
              })
            }
          >
            自动准备 Java
          </button>
        )}
        <h3 className="startup-tuning-title">内存与性能</h3>
        <HeapEditor
          source={source}
          capacity={capacity}
          setValid={setValidHeap}
          update={(v) => edit("jvmArgs", v)}
        />
        <button
          type="button"
          className="primary"
          disabled={!validHeap || !jvmTokens(source)}
          onClick={() =>
            void action(async () => {
              const next = {
                ...prefs,
                java: java || null,
                jar,
                jvmArgs: source,
              };
              await rpc("savePreferences", { preferences: next });
              for (const [key, value] of [
                ["java", java],
                ["launchJar", jar],
                ["jvmArgs", source],
              ]) {
                if (ctx.draft(key) === value) ctx.edit(key, undefined);
              }
              loaded({
                prefs: { ...prefs, java, jar, jvmArgs: source },
                facts,
              });
              ctx.notify("启动设置已保存");
            })
          }
        >
          保存启动设置
        </button>
      </fieldset>
      {error && <p role="alert">{error}</p>}
    </article>
  );
}
