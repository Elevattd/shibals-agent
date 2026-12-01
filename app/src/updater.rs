//! Actualizaciones firmadas: busca una versión nueva en el server, la baja, verifica
//! la firma y la instala sola, fuera de partida.
//!
//! **Solo con el instalador.** Instalado desde la Microsoft Store (paquete MSIX), lo actualiza la
//! Store: el agente no busca ni instala nada (la carpeta del paquete es de solo lectura y la
//! Store no deja que una app se actualice por otro lado).
//!
//! Corre en el hilo del agente, al lado del vigilante y del canal (no suma hilos). Las reglas de
//! cuándo (nunca en modo dormido; instalar solo con el cliente cerrado, sin lobby o en el lobby)
//! son de [`update_policy`]. Además:
//!
//! - Pregunta solo con la PC **vinculada y conectada**: el feed pide el token de la PC.
//! - **La firma la verifica el plugin de Tauri** con la clave pública de `tauri.conf.json`; una
//!   actualización sin firma válida, o firmada para otra versión, se rechaza y queda en el log.
//! - **El instalador se baja solo del mismo server** que el feed: el token viaja en ese pedido, y
//!   un `latest.json` trucho no lo puede mandar a otro host.
//! - **Se baja recién cuando se puede instalar** y se instala en seguida: así nunca hay ~6 MB en
//!   memoria durante una partida. Si mientras bajaba se entró a la cola, se descarta y se espera.
//! - Instalar cierra el agente (el plugin hace `exit(0)`) y el instalador, en modo pasivo, lo
//!   vuelve a abrir. Antes, el agente sale del modo eficiencia: el instalador hereda su prioridad.

use std::time::Duration;

use shibals_core::link_supervisor::LinkStatus;
use shibals_core::ports::TokenVault;
use shibals_core::update_policy::{CHECK_EVERY, may_check, may_install};
use shibals_core::watch_client::AgentStatus;
use shibals_link::server_url::ServerEndpoint;
use shibals_win::dpapi_vault::DpapiVault;
use shibals_win::packaging::{self, Packaging};
use tauri::http::HeaderValue;
use tauri::http::header::AUTHORIZATION;
use tauri::{AppHandle, Url};
use tauri_plugin_updater::{Error as PluginError, Update, UpdaterExt};
use thiserror::Error;
use tokio::sync::watch;

use crate::{data_paths, server_config};

/// Ruta del feed en el server.
const FEED_PATH: &str = "/api/agent/updates/latest.json";

/// Tope de cada pedido (el feed, o bajar el instalador entero).
const REQUEST_TIMEOUT: Duration = Duration::from_mins(5);

