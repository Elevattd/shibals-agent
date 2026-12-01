import { useEffect, useState } from 'react';
import type { LiveSource } from './liveSource';

/** Lo que se sabe de un valor en vivo: cargando, leído o con error. */
export type Loaded<T> =
  | { readonly kind: 'loading' }
  | { readonly kind: 'ready'; readonly value: T }
  | { readonly kind: 'failed' };

/**
 * Lee un valor una vez y lo sigue en vivo. Se suscribe antes de leer para no perder un cambio;
 * si llega un evento antes que la lectura, gana el evento.
 *
 * @param source la fuente del valor
 * @returns lo cargado
 */
export function useLive<T>(source: LiveSource<T>): Loaded<T> {
  const [loaded, setLoaded] = useState<Loaded<T>>({ kind: 'loading' });
  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    const show = (value: T) => {
      if (active) setLoaded({ kind: 'ready', value });
    };
    void source.subscribe(show).then((unsubscribe) => {
      if (active) stop = unsubscribe;
      else unsubscribe();
    });
    source.current().then(
      (value) => {
        if (active)
          setLoaded((previous) =>
            previous.kind === 'ready' ? previous : { kind: 'ready', value },
          );
      },
      () => {
        if (active) setLoaded({ kind: 'failed' });
      },
    );
    return () => {
      active = false;
      stop?.();
    };
  }, [source]);
  return loaded;
}
