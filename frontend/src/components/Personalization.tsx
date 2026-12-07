import { useEffect, useRef, useState } from "react";
import {
  ImagePlus,
  Music,
  PanelsTopLeft,
  PanelLeft,
  SlidersHorizontal,
} from "lucide-react";
import WorkbenchGroup from "./WorkbenchGroup";
import SceneFraming, { RangeControl } from "./SceneFraming";
import { HomeLandscape, SceneSample } from "./HomeLandscape";
import {
  BLUE_CAMP,
  getWorkspace,
  initialWorkspace,
  layoutDocument,
  navigationChoices,
  setWorkspace,
  useWorkspace,
  httpsAddress,
  type Asset,
} from "../lib/personalWorkspace";
import { addMedia, removeMedia, relinkMedia } from "../lib/mediaLibrary";
import { remoteJson } from "../lib/workbenchFeeds";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import { getErrorMessage } from "../lib/gateway";
import "./workbench.css";

export default function Personalization() {
  const p = useWorkspace();
  const instance = useNativeInstances().selectedInstance;
  const [edit, setEdit] = useState<Asset | null | undefined>();
  const [status, setStatus] = useState("");
  const [busy, setBusy] = useState(false);
  const [address, setAddress] = useState(p.homeUrl);
  const files = useRef<HTMLInputElement>(null),
    folder = useRef<HTMLInputElement>(null),
    music = useRef<HTMLInputElement>(null),
    layoutFile = useRef<HTMLInputElement>(null);
  useEffect(() => {
    folder.current?.setAttribute("webkitdirectory", "");
  }, []);
  async function run(action: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setStatus("");
    try {
      await action();
    } catch (e) {
      setStatus(getErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  async function importFiles(input: HTMLInputElement, kind: "image" | "audio") {
    const list = Array.from(input.files ?? []);
    input.value = "";
    if (!list.length) return;
    await run(async () => {
      const key = kind === "image" ? "pictures" : "tracks";
      const refs = await addMedia(list, kind, getWorkspace()[key].length);
      setWorkspace({ [key]: [...getWorkspace()[key], ...refs] });
      if (kind === "image") setEdit(refs[0]);
      else setStatus("已加入 " + refs.length + " 首音乐。");
    });
  }
  const replacement = useRef<HTMLInputElement>(null),
    chosen = useRef<{ asset: Asset; kind: "image" | "audio" } | null>(null);
  function locate(asset: Asset, kind: "image" | "audio") {
    chosen.current = { asset, kind };
    if (replacement.current) {
      replacement.current.accept = kind + "/*";
      replacement.current.click();
    }
  }
  const [playing, setPlaying] = useState("");
  useEffect(() => {
    const update = (e: Event) => setPlaying((e as CustomEvent<string>).detail);
    window.addEventListener("workbench-track", update);
    window.dispatchEvent(new Event("workbench-track-query"));
    return () => window.removeEventListener("workbench-track", update);
  }, []);
  const current =
    p.picture === BLUE_CAMP
      ? { id: BLUE_CAMP, name: "蓝夜营地" }
      : p.pictures.find((a) => a.id === p.picture);

  return (
    <div className="personalization">
      <input
        hidden
        type="file"
        ref={replacement}
        onChange={(e) => {
          const f = e.target.files?.[0],
            choice = chosen.current;
          e.target.value = "";
          if (f && choice)
            void run(async () => {
              await relinkMedia(choice.asset, f, choice.kind);
              const key = choice.kind === "image" ? "pictures" : "tracks";
              setWorkspace({
                [key]: getWorkspace()[key].map((a) =>
                  a.id === choice.asset.id ? { ...a, name: f.name } : a,
                ),
              });
              setStatus("已重新关联本地素材。");
            });
        }}
      />
      <div className="workbench-lead">
        <h2>首页场景</h2>
        <p>用自己的游戏截图迎接下一次启动。</p>
      </div>
      <HomeLandscape scene={p} preview>
        <SceneSample game={instance} />
      </HomeLandscape>
      <div className="scene-tools">
        <strong>
          {p.rotate ? "图片库轮换" : (current?.name ?? "山谷 · 默认场景")}
        </strong>
        <button className="button" onClick={() => setEdit(current ?? null)}>
          <SlidersHorizontal size={15} />
          调整取景
        </button>
        <button
          className="text-button"
          onClick={() => {
            setWorkspace({
              picture: "",
              rotate: false,
              fit: "cover",
              x: 50,
              y: 60,
              dim: 24,
              blur: 0,
            });
            setStatus("已恢复山谷，你的素材仍在图片库。");
          }}
        >
          恢复山谷
        </button>
        <button
          className="text-button"
          onClick={() =>
            setWorkspace({
              picture: BLUE_CAMP,
              rotate: false,
              x: 60,
              y: 58,
              dim: 8,
              blur: 0,
              fit: "cover",
            })
          }
        >
          使用蓝夜营地
        </button>
      </div>
      <WorkbenchGroup
        title="背景图片库"
        value={p.pictures.length + " 张"}
        icon={ImagePlus}
      >
        <input
          hidden
          type="file"
          ref={files}
          multiple
          accept="image/png,image/jpeg,image/webp"
          onChange={(e) => void importFiles(e.currentTarget, "image")}
        />
        <input
          hidden
          type="file"
          ref={folder}
          multiple
          onChange={(e) => void importFiles(e.currentTarget, "image")}
        />
        <div className="bench-actions">
          <button
            className="button"
            disabled={busy}
            onClick={() => files.current?.click()}
          >
            选择图片
          </button>
          <button
            className="button"
            disabled={busy}
            onClick={() => folder.current?.click()}
          >
            从文件夹导入
          </button>
        </div>
        <p>导入本地副本；也可以从实例的「游戏时刻」选一张截图。</p>
        {p.pictures.length > 0 && (
          <>
            <label className="bench-check">
              <input
                type="checkbox"
                checked={p.rotate}
                onChange={(e) => setWorkspace({ rotate: e.target.checked })}
              />
              每次进入首页换一张
            </label>
            <ul className="bench-list">
              {p.pictures.map((a) => (
                <li key={a.id}>
                  <span>{a.name}</span>
                  <button
                    className="text-button"
                    onClick={() => locate(a, "image")}
                  >
                    重新关联
                  </button>
                  <button className="text-button" onClick={() => setEdit(a)}>
                    取景并使用
                  </button>
                  <button
                    className="text-button"
                    onClick={() =>
                      void run(async () => {
                        setWorkspace({
                          pictures: getWorkspace().pictures.filter(
                            (v) => v.id !== a.id,
                          ),
                          titleImage:getWorkspace().titleImage===a.id?"":getWorkspace().titleImage,
                          picture:
                            getWorkspace().picture === a.id
                              ? ""
                              : getWorkspace().picture,
                        });
                        await removeMedia([a.id]);
                        return undefined;
                      })
                    }
                  >
                    移除本地副本
                  </button>
                </li>
              ))}
            </ul>
          </>
        )}
      </WorkbenchGroup>
      <WorkbenchGroup
        title="主页内容"
        value={
          { preset: "预设布局", local: "本地布局", remote: "订阅布局" }[
            p.homeMode
          ]
        }
        icon={PanelsTopLeft}
      >
        <div className="bench-actions">
          {(["日常", "只看启动", "发现资源"] as const).map((s, i) => (
            <button
              key={s}
              className="button"
              onClick={() =>
                setWorkspace({
                  homeMode: "preset",
                  layout: {
                    ...initialWorkspace.layout,
                    library: i !== 1,
                    resources: i !== 1,
                    order: i === 2 ? "resources" : "library",
                  },
                })
              }
            >
              {s}
            </button>
          ))}
        </div>
        <label className="bench-control">
          首页留言
          <input
            maxLength={240}
            value={p.layout.note}
            onChange={(e) =>
              setWorkspace({
                homeMode: "preset",
                layout: { ...p.layout, note: e.target.value },
              })
            }
          />
        </label>
        <div className="bench-actions">
          {(["library", "resources"] as const).map((k, i) => (
            <label key={k}>
              <input
                type="checkbox"
                checked={p.layout[k]}
                onChange={(e) =>
                  setWorkspace({
                    homeMode: "preset",
                    layout: { ...p.layout, [k]: e.target.checked },
                  })
                }
              />{" "}
              {i ? "探索资源" : "我的实例"}
            </label>
          ))}
        </div>
        <input
          type="file"
          hidden
          ref={layoutFile}
          accept="application/json,.json"
          onChange={(e) => {
            const f = e.target.files?.[0];
            e.target.value = "";
            if (f)
              void run(async () => {
                if (f.size > 65536) throw Error("布局文件超过 64 KiB");
                setWorkspace({
                  layout: layoutDocument(JSON.parse(await f.text())),
                  homeMode: "local",
                });
                setStatus("已应用本地布局。");
              });
          }}
        />
        <div className="bench-actions">
          <button
            className="button"
            onClick={() => layoutFile.current?.click()}
          >
            载入本地布局
          </button>
          <button
            className="text-button"
            onClick={() =>
              void run(async () => {
                await navigator.clipboard.writeText(
                  JSON.stringify(
                    { format: "ylmcl-home/1", layout: p.layout },
                    null,
                    2,
                  ),
                );
                setStatus(
                  "已复制当前布局 JSON，可保存为本地布局或发布到 HTTPS 地址。",
                );
              })
            }
          >
            复制布局示例
          </button>
        </div>
        <label className="bench-control">
          布局订阅地址
          <input
            value={address}
            placeholder="https://…/home.json"
            onChange={(e) => setAddress(e.target.value)}
          />
        </label>
        <button
          className="button"
          disabled={!address.trim() || busy}
          onClick={() =>
            void run(async () => {
              const u = httpsAddress(address);
              setWorkspace({
                homeMode: "remote",
                homeUrl: u,
                layout: layoutDocument(await remoteJson(u)),
              });
              setStatus("订阅布局已应用。");
            })
          }
        >
          读取并应用订阅
        </button>
      </WorkbenchGroup>
      <WorkbenchGroup
        title="背景音乐"
        icon={Music}
        value={
          playing || (p.tracks.length ? p.tracks.length + " 首" : "未添加")
        }
      >
        <input
          hidden
          ref={music}
          type="file"
          multiple
          accept="audio/*"
          onChange={(e) => void importFiles(e.currentTarget, "audio")}
        />
        <div className="bench-actions">
          <button
            className="button"
            disabled={busy}
            onClick={() => music.current?.click()}
          >
            添加本地音乐
          </button>
          {p.tracks.length > 0 &&
            (["play", "pause", "next"] as const).map((name, i) => (
              <button
                key={name}
                className="button"
                onClick={() =>
                  window.dispatchEvent(
                    new CustomEvent("workbench-music", { detail: name }),
                  )
                }
              >
                {["播放", "暂停", "下一首"][i]}
              </button>
            ))}
        </div>
        {p.tracks.length > 0 && (
          <ul className="bench-list">
            {p.tracks.map((t) => (
              <li key={t.id}>
                <span>{t.name}</span>
                <button
                  className="text-button"
                  onClick={() => locate(t, "audio")}
                >
                  重新关联
                </button>
                <button
                  className="text-button"
                  onClick={() =>
                    void run(async () => {
                      setWorkspace({
                        tracks: getWorkspace().tracks.filter(
                          (v) => v.id !== t.id,
                        ),
                      });
                      await removeMedia([t.id]);
                    })
                  }
                >
                  移除本地副本
                </button>
              </li>
            ))}
          </ul>
        )}
        <RangeControl
          label="音量"
          value={p.volume}
          max={100}
          unit="%"
          change={(volume) => setWorkspace({ volume })}
        />
        {(
          [
            ["shuffle", "随机播放"],
            ["autoplay", "打开启动器时播放"],
            ["pauseInGame", "游戏运行时暂停，退出后继续"],
          ] as const
        ).map(([k, l]) => (
          <label key={k}>
            <input
              type="checkbox"
              checked={p[k]}
              onChange={(e) => setWorkspace({ [k]: e.target.checked })}
            />{" "}
            {l}
          </label>
        ))}
      </WorkbenchGroup>
      <WorkbenchGroup
        title="标题栏与导航"
        icon={PanelLeft}
        value={
          p.hidden.length ? "隐藏 " + p.hidden.length + " 项" : "所有入口可见"
        }
      >
        <label className="bench-control">
          标题栏文字
          <input
            maxLength={48}
            placeholder="使用当前页面名称"
            value={p.title}
            onChange={(e) => setWorkspace({ title: e.target.value })}
          />
        </label>
        <label className="bench-control">
          标题位置
          <select
            value={p.titleAlign}
            onChange={(e) =>
              setWorkspace({
                titleAlign: e.target.value as typeof p.titleAlign,
              })
            }
          >
            <option value="start">靠左</option>
            <option value="center">居中</option>
          </select>
        </label>
        <label className="bench-control">
          标题栏图片
          <select
            value={p.titleImage}
            onChange={(e) => setWorkspace({ titleImage: e.target.value })}
          >
            <option value="">不显示</option>
            {p.pictures.map((a) => (
              <option key={a.id} value={a.id}>
                {a.name}
              </option>
            ))}
          </select>
        </label>
        <div className="bench-actions">
          {navigationChoices.map(([key, name]) => (
            <label key={key}>
              <input
                type="checkbox"
                checked={!p.hidden.includes(key)}
                onChange={(e) =>
                  setWorkspace({
                    hidden: e.target.checked
                      ? p.hidden.filter((v) => v !== key)
                      : [...p.hidden, key],
                  })
                }
              />{" "}
              {name}
            </label>
          ))}
        </div>
        <small>
          隐藏不禁用功能。Ctrl+, 可打开设置，F12 可临时显示全部入口。
        </small>
      </WorkbenchGroup>
      {status && (
        <p role="status" className="bench-feedback">
          {status}
        </p>
      )}
      {edit !== undefined && (
        <SceneFraming
          asset={edit ?? undefined}
          onClose={() => setEdit(undefined)}
        />
      )}
    </div>
  );
}
