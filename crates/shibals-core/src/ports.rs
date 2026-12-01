//! Puertos del agente: lo que los casos de uso necesitan de afuera.
//!
//! Son `async fn` en traits sin `Send`: el runtime es `current_thread` y
//! se usan con genéricos, nunca como `dyn`.
#![allow(
    async_fn_in_trait,
    reason = "runtime de un solo hilo: los futuros no cruzan hilos"
)]

use std::time::{Duration, Instant};

use shibals_domain::agent_command::{CommandError, CommandReply, CommandRequest};
use shibals_domain::agent_settings::AutoAcceptSetting;
use shibals_domain::champ_select::{AllowedChampions, ChampSelect};
use shibals_domain::champion_id::ChampionId;
use shibals_domain::custom_lobby_template::CustomLobbyRequest;
use shibals_domain::device_token::DeviceToken;
use shibals_domain::friend_directory::{FriendList, Invitees};
use shibals_domain::game_phase::GamePhase;
use shibals_domain::lcu_credentials::LcuCredentials;
use shibals_domain::lcu_event::{LcuEvent, LcuTopic};
use shibals_domain::link_messages::{AgentMessage, ServerMessage};
use shibals_domain::lobby::Lobby;
use shibals_domain::my_action::ActionKind;
use shibals_domain::pairing::{PairingPoll, PairingTicket};
use shibals_domain::position::PositionPair;
use shibals_domain::queue_catalog::{QueueCatalog, QueueId};
use shibals_domain::recommended_runes::{MapId, RecommendationKey, RecommendedRunes};
use shibals_domain::rune_page::{RunePage, RunePageSlot, SummonerSpells};
use shibals_domain::skins::{MySkins, SkinId};
use thiserror::Error;

use crate::watch_client::AgentStatus;

/// Por qué falló una operación con el LCU. El detalle técnico lo registra el adaptador; acá
/// queda lo que le importa al caso de uso.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum LcuError {
    /// No hay sesión abierta con el LCU.
    #[error("no hay conexión con el LCU")]
    NotConnected,
    /// El LCU no contesta en su puerto (todavía arrancando o ya cerrado).
    #[error("el LCU no contesta")]
    Unreachable,
    /// El LCU rechazó la clave o el certificado no es de Riot.
    #[error("el LCU rechazó la conexión")]
    Rejected,
    /// El LCU contestó algo que no se esperaba (un parche cambió la API).
    #[error("el LCU contestó algo inesperado")]
    UnexpectedResponse,
    /// Se cortó el WebSocket de eventos.
    #[error("se cortó la conexión con el LCU")]
    Disconnected,
}

/// Cambio en el `lockfile` del cliente.
#[derive(Debug)]
pub enum LocatorEvent {
    /// El cliente se abrió (o cambió de sesión): estas son sus credenciales.
    Appeared(LcuCredentials),
    /// El cliente se cerró: el `lockfile` ya no está.
    Removed,
}

/// Avisa cuándo se abre y se cierra el cliente de LoL, sin polling.
pub trait LcuLocator {
    /// Espera el próximo cambio. La primera llamada informa el estado actual si el cliente ya
    /// estaba abierto. Devuelve `None` si el vigilante dejó de funcionar.
    async fn next_change(&mut self) -> Option<LocatorEvent>;
}

/// El LCU, con un método con nombre por acción: no existe un `request(method, path)` público
/// (lista blanca).
pub trait LcuPort {
    /// Abre la sesión con el LCU (el WebSocket de eventos) con estas credenciales.
    ///
    /// # Errors
    ///
    /// [`LcuError::Unreachable`] o [`LcuError::Rejected`] si no se pudo conectar.
    async fn connect(&mut self, credentials: &LcuCredentials) -> Result<(), LcuError>;

    /// Cierra la sesión, si había una. No falla.
    fn disconnect(&mut self);

    /// Se suscribe a un tema.
    ///
    /// # Errors
    ///
    /// [`LcuError::NotConnected`] sin sesión, o [`LcuError::Disconnected`] si se cortó.
    async fn subscribe(&mut self, topic: LcuTopic) -> Result<(), LcuError>;

    /// Se desuscribe de un tema.
    ///
    /// # Errors
    ///
    /// [`LcuError::NotConnected`] sin sesión, o [`LcuError::Disconnected`] si se cortó.
    async fn unsubscribe(&mut self, topic: LcuTopic) -> Result<(), LcuError>;

    /// Lee la fase actual del cliente.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o la respuesta no es una fase.
    async fn current_phase(&mut self) -> Result<GamePhase, LcuError>;

