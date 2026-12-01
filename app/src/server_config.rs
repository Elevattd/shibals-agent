//! De dónde sale la dirección del server.
//!
//! En orden: la variable de entorno `SHIBALS_SERVER_URL` (para probar), la que se fijó al
//! compilar con la misma variable (la del instalador) y, si no hay ninguna, el server
//! local de desarrollo. `http://` solo se acepta para esta misma PC (ver `ServerEndpoint`).

use shibals_link::server_url::{ServerEndpoint, ServerUrlError};

/// Variable de entorno con la dirección del server.
const SERVER_URL_VAR: &str = "SHIBALS_SERVER_URL";

/// El server de desarrollo (`npm run start:dev` en `shibals-server`).
const DEV_SERVER_URL: &str = "http://localhost:8100";

/// La dirección fijada al compilar, o la del server de desarrollo.
const BUILT_IN_URL: &str = match option_env!("SHIBALS_SERVER_URL") {
    Some(url) => url,
    None => DEV_SERVER_URL,
};

/// La dirección del server de esta ejecución.
///
/// # Errors
///
/// [`ServerUrlError`] si la dirección no sirve (por ejemplo, `http://` hacia internet).
pub fn resolve() -> Result<ServerEndpoint, ServerUrlError> {
    let from_env = std::env::var(SERVER_URL_VAR).ok();
    ServerEndpoint::parse(from_env.as_deref().unwrap_or(BUILT_IN_URL))
}

#[cfg(test)]
mod tests {
    use shibals_link::server_url::ServerEndpoint;

    use super::{BUILT_IN_URL, DEV_SERVER_URL};

    #[test]
    fn la_direccion_de_desarrollo_es_valida() {
        assert!(ServerEndpoint::parse(DEV_SERVER_URL).is_ok());
    }

    #[test]
    fn la_direccion_incorporada_es_valida() {
        assert!(ServerEndpoint::parse(BUILT_IN_URL).is_ok());
    }
}
