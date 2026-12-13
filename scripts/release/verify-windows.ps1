# Verify the exact executable bytes in the two ZIPs, without running them.
param(
    [Parameter(Mandatory)][string]$LauncherZip,
    [Parameter(Mandatory)][string]$SuiteZip,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$LauncherCertificateSHA256,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$SuiteCertificateSHA256
)
$ErrorActionPreference = 'Stop'
$tool = (Get-Command 'signtool.exe' -CommandType Application -ErrorAction Stop).Source
function Test-ReleaseBinary([string]$Package, [string]$Member, [string]$Expected) {
    $zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Package).Path)
    $temp = [IO.Directory]::CreateTempSubdirectory('ylmcl-signer-')
    $path = Join-Path $temp.FullName $Member
    try {
        $items = @($zip.Entries | Where-Object FullName -CEQ $Member)
        if ($items.Count -ne 1 -or $items[0].Length -gt 300MB) { throw "Invalid ZIP member $Member" }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($items[0], $path, $false)
        & $tool verify /pa /all /tw $path
        if ($LASTEXITCODE -ne 0) { throw "Signature or timestamp failed on $Member" }
        $signature = Get-AuthenticodeSignature -LiteralPath $path
        if ($signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate -or
            $signature.SignerCertificate.GetCertHashString('SHA256') -ne $Expected) {
            throw "Unexpected publisher or timestamp on $Member"
        }
        Get-FileHash -LiteralPath $path -Algorithm SHA256
    } finally {
        $zip.Dispose()
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
        $temp.Delete()
    }
}
Test-ReleaseBinary $LauncherZip 'ylmcl-gpui.exe' $LauncherCertificateSHA256
Test-ReleaseBinary $LauncherZip 'ylmcl-session-supervisor.exe' $LauncherCertificateSHA256
Test-ReleaseBinary $SuiteZip 'ylmcl-server-suite.exe' $SuiteCertificateSHA256
Get-FileHash -LiteralPath $LauncherZip,$SuiteZip -Algorithm SHA256
