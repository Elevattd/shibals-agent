// Lo común de armar el paquete MSIX de la Microsoft Store: la versión de cuatro partes, la
// identidad del paquete y el manifiesto completo. Funciones puras: reciben texto y el entorno, y
// cortan con un ReleaseError, que el script muestra.
import { ReleaseError } from './release-lib.mjs';

/** Nombre visible de la app (menú Inicio, Administrador de tareas): el que se reservó en la Store. */
export const DISPLAY_NAME = 'Shibals Lobby';

/**
 * Identidad para probar en esta PC, sin cuenta de la Store. El OID del editor marca el paquete
 * como "sin firmar a propósito": Windows lo instala con `Add-AppxPackage -AllowUnsigned`. La
 * Store rechaza esta identidad: para subirlo hacen falta las variables SHIBALS_MSIX_*.
 */
export const DEV_IDENTITY = Object.freeze({
  name: 'Shibals.Dev',
  publisher: 'CN=Shibals Dev, OID.2.25.311729368913984317654407730594956997722=1',
  publisherDisplayName: 'Shibals (prueba local)',
  source: 'dev',
});

/** Valores de la identidad: los de Partner Center → Identidad del producto. */
const IDENTITY_VARS = Object.freeze({
  name: 'SHIBALS_MSIX_IDENTITY_NAME',
  publisher: 'SHIBALS_MSIX_PUBLISHER',
  publisherDisplayName: 'SHIBALS_MSIX_PUBLISHER_DISPLAY_NAME',
});

/**
 * La versión de un paquete MSIX: cuatro números de 0 a 65535. La cuarta tiene que ser 0 para la
 * Store (la reserva para sí).
 * @param {string} version versión de package.json (`0.1.0`)
 * @returns {string} `0.1.0.0`
 */
export function msixVersion(version) {
  const match = /^(\d+)\.(\d+)\.(\d+)$/.exec(version);
  if (match === null) {
    throw new ReleaseError(`La versión ${version} no sirve para la Store: tiene que ser x.y.z, sin sufijos.`);
  }
  const parts = match.slice(1).map(Number);
  if (parts.some((part) => part > 65535)) {
    throw new ReleaseError(`La versión ${version} no sirve para la Store: cada número llega hasta 65535.`);
  }
  return `${parts.join('.')}.0`;
}

/**
 * La identidad del paquete: las tres variables SHIBALS_MSIX_* (todas o ninguna). Sin ninguna, la
 * de prueba local.
 * @param {Record<string, string | undefined>} env el entorno de la terminal
 * @returns {{ name: string, publisher: string, publisherDisplayName: string, source: 'store' | 'dev' }}
 */
export function packageIdentity(env) {
  const values = Object.fromEntries(
    Object.entries(IDENTITY_VARS).map(([key, variable]) => [key, env[variable]?.trim() ?? '']),
  );
  const missing = Object.entries(IDENTITY_VARS).filter(([key]) => values[key] === '');
  if (missing.length === Object.keys(IDENTITY_VARS).length) return DEV_IDENTITY;
  if (missing.length > 0) {
    throw new ReleaseError(`Faltan ${missing.map(([, variable]) => variable).join(', ')} (van las tres juntas).`);
  }
  if (!/^[A-Za-z0-9.-]{3,50}$/.test(values.name)) {
    throw new ReleaseError('SHIBALS_MSIX_IDENTITY_NAME no parece el "Package/Identity/Name" de Partner Center.');
  }
  if (!/^CN=[^<>"&]+$/.test(values.publisher)) {
    throw new ReleaseError('SHIBALS_MSIX_PUBLISHER tiene que ser el "Package/Identity/Publisher" (CN=…).');
  }
  return { ...values, source: 'store' };
}

/** @param {string} text @returns {string} el texto listo para un atributo o nodo XML */
function xmlEscape(text) {
  return text
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&apos;');
}

/**
 * El manifiesto con los `{{...}}` completos.
 * @param {string} template texto de app/msix/AppxManifest.xml
 * @param {{ version: string, identity: ReturnType<typeof packageIdentity> }} values
 * @returns {string}
 */
export function renderManifest(template, { version, identity }) {
  const fields = {
    IDENTITY_NAME: identity.name,
    PUBLISHER: identity.publisher,
    PUBLISHER_DISPLAY_NAME: identity.publisherDisplayName,
    VERSION: version,
    DISPLAY_NAME: DISPLAY_NAME,
  };
  const text = template.replaceAll(/\{\{([A-Z_]+)\}\}/g, (whole, key) =>
    key in fields ? xmlEscape(fields[key]) : whole,
  );
  const left = /\{\{[A-Z_]+\}\}/.exec(text.replaceAll(/<!--[\s\S]*?-->/g, ''));
  if (left !== null) throw new ReleaseError(`El manifiesto tiene un campo sin completar: ${left[0]}.`);
  return text;
}

/**
 * Nombre del paquete: el de la Store lleva la versión; el de prueba, además, `-dev` para no
 * subirlo por error.
 * @param {string} version versión de cuatro partes
 * @param {'store' | 'dev'} source
 * @returns {string}
 */
export function packageFileName(version, source) {
  return source === 'store' ? `Shibals_${version}_x64.msix` : `Shibals_${version}_x64-dev.msix`;
}

/**
 * La carpeta del SDK de Windows más nueva que tiene la herramienta (`10.0.26100.0`, …).
 * @param {string[]} versions carpetas de `Windows Kits\10\bin`
 * @returns {string | null}
 */
export function newestSdk(versions) {
  const numeric = versions.filter((name) => /^10\.0\.\d+\.\d+$/.test(name));
  const key = (name) => name.split('.').map(Number);
  numeric.sort((a, b) => {
    const [x, y] = [key(a), key(b)];
    return x.map((part, i) => part - y[i]).find((diff) => diff !== 0) ?? 0;
  });
  return numeric.at(-1) ?? null;
}
