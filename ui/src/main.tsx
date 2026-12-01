import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { DiagnosticsWindow } from './DiagnosticsWindow';
import { PairingWindow } from './PairingWindow';
import { createTauriAgentStatusSource } from './tauriAgentStatusSource';
import { createTauriLinkStatusSource } from './tauriLinkStatusSource';
import './styles.css';

/** Etiqueta de la ventana de vinculación (`app/src/pairing_window.rs`). */
const PAIRING_LABEL = 'pairing';

const root = document.getElementById('root');
if (root) {
  const tauri = window.__TAURI__;
  // Las dos ventanas cargan la misma página: se elige qué mostrar por la etiqueta de la ventana.
  const isPairing = tauri.window.getCurrentWindow().label === PAIRING_LABEL;
  createRoot(root).render(
    <StrictMode>
      {isPairing ? (
        <PairingWindow source={createTauriLinkStatusSource(tauri)} />
      ) : (
        <DiagnosticsWindow source={createTauriAgentStatusSource(tauri)} />
      )}
    </StrictMode>,
  );
}
