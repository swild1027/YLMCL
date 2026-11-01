/** Pure accounting for Windows process snapshots. Never counts the game as UI. */
export function selectUiProcesses(records, rootPid, rootStartedAt) {
  const root = records.find((p) => p.pid === rootPid && p.startedAt === rootStartedAt);
  if (!root) return [];
  if (!Number.isFinite(Date.parse(root.startedAt))) throw Error("invalid root creation time");
  const selected = new Map([[root.pid, root]]);
  let changed = true;
  while (changed) {
    changed = false;
    for (const process of records) {
      const parent = selected.get(process.parentPid);
      if (!selected.has(process.pid) && parent &&
          process.name.toLowerCase() === "msedgewebview2.exe" &&
          Date.parse(process.startedAt) >= Date.parse(parent.startedAt)) {
        selected.set(process.pid, process);
        changed = true;
      }
    }
  }
  return [...selected.values()];
}

export function summarizeSamples(samples, logicalProcessors) {
  if (!Number.isInteger(logicalProcessors) || logicalProcessors < 1) throw Error("invalid processor count");
  let cpuSeconds = 0;
  let durationSeconds = 0;
  let unmatchedProcesses = 0;
  let disappearedProcesses = 0;
  for (let index = 1; index < samples.length; index++) {
    const before = samples[index - 1], after = samples[index];
    const interval = after.elapsedSeconds - before.elapsedSeconds;
    if (!(interval > 0)) throw Error("sample times must increase");
    durationSeconds += interval;
    const previous = new Map(before.processes.map((p) => [`${p.pid}/${p.startedAt}`, p]));
    for (const process of after.processes) {
      const key = `${process.pid}/${process.startedAt}`;
      const old = previous.get(key);
      if (old) {
        const delta = process.cpuSeconds - old.cpuSeconds;
        if (!Number.isFinite(delta) || delta < 0) throw Error("invalid or decreasing CPU counter");
        cpuSeconds += delta;
        previous.delete(key);
      } else unmatchedProcesses++;
    }
    disappearedProcesses += previous.size;
  }
  const memory = samples.map((sample) => sample.processes.reduce((total, p) => ({
    workingSetBytes: total.workingSetBytes + p.workingSetBytes,
    privateBytes: total.privateBytes + p.privateBytes,
  }), { workingSetBytes: 0, privateBytes: 0 }));
  const mean = (key) => memory.length ? memory.reduce((sum, item) => sum + item[key], 0) / memory.length : null;
  const peak = (key) => memory.length ? Math.max(...memory.map((item) => item[key])) : null;
  const singleCorePercent = durationSeconds > 0 ? cpuSeconds / durationSeconds * 100 : null;
  return {
    sampleCount: samples.length, durationSeconds, cpuSeconds, logicalProcessors,
    singleCorePercent,
    machinePercent: singleCorePercent === null ? null : singleCorePercent / logicalProcessors,
    meanWorkingSetBytes: mean("workingSetBytes"), peakWorkingSetBytes: peak("workingSetBytes"),
    meanPrivateBytes: mean("privateBytes"), peakPrivateBytes: peak("privateBytes"),
    unmatchedProcesses, disappearedProcesses,
    webviewPresentInEverySample: samples.length > 0 && samples.every((s) => s.processes.some((p) => p.name.toLowerCase() === "msedgewebview2.exe")),
  };
}
