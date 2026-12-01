import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  MAX_INSTALLER_BYTES,
  ReleaseError,
  checkInstallerSize,
  checkUpdaterSigning,
  installerName,
  manifestText,
  matchingVersion,
  releaseNotes,
  serverUrl,
  updaterManifest,
} from '../release-lib.mjs';

const cargo = (version) => `[workspace]\nmembers = []\n\n[workspace.package]\nversion = "${version}"\nedition = "2024"\n`;

describe('matchingVersion', () => {
  it('devuelve la versión si package.json y Cargo.toml coinciden', () => {
    assert.equal(matchingVersion('{"version":"0.2.0"}', cargo('0.2.0')), '0.2.0');
  });

  it('corta si no coinciden', () => {
    assert.throws(() => matchingVersion('{"version":"0.2.0"}', cargo('0.1.0')), ReleaseError);
  });
});

describe('serverUrl', () => {
  it('acepta https y le saca la barra final', () => {
    assert.equal(serverUrl(' https://shibals.example.com:8443/ '), 'https://shibals.example.com:8443');
  });

  it('acepta http solo con localhost', () => {
    assert.equal(serverUrl('http://localhost:8100'), 'http://localhost:8100');
    assert.throws(() => serverUrl('http://192.168.0.10:8100'), ReleaseError);
  });

  it('corta si falta o trae una ruta', () => {
    assert.throws(() => serverUrl(undefined), ReleaseError);
    assert.throws(() => serverUrl('https://shibals.example.com/api'), ReleaseError);
  });
});

describe('checkUpdaterSigning', () => {
  const conf = (pubkey) => JSON.stringify({ plugins: { updater: { pubkey } } });

  it('pide la clave pública y la privada', () => {
    assert.throws(() => checkUpdaterSigning(conf(''), { TAURI_SIGNING_PRIVATE_KEY: 'k' }), ReleaseError);
    assert.throws(() => checkUpdaterSigning(conf('pub'), {}), ReleaseError);
    assert.doesNotThrow(() => checkUpdaterSigning(conf('pub'), { TAURI_SIGNING_PRIVATE_KEY: 'k' }));
  });
});

describe('releaseNotes', () => {
  const changelog = '# Changelog\n\n## [Sin publicar]\n\n- Nuevo.\n\n## [0.1.0] - 2026-11-30\n\n- Primera.\n';

  it('usa la sección de la versión si existe', () => {
    assert.equal(releaseNotes(changelog, '0.1.0'), '- Primera.');
  });

  it('si no, usa la de Sin publicar', () => {
    assert.equal(releaseNotes(changelog, '0.2.0'), '- Nuevo.');
  });

  it('corta las notas largas', () => {
    const notes = releaseNotes(`## [Sin publicar]\n\n${'x'.repeat(5000)}\n`, '0.2.0');
    assert.equal(notes.length, 4000);
    assert.ok(notes.endsWith('…'));
  });
});

describe('checkInstallerSize', () => {
  it('corta desde los 10 MB', () => {
    assert.doesNotThrow(() => checkInstallerSize(MAX_INSTALLER_BYTES - 1));
    assert.throws(() => checkInstallerSize(MAX_INSTALLER_BYTES), ReleaseError);
  });
});

describe('updaterManifest', () => {
  it('arma el latest.json con la forma de siempre', () => {
    const manifest = updaterManifest({
      version: '0.1.0',
      notes: '- Primera.',
      server: 'https://shibals.example.com',
      signature: 'c2ln\n',
      pubDate: new Date('2026-12-01T10:00:00.000Z'),
    });
    assert.equal(
      manifestText(manifest),
      `${JSON.stringify(
        {
          version: '0.1.0',
          notes: '- Primera.',
          pub_date: '2026-12-01T10:00:00.000Z',
          platforms: {
            'windows-x86_64': {
              url: 'https://shibals.example.com/api/agent/updates/files/Shibals-Setup-0.1.0.exe',
              signature: 'c2ln',
            },
          },
        },
        null,
        2,
      )}\n`,
    );
    assert.equal(installerName('0.1.0'), 'Shibals-Setup-0.1.0.exe');
  });
});
