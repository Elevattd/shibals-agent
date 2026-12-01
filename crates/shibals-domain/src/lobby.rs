//! El lobby actual (`GET /lol-lobby/v2/lobby` y su evento) convertido al `lobby` del mensaje
//! `state`. Puro: sin E/S.
//!
//! Privacidad: de cada miembro y de cada invitación salen solo el Riot ID, si es el líder y sus
//! líneas. El `summonerId` queda adentro (sirve para ponerle nombre a una invitación con la lista
//! de amigos) y no se manda.

use serde::{Deserialize, Serialize};

use crate::bounded_list::BoundedList;
use crate::friend_directory::{FriendDirectory, PlayerName, SummonerId, riot_id};
use crate::position::{LobbyPosition, PositionPair};
use crate::queue_catalog::QueueId;

/// Tope de miembros de un lobby (personalizada de 5 contra 5).
pub const MAX_LOBBY_MEMBERS: usize = 10;

/// Tope de invitaciones que se mandan.
pub const MAX_PENDING_INVITES: usize = 10;

/// Tope de jugadores de un lobby (lo mismo acepta el server).
const MAX_PLAYERS: i64 = 40;

/// Jugadores de un lobby si el cliente no lo dice: 5 (10 en una personalizada).
const DEFAULT_PLAYERS: u8 = 5;

/// Jugadores de una personalizada si el cliente no lo dice.
const DEFAULT_CUSTOM_PLAYERS: u8 = 10;

/// Estado de una invitación enviada que todavía no es un miembro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InviteState {
    /// Esperando respuesta.
    #[default]
    Pending,
    /// La rechazó.
    Declined,
}

impl InviteState {
    /// Interpreta el estado del LCU; las aceptadas (ya son miembros) y las demás no se muestran.
    fn from_lcu(raw: &str) -> Option<Self> {
        match raw {
            "Requested" | "Pending" | "OnHold" => Some(Self::Pending),
            "Declined" => Some(Self::Declined),
            _ => None,
        }
    }
}

/// Un miembro del lobby.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LobbyMember {
    /// Riot ID (vacío si el cliente no lo mandó y no es un amigo).
    pub name: PlayerName,
    /// Si es el jugador de la PC.
    pub is_me: bool,
    /// Si es el líder.
    pub is_leader: bool,
    /// Sus dos líneas, o `None` si la cola no pide posiciones.
    pub positions: Option<PositionPair>,
    /// Su `summonerId`: no se manda.
    #[serde(skip)]
    pub summoner_id: Option<SummonerId>,
}

/// Una invitación enviada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingInvite {
    /// Riot ID del invitado.
    pub name: PlayerName,
    /// Si espera respuesta o la rechazó.
    pub state: InviteState,
    /// Su `summonerId`: no se manda.
    #[serde(skip)]
    pub summoner_id: Option<SummonerId>,
}

/// Los miembros del lobby.
pub type LobbyMembers = BoundedList<LobbyMember, MAX_LOBBY_MEMBERS>;

/// Las invitaciones enviadas.
pub type PendingInvites = BoundedList<PendingInvite, MAX_PENDING_INVITES>;

/// El lobby actual: el `lobby` del mensaje `state` (solo en `Lobby` y `Matchmaking`).
#[expect(
    clippy::struct_excessive_bools,
    reason = "son los campos del contrato con la web: cada uno es un dato distinto del lobby"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lobby {
    /// Cola, o `None` en una personalizada.
    pub queue_id: Option<QueueId>,
    /// Mapa, o `None` si el cliente no lo mandó.
    pub map_id: Option<u16>,
    /// Si es una partida personalizada.
    pub custom: bool,
    /// Si la cola pide elegir dos líneas.
    pub uses_positions: bool,
    /// Cuántos jugadores entran.
    pub max_players: u8,
    /// Si el jugador de la PC es el líder.
    pub is_leader: bool,
    /// Si el cliente deja buscar partida ya (`canStartActivity`).
    pub can_search: bool,
    /// Miembros.
    pub members: LobbyMembers,
    /// Invitaciones pendientes o rechazadas.
    pub pending_invites: PendingInvites,
}

impl Lobby {
    /// Convierte el lobby del LCU.
    #[must_use]
    pub fn from_lcu(raw: &LcuLobby) -> Self {
        let config = &raw.game_config;
        let local = SummonerId::from_lcu(raw.local_member.summoner_id);
        let uses_positions = config.show_position_selector;
        Self {
            queue_id: QueueId::from_lcu(config.queue_id),
            map_id: (1..=i64::from(u16::MAX))
                .contains(&config.map_id)
                .then(|| u16::try_from(config.map_id).ok())
                .flatten(),
            custom: config.is_custom,
            uses_positions,
            max_players: max_players_of(config),
            is_leader: raw.local_member.is_leader,
            can_search: raw.can_start_activity,
            members: LobbyMembers::truncated_from(
                raw.members
                    .iter()
                    .map(|member| member.member(local, uses_positions)),
            ),
            pending_invites: PendingInvites::truncated_from(
                raw.invitations.iter().filter_map(LcuInvitation::invite),
            ),
        }
    }

