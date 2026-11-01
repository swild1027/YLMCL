import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { cpus } from "node:os";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { createHash } from "node:crypto";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { selectUiProcesses, summarizeSamples } from "./native-metrics.mjs";

const args = process.argv.slice(2);
const option = (name, fallback) => { const index = args.indexOf(name); return index < 0 ? fallback : args[index + 1]; };
const snapshotScript = `
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
function Read-NativeSnapshot {
$nativeRecords = @(Get-CimInstance Win32_Process -Filter 'ProcessId = __YLMCL_ROOT_PID__ OR Name = "msedgewebview2.exe"')
$nativeProcessesById = @{}
foreach ($nativeRecord in $nativeRecords) {
  try { $nativeProcessesById[[int]$nativeRecord.ProcessId] = Get-Process -Id $nativeRecord.ProcessId -ErrorAction Stop } catch {}
}
$nativeProcessSnapshot = @($nativeRecords | ForEach-Object {
  $nativeCounters = $nativeProcessesById[[int]$_.ProcessId]
  $nativeIdentityMatches = $false
  try { $nativeIdentityMatches = $null -ne $nativeCounters -and [math]::Abs(($_.CreationDate.ToUniversalTime() - $nativeCounters.StartTime.ToUniversalTime()).TotalMilliseconds) -lt 1 } catch {}
  [pscustomobject]@{
    pid = [int]$_.ProcessId; parentPid = [int]$_.ParentProcessId; name = $_.Name
    executablePath = $_.ExecutablePath
    startedAt = if ($_.CreationDate) { $_.CreationDate.ToUniversalTime().ToString('o') } else { $null }
    cpuSeconds = if ($nativeIdentityMatches) { try { [double]$nativeCounters.TotalProcessorTime.TotalSeconds } catch { $null } } else { $null }
    workingSetBytes = if ($nativeIdentityMatches) { try { [double]$nativeCounters.WorkingSet64 } catch { $null } } else { $null }
    privateBytes = if ($nativeIdentityMatches) { try { [double]$nativeCounters.PrivateMemorySize64 } catch { $null } } else { $null }
  }
})
return $nativeProcessSnapshot
}
$initial = @(Read-NativeSnapshot)
$root = $initial | Where-Object { $_.pid -eq __YLMCL_ROOT_PID__ }
if (-not $root.startedAt -or -not $root.executablePath -or $root.name -notmatch '^ylmcl.*\\.exe$') {
  throw 'Existing YLMCL process is unavailable; no launcher was started.'
}
$sha = [System.Security.Cryptography.SHA256]::Create()
try { $artifactHash = [BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes($root.executablePath))).Replace('-', '').ToLowerInvariant() }
finally { $sha.Dispose() }
Start-Sleep -Seconds __YLMCL_IDLE__
$snapshots = [System.Collections.Generic.List[object]]::new()
$watch = [System.Diagnostics.Stopwatch]::StartNew()
$firstElapsed = $null
do {
  $records = @(Read-NativeSnapshot)
  $elapsed = $watch.Elapsed.TotalSeconds
  if ($null -eq $firstElapsed) { $firstElapsed = $elapsed }
  $snapshots.Add([pscustomobject]@{ elapsedSeconds = $elapsed - $firstElapsed; records = $records })
  if ($elapsed - $firstElapsed -ge __YLMCL_SECONDS__) { break }
  Start-Sleep -Milliseconds 1000
} while ($true)
[pscustomobject]@{initial=$initial;artifactHash=$artifactHash;collectorPid=$PID;snapshots=$snapshots} | ConvertTo-Json -Compress -Depth 6
`;

