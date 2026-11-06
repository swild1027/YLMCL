import NativeAcquireForm from "../components/NativeAcquireForm";
import { useEffect, useState } from "react";
import { getErrorMessage } from "../lib/gateway";
import { nativeCatalogGateway } from "../lib/nativeCatalogGateway";
import {
  availabilityLabel,
  canTryComponent,
  selectGameVersion,
  selectComponent,
  type CatalogSnapshot,
  type GameCatalogSnapshot,
  type GameCatalogRequest,
} from "../lib/acquisition";

export default function NativeGameCatalog({
  onOpenJob,
}: {
  onOpenJob: (id: string) => void;
}) {
  const [games, setGames] = useState<GameCatalogSnapshot | null>(null);
  const [gameError, setGameError] = useState("");
  const [gameReload, setGameReload] = useState(0);
  const [channel, setChannel] = useState<
    NonNullable<GameCatalogRequest["channel"]> | "all"
  >("all");
  const [selection, setSelection] = useState({
    gameVersion: "",
    componentId: "",
    componentVersion: "",
  });
  const version = selection.gameVersion;
  const [components, setComponents] = useState<CatalogSnapshot | null>(null);
  const [componentError, setComponentError] = useState("");
  const [componentLoading, setComponentLoading] = useState(false);
  const [componentReload, setComponentReload] = useState(0);
  useEffect(() => {
    let active = true;
    setGames(null);
    setGameError("");
    setSelection((old) => selectGameVersion(old, ""));
    nativeCatalogGateway
      .games(channel === "all" ? {} : { channel })
      .then((value) => {
        if (active) setGames(value);
      })
      .catch((error) => {
        if (active) setGameError(getErrorMessage(error));
      });
    return () => {
      active = false;
    };
  }, [gameReload, channel]);
  useEffect(() => {
    let active = true;
    setComponents(null);
    setComponentError("");
    setSelection((old) =>
      old.componentId ? { ...old, componentId: "", componentVersion: "" } : old,
    );
    if (!version) {
      setComponentLoading(false);
      return () => {
        active = false;
      };
    }
    setComponentLoading(true);
    nativeCatalogGateway
      .components({ game_version: version })
      .then((value) => {
        if (active) setComponents(value);
      })
      .catch((error) => {
        if (active) setComponentError(getErrorMessage(error));
      })
      .finally(() => {
        if (active) setComponentLoading(false);
      });
    return () => {
      active = false;
    };
  }, [version, componentReload]);
  const currentComponents =
    components?.game_version === version ? components : null;
  return (
    <section aria-label="游戏版本目录">
      <label className="field">
        版本类别
        <select
          value={channel}
          onChange={(e) => {
            setSelection((old) => selectGameVersion(old, ""));
            setGames(null);
            setChannel(e.target.value as typeof channel);
          }}
        >
          <option value="all">全部版本</option>
          <option value="release">正式版</option>
          <option value="snapshot">快照版</option>
          <option value="historical">历史版本</option>
          <option value="unknown">未知类别</option>
        </select>
      </label>
      <label className="field">
        游戏版本
        <select
          value={version}
          onChange={(e) =>
            setSelection((old) => selectGameVersion(old, e.target.value))
          }
          disabled={!games}
        >
          <option value="">
            {gameError
              ? "版本目录不可用"
              : games
                ? "请选择游戏版本"
                : "正在读取版本目录…"}
          </option>
          {games?.versions.map((item) => (
            <option key={item.id} value={item.id}>
              {item.id} · {item.channel}
            </option>
          ))}
        </select>
      </label>
      {gameError && (
        <p role="alert">
          版本目录读取失败：{gameError}{" "}
          <button
            className="button"
            onClick={() => setGameReload((v) => v + 1)}
          >
            重试
          </button>
        </p>
      )}
      {games && (
        <p>
          来源：{games.source_id}
          {games.versions.length === 0 && " · " + games.empty_reason}
        </p>
      )}
      {version && (
        <div aria-live="polite">
          <h3>启动组件</h3>
          <button
            className="button"
            aria-pressed={!selection.componentId}
            onClick={() =>
              setSelection((old) => ({
                ...old,
                componentId: "",
                componentVersion: "",
              }))
            }
          >
            原版
          </button>
          {componentLoading && <p>正在读取组件目录…</p>}
          {componentError && (
            <p role="alert">
              组件目录读取失败：{componentError}{" "}
              <button
                className="button"
                onClick={() => setComponentReload((v) => v + 1)}
              >
                重试
              </button>
            </p>
          )}
          {currentComponents?.failures?.map((failure, index) => (
            <p role="alert" key={index}>
              来源错误（{failure.reason}）：{failure.message}
            </p>
          ))}
          {currentComponents?.empty_reason && (
            <p>{currentComponents.empty_reason}</p>
          )}
          {currentComponents?.components.map((entry, index) => (
            <div key={entry.source_id + ":" + entry.id + ":" + index}>
              <strong>{entry.display_name}</strong> ·{" "}
              {availabilityLabel[entry.availability]} · 来源 {entry.source_id}
              <p>
                {entry.versions?.join("、") || "未提供组件版本"}
                {entry.note ? " · " + entry.note : ""}
              </p>
              {canTryComponent(entry) &&
                entry.versions?.map((componentVersion) => (
                  <button
                    key={componentVersion}
                    className="button"
                    aria-pressed={
                      selection.componentId === entry.id &&
                      selection.componentVersion === componentVersion
                    }
                    onClick={() =>
                      setSelection((old) =>
                        selectComponent(old, entry, componentVersion),
                      )
                    }
                  >
                    {componentVersion} ·{" "}
                    {entry.availability === "supported"
                      ? "已验证支持"
                      : "可尝试（未验证）"}
                  </button>
                ))}
            </div>
          ))}
        </div>
      )}
      <NativeAcquireForm
        version={version}
        componentId={selection.componentId}
        componentVersion={selection.componentVersion}
        onOpenJob={onOpenJob}
      />
    </section>
  );
}
