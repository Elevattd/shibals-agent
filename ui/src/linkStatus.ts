import type { LiveSource } from './liveSource';

/** Estado de la vinculación, como lo manda `app/src/link_view.rs`. */
export type LinkState =
  'off' | 'requesting-code' | 'waiting-confirmation' | 'connecting' | 'connected' | 'disconnected';

/** La vinculación de esta PC con el server. */
export type LinkStatus = {
  readonly state: LinkState;
  /** El código para confirmar en la web; solo con `waiting-confirmation`. */
  readonly userCode: string | null;
  /** El nombre con que esta PC se presenta. */
  readonly deviceName: string;
};

/** De dónde sale el estado y qué se le puede pedir al agente. */
export type LinkStatusSource = LiveSource<LinkStatus> & {
  /** Abre en el navegador la página donde se confirma el código. */
  readonly openPairingPage: () => Promise<void>;
};
