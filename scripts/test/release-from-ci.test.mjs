import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, truncateSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, it } from 'node:test';
import { ReleaseError } from '../release-lib.mjs';
import { checkSignedVersion, releaseFromCi } from '../release-from-ci.mjs';

/** Un .sig como el de `tauri signer sign --app-version`. */
const signature = (trusted) =>
  Buffer.from(
    `untrusted comment: signature from tauri secret key\nRUQ=\ntrusted comment: ${trusted}\nc2ln\n`,
  ).toString('base64');

const VALID = { status: 'Valid', publisher: 'SignPath Foundation', productVersion: '0.2.0' };
const ENV = { SHIBALS_SERVER_URL: 'https://shibals.example.com', TAURI_SIGNING_PRIVATE_KEY: 'clave' };

let root;
let installer;

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'shibals-release-'));
  mkdirSync(join(root, 'app'));
  mkdirSync(join(root, 'docs', 'es'), { recursive: true });
  writeFileSync(join(root, 'package.json'), '{"version":"0.2.0"}');
  writeFileSync(join(root, 'Cargo.toml'), '[workspace.package]\nversion = "0.2.0"\n');
  writeFileSync(join(root, 'app', 'tauri.conf.json'), '{"plugins":{"updater":{"pubkey":"pub"}}}');
  writeFileSync(join(root, 'docs', 'es', 'CHANGELOG.md'), '## [Sin publicar]\n\n- Firmado.\n');
  installer = join(root, 'Shibals-Setup-0.2.0.exe');
  writeFileSync(installer, 'MZ instalador');
});

afterEach(() => rmSync(root, { recursive: true, force: true }));

/** Corre releaseFromCi con fakes; `signed` es lo que escribe la firma del updater. */
function run({ info = VALID, env = ENV, signed = signature('timestamp:1\tfile:x.exe\tversion:0.2.0') } = {}) {
  const calls = [];
  const result = releaseFromCi({
    installer,
    root,
    env,
    inspectInstaller: () => info,
    signForUpdater: (path, version) => {
      calls.push({ path, version });
      writeFileSync(`${path}.sig`, signed);
    },
    now: new Date('2026-12-01T10:00:00.000Z'),
  });
  return { result, calls };
}

describe('releaseFromCi', () => {
  it('arma release/<versión>/ con el instalador, su .sig y el latest.json', () => {
    const { result, calls } = run();
    const out = join(root, 'release', '0.2.0');
    assert.equal(result.out, out);
    assert.deepEqual(calls, [{ path: join(out, 'Shibals-Setup-0.2.0.exe'), version: '0.2.0' }]);
    assert.equal(readFileSync(join(out, 'Shibals-Setup-0.2.0.exe'), 'utf8'), 'MZ instalador');
    const manifest = JSON.parse(readFileSync(join(out, 'latest.json'), 'utf8'));
    assert.deepEqual(manifest, {
      version: '0.2.0',
      notes: '- Firmado.',
      pub_date: '2026-12-01T10:00:00.000Z',
      platforms: {
        'windows-x86_64': {
          url: 'https://shibals.example.com/api/agent/updates/files/Shibals-Setup-0.2.0.exe',
          signature: signature('timestamp:1\tfile:x.exe\tversion:0.2.0'),
        },
      },
    });
  });

  it('corta si el instalador no tiene firma de Windows', () => {
    assert.throws(() => run({ info: { ...VALID, status: 'NotSigned', publisher: null } }), /firma de Windows válida/);
  });

  it('corta si lo firmó otro editor', () => {
    assert.throws(() => run({ info: { ...VALID, publisher: 'Otro' } }), /firmado por "Otro"/);
  });

  it('corta si la versión del instalador no coincide con package.json', () => {
    assert.throws(() => run({ info: { ...VALID, productVersion: '0.1.0' } }), /versión 0\.1\.0/);
  });

  it('corta si el instalador pesa 10 MB o más', () => {
    truncateSync(installer, 10 * 1024 * 1024);
    assert.throws(() => run(), /tope es 10 MB/);
  });

  it('corta si falta la clave del updater, antes de tocar nada', () => {
    assert.throws(() => run({ env: { SHIBALS_SERVER_URL: ENV.SHIBALS_SERVER_URL } }), ReleaseError);
  });

  it('corta si la firma del updater no está atada a la versión', () => {
    assert.throws(() => run({ signed: signature('timestamp:1\tfile:x.exe') }), /version:0\.2\.0/);
  });

  it('corta si no existe el instalador', () => {
    installer = join(root, 'no-esta.exe');
    assert.throws(() => run(), /No existe el instalador/);
  });
});

describe('checkSignedVersion', () => {
  it('no confunde 0.2.0 con 0.2.01', () => {
    assert.throws(() => checkSignedVersion(signature('version:0.2.01'), '0.2.0'), ReleaseError);
    assert.doesNotThrow(() => checkSignedVersion(signature('timestamp:1\tversion:0.2.0'), '0.2.0'));
  });
});