    /// Lee cuántos segundos lleva en cola. Se pide una vez al entrar a la cola.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o no hay búsqueda en curso.
    async fn queue_seconds(&mut self) -> Result<u32, LcuError>;

    /// Acepta la partida encontrada.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó (no hay ready check).
    async fn accept_ready_check(&mut self) -> Result<(), LcuError>;

    /// Rechaza la partida encontrada.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó (no hay ready check).
    async fn decline_ready_check(&mut self) -> Result<(), LcuError>;

    /// Lee la champ select en curso, sin la lista de permitidos. Se pide al entrar a
    /// la fase y al conectar en el medio; después llegan los eventos.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió. Sin selección en curso es `Ok(None)`.
    async fn champ_select(&mut self) -> Result<Option<ChampSelect>, LcuError>;

    /// Lee los campeones permitidos para un ban o un pick (`bannable-` o
    /// `pickable-champion-ids`).
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o la respuesta no es una lista de ids.
    async fn allowed_champions(&mut self, kind: ActionKind) -> Result<AllowedChampions, LcuError>;

    /// Marca un campeón en una acción de la champ select (hover). La acción la buscó
    /// el agente en la sesión: nunca llega de afuera.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó.
    async fn hover_champion(
        &mut self,
        action_id: u32,
        champion: ChampionId,
    ) -> Result<(), LcuError>;

    /// Confirma un campeón en una acción de la champ select (lock).
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó.
    async fn lock_champion(&mut self, action_id: u32, champion: ChampionId)
    -> Result<(), LcuError>;

    /// Pone los dos hechizos de invocador del jugador en la champ select.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó (fuera de la champ
    /// select, o un hechizo que no es del modo de juego).
    async fn set_summoner_spells(&mut self, spells: SummonerSpells) -> Result<(), LcuError>;

    /// Lee las páginas de runas del jugador.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o la respuesta no es una lista de páginas.
    async fn rune_pages(&mut self) -> Result<Vec<RunePageSlot>, LcuError>;

    /// Si hay lugar para crear otra página de runas.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o la respuesta no es el inventario.
    async fn can_add_rune_page(&mut self) -> Result<bool, LcuError>;

    /// Reescribe la página propia del agente y la deja como actual.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU rechazó la página.
    async fn update_rune_page(&mut self, page_id: u64, page: RunePage) -> Result<(), LcuError>;

    /// Crea la página propia del agente y la deja como actual. No existe un método
    /// para borrar páginas: el agente nunca borra una página del jugador.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU rechazó la página.
    async fn create_rune_page(&mut self, page: RunePage) -> Result<(), LcuError>;

    /// Lee las skins y chromas desbloqueados del campeón del jugador, del carrusel de la champ
    /// select. Se pide una vez por campeón confirmado.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o la respuesta no es el carrusel.
    async fn skin_carousel(&mut self) -> Result<MySkins, LcuError>;

    /// Elige una skin o un chroma en la champ select. El core ya validó que esté
    /// desbloqueado.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó.
    async fn select_skin(&mut self, skin: SkinId) -> Result<(), LcuError>;

    /// Lee el mapa de la partida (`map.id` de la sesión de la partida). La sesión de la
    /// champ select no lo trae: se pide una vez por selección.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o la respuesta no trae un mapa.
    async fn current_map(&mut self) -> Result<MapId, LcuError>;

    /// Lee las runas recomendadas por el cliente para un campeón, una posición y un mapa.
    /// Se pide una vez por combinación.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o la respuesta no es la lista esperada.
    async fn recommended_runes(
        &mut self,
        key: RecommendationKey,
    ) -> Result<RecommendedRunes, LcuError>;

    /// Lee las colas disponibles del cliente. Se pide una vez por sesión del cliente (la
    /// respuesta pesa ~155 KB).
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o la respuesta no es la lista de colas.
    async fn queues(&mut self) -> Result<QueueCatalog, LcuError>;

    /// Lee los amigos invitables (conectados en el cliente de LoL). Se pide solo cuando el
    /// celular los pide: el agente no escucha los eventos del chat.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o la respuesta no es la lista de amigos.
    async fn friends(&mut self) -> Result<FriendList, LcuError>;

    /// Lee el lobby actual. Se pide al entrar a la fase y al conectar en el medio; después
    /// llegan los eventos.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió. Sin lobby es `Ok(None)`.
    async fn lobby(&mut self) -> Result<Option<Lobby>, LcuError>;

    /// Crea el lobby de una cola. El core ya validó que esté entre las disponibles.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó.
    async fn create_lobby(&mut self, queue: QueueId) -> Result<(), LcuError>;

