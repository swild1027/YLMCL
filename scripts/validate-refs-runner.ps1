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
    cargo +1.100.0 test --locked -p ylmcl-storage --lib refs_path_stage_uses_blocks_but_preserves_independent_writes -- --ignored --nocapture
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    cargo +1.100.0 test --locked -p ylmcl-storage --lib independent_materialization_volume_probe -- --ignored --nocapture
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    $sources = @(
        @('2.9.0','6D0EBE7E6BE18FB74B4FC920916CC5710E142A3F885072D324DA05244D398B16'),
        @('2.9.2','29B7DF378D66C31EAC220DDC1AA490E9C826F57C7B8538BECE718E1957AE2997')
    )
    foreach ($source in $sources) {
        $version = $source[0]
        $name = "GT_New_Horizons_${version}_Java_17-26.zip"
        $archive = Join-Path $directory $name
        curl.exe --fail --location --retry 2 --max-time 220 --max-filesize 810000000 --output $archive "https://downloads.gtnewhorizons.com/Multi_mc_downloads/$name"
        if ($LASTEXITCODE) { throw "Official GTNH archive $version unavailable." }
        if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $source[1]) { throw 'Archive does not match the pinned public release.' }
        $jars = Join-Path $refs $version
        New-Item -ItemType Directory -Path $jars | Out-Null
        $zip=[IO.Compression.ZipFile]::OpenRead($archive)
        try {
            foreach ($e in $zip.Entries) {
                if ($e.FullName -notmatch '(^|/)mods/[^/]+\.jar$') { continue }
                if ($e.Name -notmatch '^[^\\/:]+\.jar$' -or $e.Length -gt 128MB) { throw 'Invalid benchmark entry.' }
                [IO.Compression.ZipFileExtensions]::ExtractToFile($e,(Join-Path $jars $e.Name),$false)
            }
        } finally { $zip.Dispose() }
    }
    cargo +1.100.0 test --release --locked -p ylmcl-storage --test refs_pack_lab -- --ignored --nocapture
    exit $LASTEXITCODE
} finally {
    if (Test-Path -LiteralPath $vhd -PathType Leaf) {
        $image = Get-DiskImage -ImagePath $vhd -ErrorAction SilentlyContinue
        if ($image.Attached -and (Resolve-Path -LiteralPath $image.ImagePath).ProviderPath -eq $vhd) {
            Dismount-DiskImage -ImagePath $vhd
        }
    }
}
