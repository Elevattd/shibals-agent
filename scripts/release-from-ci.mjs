// Arma una versión del agente con el instalador que firmó SignPath en CI.
//
// Comprueba que el instalador tenga firma de Windows válida de SignPath Foundation, que sea la
// versión de package.json y que pese menos de 10 MB; lo firma con la clave del updater (que vive
// solo en esta PC) y deja en release/<versión>/ el .exe, el .sig y el latest.json, igual que
// `npm run release`. Se firma para el updater DESPUÉS de Authenticode: firmar cambia los bytes.
//
// Necesita, en el entorno de la terminal (NUNCA en un archivo del repo):
//   SHIBALS_SERVER_URL                  la misma con la que compiló CI (variable del repo)
//   TAURI_SIGNING_PRIVATE_KEY           la clave privada del updater (o la ruta al .key)
//   TAURI_SIGNING_PRIVATE_KEY_PASSWORD  su contraseña
//
// Uso: npm run release:from-ci -- <ruta al Shibals-Setup-x.y.z.exe bajado del workflow>
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import {
  ReleaseError,
  checkInstallerSize,
  checkUpdaterSigning,
  installerName,
  manifestText,
  matchingVersion,
  releaseNotes,
  serverUrl,
  updaterManifest,
} from './release-lib.mjs';

/** Editor que tiene que firmar el instalador (el certificado de SignPath para open source). */
export const EXPECTED_PUBLISHER = 'SignPath Foundation';

/**
 * Lo que Windows dice de un instalador.
 * @typedef {{ status: string, publisher: string | null, productVersion: string | null }} InstallerInfo
 */

/**
 * Corta si el instalador no tiene la firma de Windows esperada o es de otra versión.
 * @param {InstallerInfo} info lo que devolvió Get-AuthenticodeSignature y el recurso de versión
 * @param {string} version la de package.json
 */
export function checkInstaller(info, version) {
  if (info.status !== 'Valid') {
    throw new ReleaseError(`El instalador no tiene firma de Windows válida (${info.status}). ¿Es el que firmó SignPath?`);
  }
  if (info.publisher !== EXPECTED_PUBLISHER) {
    throw new ReleaseError(`El instalador está firmado por "${info.publisher}", no por "${EXPECTED_PUBLISHER}".`);
  }
  if (info.productVersion !== version) {
    throw new ReleaseError(`El instalador es la versión ${info.productVersion}, pero package.json dice ${version}.`);
  }
}

/**
 * Corta si la firma del updater no está atada a la versión (el agente la exige:
 * `requireSignedVersion`).
 * @param {string} signature el .sig (base64 del texto de minisign)
 * @param {string} version
 */
export function checkSignedVersion(signature, version) {
  const decoded = Buffer.from(signature.trim(), 'base64').toString('utf8');
  const trusted = /^trusted comment: (.*)$/m.exec(decoded)?.[1] ?? '';
  if (!trusted.split('\t').includes(`version:${version}`)) {
    throw new ReleaseError(`La firma del updater no dice version:${version} (el agente la rechazaría).`);
  }
}

/**
 * Valida el instalador firmado en CI, lo firma para el updater y arma release/<versión>/.
 * @param {object} options
 * @param {string} options.installer ruta al instalador bajado del workflow
 * @param {string} options.root raíz del repo
 * @param {Record<string, string | undefined>} options.env el entorno de la terminal
 * @param {(path: string) => InstallerInfo} options.inspectInstaller firma de Windows y versión
 * @param {(path: string, version: string) => void} options.signForUpdater deja `<path>.sig`
 * @param {Date} options.now fecha de publicación
 * @returns {{ version: string, name: string, out: string, size: number }}
 */
export function releaseFromCi({ installer, root, env, inspectInstaller, signForUpdater, now }) {
  const read = (path) => readFileSync(join(root, path), 'utf8');
  const version = matchingVersion(read('package.json'), read('Cargo.toml'));
  const server = serverUrl(env.SHIBALS_SERVER_URL);
  checkUpdaterSigning(read('app/tauri.conf.json'), env);

  if (!installer || !existsSync(installer)) {
    throw new ReleaseError(`No existe el instalador: ${installer ?? '(falta la ruta)'}. Uso: npm run release:from-ci -- <instalador>`);
  }
  const size = statSync(installer).size;
  checkInstallerSize(size);
  checkInstaller(inspectInstaller(installer), version);

  const name = installerName(version);
  const out = join(root, 'release', version);
  mkdirSync(out, { recursive: true });
  const published = join(out, name);
  copyFileSync(installer, published);
  signForUpdater(published, version);
  if (!existsSync(`${published}.sig`)) {
    throw new ReleaseError(`La firma del updater no dejó ${name}.sig.`);
  }
  const signature = readFileSync(`${published}.sig`, 'utf8');
  checkSignedVersion(signature, version);

  const manifest = updaterManifest({
    version,
    notes: releaseNotes(read('docs/es/CHANGELOG.md'), version),
    server,
    signature,
    pubDate: now,
  });
  writeFileSync(join(out, 'latest.json'), manifestText(manifest));
  return { version, name, out, size };
}

/** Script de PowerShell que describe el instalador (la ruta llega por el entorno, sin comillas). */
const INSPECT_SCRIPT = `
$ErrorActionPreference = 'Stop'
$path = $env:SHIBALS_INSPECT_PATH
$signature = Get-AuthenticodeSignature -LiteralPath $path
$publisher = $null
if ($signature.SignerCertificate) {
  $publisher = $signature.SignerCertificate.GetNameInfo([System.Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false)
}
[pscustomobject]@{
  status = [string]$signature.Status
  publisher = $publisher
  productVersion = (Get-Item -LiteralPath $path).VersionInfo.ProductVersion
} | ConvertTo-Json -Compress
`;

/** @type {(path: string) => InstallerInfo} */
function inspectWithWindows(path) {
  const result = spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', INSPECT_SCRIPT], {
    encoding: 'utf8',
    env: { ...process.env, SHIBALS_INSPECT_PATH: path },
  });
  if (result.status !== 0) {
    throw new ReleaseError(`No pude leer la firma de Windows del instalador: ${result.stderr.trim()}`);
  }
  return JSON.parse(result.stdout);
}

/** @type {(path: string, version: string) => void} */
function signWithTauri(path, version) {
  if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$/.test(version)) {
    throw new ReleaseError(`Versión con forma rara: ${version}.`);
  }
  const result = spawnSync(`npx tauri signer sign --app-version ${version} "${path}"`, {
    stdio: 'inherit',
    shell: true,
  });
  if (result.status !== 0) throw new ReleaseError('tauri signer sign falló (ver arriba).');
}

function main() {
  const root = fileURLToPath(new URL('../', import.meta.url));
  const raw = process.argv[2];
  const { version, name, out, size } = releaseFromCi({
    installer: raw === undefined ? undefined : resolve(raw),
    root,
    env: process.env,
    inspectInstaller: inspectWithWindows,
    signForUpdater: signWithTauri,
    now: new Date(),
  });
  console.log(`\n✔ release/${version}/: ${name} (${(size / 1024 / 1024).toFixed(2)} MB, firmado por ${EXPECTED_PUBLISHER}), ${name}.sig y latest.json`);
  console.log(`  ${out}`);
  console.log('  Para publicarla: $env:DOWNLOADS_DIR = "<carpeta del server>" ; npm run release:upload');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    main();
  } catch (error) {
    if (!(error instanceof ReleaseError)) throw error;
    console.error(`\n✖ ${error.message}\n`);
    process.exit(1);
  }
}
