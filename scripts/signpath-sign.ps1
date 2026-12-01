<#
.SYNOPSIS
    El signCommand de Tauri en CI: pone la versión firmada de un binario, o lo junta
    para mandarlo a firmar.

.DESCRIPTION
    SignPath Foundation solo firma artifacts que subió el workflow de GitHub (verificación de
    origen), así que este script no habla con SignPath. Tauri lo llama por cada binario que quiere
    firmar (el .exe del agente, los plugins de NSIS, el desinstalador y el instalador) y él:

    - Si en <Directory>\signed\ está la versión firmada de un archivo con ese mismo hash, lo
      reemplaza por ella.
    - Si no, lo copia a <Directory>\unsigned\<sha256>.exe|.dll y lo deja como está. Esa carpeta es
      la que el workflow sube y manda a SignPath en un zip.

    Funciona porque compilar dos veces lo mismo da los mismos bytes. El workflow repite el
    empaquetado hasta que no queda nada por juntar: el desinstalador lleva adentro los plugins,
    así que cambia (y se junta) recién cuando ellos ya están firmados. Si algo no se reemplaza, el
    paso de verificación del workflow corta: todo lo de adentro tiene que estar firmado.

.PARAMETER Path
    El archivo que pasa Tauri (%1).

.PARAMETER Directory
    Carpeta de trabajo, con unsigned\ y signed\ adentro. Por defecto, $env:SHIBALS_SIGN_DIR
    (Tauri no expande variables en los argumentos del signCommand, así la config queda fija).
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $Path,

    [string] $Directory = $env:SHIBALS_SIGN_DIR
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

<#
    Nombre con el que se guarda un archivo: su hash, y .dll o .exe. Todo lo que firma Tauri es un
    PE; el desinstalador llega como un temporal de NSIS (.tmp) y Authenticode y SignPath eligen el
    formato por la extensión.
#>
function Get-SigningName {
    param([Parameter(Mandatory)] [string] $File)
    $hash = (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant()
    $extension = if ([System.IO.Path]::GetExtension($File) -ieq '.dll') { '.dll' } else { '.exe' }
    return "$hash$extension"
}

if ([string]::IsNullOrWhiteSpace($Directory)) {
    throw 'Falta la carpeta de trabajo (SHIBALS_SIGN_DIR).'
}
if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
    throw "No existe el archivo a firmar: $Path"
}

$name = Get-SigningName -File $Path
$leaf = Split-Path -Leaf $Path
$signed = Join-Path (Join-Path $Directory 'signed') $name

if (Test-Path -LiteralPath $signed -PathType Leaf) {
    Copy-Item -LiteralPath $signed -Destination $Path -Force
    Write-Output "signpath-sign: firmado $leaf ($name)"
    return
}

$unsigned = Join-Path $Directory 'unsigned'
New-Item -ItemType Directory -Force -Path $unsigned | Out-Null
Copy-Item -LiteralPath $Path -Destination (Join-Path $unsigned $name) -Force
Write-Output "signpath-sign: para firmar $leaf ($name)"
