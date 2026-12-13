# One-off lab entry point. It cannot format a physical disk or accept an
# existing path. It is deliberately not part of the ordinary CI matrix.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:GITHUB_REPOSITORY -ne 'swild1027/YLMCL') { throw 'GitHub-hosted lab only.' }
$principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (!$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Runner is not elevated.' }
$parent = (Resolve-Path -LiteralPath $env:RUNNER_TEMP).ProviderPath
$directory = Join-Path $parent ("ylmcl-refs-" + [Guid]::NewGuid().ToString('N'))
if (Test-Path -LiteralPath $directory) { throw 'Existing lab path.' }
New-Item -ItemType Directory -Path $directory | Out-Null
$vhd = Join-Path $directory 'materialization.vhdx'
$partScript = Join-Path $directory 'attach.txt'
$original = @(Get-Disk | ForEach-Object Number)
if (Test-Path -LiteralPath $vhd) { throw 'Existing virtual disk.' }
@("create vdisk file=`"$vhd`" maximum=4096 type=expandable",
  "select vdisk file=`"$vhd`"",
  "attach vdisk") | Set-Content -LiteralPath $partScript -Encoding Ascii
try {
    & (Join-Path ([Environment]::SystemDirectory) 'diskpart.exe') /s $partScript
    if ($LASTEXITCODE) { throw "DiskPart failed ($LASTEXITCODE)." }
    $image = Get-DiskImage -ImagePath $vhd
    if (!$image.Attached -or (Resolve-Path -LiteralPath $image.ImagePath).ProviderPath -ne $vhd) {
        throw 'Cannot prove attachment ownership.'
    }
    $disks = @($image | Get-Disk)
    if ($disks.Count -ne 1) { throw 'Expected one disk mapped from the new VHDX.' }
    $disk = $disks[0]
    if ($disk.IsBoot -or $disk.IsSystem -or $disk.Number -in $original -or $disk.PartitionStyle -ne 'RAW' -or
        $disk.BusType -notin @('File Backed Virtual','Virtual','FileBackedVirtual') -or
        $disk.Size -ne 4GB) { throw 'Refusing to initialize a disk not proven to be the new virtual disk.' }
    $id = $disk.Number
    Initialize-Disk -InputObject $disk -PartitionStyle GPT
    if ((Get-DiskImage -ImagePath $vhd | Get-Disk).Number -ne $id) { throw 'Disk mapping changed.' }
    $partition = New-Partition -DiskNumber $id -UseMaximumSize -AssignDriveLetter
    if ($partition.DiskNumber -ne $id -or !$partition.DriveLetter) { throw 'Partition mapping failed.' }
    $v = Format-Volume -Partition $partition -FileSystem ReFS -NewFileSystemLabel 'YLMCL-Refs-Lab' -Confirm:$false
    if ($v.FileSystemType -ne 'ReFS') { throw "Not ReFS: $($v.FileSystemType)" }
    $refs = "$($partition.DriveLetter):\"
    Get-Volume -DriveLetter $partition.DriveLetter | Format-List DriveLetter,FileSystemType,Size,AllocationUnitSize
    $env:YLMCL_REFS_TEST_ROOT=$refs
    $env:YLMCL_CLONE_PROBE_SRC=$refs
    $env:YLMCL_CLONE_PROBE_DST=$directory
    rustup toolchain install 1.100.0 --profile minimal
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    cargo +1.100.0 test --release --locked -p ylmcl-storage --lib refs_path_stage_uses_blocks_but_preserves_independent_writes -- --ignored --nocapture | Tee-Object -Variable result
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    if (!(($result -join " ") -match "test result: ok. 1 passed")) {throw "Expected exactly one passing volume probe"}
    cargo +1.100.0 test --release --locked -p ylmcl-storage --lib independent_materialization_volume_probe -- --ignored --nocapture | Tee-Object -Variable result
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    if (!(($result -join " ") -match "test result: ok. 1 passed")) {throw "Expected exactly one passing volume probe"}
} finally {
    if (Test-Path -LiteralPath $vhd -PathType Leaf) {
        $image = Get-DiskImage -ImagePath $vhd -ErrorAction SilentlyContinue
        if ($image.Attached -and (Resolve-Path -LiteralPath $image.ImagePath).ProviderPath -eq $vhd) {
            Dismount-DiskImage -ImagePath $vhd
        }
    }
}
