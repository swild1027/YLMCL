export function byteSize(n: unknown) {
  if (typeof n !== "number" || !Number.isFinite(n) || n < 0) return "未知";
  let value = n;
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return (
    (unit
      ? value.toLocaleString("zh-CN", { maximumFractionDigits: 2 })
      : value) +
    " " +
    units[unit]
  );
}
