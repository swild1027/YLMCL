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
  >("release");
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
    <section aria-label="游戏版本目录" className="game-acquisition">
      <div className="game-version-fields">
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
      </div>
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
        <div className="component-selection" aria-live="polite">
          <h3>启动方式</h3>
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
            <div
              className="component-row"
              key={entry.source_id + ":" + entry.id + ":" + index}
            >
              <div>
                <strong>{entry.display_name}</strong>
                <p>
                  {availabilityLabel[entry.availability]}
                  {entry.note ? " · " + entry.note : ""}
                </p>
              </div>
              {canTryComponent(entry) ? (
                <label className="field">
                  <span className="sr-only">{entry.display_name}版本</span>
                  <select
                    aria-label={entry.display_name + "版本"}
                    value={
                      selection.componentId === entry.id
                        ? selection.componentVersion
                        : ""
                    }
                    onChange={(e) =>
                      setSelection((old) =>
                        e.target.value
                          ? selectComponent(old, entry, e.target.value)
                          : { ...old, componentId: "", componentVersion: "" },
                      )
                    }
                  >
                    <option value="">选择版本</option>
                    {entry.versions?.map((v) => (
                      <option key={v} value={v}>
                        {v}
                      </option>
                    ))}
                  </select>
                </label>
              ) : (
                <span className="muted">暂不可安装</span>
              )}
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