    /// Crea una partida personalizada con una plantilla fija.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó.
    async fn create_custom_lobby(&mut self, request: CustomLobbyRequest) -> Result<(), LcuError>;

    /// Elige las dos líneas del jugador en el lobby.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó.
    async fn set_positions(&mut self, positions: PositionPair) -> Result<(), LcuError>;

    /// Invita a estos jugadores al lobby. Los `summonerId` salen del mapa de amigos del agente.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó.
    async fn invite(&mut self, invitees: Invitees) -> Result<(), LcuError>;

    /// Empieza a buscar partida.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó.
    async fn start_matchmaking(&mut self) -> Result<(), LcuError>;

    /// Cancela la búsqueda.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó.
    async fn stop_matchmaking(&mut self) -> Result<(), LcuError>;

    /// Sale del lobby.
    ///
    /// # Errors
    ///
    /// Cualquier [`LcuError`] si el pedido no salió o el LCU lo rechazó.
    async fn leave_lobby(&mut self) -> Result<(), LcuError>;

    /// Espera el próximo evento de los temas suscriptos. Sin sesión, espera para siempre.
    ///
    /// # Errors
    ///
    /// [`LcuError::Disconnected`] si se cortó el WebSocket.
    async fn next_event(&mut self) -> Result<LcuEvent, LcuError>;
}

/// El reloj: para esperar entre reintentos y medir cuánto tarda cada evento.
pub trait Clock {
    /// Espera el tiempo pedido.
    async fn sleep(&self, duration: Duration);

    /// El instante actual, para medir duraciones.
    fn now(&self) -> Instant;
}

/// Lo que el agente le pide a Windows para gastar menos.
pub trait PowerControl {
    /// Recorta la memoria del proceso (al dormirse en partida). Si falla, lo registra.
    fn trim_memory(&self);
}

/// Por qué falló algo con el canal en vivo del server. El detalle técnico lo registra el
/// adaptador; acá queda lo que le importa al caso de uso.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum LinkError {
    /// El server rechazó el token (401): la PC ya no está vinculada.
    #[error("el server rechazó el token de la PC")]
    Unauthorized,
    /// El server cerró la conexión porque la PC se desvinculó (código 4401).
    #[error("la PC fue desvinculada desde la web")]
    Revoked,
    /// El server cerró la conexión porque la misma PC abrió otra (código 4409).
    #[error("la misma PC abrió otra conexión")]
    Replaced,
    /// No se pudo conectar (sin internet, server caído o en mantenimiento).
    #[error("no se pudo conectar con el server")]
    Unreachable,
    /// Se cortó una conexión que estaba abierta.
    #[error("se cortó la conexión con el server")]
    Disconnected,
}

impl LinkError {
    /// Si el error significa que la PC ya no está vinculada: hay que volver a pedir un código.
    #[must_use]
    pub const fn is_unlinked(self) -> bool {
        matches!(self, Self::Unauthorized | Self::Revoked)
    }
}

/// El WebSocket saliente con el server: una sola conexión a la vez.
pub trait ServerLink {
    /// Abre la conexión con este token.
    ///
    /// # Errors
    ///
    /// [`LinkError::Unauthorized`] si el server no reconoce el token, o
    /// [`LinkError::Unreachable`] si no se pudo conectar.
    async fn connect(&mut self, token: &DeviceToken) -> Result<(), LinkError>;

    /// Cierra la conexión, si había una. No falla.
    fn disconnect(&mut self);

    /// Manda un mensaje.
    ///
    /// # Errors
    ///
    /// [`LinkError::Disconnected`] si no hay conexión o se cortó.
    async fn send(&mut self, message: &AgentMessage) -> Result<(), LinkError>;

    /// Manda un ping de WebSocket (el latido: el server cuenta 150 s sin señales).
    ///
    /// # Errors
    ///
    /// [`LinkError::Disconnected`] si no hay conexión o se cortó.
    async fn ping(&mut self) -> Result<(), LinkError>;

    /// Espera el próximo mensaje que el agente entienda (los demás se descartan). Se puede
    /// cancelar sin perder nada.
    ///
    /// # Errors
    ///
    /// [`LinkError::Revoked`] o [`LinkError::Replaced`] si el server cerró con esos códigos, o
    /// [`LinkError::Disconnected`] si se cortó.
    async fn next_message(&mut self) -> Result<ServerMessage, LinkError>;
}

/// Por qué falló un pedido de la vinculación.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum PairingError {
    /// No se pudo llegar al server (o contestó mal: 5xx, límite de pedidos).
    #[error("no se pudo hablar con el server")]
    Unreachable,
    /// El server contestó algo que el agente no entiende (un cambio del contrato).
    #[error("el server contestó algo inesperado")]
    UnexpectedResponse,
}