try {
  if (process.platform !== "win32") throw Error("Windows only");
  const pid = Number(option("--pid")), seconds = Number(option("--seconds", 60)), idle = Number(option("--idle", 30));
  if (!Number.isSafeInteger(pid) || pid <= 0 || !Number.isInteger(seconds) || seconds < 1 || seconds > 3600 || !Number.isInteger(idle) || idle < 0 || idle > 3600) throw Error("Usage: node measure-native.mjs --pid EXISTING_PID [--idle 30] [--seconds 60] [--output PATH]");
  // One collector for the entire run. Starting a shell for every sample can
  // wake desktop hooks and contaminate the very idle CPU being measured.
  const script = snapshotScript.replaceAll("__YLMCL_ROOT_PID__", String(pid))
    .replaceAll("__YLMCL_IDLE__", String(idle)).replaceAll("__YLMCL_SECONDS__", String(seconds));
  console.log(`Collecting PID ${pid}; waiting ${idle}s, then measuring ${seconds}s in one hidden collector. No window input or launcher launch.`);
  const abort = new AbortController();
  const stop = () => abort.abort();
  process.once("SIGINT", stop);
  process.once("SIGTERM", stop);
  let collected;
  try {
    const { stdout } = await promisify(execFile)("powershell.exe", ["-NoProfile", "-NonInteractive", "-EncodedCommand", Buffer.from(script, "utf16le").toString("base64")], { windowsHide: true, maxBuffer: 16 * 1024 * 1024, signal: abort.signal });
    collected = JSON.parse(stdout.replace(/^\uFEFF/, ""));
  } finally {
    process.removeListener("SIGINT", stop);
    process.removeListener("SIGTERM", stop);
  }
  const initial = collected.initial;
  const root = initial.find((p) => p.pid === pid);
  if (!root?.startedAt || !root.executablePath || !/^ylmcl.*\.exe$/i.test(root.name)) throw Error("Existing YLMCL process is unavailable; no launcher was started.");
  const artifact_sha256 = createHash("sha256").update(await readFile(root.executablePath)).digest("hex");
  if (artifact_sha256 !== collected.artifactHash) throw Error("Executable changed during measurement; sample cannot be certified.");
  const samples = [];
  const counterErrors = [];
  let started;
  let interrupted = false;
  for (const raw of collected.snapshots) {
    const all = raw.records;
    const processes = selectUiProcesses(all, pid, root.startedAt);
    if (!processes.length) { interrupted = true; break; }
    const missing = processes.filter((p) => ![p.cpuSeconds, p.workingSetBytes, p.privateBytes].every((value) => Number.isFinite(value) && value >= 0));
    if (missing.length) {
      counterErrors.push({ elapsedSeconds: raw.elapsedSeconds, processes: missing });
      interrupted = true;
      break;
    }
    const now = raw.elapsedSeconds;
    started ??= now;
    samples.push({ elapsedSeconds: now - started, processes });
  }
  const summary = summarizeSamples(samples, cpus().length);
  const complete = !interrupted && summary.durationSeconds >= seconds && summary.webviewPresentInEverySample && summary.unmatchedProcesses === 0 && summary.disappearedProcesses === 0;
  const budgetSampleEligible = complete && idle >= 30 && seconds >= 60;
  const report = { schema_version: 1, captured_at: new Date().toISOString(), root: { pid, name: root.name, startedAt: root.startedAt, executablePath: root.executablePath }, artifact_sha256,
    collector: { mode: "single-process", pid: collected.collectorPid },
    requested: { idleSeconds: idle, durationSeconds: seconds }, status: complete ? "sampled" : "incomplete", interrupted, counterErrors, summary,
    singleCoreBudgetPercent: 1, budgetSampleEligible, belowCpuBudget: budgetSampleEligible ? summary.singleCorePercent <= 1 : null,
    limits: ["Only the root and its msedgewebview2.exe descendants are counted; game/Java and unrelated WebViews are excluded.", "User inactivity and other host workload are not verified; this is not a clean-OS or startup-time test.", "CPU uses counter deltas for matching PID+creation time. Newly observed and disappeared processes can lose sub-interval CPU; counts are reported.", "Working-set sums may double-count shared pages. Private bytes are private committed memory, not physical RAM.", "Missing WebView or root exit/PID reuse makes the sample incomplete. Artifact hash is the on-disk executable."], samples };
  const output = resolve(option("--output", `target/m1-final-cli/resources-${Date.now()}.json`));
  await mkdir(dirname(output), { recursive: true });
  await writeFile(output, JSON.stringify(report, null, 2));
  console.log(JSON.stringify({ output, status: report.status, summary }));
  if (!complete) process.exitCode = 2;
} catch (cause) { console.error(cause.message); process.exitCode = 1; }
