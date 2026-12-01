import type { LinkStatus, LinkStatusSource } from './linkStatus';

/** Comando de Tauri que devuelve el estado (`app/src/link_view.rs`). */
const STATUS_COMMAND = 'link_status';

/** Comando de Tauri que abre la página donde se confirma el código. */
const OPEN_PAGE_COMMAND = 'open_pairing_page';

/** Evento de Tauri con cada cambio de la vinculación. */
const STATUS_EVENT = 'link-status';

/**
 * La vinculación desde Tauri: el comando para leerla, el evento para seguirla y el comando para
 * abrir la web (la dirección nunca pasa por la ventana: la tiene Rust).
 *
 * @param tauri la API global de Tauri
 * @returns la fuente de la vinculación
 */
export function createTauriLinkStatusSource(tauri: TauriGlobal): LinkStatusSource {
  return {
    current: () => tauri.core.invoke<LinkStatus>(STATUS_COMMAND),
    subscribe: (onChange) =>
      tauri.event.listen<LinkStatus>(STATUS_EVENT, (event) => {
        onChange(event.payload);
      }),
    openPairingPage: () => tauri.core.invoke<undefined>(OPEN_PAGE_COMMAND),
  };
}
