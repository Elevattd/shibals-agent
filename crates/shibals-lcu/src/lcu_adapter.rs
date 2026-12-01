//! Implementa `LcuPort` sobre el WebSocket y el HTTPS del LCU.

use std::sync::Arc;

use hyper::body::Bytes;
use hyper::{Method, StatusCode};
use rustls::ClientConfig;
use serde::{Deserialize, Serialize};
use shibals_core::ports::{LcuError, LcuPort};
use shibals_domain::champ_select::{AllowedChampions, ChampSelect};
use shibals_domain::champ_select_session::LcuSession;
use shibals_domain::champion_id::ChampionId;
use shibals_domain::custom_lobby_template::CustomLobbyRequest;
use shibals_domain::friend_directory::{FriendList, Invitees, parse_friends};
use shibals_domain::game_phase::GamePhase;
use shibals_domain::lcu_credentials::LcuCredentials;
use shibals_domain::lcu_event::{LcuEvent, LcuTopic};
use shibals_domain::lobby::{LcuLobby, Lobby};
use shibals_domain::my_action::ActionKind;
use shibals_domain::position::PositionPair;
use shibals_domain::queue_catalog::{QueueCatalog, QueueId};
use shibals_domain::ready_check::whole_seconds;
use shibals_domain::recommended_runes::{MapId, RecommendationKey, RecommendedRunes};
use shibals_domain::rune_page::{
    PERK_COUNT, RUNE_PAGE_NAME, RunePage, RunePageSlot, SummonerSpells,
};
use shibals_domain::skins::{MySkins, SkinId};

use crate::error::LcuAdapterError;
use crate::event_socket::EventSocket;
use crate::http_client::{ActionPath, LcuHttpClient, RecommendedPagesPath, RunePagePath};
use crate::{lcu_auth, riot_tls, wall_clock};

/// Fase del cliente.
const GAMEFLOW_PHASE_PATH: &str = "/lol-gameflow/v1/gameflow-phase";
/// Aceptar la partida encontrada.
const READY_CHECK_ACCEPT_PATH: &str = "/lol-matchmaking/v1/ready-check/accept";
/// Rechazar la partida encontrada.
const READY_CHECK_DECLINE_PATH: &str = "/lol-matchmaking/v1/ready-check/decline";
/// La búsqueda en curso: de ahí sale el tiempo en cola.
const MATCHMAKING_SEARCH_PATH: &str = "/lol-matchmaking/v1/search";
/// La sesión de la champ select; `404` fuera de la selección.
const CHAMP_SELECT_SESSION_PATH: &str = "/lol-champ-select/v1/session";
/// Campeones que el jugador puede elegir ahora.
const PICKABLE_CHAMPIONS_PATH: &str = "/lol-champ-select/v1/pickable-champion-ids";
/// Campeones que el jugador puede banear ahora.
const BANNABLE_CHAMPIONS_PATH: &str = "/lol-champ-select/v1/bannable-champion-ids";

/// Cuerpo de `PATCH …/actions/{id}`: el campeón y, para confirmar, `completed: true`.
/// `POST …/actions/{id}/complete` contesta 2xx pero no confirma nada (probado con el cliente real
/// el 30/11/2026): la acción se confirmaba sola al vencer el tiempo.
#[derive(serde::Serialize)]
struct ActionChange {
    #[serde(rename = "championId")]
    champion_id: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    completed: Option<bool>,
}

/// La selección del jugador en la champ select: los hechizos y la skin.
const MY_SELECTION_PATH: &str = "/lol-champ-select/v1/session/my-selection";
/// Las skins del campeón del jugador, con sus chromas. ~40–65 KB: entra en el tope
/// de 256 KB del cliente HTTP.
const SKIN_CAROUSEL_PATH: &str = "/lol-champ-select/v1/skin-carousel-skins";
/// Las páginas de runas del jugador.
const RUNE_PAGES_PATH: &str = "/lol-perks/v1/pages";
/// Cuántas páginas tiene y si puede crear otra.
const RUNE_INVENTORY_PATH: &str = "/lol-perks/v1/inventory";
/// La página actual.
const CURRENT_RUNE_PAGE_PATH: &str = "/lol-perks/v1/currentpage";
/// La sesión de la partida: de ahí sale el mapa. ~7 KB; trae también los equipos, que
/// el agente no lee.
const GAMEFLOW_SESSION_PATH: &str = "/lol-gameflow/v1/session";

