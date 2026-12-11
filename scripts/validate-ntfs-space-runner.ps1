# One-off lab entry point. It cannot format a physical disk or accept an
# existing path. It is deliberately not part of the ordinary CI matrix.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:GITHUB_REPOSITORY -ne 'swild1027/YLMCL') { throw 'GitHub-hosted lab only.' }
$principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (!$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Runner is not elevated.' }
$parent = (Resolve-Path -LiteralPath $env:RUNNER_TEMP).ProviderPath
$directory = Join-Path $parent ("ylmcl-space-" + [Guid]::NewGuid().ToString('N'))
if (Test-Path -LiteralPath $directory) { throw 'Existing lab path.' }
New-Item -ItemType Directory -Path $directory | Out-Null
$vhd = Join-Path $directory 'materialization.vhdx'
$partScript = Join-Path $directory 'attach.txt'
$original = @(Get-Disk | ForEach-Object Number)
if (Test-Path -LiteralPath $vhd) { throw 'Existing virtual disk.' }
@("create vdisk file=`"$vhd`" maximum=1024 type=expandable",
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
        $disk.Size -ne 1GB) { throw 'Refusing to initialize a disk not proven to be the new virtual disk.' }
    $id = $disk.Number
    Initialize-Disk -InputObject $disk -PartitionStyle GPT
    if ((Get-DiskImage -ImagePath $vhd | Get-Disk).Number -ne $id) { throw 'Disk mapping changed.' }
    $partition = New-Partition -DiskNumber $id -UseMaximumSize -AssignDriveLetter
    if ($partition.DiskNumber -ne $id -or !$partition.DriveLetter) { throw 'Partition mapping failed.' }
    $v = Format-Volume -Partition $partition -FileSystem NTFS -NewFileSystemLabel 'YLMCL-Space-Lab' -Confirm:$false
    if ($v.FileSystemType -ne 'NTFS') { throw 'Not NTFS.' }
    $env:YLMCL_NTFS_SPACE_LAB = "$($partition.DriveLetter):\"
    [IO.File]::WriteAllText((Join-Path $env:YLMCL_NTFS_SPACE_LAB 'ylmcl-space-lab.marker'), 'disposable GitHub VHDX')
    Get-Volume -DriveLetter $partition.DriveLetter | Format-List DriveLetter,FileSystemType,Size,AllocationUnitSize
    rustup toolchain install 1.100.0 --profile minimal
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    cargo +1.100.0 test --locked -p ylmcl-app --test sharing_integration real_volume_space_pressure_has_a_durable_stop_and_resume -- --ignored --nocapture
    exit $LASTEXITCODE
} finally {
    if (Test-Path -LiteralPath $vhd -PathType Leaf) {
        $image = Get-DiskImage -ImagePath $vhd -ErrorAction SilentlyContinue
        if ($image.Attached -and (Resolve-Path -LiteralPath $image.ImagePath).ProviderPath -eq $vhd) {
            Dismount-DiskImage -ImagePath $vhd
        }
    }
}