/// Por qué no se pudo buscar o bajar una actualización.
#[derive(Debug, Error)]
enum UpdateError {
    /// El plugin falló (red, server o firma).
    #[error(transparent)]
    Plugin(#[from] PluginError),
    /// No se pudo leer el token de la PC.
    #[error("token de la PC: {0}")]
    Vault(String),
    /// El token no entra en un encabezado HTTP (no debería pasar: es ASCII visible).
    #[error("el token de la PC no es un encabezado válido")]
    Header,
    /// La URL del feed no es válida (no debería pasar: la arma `ServerEndpoint`).
    #[error("la dirección del feed no es válida")]
    FeedUrl,
    /// El `latest.json` manda a bajar el instalador de otro lado.
    #[error("el instalador no es de este server: {0}")]
    ForeignDownload(String),
}

/// Corre hasta que el agente termine. Instalado desde la Store, o si la dirección del server o
/// la carpeta de datos no sirven, lo registra y no busca actualizaciones.
pub async fn run(
    app: AppHandle,
    mut agent: watch::Receiver<AgentStatus>,
    mut link: watch::Receiver<Option<LinkStatus>>,
) {
    if packaging::current() == Packaging::Packaged {
        tracing::info!("instalado desde la Microsoft Store: las actualizaciones las hace la Store");
        return;
    }
    let Ok(endpoint) = server_config::resolve() else {
        tracing::warn!("sin dirección del server válida: no se buscan actualizaciones");
        return;
    };
    let Ok(vault_file) = data_paths::device_file() else {
        tracing::warn!("sin carpeta de datos: no se buscan actualizaciones");
        return;
    };
    let vault = DpapiVault::new(vault_file);
    loop {
        if link
            .wait_for(|status| matches!(status, Some(LinkStatus::Connected)))
            .await
            .is_err()
            || agent
                .wait_for(|status| may_check(status.mode))
                .await
                .is_err()
        {
            return;
        }
        match find_update(&app, &endpoint, &vault).await {
            Ok(Some(update)) => {
                if install_when_possible(&update, &mut agent).await.is_err() {
                    return;
                }
            }
            Ok(None) => tracing::info!("el agente está al día"),
            Err(error) => tracing::warn!(%error, "no se pudo buscar una actualización"),
        }
        tokio::time::sleep(CHECK_EVERY).await;
    }
}

/// Pregunta al server si hay una versión más nueva que esta.
async fn find_update(
    app: &AppHandle,
    endpoint: &ServerEndpoint,
    vault: &DpapiVault,
) -> Result<Option<Update>, UpdateError> {
    let Some(token) = vault
        .load()
        .map_err(|error| UpdateError::Vault(error.to_string()))?
    else {
        return Ok(None);
    };
    let mut authorization = HeaderValue::try_from(format!("Bearer {}", token.expose()))
        .map_err(|_| UpdateError::Header)?;
    authorization.set_sensitive(true);
    let feed = Url::parse(&endpoint.http_url(FEED_PATH)).map_err(|_| UpdateError::FeedUrl)?;
    let updater = app
        .updater_builder()
        .endpoints(vec![feed])?
        .header(AUTHORIZATION, authorization)?
        .timeout(REQUEST_TIMEOUT)
        .on_before_exit(before_installing)
        .build()?;
    match updater.check().await? {
        Some(update) if !endpoint.is_own_url(update.download_url.as_str()) => Err(
            UpdateError::ForeignDownload(update.download_url.to_string()),
        ),
        found => Ok(found),
    }
}

/// Espera a poder instalar, baja la versión (el plugin verifica la firma) y la instala. Si al
/// terminar de bajarla ya no se puede, la descarta y vuelve a esperar.
///
/// # Errors
///
/// Solo si se cerró la fuente de estado (el agente terminó).
async fn install_when_possible(
    update: &Update,
    agent: &mut watch::Receiver<AgentStatus>,
) -> Result<(), watch::error::RecvError> {
    let version = update.version.as_str();
    tracing::info!(
        version,
        "hay una versión nueva: se instala fuera de partida"
    );
    loop {
        agent.wait_for(may_install).await?;
        tracing::info!(version, "bajando la actualización");
        let bytes = match update.download(|_, _| {}, || {}).await {
            Ok(bytes) => bytes,
            Err(error) => {
                log_download_failure(version, &error);
                return Ok(());
            }
        };
        if !may_install(&agent.borrow()) {
            tracing::info!(version, "el cliente salió del lobby: se instala más tarde");
            continue;
        }
        tracing::info!(version, "firma válida: instalando");
        if let Err(error) = update.install(bytes) {
            tracing::error!(version, %error, "no se pudo abrir el instalador");
        }
        return Ok(());
    }
}

/// Justo antes de lanzar el instalador: sale del modo eficiencia, porque el instalador hereda la
/// prioridad del agente y con `IDLE` se trababa con la CPU ocupada (visto al probarlo).
fn before_installing() {
    if let Err(error) = shibals_win::efficiency_mode::leave_efficiency_mode() {
        tracing::warn!(%error, "no se pudo salir del modo eficiencia para instalar");
    }
    tracing::info!("el agente se cierra para instalar la actualización");
}

/// Una firma que no verifica es un intento de colar un instalador: se registra como error y la
/// versión no se vuelve a bajar hasta la próxima búsqueda. Un corte de red es solo un aviso.
fn log_download_failure(version: &str, error: &PluginError) {
    if is_signature_error(error) {
        tracing::error!(version, %error, "actualización rechazada: la firma no es válida");
    } else {
        tracing::warn!(version, %error, "no se pudo bajar la actualización");
    }
}

/// Si el error es de la verificación de la firma (no de la red).
const fn is_signature_error(error: &PluginError) -> bool {
    matches!(
        error,
        PluginError::Minisign(_)
            | PluginError::Base64(_)
            | PluginError::SignatureUtf8(_)
            | PluginError::SignedVersionMismatch { .. }
            | PluginError::MissingSignedVersion
    )
}
