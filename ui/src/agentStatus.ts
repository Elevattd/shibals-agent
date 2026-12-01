import type { LiveSource } from './liveSource';

/** Modo del agente, como lo manda `app/src/status_view.rs`. */
export type AgentMode = 'waiting' | 'attentive' | 'asleep';

/** Estado del agente: su modo y la fase del cliente con el nombre del LCU (o `null`). */
export type AgentStatus = {
  readonly mode: AgentMode;
  readonly phase: string | null;
};

/** De dónde sale el estado: Tauri en la app, un fake en los tests. */
export type AgentStatusSource = LiveSource<AgentStatus>;

/** Texto de cada modo. */
export const MODE_LABELS: Readonly<Record<AgentMode, string>> = {
  waiting: 'Esperando el cliente de LoL',
  attentive: 'Conectado al cliente',
  asleep: 'En partida (dormido)',
};
