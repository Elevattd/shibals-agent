//! HTTPS + Basic al LCU. Privado del crate: afuera solo se ven los métodos con nombre de
//! `LcuAdapter` (lista blanca), nunca un `request(method, path)`.

use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HOST, HeaderValue};
use hyper::{Method, Request, Response};
use hyper_util::rt::TokioIo;
use rustls::ClientConfig;
use tokio::time::timeout;

use shibals_domain::recommended_runes::RecommendationKey;

use crate::error::LcuAdapterError;
use crate::riot_tls;

/// Tope de una respuesta del LCU. La fase mide unos bytes; las
/// respuestas grandes (champ select) no pasan de unas decenas de KB.
const MAX_RESPONSE_BYTES: usize = 262_144;

/// Tope de un pedido entero, de conectar a leer la respuesta.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// La IP del LCU. El `Host` tiene que llevar además el puerto: sin él, el LCU contesta 403
/// (confirmado con el cliente real).
const LCU_HOST: &str = "127.0.0.1";

/// Cliente HTTP de una sesión con el LCU. Abre una conexión por pedido: son pocos (uno al
/// conectar, uno al despertar, uno al entrar a la cola, uno por aceptar o rechazar y, en la champ
/// select, los de cada turno y cada comando, y unos pocos por hechizos y runas) y así no quedan conexiones ni timers vivos en
/// reposo.
pub struct LcuHttpClient {
    port: u16,
    authorization: HeaderValue,
    tls: Arc<ClientConfig>,
}

impl LcuHttpClient {
    /// Cliente para el LCU en este puerto, con este `Authorization`.
    pub const fn new(port: u16, authorization: HeaderValue, tls: Arc<ClientConfig>) -> Self {
        Self {
            port,
            authorization,
            tls,
        }
    }

    /// `GET` a una ruta fija del LCU; devuelve el cuerpo si la respuesta es 2xx.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuAdapterError`] de conexión, estado o cuerpo.
    pub async fn get(&self, path: &'static str) -> Result<Bytes, LcuAdapterError> {
        self.send(Method::GET, path, None).await
    }

    /// `POST` sin cuerpo a una ruta fija del LCU (aceptar o rechazar); devuelve el
    /// cuerpo si la respuesta es 2xx (suele ser `204` sin cuerpo).
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuAdapterError`] de conexión, estado o cuerpo.
    pub async fn post(&self, path: &'static str) -> Result<Bytes, LcuAdapterError> {
        self.send(Method::POST, path, None).await
    }

    /// `DELETE` a una ruta fija del LCU (salir del lobby o cancelar la búsqueda).
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuAdapterError`] de conexión, estado o cuerpo.
    pub async fn delete(&self, path: &'static str) -> Result<Bytes, LcuAdapterError> {
        self.send(Method::DELETE, path, None).await
    }

    /// `PATCH` con un cuerpo JSON a la ruta de una acción de la champ select (marcar o confirmar
    /// un campeón). La ruta la arma el adaptador con el id numérico de la acción, nunca
    /// con texto de afuera.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuAdapterError`] de conexión, estado o cuerpo.
    pub async fn patch_action(
        &self,
        path: &ActionPath,
        json: Bytes,
    ) -> Result<Bytes, LcuAdapterError> {
        self.send(Method::PATCH, path.as_str(), Some(json)).await
    }

    /// Pedido con un cuerpo JSON a una ruta fija del LCU (hechizos, runas y el lobby).
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuAdapterError`] de conexión, estado o cuerpo.
    pub async fn send_json(
        &self,
        method: Method,
        path: &'static str,
        json: Bytes,
    ) -> Result<Bytes, LcuAdapterError> {
        self.send(method, path, Some(json)).await
    }

    /// `PUT` con un cuerpo JSON a una página de runas (la "Shibals").
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuAdapterError`] de conexión, estado o cuerpo.
    pub async fn put_rune_page(
        &self,
        path: &RunePagePath,
        json: Bytes,
    ) -> Result<Bytes, LcuAdapterError> {
        self.send(Method::PUT, path.as_str(), Some(json)).await
    }

    /// `GET` a las runas recomendadas de un campeón. La ruta la arma el adaptador con
    /// números y nombres fijos, nunca con texto de afuera.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuAdapterError`] de conexión, estado o cuerpo.
    pub async fn get_recommended(
        &self,
        path: &RecommendedPagesPath,
    ) -> Result<Bytes, LcuAdapterError> {
        self.send(Method::GET, path.as_str(), None).await
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        json: Option<Bytes>,
    ) -> Result<Bytes, LcuAdapterError> {
        timeout(REQUEST_TIMEOUT, self.exchange(method, path, json))
            .await
            .map_err(|_| LcuAdapterError::Timeout)?
    }

    async fn exchange(
        &self,
        method: Method,
        path: &str,
        json: Option<Bytes>,
    ) -> Result<Bytes, LcuAdapterError> {
        let stream = riot_tls::connect(self.port, Arc::clone(&self.tls)).await?;
        let (mut sender, connection) =
            hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, host_header(self.port))
            .header(ACCEPT, "application/json")
            .header(AUTHORIZATION, self.authorization.clone());
        if json.is_some() {
            builder = builder.header(CONTENT_TYPE, "application/json");
        }
        let request = builder.body(Full::new(json.unwrap_or_default()))?;
        // El pedido y la conexión avanzan juntos; al terminar el pedido se suelta `sender` y la
        // conexión se cierra sola.
        let exchange = async move {
            let response = sender.send_request(request).await?;
            read_body(response).await
        };
        let (result, closed) = tokio::join!(exchange, connection);
        if let Err(error) = closed {
            tracing::debug!(%error, "la conexión HTTP con el LCU terminó con error");
        }
        result
    }
}