/// El HTTP de la vinculación (`/api/agent/pairings`).
pub trait PairingApi {
    /// Pide un código para esta PC (paso 1 de la vinculación).
    ///
    /// # Errors
    ///
    /// [`PairingError`] si el server no contestó o contestó algo raro.
    async fn start(&mut self, device_name: &str) -> Result<PairingTicket, PairingError>;

    /// Pregunta si el dueño ya confirmó el código (paso 4).
    ///
    /// # Errors
    ///
    /// [`PairingError`] si el server no contestó o contestó algo raro.
    async fn poll(&mut self, ticket: &PairingTicket) -> Result<PairingPoll, PairingError>;
}

/// Por qué no se pudo leer o guardar el token.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum VaultError {
    /// El disco no dejó leer o escribir el archivo.
    #[error("no se pudo acceder al archivo del token")]
    Io,
    /// El archivo existe pero no se puede descifrar (otro usuario de Windows, o está dañado).
    #[error("el archivo del token no se puede descifrar")]
    Corrupt,
}

/// Dónde vive el token de la PC: cifrado con DPAPI, ligado al usuario de Windows.
pub trait TokenVault {
    /// Lee el token guardado; `None` si la PC todavía no está vinculada.
    ///
    /// # Errors
    ///
    /// [`VaultError`] si el archivo existe pero no se pudo leer o descifrar.
    fn load(&self) -> Result<Option<DeviceToken>, VaultError>;

    /// Guarda el token (reemplaza al anterior).
    ///
    /// # Errors
    ///
    /// [`VaultError::Io`] si no se pudo escribir.
    fn save(&self, token: &DeviceToken) -> Result<(), VaultError>;

    /// Borra el token. Que no exista no es un error.
    ///
    /// # Errors
    ///
    /// [`VaultError::Io`] si el archivo existe y no se pudo borrar.
    fn clear(&self) -> Result<(), VaultError>;
}

/// No se pudo abrir el navegador.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
#[error("no se pudo abrir el navegador")]
pub struct DesktopError;

/// Lo que el agente le pide al escritorio del usuario.
pub trait Desktop {
    /// Abre una página web en el navegador por defecto.
    ///
    /// # Errors
    ///
    /// [`DesktopError`] si Windows no pudo abrirla.
    fn open_url(&self, url: &str) -> Result<(), DesktopError>;

    /// Si hay una ventana del agente abierta (alguien lo está mirando).
    fn window_is_open(&self) -> bool;
}

/// Los cambios de estado del agente, para que el canal los reporte.
pub trait StatusFeed {
    /// El estado más reciente.
    fn current(&self) -> AgentStatus;

    /// Espera el próximo cambio. `None` si el agente terminó. Se puede cancelar sin perder nada.
    async fn changed(&mut self) -> Option<AgentStatus>;
}

/// Lo que el canal con el server le pasa al vigilante del LCU.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayRequest {
    /// Un comando validado que necesita el cliente de LoL.
    Command(CommandRequest),
    /// La configuración de la cuenta que mandó el server.
    Settings(AutoAcceptSetting),
}

/// Del lado del canal con el server: pasa comandos y configuración al vigilante del LCU.
///
/// El vigilante es el dueño de la conexión con el cliente; acá vuelven sus respuestas. Los dos
/// lados corren en el mismo hilo y la cola de comandos es acotada.
pub trait LcuRelay {
    /// Encola un comando para el vigilante.
    ///
    /// # Errors
    ///
    /// [`CommandError::Busy`] si la cola está llena, o [`CommandError::ClientClosed`] si el
    /// vigilante ya no corre.
    fn submit(&mut self, request: CommandRequest) -> Result<(), CommandError>;

    /// Pasa la configuración de la cuenta. No se encola: la última gana.
    fn configure(&mut self, setting: AutoAcceptSetting);

    /// Espera la próxima respuesta de un comando. Si el vigilante ya no corre, espera para
    /// siempre. Se puede cancelar sin perder nada.
    async fn next_reply(&mut self) -> CommandReply;
}

/// Del lado del vigilante del LCU: recibe lo que pasa el canal con el server y le devuelve las
/// respuestas.
pub trait RelayInbox {
    /// Espera el próximo pedido. Si el canal ya no corre (por ejemplo, sin dirección de server),
    /// espera para siempre: el vigilante sigue solo. Se puede cancelar sin perder nada.
    async fn next_request(&mut self) -> RelayRequest;

    /// Devuelve la respuesta de un comando. Si el canal ya no la puede recibir, se descarta.
    fn reply(&mut self, reply: CommandReply);
}