/// Las colas del cliente: ~155 KB con 90 colas (cliente real, 01/12/2026), entra en el tope de
/// 256 KB del cliente HTTP. Se lee una vez por sesión del cliente.
const QUEUES_PATH: &str = "/lol-game-queues/v1/queues";
/// Los amigos: ~700 bytes por amigo (27 KB con 38 amigos). Se lee solo cuando el celular lo pide.
const FRIENDS_PATH: &str = "/lol-chat/v1/friends";
/// El lobby actual (`404` sin lobby). `POST` lo crea y `DELETE` sale.
const LOBBY_PATH: &str = "/lol-lobby/v2/lobby";
/// Las dos líneas del jugador en el lobby.
const POSITIONS_PATH: &str = "/lol-lobby/v2/lobby/members/localMember/position-preferences";
/// Invitar al lobby.
const INVITATIONS_PATH: &str = "/lol-lobby/v2/lobby/invitations";
/// Buscar partida (`POST`) y cancelar (`DELETE`).
const MATCHMAKING_PATH: &str = "/lol-lobby/v2/lobby/matchmaking/search";

/// Cuerpo de `POST /lol-lobby/v2/lobby` para una cola con matchmaking.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QueueLobbyBody {
    queue_id: u32,
}

/// Cuerpo de `PUT …/position-preferences`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PositionsBody {
    first_preference: &'static str,
    second_preference: &'static str,
}

/// Un invitado de `POST …/invitations`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InvitationBody {
    to_summoner_id: u64,
}

/// Lo único que se lee de `/lol-gameflow/v1/session`: `map.id`.
#[derive(Deserialize)]
struct GameflowSession {
    map: GameflowMap,
}

/// El mapa de la sesión de la partida.
#[derive(Deserialize)]
struct GameflowMap {
    id: i64,
}

/// Cuerpo de `PATCH my-selection`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SpellSelection {
    spell1_id: u32,
    spell2_id: u32,
}

/// Cuerpo de `PATCH my-selection` para la skin: un chroma se elige igual, con su id.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SkinSelection {
    selected_skin_id: u32,
}

/// Lo que se lee de cada página de `/lol-perks/v1/pages` (el resto se descarta).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LcuRunePage {
    id: u64,
    name: String,
    is_editable: bool,
}

/// Lo único que se lee de `/lol-perks/v1/inventory`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuneInventory {
    can_add_custom_page: bool,
}

/// Cuerpo de `POST` y `PUT` de una página: siempre "Shibals" y como actual.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RunePageBody {
    name: &'static str,
    primary_style_id: u32,
    sub_style_id: u32,
    selected_perk_ids: [u32; PERK_COUNT],
    current: bool,
}

impl RunePageBody {
    const fn shibals(page: RunePage) -> Self {
        Self {
            name: RUNE_PAGE_NAME,
            primary_style_id: page.primary_style_id(),
            sub_style_id: page.sub_style_id(),
            selected_perk_ids: *page.selected_perk_ids(),
            current: true,
        }
    }
}

/// Lo único que se lee de `/lol-matchmaking/v1/search`.
#[derive(Deserialize)]
struct MatchmakingSearch {
    #[serde(rename = "timeInQueue")]
    time_in_queue: f64,
}

/// El LCU real. Sin sesión no hace nada ni consume nada.
pub struct LcuAdapter {
    tls: Arc<ClientConfig>,
    session: Option<Session>,
}

/// Una sesión abierta: el WebSocket de eventos y el cliente HTTP con la misma clave.
struct Session {
    socket: EventSocket,
    http: LcuHttpClient,
}

