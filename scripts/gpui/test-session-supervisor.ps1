param([Parameter(Mandatory)][string]$Supervisor, [Parameter(Mandatory)][string]$Output, [switch]$LongProfile)
$ErrorActionPreference = 'Stop'
$Supervisor = (Resolve-Path -LiteralPath $Supervisor).Path
if (Test-Path -LiteralPath $Output) { throw 'Choose a new session test directory.' }
$root = (New-Item -ItemType Directory -Path $Output).FullName
$source = Join-Path $root 'fixture.rs'
@'
#![windows_subsystem = "windows"]
use std::{fs, io::Write, path::Path, thread, time::Duration};
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args[0] == "--data-dir" {
        let mut file = fs::OpenOptions::new().create_new(true).write(true)
            .open(Path::new(&args[1]).join("restored.txt")).unwrap();
        writeln!(file, "{}", args[3].to_string_lossy()).unwrap();
        return;
    }
    let game = args[0] == "--game";
    if game {
        writeln!(fs::OpenOptions::new().append(true).open(&args[2]).unwrap(),
            "--accessToken ONLY-A-FAKE-TEST-TOKEN").unwrap();
    }
    for _ in 0..2000 {
        if Path::new(&args[1]).exists() { std::process::exit(if game { 259 } else { 0 }); }
        thread::sleep(Duration::from_millis(10));
    }
    std::process::exit(40);
}
'@ | Set-Content -LiteralPath $source -Encoding utf8NoBOM
$fixture = Join-Path $root 'fixture.exe'
rustc +1.100.0 -O $source -o $fixture
if ($LASTEXITCODE -ne 0) { throw 'Fixture compilation failed.' }

function Start-Child($Path, [string[]]$Arguments, [bool]$Pipes = $false) {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $Path
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $info.RedirectStandardInput = $Pipes
    $info.RedirectStandardOutput = $Pipes
    $info.RedirectStandardError = $Pipes
    # The wire protocol is UTF-8 regardless of the host console code page.
    if ($Pipes) {
        $info.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
        $info.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
    }
    foreach ($arg in $Arguments) { $info.ArgumentList.Add($arg) }
    [Diagnostics.Process]::Start($info)
}
function Identity($p) { @{ pid = $p.Id; created = $p.StartTime.ToFileTimeUtc() } }
function Await([scriptblock]$Condition, [string]$ErrorMessage) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 20
    } while ($timer.Elapsed.TotalSeconds -lt 5)
    throw $ErrorMessage
}

# Keep the toolchain's EXE output short. Only the launcher's data is under test.
if ($LongProfile) {
    while ($root.Length -lt 270) { $root = Join-Path $root '世界与会话记录' }
    $root = (New-Item -ItemType Directory -Path $root).FullName
}
foreach ($case in 'abort', 'handoff') {
    $profile = (New-Item -ItemType Directory -Path (Join-Path $root $case)).FullName
    $parentSignal = Join-Path $profile 'stop-parent'
    $gameSignal = Join-Path $profile 'stop-game'
    $receipt = Join-Path $profile 's-fixture.json'
    $log = (New-Item -ItemType File -Path (Join-Path $profile 's-fixture.log')).FullName
    $lease = (New-Item -ItemType File -Path (Join-Path $profile 'java.lease')).FullName
    $parent = $game = $monitor = $null
    try {
        $parent = Start-Child $fixture @('--parent', $parentSignal)
        $game = Start-Child $fixture @('--game', $gameSignal, $log)
        $monitor = Start-Child $Supervisor @() $true
        $manifest = @{
            protocol = 1; launcher = Identity $parent; game = Identity $game;
            session_id = 's-fixture'; record = $receipt; log = $log; data = $profile;
            java_lock = $lease; secrets = @('ONLY-A-FAKE-TEST-TOKEN');
        }
        $monitor.StandardInput.WriteLine(($manifest | ConvertTo-Json -Compress))
        $monitor.StandardInput.Flush()
        $ready = [byte[]]::new(1)
        $read = $monitor.StandardOutput.BaseStream.ReadAsync($ready, 0, 1)
        if (!$read.Wait(5000) -or $read.Result -ne 1 -or $ready[0] -ne 82) {
            $detail = if ($monitor.HasExited) { $monitor.StandardError.ReadToEnd() } else { 'timeout' }
            throw "Supervisor did not acknowledge the exact process identities. $detail"
        }

        if ($case -eq 'abort') {
            $monitor.StandardInput.Close()
            if (!$monitor.WaitForExit(5000) -or $monitor.ExitCode -eq 0 -or $game.HasExited -or (Test-Path -LiteralPath $receipt)) {
                throw 'Uncommitted transfer affected the game or a session receipt.'
            }
            continue
        }

        $owner = Identity $monitor
        @{
            schema_version = 1; session_id = 's-fixture'; instance_id = 'witness-game'; state = 'started'; owner_pid = $owner.pid;
            owner_created = $owner.created; pid = $manifest.game.pid; process_created = $manifest.game.created;
        } | ConvertTo-Json | Set-Content -LiteralPath $receipt -Encoding utf8NoBOM
        $monitor.StandardInput.Write('C')
        $monitor.StandardInput.Close()
        $file = [IO.File]::Open($lease, 'Open', 'ReadWrite', 'ReadWrite')
        try {
            $blocked = $false
            try { $file.Lock(0, 1) } catch [IO.IOException] { $blocked = $true }
            if (!$blocked) { $file.Unlock(0, 1); throw 'Supervisor did not protect Java.' }
        } finally { $file.Dispose() }
        $monitor.Refresh()
        $memory = [Math]::Round($monitor.PrivateMemorySize64 / 1MB, 2)
        New-Item -ItemType File -Path $gameSignal | Out-Null
        Await { (Get-Content -LiteralPath $receipt -Raw | ConvertFrom-Json).state -eq 'exited' } 'Exit receipt was not saved.'
        $saved = Get-Content -LiteralPath $receipt -Raw | ConvertFrom-Json
        if ($saved.exit_code -ne 259 -or !$saved.ended_unix_ms -or (Select-String -LiteralPath $log -SimpleMatch 'ONLY-A-FAKE-TEST-TOKEN')) {
            throw 'The exit status or log redaction was wrong.'
        }
        $restored = Join-Path $profile 'restored.txt'
        if (Test-Path -LiteralPath $restored) { throw 'Supervisor restored before parent exit.' }
        New-Item -ItemType File -Path $parentSignal | Out-Null
        Await { (Test-Path -LiteralPath $restored) -and (Get-Content -LiteralPath $restored) -eq 's-fixture' } 'Wrong restored profile or session.'
        if (!$monitor.WaitForExit(5000) -or $monitor.ExitCode -ne 0) { throw 'Supervisor did not exit successfully.' }
        $notification = Get-Content -LiteralPath (Join-Path $profile 'native-desktop/game-exits/s-fixture.json') -Raw | ConvertFrom-Json
        if ($notification.session -ne 's-fixture' -or $notification.instance -ne 'witness-game') { throw 'Mismatched restored session.' }
        "Native supervisor: abort, Java lease, exit 259, redaction, parent wait and restore passed. Private bytes: $memory MiB."
    } finally {
        foreach ($child in $monitor, $parent, $game) {
            if ($null -ne $child) {
                if (!$child.HasExited) { $child.Kill(); $child.WaitForExit(5000) | Out-Null }
                $child.Dispose()
            }
        }
    }
}
