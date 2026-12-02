# Packs a built run-pooltool.exe with assets/ for Windows.
# Usage: packaging/package.ps1 -Version <v> -Binary <exe> -OutDir <dir>
# Output: <OutDir>/pooltool_RUST-<version>-windows.zip
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][string]$OutDir
)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$root = Split-Path $here -Parent
$name = "pooltool_RUST-$Version-windows"
$stage = Join-Path ([System.IO.Path]::GetTempPath()) ([System.IO.Path]::GetRandomFileName())
$top = Join-Path $stage $name
New-Item -ItemType Directory -Force $top | Out-Null
New-Item -ItemType Directory -Force $OutDir | Out-Null
try {
    Copy-Item $Binary (Join-Path $top 'run-pooltool.exe')
    Copy-Item (Join-Path $root 'assets') (Join-Path $top 'assets') -Recurse
    foreach ($f in 'LICENSE', 'NOTICE', 'README.md') { Copy-Item (Join-Path $root $f) $top }
    Copy-Item (Join-Path $here 'FIRST_START.txt') $top
    $zip = Join-Path (Resolve-Path $OutDir) "$name.zip"
    if (Test-Path $zip) { Remove-Item $zip }
    Compress-Archive -Path $top -DestinationPath $zip -CompressionLevel Optimal
    Write-Output $zip
} finally {
    Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
}