impl LcuAdapter {
    /// Arma el adaptador con el TLS de Riot, sin conectar.
    ///
    /// # Errors
    ///
    /// [`LcuAdapterError`] si la raíz de Riot o la configuración TLS no son válidas.
    pub fn new() -> Result<Self, LcuAdapterError> {
        Ok(Self {
            tls: riot_tls::client_config()?,
            session: None,
        })
    }

    fn session(&mut self) -> Result<&mut Session, LcuError> {
        self.session.as_mut().ok_or(LcuError::NotConnected)
    }

    /// Un pedido del lobby con cuerpo JSON a una ruta fija.
    async fn send_lobby(
        &mut self,
        method: Method,
        path: &'static str,
        body: Bytes,
    ) -> Result<(), LcuError> {
        self.session()?
            .http
            .send_json(method, path, body)
            .await
            .map_err(report)?;
        Ok(())
    }
}

impl Session {
    async fn open(
        credentials: &LcuCredentials,
        tls: Arc<ClientConfig>,
    ) -> Result<Self, LcuAdapterError> {
        let authorization = lcu_auth::basic_authorization(credentials.password())?;
        let socket =
            EventSocket::open(credentials.port(), &authorization, Arc::clone(&tls)).await?;
        let http = LcuHttpClient::new(credentials.port(), authorization, tls);
        Ok(Self { socket, http })
    }
}

impl LcuPort for LcuAdapter {
    async fn connect(&mut self, credentials: &LcuCredentials) -> Result<(), LcuError> {
        self.session = None;
        let session = Session::open(credentials, Arc::clone(&self.tls))
            .await
            .map_err(report)?;
        self.session = Some(session);
        Ok(())
    }

    fn disconnect(&mut self) {
        self.session = None;
    }

    async fn subscribe(&mut self, topic: LcuTopic) -> Result<(), LcuError> {
        self.session()?
            .socket
            .subscribe(topic)
            .await
            .map_err(report)
    }

    async fn unsubscribe(&mut self, topic: LcuTopic) -> Result<(), LcuError> {
        self.session()?
            .socket
            .unsubscribe(topic)
            .await
            .map_err(report)
    }

    async fn current_phase(&mut self) -> Result<GamePhase, LcuError> {
        let body = self
            .session()?
            .http
            .get(GAMEFLOW_PHASE_PATH)
            .await
            .map_err(report)?;
        let raw: &str = serde_json::from_slice(&body).map_err(|error| report(error.into()))?;
        Ok(GamePhase::parse(raw))
    }

    async fn queue_seconds(&mut self) -> Result<u32, LcuError> {
        let body = self
            .session()?
            .http
            .get(MATCHMAKING_SEARCH_PATH)
            .await
            .map_err(report)?;
        let search: MatchmakingSearch =
            serde_json::from_slice(&body).map_err(|error| report(error.into()))?;
        Ok(whole_seconds(search.time_in_queue))
    }

    async fn accept_ready_check(&mut self) -> Result<(), LcuError> {
        self.session()?
            .http
            .post(READY_CHECK_ACCEPT_PATH)
            .await
            .map_err(report)?;
        Ok(())
    }

    async fn decline_ready_check(&mut self) -> Result<(), LcuError> {
        self.session()?
            .http
            .post(READY_CHECK_DECLINE_PATH)
            .await
            .map_err(report)?;
        Ok(())
    }

    async fn champ_select(&mut self) -> Result<Option<ChampSelect>, LcuError> {
        let body = match self.session()?.http.get(CHAMP_SELECT_SESSION_PATH).await {
            Ok(body) => body,
            Err(LcuAdapterError::Status(StatusCode::NOT_FOUND)) => return Ok(None),
            Err(error) => return Err(report(error)),
        };
        let session: LcuSession<'_> =
            serde_json::from_slice(&body).map_err(|error| report(error.into()))?;
        Ok(ChampSelect::from_session(
            &session,
            wall_clock::now_epoch_ms(),
        ))
    }

