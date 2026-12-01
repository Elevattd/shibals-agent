// Arma una versión del agente: el instalador firmado, su firma y el latest.json del
// updater, en release/<versión>/. No sube nada: eso es `npm run release:upload`.
//
// El instalador no tiene firma de Windows (SmartScreen avisa y Smart App Control lo bloquea):
// a los amigos el agente les llega por la Microsoft Store (`npm run msix`). Esto queda para
// quien lo instale a mano y para el updater de esas instalaciones.
//
// Necesita, en el entorno de la terminal (NUNCA en un archivo del repo):
//   SHIBALS_SERVER_URL                  https://… del server (queda fija dentro del agente)
//   TAURI_SIGNING_PRIVATE_KEY           la clave privada (o la ruta al archivo .key)
//   TAURI_SIGNING_PRIVATE_KEY_PASSWORD  su contraseña
// y la clave pública en app/tauri.conf.json (plugins.updater.pubkey).
//
// Uso: npm run release
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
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

const ROOT = new URL('../', import.meta.url);

/** Corta con un mensaje claro, sin traza. */
function fail(message) {
  console.error(`\n✖ ${message}\n`);
  process.exit(1);
}

const read = (path) => readFileSync(new URL(path, ROOT), 'utf8');

function main() {
  const current = matchingVersion(read('package.json'), read('Cargo.toml'));
  const server = serverUrl(process.env.SHIBALS_SERVER_URL);
  checkUpdaterSigning(read('app/tauri.conf.json'), process.env);

  console.log(`Armando Shibals ${current} para ${server}…`);
  const build = spawnSync('npx tauri build', {
    cwd: ROOT,
    stdio: 'inherit',
    shell: true,
    env: { ...process.env, SHIBALS_SERVER_URL: server },
  });
  if (build.status !== 0) fail('tauri build falló (ver arriba).');

  const bundle = new URL(`target/release/bundle/nsis/Shibals_${current}_x64-setup.exe`, ROOT);
  if (!existsSync(bundle) || !existsSync(new URL(`${bundle.href}.sig`))) {
    fail(`No encontré el instalador o su firma en ${bundle.pathname}.`);
  }
  const size = statSync(bundle).size;
  checkInstallerSize(size);

  const name = installerName(current);
  const out = new URL(`release/${current}/`, ROOT);
  mkdirSync(out, { recursive: true });
  copyFileSync(bundle, new URL(name, out));
  copyFileSync(new URL(`${bundle.href}.sig`), new URL(`${name}.sig`, out));
  const manifest = updaterManifest({
    version: current,
    notes: releaseNotes(read('docs/es/CHANGELOG.md'), current),
    server,
    signature: readFileSync(new URL(`${bundle.href}.sig`), 'utf8'),
    pubDate: new Date(),
  });
  writeFileSync(new URL('latest.json', out), manifestText(manifest));
  console.log(`\n✔ release/${current}/: ${name} (${(size / 1024 / 1024).toFixed(2)} MB), ${name}.sig y latest.json`);
  console.log('  Para publicarla: $env:DOWNLOADS_DIR = "<carpeta del server>" ; npm run release:upload');
}

try {
  main();
} catch (error) {
  if (error instanceof ReleaseError) fail(error.message);
  throw error;
}