/// El `Host` que espera el LCU: IP y puerto.
fn host_header(port: u16) -> String {
    format!("{LCU_HOST}:{port}")
}

async fn read_body(response: Response<Incoming>) -> Result<Bytes, LcuAdapterError> {
    let status = response.status();
    if !status.is_success() {
        return Err(LcuAdapterError::Status(status));
    }
    let collected = Limited::new(response.into_body(), MAX_RESPONSE_BYTES)
        .collect()
        .await
        .map_err(|_| LcuAdapterError::Body)?;
    Ok(collected.to_bytes())
}

/// Ruta de una acción de la champ select (`/lol-champ-select/v1/session/actions/{id}`). Solo se
/// arma con un id numérico: no se puede meter otra ruta del LCU.
pub struct ActionPath(String);

impl ActionPath {
    /// La acción.
    #[must_use]
    pub fn action(action_id: u32) -> Self {
        Self(format!("/lol-champ-select/v1/session/actions/{action_id}"))
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

/// Ruta de una página de runas (`/lol-perks/v1/pages/{id}`). Solo se arma con un id
/// numérico: no se puede meter otra ruta del LCU.
pub struct RunePagePath(String);

impl RunePagePath {
    /// La página.
    #[must_use]
    pub fn page(page_id: u64) -> Self {
        Self(format!("/lol-perks/v1/pages/{page_id}"))
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

/// Ruta de las runas recomendadas
/// (`/lol-perks/v1/recommended-pages/champion/{id}/position/{POSICIÓN}/map/{id}`). Solo
/// se arma con el id del campeón, una posición fija y el id del mapa: no se puede meter otra ruta
/// del LCU.
pub struct RecommendedPagesPath(String);

impl RecommendedPagesPath {
    /// La ruta para esa combinación.
    #[must_use]
    pub fn of(key: RecommendationKey) -> Self {
        Self(format!(
            "/lol-perks/v1/recommended-pages/champion/{}/position/{}/map/{}",
            key.champion.get(),
            key.position_segment(),
            key.map.get()
        ))
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use shibals_domain::champ_select::Position;
    use shibals_domain::champion_id::ChampionId;
    use shibals_domain::recommended_runes::{MapId, RecommendationKey};

    use super::{ActionPath, RecommendedPagesPath, RunePagePath, host_header};

    #[test]
    fn la_ruta_de_las_recomendadas_lleva_la_posicion_en_mayusculas() {
        let key = RecommendationKey {
            champion: ChampionId::from_lcu(80).unwrap(),
            position: Some(Position::Top),
            map: MapId::SUMMONERS_RIFT,
        };

        assert_eq!(
            RecommendedPagesPath::of(key).as_str(),
            "/lol-perks/v1/recommended-pages/champion/80/position/TOP/map/11"
        );
    }

    #[test]
    fn el_host_lleva_el_puerto() {
        assert_eq!(host_header(54321), "127.0.0.1:54321");
    }

    #[test]
    fn la_ruta_de_una_accion_solo_lleva_su_id() {
        assert_eq!(
            ActionPath::action(7).as_str(),
            "/lol-champ-select/v1/session/actions/7"
        );
    }

    #[test]
    fn la_ruta_de_una_pagina_de_runas_solo_lleva_su_id() {
        assert_eq!(
            RunePagePath::page(1_640_678_317).as_str(),
            "/lol-perks/v1/pages/1640678317"
        );
    }
}
