import { Moon, Sun, Monitor } from "lucide-react";
import BiomePicker from "./BiomePicker";
import type { LauncherAppearance } from "../lib/launcherAppearance";

export default function AppearanceSettings({
  appearance,
  onChange,
}: {
  appearance: LauncherAppearance;
  onChange: (appearance: LauncherAppearance) => void;
}) {
  return (
    <section
      className="native-settings-section"
      aria-labelledby="launcher-appearance"
    >
      <div>
        <h2 id="launcher-appearance">外观与动效</h2>
        <p>显示模式和生物群系配色会立即应用。</p>
      </div>
      <div className="form-stack">
        <div role="group" aria-label="主题" className="theme-options">
          {(
            [
              ["dark", "深色", Moon],
              ["light", "浅色", Sun],
              ["system", "跟随系统", Monitor],
            ] as const
          ).map(([theme, label, Icon]) => (
            <button
              type="button"
              key={theme}
              className="button"
              aria-pressed={appearance.theme === theme}
              onClick={() => onChange({ ...appearance, theme })}
            >
              <Icon size={16} aria-hidden="true" /> {label}
            </button>
          ))}
        </div>
        <div className="field">
          <h3>生物群系配色</h3>
          <BiomePicker
            value={appearance.biome}
            onChange={(biome) => onChange({ ...appearance, biome })}
          />
        </div>
        <label className="native-setting-check">
          <input
            type="checkbox"
            checked={appearance.reduceMotion}
            onChange={(event) =>
              onChange({ ...appearance, reduceMotion: event.target.checked })
            }
          />
          减少动态效果
        </label>
      </div>
    </section>
  );
}
