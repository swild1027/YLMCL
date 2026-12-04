import type { MemoryCapacity } from "../lib/nativeVersionsGateway";
import NumericSlider from "./NumericSlider";

export function memoryInRange(value: number, capacity?: MemoryCapacity) {
  return (
    !!capacity &&
    Number.isInteger(value) &&
    value >= 256 &&
    value <= capacity.max_fixed_mb
  );
}

export function MemoryCapacityNote({ capacity }: { capacity: MemoryCapacity }) {
  const gib = (mb: number) =>
    (mb / 1024).toLocaleString("zh-CN", { maximumFractionDigits: 1 });
  return (
    <p className="launch-help">
      系统可见内存 {gib(capacity.total_mb)} GiB · 读取时可用{" "}
      {gib(capacity.available_mb)} GiB
    </p>
  );
}

export default function FixedMemoryField({
  label,
  value,
  capacity,
  onChange,
  disabled,
}: {
  label: string;
  value: number;
  capacity: MemoryCapacity;
  onChange: (n: number) => void;
  disabled?: boolean;
}) {
  return (
    <>
      <NumericSlider
        label={label}
        min={256}
        max={capacity.max_fixed_mb}
        unit="MiB"
        value={value ? String(value) : ""}
        disabled={disabled}
        onChange={(v) => onChange(Number(v))}
      />
      <div className="memory-presets" role="group" aria-label="常用内存额度">
        {[2,4,6,8,12,16].filter(gib => gib * 1024 <= capacity.max_fixed_mb).map(gib =>
          <button type="button" key={gib} disabled={disabled} aria-pressed={value === gib * 1024}
            onClick={() => onChange(gib * 1024)}>{gib} GiB</button>)}
      </div>
      {value > capacity.max_fixed_mb ? (
        <p className="inline-error" role="alert">
          此额度超过本机可设上限 {capacity.max_fixed_mb}{" "}
          MiB。请降低额度或选择自动估算。
        </p>
      ) : (
        value > capacity.available_mb && (
          <p className="launch-help">
            超过读取时的可用内存；启动前请释放内存，或降低额度。
          </p>
        )
      )}
    </>
  );
}
