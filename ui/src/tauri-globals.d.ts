/**
 * La parte de la API global de Tauri (`withGlobalTauri` en `app/tauri.conf.json`) que usa la
 * `ui/`. Así no hace falta `@tauri-apps/api` para dos funciones.
 */
type TauriGlobal = {
  readonly core: {
    readonly invoke: <T>(command: string, args?: Readonly<Record<string, unknown>>) => Promise<T>;
  };
  readonly window: {
    readonly getCurrentWindow: () => { readonly label: string };
  };
  readonly event: {
    readonly listen: <T>(
      event: string,
      handler: (event: { readonly payload: T }) => void,
    ) => Promise<() => void>;
  };
};

interface Window {
  readonly __TAURI__: TauriGlobal;
}
