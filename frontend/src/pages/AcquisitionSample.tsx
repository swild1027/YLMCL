import { useState } from "react";
import samples from "../../../fixtures/m5/acquisition-samples.json";
import {
  availabilityLabel,
  previewCanSubmit,
  selectGameVersion,
  selectComponent,
  parseAcquisitionSamples,
} from "../lib/acquisition";
const sample = parseAcquisitionSamples(samples);
// Used only by the explicitly labelled preview; never a native gateway.
export default function AcquisitionSample() {
  const [selection, setSelection] = useState({
    gameVersion: sample.catalog.game_version,
    componentId: "",
    componentVersion: "",
  });
  const entries = sample.catalog.components.filter(
    (item) => item.game_version === selection.gameVersion,
  );
  return (
    <section aria-label="目录交互样本">
      <p className="preview-note">
        预览样本 · 虚构目录，不代表真实来源或支持情况。
      </p>
      <label className="field">
        示例游戏版本
        <input
          value={selection.gameVersion}
          onChange={(e) =>
            setSelection((old) => selectGameVersion(old, e.target.value))
          }
        />
      </label>
      <p>
        修改游戏版本会清除组件选择；样本仅包含 {sample.catalog.game_version}。
      </p>
      <div aria-live="polite">
        {entries.length ? (
          entries.map((entry) => (
            <div key={entry.id}>
              <strong>{entry.display_name}</strong> ·{" "}
              {availabilityLabel[entry.availability]} · 来源 {entry.source_id}
              {entry.note && <p>{entry.note}</p>}
              {entry.versions?.map((version) => (
                <button
                  key={version}
                  className="button"
                  disabled={entry.availability !== "supported"}
                  aria-pressed={
                    selection.componentId === entry.id &&
                    selection.componentVersion === version
                  }
                  onClick={() =>
                    setSelection((old) => selectComponent(old, entry, version))
                  }
                >
                  {version}
                </button>
              ))}
            </div>
          ))
        ) : (
          <p>该版本没有样本数据；这不代表真实目录为空。</p>
        )}
      </div>
      <p>
        当前样本选择：
        {selection.componentId
          ? selection.componentId + " / " + selection.componentVersion
          : "未选择"}
      </p>
      <div role="status">
        <strong>冲突样本：不可提交</strong>
        <ul>
          {sample.preview.conflicts?.map((c) => (
            <li key={c}>{c}</li>
          ))}
        </ul>
        <p>
          {previewCanSubmit(sample.preview)
            ? "样本形状可确认，仍需服务端复核。"
            : "该 Ready 样本包含未解决冲突，必须重新解析。"}
        </p>
        <button className="button" disabled>
          确认样本（未接服务）
        </button>
      </div>
    </section>
  );
}
