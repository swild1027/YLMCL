[CmdletBinding()]param([Parameter(Mandatory)][int]$OwnerPid,[Parameter(Mandatory)][string]$File)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot native-ui.ps1)
$app=Get-Process -Id $OwnerPid
Complete-OwnedChooser 'Java 实机参照' $File
