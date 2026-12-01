// Arma el paquete MSIX del agente para la Microsoft Store en target/msix/. No lo firma: la Store
// lo firma al publicarlo (y ese certificado es el que ven Windows, SmartScreen y Smart App
// Control). No sube nada: el paquete se sube a mano en Partner Center.
//
// Necesita, en el entorno de la terminal:
//   SHIBALS_SERVER_URL                    https://… del server (queda fija dentro del agente)
//   SHIBALS_MSIX_IDENTITY_NAME            Partner Center → Identidad del producto → Package/Identity/Name
//   SHIBALS_MSIX_PUBLISHER                … → Package/Identity/Publisher (CN=…)
//   SHIBALS_MSIX_PUBLISHER_DISPLAY_NAME   … → Package/Properties/PublisherDisplayName
// Sin las tres SHIBALS_MSIX_*, arma un paquete de prueba local (identidad "Shibals.Dev"), que se
// instala con: Add-AppxPackage -Path <paquete> -AllowUnsigned
//
// Usa makeappx.exe del SDK de Windows (viene con las Build Tools de Visual Studio).
// Uso: npm run msix
import { spawnSync } from 'node:child_process';
import { copyFileSync, cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { packageFileName, packageIdentity, msixVersion, newestSdk, renderManifest } from './msix-lib.mjs';
import { ReleaseError, matchingVersion, serverUrl } from './release-lib.mjs';

const ROOT = fileURLToPath(new URL('../', import.meta.url));
const OUT = join(ROOT, 'target', 'msix');
const LAYOUT = join(OUT, 'layout');
const EXE = join(ROOT, 'target', 'release', 'shibals-agent.exe');

/** Corta con un mensaje claro, sin traza. */
function fail(message) {
  console.error(`\n✖ ${message}\n`);
  process.exit(1);
}

const read = (path) => readFileSync(join(ROOT, path), 'utf8');

/** makeappx.exe del SDK de Windows más nuevo (x64). */
function makeappx() {
  const bin = join(process.env['ProgramFiles(x86)'] ?? 'C:\\Program Files (x86)', 'Windows Kits', '10', 'bin');
  const sdk = existsSync(bin) ? newestSdk(readdirSync(bin)) : null;
  const tool = sdk === null ? null : join(bin, sdk, 'x64', 'makeappx.exe');
  if (tool === null || !existsSync(tool)) {
    throw new ReleaseError('No está makeappx.exe: instalá el SDK de Windows (viene con las Build Tools de Visual Studio).');
  }
  return tool;
}

/** Corre un comando y corta si falla. */
function run(command, args) {
  const result = spawnSync(command, args, { cwd: ROOT, stdio: 'inherit' });
  if (result.status !== 0) fail(`${command} falló (ver arriba).`);
}

/** Compila el agente sin instalador (npx necesita la shell en Windows). */
function buildAgent(server) {
  const result = spawnSync('npx tauri build --no-bundle', {
    cwd: ROOT,
    stdio: 'inherit',
    shell: true,
    env: { ...process.env, SHIBALS_SERVER_URL: server },
  });
  if (result.status !== 0) fail('tauri build falló (ver arriba).');
}

function main() {
  const current = matchingVersion(read('package.json'), read('Cargo.toml'));
  const version = msixVersion(current);
  const server = serverUrl(process.env.SHIBALS_SERVER_URL);
  const identity = packageIdentity(process.env);
  const tool = makeappx();
  const manifest = renderManifest(read('app/msix/AppxManifest.xml'), { version, identity });

  console.log(`Armando el paquete de Shibals ${version} para ${server}…`);
  buildAgent(server);

  rmSync(OUT, { recursive: true, force: true });
  mkdirSync(LAYOUT, { recursive: true });
  copyFileSync(EXE, join(LAYOUT, 'shibals-agent.exe'));
  cpSync(join(ROOT, 'app', 'msix', 'Assets'), join(LAYOUT, 'Assets'), { recursive: true });
  writeFileSync(join(LAYOUT, 'AppxManifest.xml'), manifest);

  const file = join(OUT, packageFileName(version, identity.source));
  run(tool, ['pack', '/o', '/h', 'SHA256', '/d', LAYOUT, '/p', file]);

  const megabytes = (statSync(file).size / 1024 / 1024).toFixed(1);
  console.log(`\n✔ ${file} (${megabytes} MB)`);
  if (identity.source === 'dev') {
    console.log('  Paquete de PRUEBA (sin las variables SHIBALS_MSIX_*): no sirve para la Store.');
    console.log(`  Instalarlo en esta PC: Add-AppxPackage -Path "${file}" -AllowUnsigned`);
  } else {
    console.log('  Subilo en Partner Center → la app → Envío → Paquetes.');
  }
}

try {
  main();
} catch (error) {
  if (error instanceof ReleaseError) fail(error.message);
  throw error;
}
