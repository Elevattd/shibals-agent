import { MODE_LABELS, type AgentStatus, type AgentStatusSource } from './agentStatus';
import { useLive, type Loaded } from './useLive';

/** Props de la ventana de diagnóstico. */
type DiagnosticsWindowProps = {
  readonly source: AgentStatusSource;
};

/**
 * Ventana de diagnóstico: el modo del agente y la fase del cliente, en vivo.
 *
 * @param props las props
 * @param props.source de dónde sale el estado
 * @returns la ventana
 */
export function DiagnosticsWindow({ source }: DiagnosticsWindowProps) {
  const loaded = useLive(source);
  return (
    <main className="diagnostics">
      <h1>Shibals — diagnóstico</h1>
      <StatusBody loaded={loaded} />
    </main>
  );
}

/**
 * Cuerpo según lo cargado: skeleton, error o los datos.
 *
 * @param props lo cargado
 * @param props.loaded estado de la carga
 * @returns el cuerpo
 */
function StatusBody({ loaded }: { readonly loaded: Loaded<AgentStatus> }) {
  if (loaded.kind === 'loading') {
    return <StatusSkeleton />;
  }
  if (loaded.kind === 'failed') {
    return <p role="alert">No se pudo leer el estado del agente.</p>;
  }
  const { mode, phase } = loaded.value;
  return (
    <dl className="status">
      <dt>Estado</dt>
      <dd>
        <span className={`dot dot-${mode}`} aria-hidden="true" />
        {MODE_LABELS[mode]}
      </dd>
      <dt>Fase</dt>
      <dd>{phase ?? '—'}</dd>
    </dl>
  );
}

/**
 * Skeleton con la forma de la lista de estado.
 *
 * @returns el skeleton
 */
function StatusSkeleton() {
  return (
    <dl className="status" aria-busy="true" aria-label="Cargando el estado">
      <dt>Estado</dt>
      <dd>
        <span className="skeleton" />
      </dd>
      <dt>Fase</dt>
      <dd>
        <span className="skeleton" />
      </dd>
    </dl>
  );
}