    /// El mismo lobby con los nombres que faltan sacados de la lista de amigos (el LCU no
    /// siempre manda el nombre de una invitación). Una invitación que sigue sin nombre no se
    /// muestra.
    #[must_use]
    pub fn with_names_from(self, directory: Option<&FriendDirectory>) -> Self {
        let name_of = |name: PlayerName, summoner: Option<SummonerId>| {
            if !name.is_empty() {
                return name;
            }
            summoner
                .zip(directory)
                .and_then(|(summoner, directory)| directory.name_of(summoner))
                .unwrap_or(name)
        };
        Self {
            members: LobbyMembers::truncated_from(self.members.as_slice().iter().map(|member| {
                LobbyMember {
                    name: name_of(member.name, member.summoner_id),
                    ..*member
                }
            })),
            pending_invites: PendingInvites::truncated_from(
                self.pending_invites
                    .as_slice()
                    .iter()
                    .map(|invite| PendingInvite {
                        name: name_of(invite.name, invite.summoner_id),
                        ..*invite
                    })
                    .filter(|invite| !invite.name.is_empty()),
            ),
            ..self
        }
    }

    /// El jugador de la PC, si está entre los miembros.
    #[must_use]
    pub fn me(&self) -> Option<LobbyMember> {
        self.members
            .as_slice()
            .iter()
            .find(|member| member.is_me)
            .copied()
    }
}

/// Jugadores del lobby: `maxLobbySize` si tiene sentido; si no, 5 (10 en una personalizada).
fn max_players_of(config: &LcuGameConfig) -> u8 {
    (1..=MAX_PLAYERS)
        .contains(&config.max_lobby_size)
        .then(|| u8::try_from(config.max_lobby_size).ok())
        .flatten()
        .unwrap_or(if config.is_custom {
            DEFAULT_CUSTOM_PLAYERS
        } else {
            DEFAULT_PLAYERS
        })
}

/// El lobby como lo manda el LCU; de lo demás que trae (chat, restricciones, `puuid`…) no se lee
/// nada.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LcuLobby {
    can_start_activity: bool,
    game_config: LcuGameConfig,
    local_member: LcuMember,
    members: Vec<LcuMember>,
    invitations: Vec<LcuInvitation>,
}

/// `gameConfig` del lobby.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LcuGameConfig {
    queue_id: i64,
    map_id: i64,
    is_custom: bool,
    max_lobby_size: i64,
    show_position_selector: bool,
}

/// Un miembro del lobby del LCU.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LcuMember {
    summoner_id: u64,
    game_name: String,
    game_tag: String,
    summoner_name: String,
    is_leader: bool,
    first_position_preference: String,
    second_position_preference: String,
}

impl LcuMember {
    fn member(&self, local: Option<SummonerId>, uses_positions: bool) -> LobbyMember {
        let summoner_id = SummonerId::from_lcu(self.summoner_id);
        LobbyMember {
            name: display_name(&self.game_name, &self.game_tag, &self.summoner_name),
            is_me: summoner_id.is_some() && summoner_id == local,
            is_leader: self.is_leader,
            positions: uses_positions.then(|| PositionPair {
                first: LobbyPosition::from_lcu(&self.first_position_preference),
                second: LobbyPosition::from_lcu(&self.second_position_preference),
            }),
            summoner_id,
        }
    }
}

/// Una invitación enviada del LCU.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LcuInvitation {
    to_summoner_id: u64,
    to_game_name: String,
    to_game_tag: String,
    to_summoner_name: String,
    state: String,
}

impl LcuInvitation {
    fn invite(&self) -> Option<PendingInvite> {
        Some(PendingInvite {
            name: display_name(
                &self.to_game_name,
                &self.to_game_tag,
                &self.to_summoner_name,
            ),
            state: InviteState::from_lcu(&self.state)?,
            summoner_id: SummonerId::from_lcu(self.to_summoner_id),
        })
    }
}