    async fn allowed_champions(&mut self, kind: ActionKind) -> Result<AllowedChampions, LcuError> {
        let path = match kind {
            ActionKind::Ban => BANNABLE_CHAMPIONS_PATH,
            ActionKind::Pick => PICKABLE_CHAMPIONS_PATH,
        };
        let body = self.session()?.http.get(path).await.map_err(report)?;
        let ids: Vec<i64> = serde_json::from_slice(&body).map_err(|error| report(error.into()))?;
        Ok(AllowedChampions::truncated_from(
            ids.into_iter().filter_map(ChampionId::from_lcu),
        ))
    }

    async fn hover_champion(
        &mut self,
        action_id: u32,
        champion: ChampionId,
    ) -> Result<(), LcuError> {
        let body = hover_body(champion)?;
        self.session()?
            .http
            .patch_action(&ActionPath::action(action_id), body)
            .await
            .map_err(report)?;
        Ok(())
    }

    async fn lock_champion(
        &mut self,
        action_id: u32,
        champion: ChampionId,
    ) -> Result<(), LcuError> {
        let body = lock_body(champion)?;
        self.session()?
            .http
            .patch_action(&ActionPath::action(action_id), body)
            .await
            .map_err(report)?;
        Ok(())
    }

    async fn set_summoner_spells(&mut self, spells: SummonerSpells) -> Result<(), LcuError> {
        let body = to_json(&SpellSelection {
            spell1_id: spells.spell1_id(),
            spell2_id: spells.spell2_id(),
        })?;
        self.session()?
            .http
            .send_json(Method::PATCH, MY_SELECTION_PATH, body)
            .await
            .map_err(report)?;
        Ok(())
    }

    async fn rune_pages(&mut self) -> Result<Vec<RunePageSlot>, LcuError> {
        let body = self
            .session()?
            .http
            .get(RUNE_PAGES_PATH)
            .await
            .map_err(report)?;
        let pages: Vec<LcuRunePage> =
            serde_json::from_slice(&body).map_err(|error| report(error.into()))?;
        Ok(pages
            .into_iter()
            .map(|page| RunePageSlot {
                id: page.id,
                name: page.name,
                is_editable: page.is_editable,
            })
            .collect())
    }

    async fn can_add_rune_page(&mut self) -> Result<bool, LcuError> {
        let body = self
            .session()?
            .http
            .get(RUNE_INVENTORY_PATH)
            .await
            .map_err(report)?;
        let inventory: RuneInventory =
            serde_json::from_slice(&body).map_err(|error| report(error.into()))?;
        Ok(inventory.can_add_custom_page)
    }

    async fn update_rune_page(&mut self, page_id: u64, page: RunePage) -> Result<(), LcuError> {
        let body = to_json(&RunePageBody::shibals(page))?;
        let current = to_json(&page_id)?;
        let http = &self.session()?.http;
        http.put_rune_page(&RunePagePath::page(page_id), body)
            .await
            .map_err(report)?;
        http.send_json(Method::PUT, CURRENT_RUNE_PAGE_PATH, current)
            .await
            .map_err(report)?;
        Ok(())
    }

    async fn create_rune_page(&mut self, page: RunePage) -> Result<(), LcuError> {
        let body = to_json(&RunePageBody::shibals(page))?;
        self.session()?
            .http
            .send_json(Method::POST, RUNE_PAGES_PATH, body)
            .await
            .map_err(report)?;
        Ok(())
    }

    async fn skin_carousel(&mut self) -> Result<MySkins, LcuError> {
        let body = self
            .session()?
            .http
            .get(SKIN_CAROUSEL_PATH)
            .await
            .map_err(report)?;
        MySkins::from_carousel(&body).map_err(|error| report(error.into()))
    }

    async fn select_skin(&mut self, skin: SkinId) -> Result<(), LcuError> {
        let body = skin_body(skin)?;
        self.session()?
            .http
            .send_json(Method::PATCH, MY_SELECTION_PATH, body)
            .await
            .map_err(report)?;
        Ok(())
    }

