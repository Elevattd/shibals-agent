// Lo común de armar una versión del agente: la versión, la URL del server, las
// notas, el nombre del instalador y el latest.json del updater. Lo usan `npm run release` (todo
// en esta PC) y `npm run release:from-ci` (el instalador firmado por SignPath). Funciones puras:
// reciben el texto de los archivos y cortan con un ReleaseError, que el script muestra.

/** El instalador "pro" tiene que pesar menos de esto. */
export const MAX_INSTALLER_BYTES = 10 * 1024 * 1024;
/** Tope de las notas (el server rechaza un latest.json con más). */
export const MAX_NOTES_CHARS = 4000;
/** Ruta del feed de archivos en el server. */
export const FILES_PATH = '/api/agent/updates/files';

/** Un motivo para no armar la versión, con un mensaje para el usuario. */
export class ReleaseError extends Error {
  /** @param {string} message qué falta o qué no coincide. */
  constructor(message) {
    super(message);
    this.name = 'ReleaseError';
  }
}

/**
 * La versión, igual en package.json y en Cargo.toml (el `hello` y el updater la usan).
 * @param {string} packageJson texto de package.json
 * @param {string} cargoToml texto de Cargo.toml
 * @returns {string}
 */
export function matchingVersion(packageJson, cargoToml) {
  const fromPackage = JSON.parse(packageJson).version;
  const fromCargo = /\[workspace\.package\][^[]*?version = "([^"]+)"/s.exec(cargoToml)?.[1];
  if (fromPackage !== fromCargo) {
    throw new ReleaseError(
      `La versión de package.json (${fromPackage}) y la de Cargo.toml (${fromCargo}) no coinciden.`,
    );
  }
  return fromPackage;
}

/**
 * `https://host[:puerto]`, o `http://` solo para esta misma PC (igual que el agente).
 * @param {string | undefined} value SHIBALS_SERVER_URL
 * @returns {string}
 */
export function serverUrl(value) {
  const raw = value?.trim().replace(/\/$/, '');
  if (!raw) throw new ReleaseError('Falta SHIBALS_SERVER_URL (la dirección del server que queda fija en el agente).');
  const url = URL.canParse(raw) ? new URL(raw) : null;
  const local = ['localhost', '127.0.0.1', '[::1]'].includes(url?.hostname ?? '');
  if (url === null || url.origin !== raw || !(url.protocol === 'https:' || (url.protocol === 'http:' && local))) {
    throw new ReleaseError('SHIBALS_SERVER_URL tiene que ser https://host[:puerto] (http:// solo con localhost).');
  }
  return raw;
}

/**
 * Que la firma del updater se pueda hacer: clave pública en la config y privada en el entorno.
 * @param {string} tauriConf texto de app/tauri.conf.json
 * @param {Record<string, string | undefined>} env el entorno de la terminal
 */
export function checkUpdaterSigning(tauriConf, env) {
  const pubkey = JSON.parse(tauriConf).plugins?.updater?.pubkey ?? '';
  if (pubkey.trim() === '') {
    throw new ReleaseError('Falta la clave pública en app/tauri.conf.json (plugins.updater.pubkey). Ver el README.');
  }
  if (!env.TAURI_SIGNING_PRIVATE_KEY) {
    throw new ReleaseError('Falta TAURI_SIGNING_PRIVATE_KEY (y su contraseña) en esta terminal. Ver el README.');
  }
}

/**
 * Las notas de la versión: su sección del changelog, o la de "Sin publicar".
 * @param {string} changelog texto de docs/es/CHANGELOG.md
 * @param {string} version
 * @returns {string}
 */
export function releaseNotes(changelog, version) {
  const section = (title) =>
    new RegExp(`^## \\[${title.replace(/\./g, '\\.')}\\][^\\n]*\\n([\\s\\S]*?)(?=^## \\[|(?![\\s\\S]))`, 'm').exec(
      changelog,
    )?.[1];
  const notes = (section(version) ?? section('Sin publicar') ?? '').trim();
  return notes.length > MAX_NOTES_CHARS ? `${notes.slice(0, MAX_NOTES_CHARS - 1)}…` : notes;
}

/**
 * Nombre con el que se publica el instalador.
 * @param {string} version
 * @returns {string}
 */
export function installerName(version) {
  return `Shibals-Setup-${version}.exe`;
}

/**
 * Corta si el instalador no entra en el tope (10 MB).
 * @param {number} bytes tamaño del instalador
 */
export function checkInstallerSize(bytes) {
  if (bytes >= MAX_INSTALLER_BYTES) {
    throw new ReleaseError(`El instalador pesa ${(bytes / 1024 / 1024).toFixed(1)} MB: el tope es 10 MB.`);
  }
}

/**
 * El latest.json del updater de Tauri.
 * @param {{ version: string, notes: string, server: string, signature: string, pubDate: Date }} release
 * @returns {object}
 */
export function updaterManifest({ version, notes, server, signature, pubDate }) {
  return {
    version,
    notes,
    pub_date: pubDate.toISOString(),
    platforms: {
      'windows-x86_64': {
        url: `${server}${FILES_PATH}/${installerName(version)}`,
        signature: signature.trim(),
      },
    },
  };
}

/**
 * El latest.json como se escribe en disco.
 * @param {object} manifest lo que devuelve updaterManifest
 * @returns {string}
 */
export function manifestText(manifest) {
  return `${JSON.stringify(manifest, null, 2)}\n`;
}
