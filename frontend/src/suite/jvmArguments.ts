// JVM flags from Paper's Aikar profile. Heap sizing is kept in the same source.
export const aikarFlags = [
  "-XX:+UseG1GC",
  "-XX:+ParallelRefProcEnabled",
  "-XX:MaxGCPauseMillis=200",
  "-XX:+UnlockExperimentalVMOptions",
  "-XX:+DisableExplicitGC",
  "-XX:+AlwaysPreTouch",
  "-XX:G1NewSizePercent=30",
  "-XX:G1MaxNewSizePercent=40",
  "-XX:G1HeapRegionSize=8M",
  "-XX:G1ReservePercent=20",
  "-XX:G1HeapWastePercent=5",
  "-XX:G1MixedGCCountTarget=4",
  "-XX:InitiatingHeapOccupancyPercent=15",
  "-XX:G1MixedGCLiveThresholdPercent=90",
  "-XX:G1RSetUpdatingPauseTimePercent=5",
  "-XX:SurvivorRatio=32",
  "-XX:+PerfDisableSharedMem",
  "-XX:MaxTenuringThreshold=1",
  "-Dusing.aikars.flags=https://mcflags.emc.gs",
  "-Daikars.new.flags=true",
];
export const aikarSet = new Set(aikarFlags);
export const optionKey = (flag: string) =>
  flag.split("=")[0].replace(/^(-XX:)[+-]/, "$1");
export const aikarKeys = new Set(aikarFlags.map(optionKey));

export function jvmTokens(source: string) {
  const tokens = [];
  const space = (c: string) =>
    c === " " || c === "\r" || c === "\n" || c === "\t";
  let i = 0;
  while (i < source.length) {
    if (space(source[i])) {
      ++i;
      continue;
    }
    const start = i;
    let value = "";
    let quote;
    while (i < source.length) {
      const c = source[i++];
      if (quote) {
        if (c === quote) quote = undefined;
        else if (c === "\\" && source[i] === quote) value += source[i++];
        else value += c;
      } else if (c === "'" || c === '"') quote = c;
      else if (space(c)) {
        --i;
        break;
      } else value += c;
    }
    if (quote) return null;
    tokens.push({ start, end: i, value });
  }
  return tokens;
}

export function heapMib(token?: string) {
  const match = /^-Xm[sx](\d+)([kKmMgGtT]?)$/.exec(token || "");
  if (!match) return null;
  return (
    Number(match[1]) *
    (
      { "": 1 / 1048576, k: 1 / 1024, m: 1, g: 1024, t: 1048576 } as Record<
        string,
        number
      >
    )[match[2].toLowerCase()]
  );
}

export function rewriteOptions(
  source: string,
  tokens: NonNullable<ReturnType<typeof jvmTokens>>,
  remove: (value: string) => boolean,
  append: string[],
) {
  for (const { start, end, value } of tokens.slice().reverse())
    if (remove(value)) source = source.slice(0, start) + source.slice(end);
  return [source.trim(), ...append].filter(Boolean).join(" ");
}