/// El Riot ID si está; si no, el nombre de invocador viejo; si no, vacío.
fn display_name(game_name: &str, tag: &str, summoner_name: &str) -> PlayerName {
    if game_name.trim().is_empty() {
        return PlayerName::truncated(summoner_name);
    }
    riot_id(game_name, tag)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{InviteState, LcuLobby, Lobby};
    use crate::friend_directory::{FriendDirectory, FriendIdSource, parse_friends};
    use crate::position::LobbyPosition;

    fn lcu_lobby() -> serde_json::Value {
        json!({
            "canStartActivity": false,
            "gameConfig": {
                "queueId": 440, "mapId": 11, "isCustom": false, "maxLobbySize": 5,
                "showPositionSelector": true, "gameMode": "CLASSIC",
            },
            "localMember": { "summonerId": 11, "puuid": "yo", "isLeader": true },
            "members": [
                {
                    "summonerId": 11, "puuid": "yo", "gameName": "Yo", "gameTag": "LAS",
                    "isLeader": true, "firstPositionPreference": "MIDDLE",
                    "secondPositionPreference": "TOP",
                },
                {
                    "summonerId": 22, "puuid": "otro", "gameName": "", "summonerName": "Viejo",
                    "isLeader": false, "firstPositionPreference": "",
                    "secondPositionPreference": "",
                },
            ],
            "invitations": [
                { "toSummonerId": 33, "toSummonerName": "", "state": "Pending" },
                { "toSummonerId": 22, "toSummonerName": "Viejo", "state": "Accepted" },
                { "toSummonerId": 44, "toSummonerName": "Chau", "state": "Declined" },
            ],
            "partyId": "no-se-lee",
        })
    }

    fn parse(raw: &serde_json::Value) -> Lobby {
        let lcu: LcuLobby = serde_json::from_value(raw.clone()).unwrap();
        Lobby::from_lcu(&lcu)
    }

    #[test]
    fn parsea_miembros_lider_y_lineas() {
        let lobby = parse(&lcu_lobby());

        assert_eq!(
            lobby.queue_id.map(crate::queue_catalog::QueueId::get),
            Some(440)
        );
        assert!(lobby.is_leader && lobby.uses_positions && !lobby.can_search);
        let me = lobby.me().unwrap();
        assert_eq!(me.name.as_str(), "Yo#LAS");
        assert_eq!(me.positions.unwrap().first, LobbyPosition::Middle);
        let other = lobby.members.as_slice()[1];
        assert_eq!(other.name.as_str(), "Viejo");
        assert!(!other.is_me && !other.is_leader);
        assert_eq!(other.positions.unwrap().first, LobbyPosition::Unselected);
    }

    #[test]
    fn las_invitaciones_aceptadas_no_se_muestran_y_las_sin_nombre_se_resuelven_con_los_amigos() {
        let friends = parse_friends(
            &serde_json::to_vec(&json!([{
                "availability": "chat", "gameName": "Amigo", "gameTag": "LAS",
                "product": "league_of_legends", "summonerId": 33,
            }]))
            .unwrap(),
        )
        .unwrap();
        let directory = FriendDirectory::assign(&friends, &mut FriendIdSource::new(1));

        let alone = parse(&lcu_lobby()).with_names_from(None);
        let named = parse(&lcu_lobby()).with_names_from(Some(&directory));

        let states = |lobby: &Lobby| -> Vec<(String, InviteState)> {
            lobby
                .pending_invites
                .as_slice()
                .iter()
                .map(|invite| (invite.name.as_str().to_owned(), invite.state))
                .collect()
        };
        assert_eq!(states(&alone), [("Chau".to_owned(), InviteState::Declined)]);
        assert_eq!(
            states(&named),
            [
                ("Amigo#LAS".to_owned(), InviteState::Pending),
                ("Chau".to_owned(), InviteState::Declined),
            ]
        );
    }

    #[test]
    fn sin_posiciones_los_miembros_van_sin_lineas_y_la_personalizada_sin_cola() {
        let mut raw = lcu_lobby();
        raw["gameConfig"] = json!({
            "queueId": -1, "mapId": 11, "isCustom": true, "maxLobbySize": 0,
            "showPositionSelector": false,
        });

        let lobby = parse(&raw);

        assert!(lobby.custom && !lobby.uses_positions);
        assert_eq!((lobby.queue_id, lobby.max_players), (None, 10));
        assert!(
            lobby
                .members
                .as_slice()
                .iter()
                .all(|member| member.positions.is_none())
        );
    }

    #[test]
    fn acota_a_10_miembros_y_no_manda_summoner_ids() {
        let mut raw = lcu_lobby();
        let member = raw["members"][1].clone();
        raw["members"] = json!(vec![member; 14]);

        let lobby = parse(&raw).with_names_from(None);
        let json = serde_json::to_string(&lobby).unwrap();

        assert_eq!(lobby.members.len(), 10);
        assert!(!json.contains("summoner") && !json.contains("puuid") && !json.contains("\"22\""));
    }

    #[test]
    fn se_escribe_con_los_nombres_del_contrato() {
        let mut raw = lcu_lobby();
        raw["members"] = json!([raw["members"][0].clone()]);
        raw["invitations"] = json!([]);

        let json = serde_json::to_string(&parse(&raw)).unwrap();

        assert_eq!(
            json,
            r#"{"queueId":440,"mapId":11,"custom":false,"usesPositions":true,"maxPlayers":5,"isLeader":true,"canSearch":false,"members":[{"name":"Yo#LAS","isMe":true,"isLeader":true,"positions":{"first":"MIDDLE","second":"TOP"}}],"pendingInvites":[]}"#
        );
    }
}
