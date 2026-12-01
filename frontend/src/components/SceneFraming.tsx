import { useEffect, useState } from "react";
import Dialog from "./Dialog";
import { HomeLandscape, SceneSample } from "./HomeLandscape";
import {
  getWorkspace,
  setWorkspace,
  type Asset,
} from "../lib/personalWorkspace";
import { addMedia } from "../lib/mediaLibrary";
import { useNativeInstances } from "../lib/nativeInstanceStore";

export function RangeControl({
  label,
  value,
  max,
  unit,
  change,
}: {
  label: string;
  value: number;
  max: number;
  unit: string;
  change: (n: number) => void;
}) {
  return (
    <label className="bench-range">
      <span>{label}</span>
      <input
        type="range"
        min="0"
        max={max}
        value={value}
        onChange={(e) => change(Number(e.target.value))}
      />
      <output>
        {value}
        {unit}
      </output>
    </label>
  );
}
export default function SceneFraming({
  asset,
  file,
  onClose,
}: {
  asset?: Asset;
  file?: File;
  onClose: () => void;
}) {
  const [draft, patch] = useState(() => ({
    ...getWorkspace(),
    picture: asset?.id ?? "",
  }));
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false),
    [error, setError] = useState("");
  const game = useNativeInstances().selectedInstance;
  useEffect(() => {
    if (!file) return;
    const u = URL.createObjectURL(file);
    setUrl(u);
    return () => URL.revokeObjectURL(u);
  }, [file]);
  async function save() {
    setBusy(true);
    try {
      const ref = file
        ? (await addMedia([file], "image", getWorkspace().pictures.length))[0]
        : asset;
      setWorkspace({
        pictures:
          file && ref
            ? [...getWorkspace().pictures, ref]
            : getWorkspace().pictures,
        picture: ref?.id ?? "",
        rotate: false,
        fit: draft.fit,
        x: draft.x,
        y: draft.y,
        dim: draft.dim,
        blur: draft.blur,
      });
      onClose();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog title="首页取景" onClose={onClose} busy={busy} wide>
      <div className="dialog-body scene-framing">
        <HomeLandscape
          scene={draft}
          override={url}
          preview
          onPosition={(x, y) => patch({ ...draft, x, y })}
        >
          <SceneSample game={game} />
        </HomeLandscape>
        <label className="bench-control">
          适配方式
          <select
            value={draft.fit}
            onChange={(e) =>
              patch({ ...draft, fit: e.target.value as "cover" | "contain" })
            }
          >
            <option value="cover">铺满画面，可裁切</option>
            <option value="contain">保留整张图片</option>
          </select>
        </label>
        <div className="scene-sliders">
          {(
            [
              ["x", "水平取景", 100, "%"],
              ["y", "垂直取景", 100, "%"],
              ["dim", "压暗", 85, "%"],
              ["blur", "模糊", 16, " px"],
            ] as const
          ).map(([k, l, m, u]) => (
            <RangeControl
              key={k}
              label={l}
              value={draft[k]}
              max={m}
              unit={u}
              change={(v) => patch({ ...draft, [k]: v })}
            />
          ))}
        </div>
        {error && <p role="alert">{error}</p>}
      </div>
      <footer className="dialog-footer">
        <button
          className="button"
          onClick={(e) => e.currentTarget.closest("dialog")?.requestClose()}
        >
          取消
        </button>
        <button
          disabled={busy}
          className="button button-primary"
          onClick={() => void save()}
        >
          应用到首页
        </button>
      </footer>
    </Dialog>
  );
}
