<#
.SYNOPSIS
    Entre pasada y pasada del workflow de firma: separa lo que falta mandar a SignPath.

.DESCRIPTION
    Después de cada empaquetado, signpath-sign.ps1 dejó en <Directory>\unsigned\ todo lo que no
    tenía versión firmada. El instalador siempre está (es nuevo en cada pasada) y se firma aparte,
    al final, así que se descarta. Lo demás se mueve a <Directory>\round-<Round>\ para subirlo, y
    unsigned\ queda vacía para la pasada siguiente.

    Escribe en $env:GITHUB_OUTPUT `count` (cuántos binarios hay para firmar) y `path` (la carpeta).

.PARAMETER Directory
    La carpeta de trabajo de signpath-sign.ps1 (SHIBALS_SIGN_DIR).

.PARAMETER Installer
    El instalador que armó la pasada.

.PARAMETER Round
    Número de pasada (1, 2, 3…).
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $Directory,

    [Parameter(Mandatory)]
    [string] $Installer,

    [Parameter(Mandatory)]
    [ValidateRange(1, 9)]
    [int] $Round
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$unsigned = Join-Path $Directory 'unsigned'
$hash = (Get-FileHash -LiteralPath $Installer -Algorithm SHA256).Hash.ToLowerInvariant()
Remove-Item -LiteralPath (Join-Path $unsigned "$hash.exe") -ErrorAction SilentlyContinue

$pending = @(Get-ChildItem -LiteralPath $unsigned -File -ErrorAction SilentlyContinue)
$target = Join-Path $Directory "round-$Round"
if ($pending.Count -gt 0) {
    New-Item -ItemType Directory -Force -Path $target | Out-Null
    $pending | Move-Item -Destination $target
}

Write-Output "Pasada ${Round}: $($pending.Count) binarios para firmar"
$pending | ForEach-Object { Write-Output "  $($_.Name)" }
if ($env:GITHUB_OUTPUT) {
    "count=$($pending.Count)" | Out-File -FilePath $env:GITHUB_OUTPUT -Append -Encoding utf8
    "path=$target" | Out-File -FilePath $env:GITHUB_OUTPUT -Append -Encoding utf8
}
