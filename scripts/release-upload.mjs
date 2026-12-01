// Publica la versión armada por `npm run release`: copia el instalador, su firma y
// el latest.json a DOWNLOADS_DIR, la carpeta de donde los sirve shibals-server. El latest.json va
// último (escrito a un temporal y renombrado), así el feed nunca anuncia un instalador que
// todavía no está. Puede ser una carpeta local o una montada del server.
//
// Uso: $env:DOWNLOADS_DIR = "C:\ruta\a\downloads" ; npm run release:upload [versión]
import { copyFileSync, existsSync, mkdirSync, readFileSync, renameSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('../', import.meta.url));

function fail(message) {
  console.error(`\n✖ ${message}\n`);
  process.exit(1);
}

const version = process.argv[2] ?? JSON.parse(readFileSync(join(ROOT, 'package.json'), 'utf8')).version;
const source = join(ROOT, 'release', version);
const name = `Shibals-Setup-${version}.exe`;
const files = [name, `${name}.sig`, 'latest.json'];
for (const file of files) {
  if (!existsSync(join(source, file))) fail(`Falta release/${version}/${file}: corré antes npm run release.`);
}

const raw = process.env.DOWNLOADS_DIR?.trim();
if (!raw) fail('Falta DOWNLOADS_DIR (la carpeta de descargas del server).');
const target = resolve(raw);
mkdirSync(target, { recursive: true });

copyFileSync(join(source, name), join(target, name));
copyFileSync(join(source, `${name}.sig`), join(target, `${name}.sig`));
const temporary = join(target, 'latest.json.tmp');
copyFileSync(join(source, 'latest.json'), temporary);
renameSync(temporary, join(target, 'latest.json'));
console.log(`✔ Shibals ${version} publicada en ${target}`);