    async fn current_map(&mut self) -> Result<MapId, LcuError> {
        let body = self
            .session()?
            .http
            .get(GAMEFLOW_SESSION_PATH)
            .await
            .map_err(report)?;
        let session: GameflowSession =
            serde_json::from_slice(&body).map_err(|error| report(error.into()))?;
        MapId::from_lcu(session.map.id).ok_or(LcuError::UnexpectedResponse)
    }

    async fn recommended_runes(
        &mut self,
        key: RecommendationKey,
    ) -> Result<RecommendedRunes, LcuError> {
        let body = self
            .session()?
            .http
            .get_recommended(&RecommendedPagesPath::of(key))
            .await
            .map_err(report)?;
        RecommendedRunes::from_lcu(&body).map_err(|error| report(error.into()))
    }

    async fn queues(&mut self) -> Result<QueueCatalog, LcuError> {
        let body = self
            .session()?
            .http
            .get(QUEUES_PATH)
            .await
            .map_err(report)?;
        QueueCatalog::from_lcu(&body).map_err(|error| report(error.into()))
    }

    async fn friends(&mut self) -> Result<FriendList, LcuError> {
        let body = self
            .session()?
            .http
            .get(FRIENDS_PATH)
            .await
            .map_err(report)?;
        parse_friends(&body).map_err(|error| report(error.into()))
    }

    async fn lobby(&mut self) -> Result<Option<Lobby>, LcuError> {
        let body = match self.session()?.http.get(LOBBY_PATH).await {
            Ok(body) => body,
            Err(LcuAdapterError::Status(StatusCode::NOT_FOUND)) => return Ok(None),
            Err(error) => return Err(report(error)),
        };
        let raw: LcuLobby = serde_json::from_slice(&body).map_err(|error| report(error.into()))?;
        Ok(Some(Lobby::from_lcu(&raw)))
    }

    async fn create_lobby(&mut self, queue: QueueId) -> Result<(), LcuError> {
        let body = queue_lobby_body(queue)?;
        self.send_lobby(Method::POST, LOBBY_PATH, body).await
    }

    async fn create_custom_lobby(&mut self, request: CustomLobbyRequest) -> Result<(), LcuError> {
        let body = to_json(&request.body())?;
        self.send_lobby(Method::POST, LOBBY_PATH, body).await
    }

    async fn set_positions(&mut self, positions: PositionPair) -> Result<(), LcuError> {
        let body = positions_body(positions)?;
        self.send_lobby(Method::PUT, POSITIONS_PATH, body).await
    }

    async fn invite(&mut self, invitees: Invitees) -> Result<(), LcuError> {
        let body = invitations_body(invitees)?;
        self.send_lobby(Method::POST, INVITATIONS_PATH, body).await
    }

    async fn start_matchmaking(&mut self) -> Result<(), LcuError> {
        self.session()?
            .http
            .post(MATCHMAKING_PATH)
            .await
            .map_err(report)?;
        Ok(())
    }

    async fn stop_matchmaking(&mut self) -> Result<(), LcuError> {
        self.session()?
            .http
            .delete(MATCHMAKING_PATH)
            .await
            .map_err(report)?;
        Ok(())
    }

    async fn leave_lobby(&mut self) -> Result<(), LcuError> {
        self.session()?
            .http
            .delete(LOBBY_PATH)
            .await
            .map_err(report)?;
        Ok(())
    }

    async fn next_event(&mut self) -> Result<LcuEvent, LcuError> {
        let Some(session) = self.session.as_mut() else {
            return std::future::pending().await;
        };
        session.socket.next_event().await.map_err(report)
    }
}

/// `{"championId": N}`: marcar.
fn hover_body(champion: ChampionId) -> Result<Bytes, LcuError> {
    encode(&ActionChange {
        champion_id: champion.get(),
        completed: None,
    })
}

/// `{"championId": N, "completed": true}`: confirmar.
fn lock_body(champion: ChampionId) -> Result<Bytes, LcuError> {
    encode(&ActionChange {
        champion_id: champion.get(),
        completed: Some(true),
    })
}

