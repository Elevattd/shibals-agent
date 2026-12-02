import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';
import { DEV_IDENTITY, msixVersion, newestSdk, packageFileName, packageIdentity, renderManifest } from '../msix-lib.mjs';
import { ReleaseError } from '../release-lib.mjs';

const TEMPLATE = readFileSync(new URL('../../app/msix/AppxManifest.xml', import.meta.url), 'utf8');

const STORE_ENV = {
  SHIBALS_MSIX_IDENTITY_NAME: '12345Shibals.Shibals',
  SHIBALS_MSIX_PUBLISHER: 'CN=1A2B3C4D-0000-1111-2222-333344445555',
  SHIBALS_MSIX_PUBLISHER_DISPLAY_NAME: 'Shibals',
};

describe('msixVersion', () => {
  it('suma la cuarta parte en 0, que la Store se reserva', () => {
    assert.equal(msixVersion('0.1.0'), '0.1.0.0');
    assert.equal(msixVersion('1.20.300'), '1.20.300.0');
  });

  it('corta con sufijos o números de más de 16 bits', () => {
    assert.throws(() => msixVersion('0.1.0-beta.1'), ReleaseError);
    assert.throws(() => msixVersion('0.1'), ReleaseError);
    assert.throws(() => msixVersion('0.65536.0'), ReleaseError);
  });
});

describe('packageIdentity', () => {
  it('sin ninguna variable es la identidad de prueba local', () => {
    assert.equal(packageIdentity({}), DEV_IDENTITY);
  });

  it('con las tres es la de la Store', () => {
    assert.deepEqual(packageIdentity(STORE_ENV), {
      name: '12345Shibals.Shibals',
      publisher: 'CN=1A2B3C4D-0000-1111-2222-333344445555',
      publisherDisplayName: 'Shibals',
      source: 'store',
    });
  });

  it('corta si falta alguna de las tres', () => {
    const { SHIBALS_MSIX_PUBLISHER: _, ...partial } = STORE_ENV;
    assert.throws(() => packageIdentity(partial), /SHIBALS_MSIX_PUBLISHER/);
  });

  it('corta con un editor que no es CN=… o un nombre inválido', () => {
    assert.throws(() => packageIdentity({ ...STORE_ENV, SHIBALS_MSIX_PUBLISHER: 'Shibals' }), ReleaseError);
    assert.throws(() => packageIdentity({ ...STORE_ENV, SHIBALS_MSIX_IDENTITY_NAME: 'con espacios' }), ReleaseError);
  });
});

describe('renderManifest', () => {
  it('completa la identidad, la versión y el nombre en el manifiesto real', () => {
    const text = renderManifest(TEMPLATE, { version: '0.1.0.0', identity: packageIdentity(STORE_ENV) });

    assert.match(text, /Name="12345Shibals\.Shibals"/);
    assert.match(text, /Publisher="CN=1A2B3C4D-0000-1111-2222-333344445555"/);
    assert.match(text, /Version="0\.1\.0\.0"/);
    assert.match(text, /<DisplayName>Shibals Lobby<\/DisplayName>/);
    assert.match(text, /TaskId="ShibalsStartup"/);
    assert.doesNotMatch(text.replaceAll(/<!--[\s\S]*?-->/g, ''), /\{\{/);
  });

  it('escapa el XML de los valores', () => {
    const text = renderManifest(TEMPLATE, {
      version: '0.1.0.0',
      identity: { ...DEV_IDENTITY, publisherDisplayName: 'A & "B"' },
    });

    assert.match(text, /A &amp; &quot;B&quot;/);
  });

  it('corta si el manifiesto pide un campo que no existe', () => {
    assert.throws(
      () => renderManifest('<x a="{{OTRO}}" />', { version: '0.1.0.0', identity: DEV_IDENTITY }),
      /\{\{OTRO\}\}/,
    );
  });
});

describe('packageFileName', () => {
  it('el de prueba se distingue del de la Store', () => {
    assert.equal(packageFileName('0.1.0.0', 'store'), 'Shibals_0.1.0.0_x64.msix');
    assert.equal(packageFileName('0.1.0.0', 'dev'), 'Shibals_0.1.0.0_x64-dev.msix');
  });
});

describe('newestSdk', () => {
  it('elige la versión más nueva comparando número por número', () => {
    assert.equal(newestSdk(['10.0.19041.0', 'x64', '10.0.26100.0', '10.0.22621.0']), '10.0.26100.0');
  });

  it('sin SDK devuelve null', () => {
    assert.equal(newestSdk(['x64', 'x86']), null);
  });
});
