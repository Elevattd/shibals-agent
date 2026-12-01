/** Un valor que se lee una vez y se sigue en vivo: Tauri en la app, un fake en los tests. */
export type LiveSource<T> = {
  /** Pide el valor actual. */
  readonly current: () => Promise<T>;
  /** Escucha cada cambio; devuelve la función para dejar de escuchar. */
  readonly subscribe: (onChange: (value: T) => void) => Promise<() => void>;
};