/// `{"queueId": N}`: crear el lobby de una cola.
fn queue_lobby_body(queue: QueueId) -> Result<Bytes, LcuError> {
    to_json(&QueueLobbyBody {
        queue_id: queue.get(),
    })
}

/// `{"firstPreference": "…", "secondPreference": "…"}`: las dos líneas.
fn positions_body(positions: PositionPair) -> Result<Bytes, LcuError> {
    to_json(&PositionsBody {
        first_preference: positions.first.as_lcu_str(),
        second_preference: positions.second.as_lcu_str(),
    })
}

/// `[{"toSummonerId": N}, …]`: los invitados.
fn invitations_body(invitees: Invitees) -> Result<Bytes, LcuError> {
    let body: Vec<InvitationBody> = invitees
        .as_slice()
        .iter()
        .map(|invitee| InvitationBody {
            to_summoner_id: invitee.get(),
        })
        .collect();
    to_json(&body)
}

/// `{"selectedSkinId": N}`: elegir una skin o un chroma.
fn skin_body(skin: SkinId) -> Result<Bytes, LcuError> {
    to_json(&SkinSelection {
        selected_skin_id: skin.get(),
    })
}

fn encode(change: &ActionChange) -> Result<Bytes, LcuError> {
    serde_json::to_vec(change)
        .map(Bytes::from)
        .map_err(|error| report(error.into()))
}

/// Escribe un cuerpo JSON (hechizos y runas). Con tipos propios no falla; si fallara, no se manda
/// nada.
fn to_json<T: Serialize>(value: &T) -> Result<Bytes, LcuError> {
    serde_json::to_vec(value)
        .map(Bytes::from)
        .map_err(|error| report(error.into()))
}

/// Registra el detalle técnico y devuelve lo que le importa al caso de uso.
fn report(error: LcuAdapterError) -> LcuError {
    tracing::warn!(%error, "error con el LCU");
    LcuError::from(error)
}

#[cfg(test)]
mod tests {
    use shibals_domain::champion_id::ChampionId;
    use shibals_domain::skins::SkinId;

    use shibals_domain::friend_directory::{Invitees, SummonerId};
    use shibals_domain::position::{LobbyPosition, PositionPair};
    use shibals_domain::queue_catalog::QueueId;

    use super::{
        hover_body, invitations_body, lock_body, positions_body, queue_lobby_body, skin_body,
    };

    #[test]
    fn los_cuerpos_del_lobby_llevan_solo_lo_validado() {
        let positions = PositionPair {
            first: LobbyPosition::Middle,
            second: LobbyPosition::Fill,
        };
        let invitees = Invitees::truncated_from([
            SummonerId::from_lcu(12).unwrap(),
            SummonerId::from_lcu(34).unwrap(),
        ]);

        assert_eq!(
            &queue_lobby_body(QueueId::from_lcu(440).unwrap()).unwrap()[..],
            br#"{"queueId":440}"#
        );
        assert_eq!(
            &positions_body(positions).unwrap()[..],
            br#"{"firstPreference":"MIDDLE","secondPreference":"FILL"}"#
        );
        assert_eq!(
            &invitations_body(invitees).unwrap()[..],
            br#"[{"toSummonerId":12},{"toSummonerId":34}]"#
        );
    }

    #[test]
    fn elegir_una_skin_manda_solo_selected_skin_id() {
        let chroma = SkinId::from_lcu(202_010).unwrap();

        assert_eq!(
            &skin_body(chroma).unwrap()[..],
            br#"{"selectedSkinId":202010}"#
        );
    }

    #[test]
    fn marcar_manda_solo_el_campeon_y_confirmar_suma_completed() {
        let ahri = ChampionId::from_lcu(103).unwrap();

        assert_eq!(&hover_body(ahri).unwrap()[..], br#"{"championId":103}"#);
        assert_eq!(
            &lock_body(ahri).unwrap()[..],
            br#"{"championId":103,"completed":true}"#
        );
    }
}
