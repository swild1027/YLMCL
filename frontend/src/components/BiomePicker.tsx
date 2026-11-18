import { Check } from "lucide-react";
import {
  biomeOptions,
  type LauncherAppearance,
} from "../lib/launcherAppearance";

type Biome = LauncherAppearance["biome"];

export default function BiomePicker({
  value,
  onChange,
}: {
  value: Biome;
  onChange: (biome: Biome) => void;
}) {
  return (
    <div className="biome-options" role="group" aria-label="生物群系配色">
      {biomeOptions.map(([id, label]) => (
        <button
          type="button"
          key={id}
          className={`biome-option ${value === id ? "selected" : ""}`}
          aria-pressed={value === id}
          onClick={() => onChange(id)}
        >
          <span
            className={`biome-theme-preview biome-preview-${id}`}
            aria-hidden="true"
          >
            <i className="biome-horizon" />
            <i className="biome-ground" />
            <i className="biome-landmark" />
            <i className="biome-light" />
          </span>
          <span className="biome-option-caption">
            <span className="biome-option-name">
              {label}
              {value === id && <Check size={14} aria-hidden="true" />}
            </span>
          </span>
        </button>
      ))}
    </div>
  );
}
