<#
.SYNOPSIS
    Comprueba que el instalador y todo lo que lleva adentro tenga firma de Windows válida.

.DESCRIPTION
    Corta (exit 1) si el instalador, o cualquier .exe o .dll que 7-Zip saque de él (el agente, el
    desinstalador si aparece, los plugins de NSIS), no tiene una firma Authenticode `Valid` del
    editor esperado. Necesita 7z en el PATH (viene en windows-latest).

.PARAMETER Installer
    El instalador firmado.

.PARAMETER Publisher
    El nombre común (CN) del certificado esperado. Por defecto, SignPath Foundation.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $Installer,

    [string] $Publisher = 'SignPath Foundation'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

<# "Valid, <editor>" o el motivo por el que no lo es. #>
function Test-Signature {
    param([Parameter(Mandatory)] [string] $File)
    $signature = Get-AuthenticodeSignature -LiteralPath $File
    if ($signature.Status -ne 'Valid') {
        return "sin firma válida ($($signature.Status))"
    }
    $name = $signature.SignerCertificate.GetNameInfo(
        [System.Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false)
    if ($name -ne $Publisher) {
        return "firmado por '$name', no por '$Publisher'"
    }
    return $null
}

$extracted = Join-Path ([System.IO.Path]::GetTempPath()) "shibals-verify-$([guid]::NewGuid())"
& 7z x $Installer "-o$extracted" -y | Out-Null
if ($LASTEXITCODE -ne 0) {
    throw "7z no pudo abrir el instalador ($LASTEXITCODE)."
}

$files = @(Get-Item -LiteralPath $Installer) +
    @(Get-ChildItem -LiteralPath $extracted -Recurse -File -Include '*.exe', '*.dll')
$failures = 0
foreach ($file in $files) {
    $relative = $file.FullName.Replace($extracted, '')
    $problem = Test-Signature -File $file.FullName
    if ($null -eq $problem) {
        Write-Output "✔ $relative"
    }
    else {
        Write-Output "✖ ${relative}: $problem"
        $failures++
    }
}
Remove-Item -LiteralPath $extracted -Recurse -Force

if (-not ($files | Where-Object Name -eq 'shibals-agent.exe')) {
    Write-Output '✖ el instalador no tiene shibals-agent.exe adentro'
    $failures++
}
if ($failures -gt 0) {
    Write-Output "$failures binarios sin la firma esperada."
    exit 1
}
Write-Output "Todo firmado por $Publisher ($($files.Count) binarios)."
