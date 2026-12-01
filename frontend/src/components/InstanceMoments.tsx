import { useEffect, useState } from "react";
import { Camera, ImagePlus, Plus } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import SceneFraming from "./SceneFraming";
import Dialog from "./Dialog";
import { getErrorMessage } from "../lib/gateway";
import type { InstanceSummary } from "../lib/nativeInstancesGateway";
import { nativeVersions } from "../lib/nativeVersionsGateway";

type Moment = {
  id: string;
  created_ms: number;
  note: string;
  image_digest?: string;
};
type Reply =
  | { kind: "moments"; value: Moment[] }
  | { kind: "moment"; value: Moment }
  | { kind: "image"; value: number[] };

function Photo({ instance, id }: { instance: string; id: string }) {
  const [url, setUrl] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    let owned: string | undefined;
    void invoke<Reply>("player_tool", {
      request: { op: "moment_image", instance_id: instance, id },
    })
      .then((reply) => {
        if (!live) return;
        if (reply.kind !== "image") throw new Error("截图数据不可用。");
        owned = URL.createObjectURL(
          new Blob([new Uint8Array(reply.value)], { type: "image/png" }),
        );
        setUrl(owned);
      })
      .catch((e) => {
        if (live) setError(getErrorMessage(e));
      });
    return () => {
      live = false;
      if (owned) URL.revokeObjectURL(owned);
    };
  }, [instance, id]);
  return url ? (
    <img className="moment-photo" src={url} alt="这次时刻保存的游戏截图" />
  ) : (
    <p role="status">{error || "正在读取截图…"}</p>
  );
}

export default function InstanceMoments({
  instance,
  onClose,
}: {
  instance: InstanceSummary;
  onClose: () => void;
}) {
  const [framing,setFraming]=useState<File>();
  const [records, setRecords] = useState<Moment[]>([]);
  const [selected, select] = useState("");
  const [composing, compose] = useState(false);
  const [note, setNote] = useState("");
  const [imagePath, setImagePath] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [loaded, setLoaded] = useState(false);
  const [revision, reload] = useState(0);
  const current = records.find((m) => m.id === selected);
  useEffect(() => {
    let live = true;
    setError("");
    void invoke<Reply>("player_tool", {
      request: { op: "list_moments", instance_id: instance.id },
    })
      .then((reply) => {
        if (!live) return;
        if (reply.kind !== "moments") throw new Error("无法读取游戏时刻。");
        const sorted = [...reply.value].sort(
          (a, b) => b.created_ms - a.created_ms,
        );
        setRecords(sorted);
        select(sorted[0]?.id ?? "");
        compose(!sorted.length);
        setLoaded(true);
      })
      .catch((e) => {
        if (live) setError(getErrorMessage(e));
      });
    return () => {
      live = false;
    };
  }, [instance.id, revision]);
  async function save() {
    setBusy(true);
    setError("");
    try {
      const reply = await invoke<Reply>("player_tool", {
        request: {
          op: "pin_moment",
          instance_id: instance.id,
          id: crypto.randomUUID(),
          note: note.trim(),
          screenshot: imagePath || null,
        },
      });
      if (reply.kind !== "moment") throw new Error("未收到保存结果。");
      setRecords((old) => [reply.value, ...old]);
      select(reply.value.id);
      compose(false);
      setNote("");
      setImagePath("");
    } catch (e) {
      setError(getErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog
      title={instance.name + " · 游戏时刻"}
      onClose={onClose}
      busy={busy}
      wide
    >
      <div className="dialog-body form-stack moment-book">
        {!loaded && !error && <p role="status">正在翻开相册…</p>}
        {error && (
          <p className="inline-error" role="alert">
            {error}{" "}
            {!loaded && (
              <button
                className="text-button"
                onClick={() => reload((n) => n + 1)}
              >
                重新读取
              </button>
            )}
          </p>
        )}
        {loaded &&
          (composing ? (
            <>
              <header className="journal-heading"><Camera size={22}/><div><span>{new Date().toLocaleDateString("zh-CN",{year:"numeric",month:"long",day:"numeric"})}</span><h3>{records.length?"写下新的时刻":"写下第一个游戏时刻"}</h3></div></header>
              <label className="field">
                记下这一刻
                <textarea
                  rows={3}
                  maxLength={2048}
                  value={note}
                  onChange={(e) => setNote(e.target.value)}
                  placeholder="今天在这份游戏里发生了什么？"
                />
              </label>
              <div className="button-group">
                <button
                  className="button"
                  disabled={busy}
                  onClick={async () => {
                    try {
                      const path = await nativeVersions.chooseCover();
                      if (path) setImagePath(path);
                    } catch (e) {
                      setError(getErrorMessage(e));
                    }
                  }}
                >
                  <ImagePlus size={16} />
                  {imagePath ? "更换截图" : "添加 PNG 截图"}
                </button>
                {imagePath && (
                  <button
                    className="text-button"
                    onClick={() => setImagePath("")}
                  >
                    移除截图
                  </button>
                )}
              </div>
              {imagePath && <small className="version-path">{imagePath}</small>}
              <div className="version-actions">
                <button
                  className="button button-primary"
                  disabled={busy || (!note.trim() && !imagePath)}
                  onClick={() => void save()}
                >
                  <Camera size={16} />
                  {busy ? "正在保存…" : "保存时刻"}
                </button>
                {records.length > 0 && (
                  <button
                    className="button"
                    disabled={busy}
                    onClick={() => compose(false)}
                  >
                    返回相册
                  </button>
                )}
              </div>
            </>
          ) : (
            current && (
              <>
                <div className="moment-toolbar">
                  <label className="field">
                    我的时刻
                    <select
                      value={selected}
                      onChange={(e) => select(e.target.value)}
                    >
                      {records.map((m) => (
                        <option key={m.id} value={m.id}>
                          {new Date(m.created_ms).toLocaleDateString()} ·{" "}
                          {m.note.slice(0, 22) || "截图"}
                        </option>
                      ))}
                    </select>
                  </label>
                  <button className="button" onClick={() => compose(true)}>
                    <Plus size={16} />
                    记录时刻
                  </button>
                </div>
                {current.image_digest && (
                  <Photo
                    key={current.id}
                    instance={instance.id}
                    id={current.id}
                  />
                )}
                {current.image_digest && <button className="button" disabled={busy} onClick={async()=>{
                  setBusy(true);setError("");try{const reply=await invoke<Reply>("player_tool",{request:{op:"moment_image",instance_id:instance.id,id:current.id}});
                  if(reply.kind!=="image")throw Error("无法读取时刻截图");setFraming(new File([new Uint8Array(reply.value)],instance.name+" · "+new Date(current.created_ms).toLocaleDateString()+".png",{type:"image/png"}));}catch(e){setError(getErrorMessage(e))}finally{setBusy(false)}
                }}>用作首页背景</button>}
                {framing && <SceneFraming file={framing} onClose={()=>setFraming(undefined)}/>}
                {current.note && <p className="journal-note">{current.note}</p>}
              </>
            )
          ))}
      </div>
    </Dialog>
  );
}
