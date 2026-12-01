import type { AgentStatus, AgentStatusSource } from './agentStatus';

/** Comando de Tauri que devuelve el estado (`app/src/status_view.rs`). */
const STATUS_COMMAND = 'agent_status';

/** Evento de Tauri con cada cambio de estado. */
const STATUS_EVENT = 'agent-status';

/**
 * El estado del agente desde Tauri: el comando para leerlo y el evento para seguirlo.
 *
 * @param tauri la API global de Tauri
 * @returns la fuente del estado
 */
export function createTauriAgentStatusSource(tauri: TauriGlobal): AgentStatusSource {
  return {
    current: () => tauri.core.invoke<AgentStatus>(STATUS_COMMAND),
    subscribe: (onChange) =>
      tauri.event.listen<AgentStatus>(STATUS_EVENT, (event) => {
        onChange(event.payload);
      }),
  };
}
