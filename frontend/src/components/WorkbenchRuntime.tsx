import { useEffect, useRef, useState } from "react";
import {
  getWorkspace,
  layoutDocument,
  setWorkspace,
  useWorkspace,
} from "../lib/personalWorkspace";
import { useAssetUrl } from "../lib/mediaLibrary";
import { checkNotices, remoteJson } from "../lib/workbenchFeeds";
import { useLaunchProgress } from "../lib/launchProgress";
import { nativeInstances } from "../lib/nativeInstancesGateway";
import { sessionActivity } from "../lib/sessionActivity";

const resumeKey = "ylmcl:music-session";
function rememberedSession(): { ids: string[]; track: string } | null {
  try {
    const s = JSON.parse(localStorage.getItem(resumeKey) ?? "null");
    if (
      s &&
      Date.now() - s.time < 86400000 &&
      typeof s.track === "string" &&
      Array.isArray(s.ids) &&
      s.ids.length <= 32 &&
      s.ids.every((v: unknown) => typeof v === "string")
    )
      return s;
  } catch {}
  return null;
}
export default function WorkbenchRuntime({
  notify,
}: {
  notify: (s: string) => void;
}) {
  const p = useWorkspace();
  const audio = useRef<HTMLAudioElement>(null);
  const [resume, forget] = useState(rememberedSession);
  const [index, setIndex] = useState(() =>
    Math.max(
      0,
      p.tracks.findIndex((t) => t.id === resume?.track),
    ),
  );
  const [want, setWant] = useState(p.autoplay || !!resume);
  const [playingGame, setGame] = useState(!!resume && p.pauseInGame);
  const track = p.tracks[index % Math.max(1, p.tracks.length)];
  const asset = useAssetUrl(track?.id ?? "");
  const progress = useLaunchProgress();
  const sessions = [
    ...new Set([
      ...(resume?.ids ?? []),
      ...Object.entries(progress)
        .filter(([, v]) => v?.sessionId)
        .map(([id]) => id),
    ]),
  ]
    .sort()
    .join(",");
  const generation = Object.values(progress)
    .map((v) => v?.sessionId ?? "")
    .join(",");
  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    if (!p.pauseInGame || !track || !sessions || !want) {
      setGame(false);
      localStorage.removeItem(resumeKey);
      if (resume) forget(null);
      return;
    }
    const ids = sessions.split(",");
    const remember = () =>
      localStorage.setItem(
        resumeKey,
        JSON.stringify({ time: Date.now(), ids, track: track.id }),
      );
    // Persist intent before the shell can park this WebView.
    remember();
    async function poll() {
      try {
        const reports = await Promise.all(
          ids.map((id) => nativeInstances.sessions(id)),
        );
        if (!live) return;
        const activity = reports.map((r) => sessionActivity(r.sessions));
        if (activity.includes("running")) {
          setGame(true);
        } else if (activity.every((s) => s === "ended") && reports.every((r) => !r.issues?.length)) {
          setGame(false);
          localStorage.removeItem(resumeKey);
          if (resume) forget(null);
          return;
        }
      } catch {
        if (!live) return;
      }
      timer = setTimeout(poll, 2000);
    }
    void poll();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [generation, sessions, p.pauseInGame, track, want, resume]);
  useEffect(() => {
    const change = (e: Event) => {
      const op = (e as CustomEvent<string>).detail;
      if (op === "next") {
        setIndex((i) => i + 1);
        setWant(true);
      } else setWant(op === "play");
    };
    window.addEventListener("workbench-music", change);
    return () => window.removeEventListener("workbench-music", change);
  }, []);
  useEffect(() => {
    if (audio.current) audio.current.volume = p.volume / 100;
  }, [p.volume, asset.url]);
  useEffect(() => {
    let live = true;
    const el = audio.current;
    if (want && !playingGame && asset.url) {
      void el?.play().catch((e) => {
        if (live) {
          setWant(false);
          notify(
            e.name === "NotAllowedError"
              ? "点「播放」开始背景音乐。"
              : "无法播放该音频，请重新选择。",
          );
        }
      });
    } else el?.pause();
    return () => {
      live = false;
    };
  }, [want, playingGame, asset.url, notify]);
  useEffect(() => {
    if (!want || !asset.error) return;
    setWant(false);
    notify("本机缺少音乐素材，请在外观设置中重新选择。");
  }, [want, asset.error, notify]);
  useEffect(() => {
    if (p.homeMode !== "remote" || !p.homeUrl) return;
    let live = true;
    const url = p.homeUrl;
    remoteJson(url)
      .then((v) => {
        if (live) setWorkspace({ layout: layoutDocument(v) });
      })
      .catch(() => {
        if (live) notify("首页订阅未刷新，保留上次布局。");
      });
    return () => {
      live = false;
    };
  }, [p.homeMode, p.homeUrl, notify]);
  useEffect(() => {
    if (!p.releases && !p.snapshots && !p.feed) return;
    let live = true;
    const check = () =>
      void checkNotices(true)
        .then(({ fresh }) => {
          if (live && fresh.length)
            notify(
              fresh[0].title +
                (fresh.length > 1 ? " 等 " + fresh.length + " 条更新" : ""),
            );
        })
        .catch(() => {});
    const start = setTimeout(check, 3500),
      interval = setInterval(check, 4 * 3600000);
    return () => {
      live = false;
      clearTimeout(start);
      clearInterval(interval);
    };
  }, [p.releases, p.snapshots, p.updates, p.announcements, p.feed, notify]);
  const report = () =>
    window.dispatchEvent(
      new CustomEvent("workbench-track", {
        detail:
          audio.current && !audio.current.paused && track
            ? "正在播放 · " + track.name
            : "",
      }),
    );
  useEffect(() => {
    window.addEventListener("workbench-track-query", report);
    return () => window.removeEventListener("workbench-track-query", report);
  }, [track]);
  return (
    <audio
      onPlay={report}
      onPause={report}
      ref={audio}
      src={asset.url || undefined}
      preload="none"
      onError={() => {
        if (asset.url && want) {
          setWant(false);
          notify("此文件无法解码，请更换音乐。");
        }
      }}
      onEnded={() => {
        const len = getWorkspace().tracks.length;
        if (len === 1 && audio.current) {
          audio.current.currentTime = 0;
          void audio.current.play().catch(() => setWant(false));
        } else
          setIndex(
            (i) =>
              i +
              (p.shuffle && len > 1
                ? 1 + Math.floor(Math.random() * (len - 1))
                : 1),
          );
      }}
    />
  );
}
