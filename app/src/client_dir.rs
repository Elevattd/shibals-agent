//! Encontrar la carpeta del cliente: la de Riot si se conoce; si no, el respaldo por procesos.

use std::path::PathBuf;
use std::time::Duration;

use shibals_lcu::install_dir::find_install_dir;
use shibals_win::process_probe::find_process_dir;

/// Proceso de la interfaz del cliente; su `.exe` está en la carpeta del `lockfile`.
const CLIENT_PROCESS: &str = "LeagueClientUx.exe";

/// Cada cuánto se busca el proceso cuando no se conoce la carpeta. Es el único
/// timer de reposo, y solo existe si Riot no dejó anotada la instalación.
const PROBE_INTERVAL: Duration = Duration::from_secs(10);

/// La carpeta de instalación. Si no se conoce, espera a que el cliente esté abierto.
pub async fn locate() -> PathBuf {
    if let Some(dir) = find_install_dir() {
        tracing::info!(dir = %dir.display(), "carpeta de LoL encontrada");
        return dir;
    }
    tracing::warn!("no se encontró la carpeta de LoL: se busca el proceso cada 10 s");
    loop {
        match find_process_dir(CLIENT_PROCESS) {
            Ok(Some(dir)) => {
                tracing::info!(dir = %dir.display(), "carpeta de LoL encontrada por el proceso");
                return dir;
            }
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "no se pudo buscar el proceso del cliente"),
        }
        tokio::time::sleep(PROBE_INTERVAL).await;
    }
}
