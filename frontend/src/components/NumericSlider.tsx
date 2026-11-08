import { useId } from "react";

export default function NumericSlider({
  label,
  value,
  onChange,
  min,
  max,
  step = 1,
  unit,
  disabled,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  min: number;
  max: number;
  step?: number;
  unit?: string;
  disabled?: boolean;
}) {
  const id = useId();
  return (
    <div className="numeric-control">
      <input
        type="range"
        aria-label={"调节" + label}
        value={Number(value) || min}
        min={min}
        max={max}
        step={step}
        disabled={disabled}
        onChange={(event) => onChange(event.target.value)}
      />
      <div className="numeric-value">
        <input
          type="number"
          aria-label={label}
          aria-describedby={unit ? id : undefined}
          value={value}
          min={min}
          max={max}
          required
          disabled={disabled}
          onChange={(event) => onChange(event.target.value)}
        />
        {unit && <span id={id}>{unit}</span>}
      </div>
    </div>
  );
}
