import { useState } from 'react';
import type { LinkStatus, LinkStatusSource } from './linkStatus';
import { useLive, type Loaded } from './useLive';

/** Props de la ventana de vinculación. */
type PairingWindowProps = {
  readonly source: LinkStatusSource;
};

/**
 * Ventana de vinculación: el código grande para confirmar en la web y el botón para abrirla.
 *
 * @param props las props
 * @param props.source de dónde sale el estado de la vinculación
 * @returns la ventana
 */
export function PairingWindow({ source }: PairingWindowProps) {
  const loaded = useLive(source);
  return (
    <main className="pairing">
      <h1>Vincular esta PC</h1>
      <PairingBody loaded={loaded} source={source} />
    </main>
  );
}

/**
 * Cuerpo según lo cargado: skeleton, error o el estado de la vinculación.
 *
 * @param props lo cargado
 * @param props.loaded estado de la carga
 * @param props.source la fuente, para abrir la web
 * @returns el cuerpo
 */
function PairingBody({
  loaded,
  source,
}: {
  readonly loaded: Loaded<LinkStatus>;
  readonly source: LinkStatusSource;
}) {
  if (loaded.kind === 'loading') {
    return <CodeSkeleton />;
  }
  if (loaded.kind === 'failed') {
    return <p role="alert">No se pudo leer el estado de la vinculación.</p>;
  }
  const { state, userCode, deviceName } = loaded.value;
  switch (state) {
    case 'waiting-confirmation':
      return <CodeCard userCode={userCode} deviceName={deviceName} source={source} />;
    case 'requesting-code':
      return <CodeSkeleton />;
    case 'connecting':
      return <p className="note">Conectando con el server…</p>;
    case 'connected':
      return (
        <p className="note">
          Vinculada a <strong>{deviceName}</strong>. Ya podés cerrar esta ventana.
        </p>
      );
    case 'disconnected':
      return <p className="note">Sin conexión con el server. Se reintenta solo.</p>;
    case 'off':
      return (
        <p role="alert">
          El agente no tiene una dirección de server válida. Revisá la variable SHIBALS_SERVER_URL.
        </p>
      );
  }
}

/**
 * El código y qué hacer con él.
 *
 * @param props las props
 * @param props.userCode el código a confirmar
 * @param props.deviceName el nombre con que se presenta la PC
 * @param props.source la fuente, para abrir la web
 * @returns la tarjeta del código
 */
function CodeCard({
  userCode,
  deviceName,
  source,
}: {
  readonly userCode: string | null;
  readonly deviceName: string;
  readonly source: LinkStatusSource;
}) {
  const [failed, setFailed] = useState(false);
  const open = () => {
    setFailed(false);
    source.openPairingPage().catch(() => {
      setFailed(true);
    });
  };
  return (
    <section className="code-card">
      <p className="note">Confirmá este código en la web con tu cuenta:</p>
      <p className="code" aria-label="Código de vinculación">
        {userCode ?? '—'}
      </p>
      <button type="button" onClick={open}>
        Abrir en el navegador
      </button>
      {failed ? <p role="alert">No se pudo abrir el navegador. Entrá a /vincular a mano.</p> : null}
      <p className="hint">
        Vas a ver «¿Vincular la PC {deviceName}?». El código vence a los 10 minutos: si pasa, se
        pide otro solo.
      </p>
    </section>
  );
}

/**
 * Skeleton con la forma del código mientras se lo pide.
 *
 * @returns el skeleton
 */
function CodeSkeleton() {
  return (
    <section className="code-card" aria-busy="true" aria-label="Pidiendo un código">
      <span className="skeleton skeleton-code" />
      <span className="skeleton skeleton-button" />
    </section>
  );
}
