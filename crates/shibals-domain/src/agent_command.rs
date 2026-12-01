//! Lista blanca de lo que el agente acepta hacer por pedido de afuera.

use serde_json::Value;
use thiserror::Error;

use crate::bounded_list::BoundedList;
use crate::champion_id::ChampionId;
use crate::custom_lobby_template::CustomLobbyTemplate;
use crate::friend_directory::FriendId;
use crate::link_messages::AgentMessage;
use crate::position::{LobbyPosition, PositionChoice};
use crate::queue_catalog::QueueId;
use crate::recommended_runes::RecommendationIndex;
use crate::rune_page::{RunePage, SelectionError, SummonerSpells};
use crate::skins::SkinId;

/// Tope de amigos por invitación (un lobby de 10 menos el jugador).
pub const MAX_FRIENDS_PER_INVITE: usize = 9;

/// Los amigos de una invitación, por sus ids opacos (sin repetidos).
pub type FriendIds = BoundedList<FriendId, MAX_FRIENDS_PER_INVITE>;

/// Comando que el agente acepta ejecutar. Es un `enum` cerrado: lo que no está acá no se hace,
/// y nunca se reenvía un método o una ruta del LCU que llegue por la red.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentCommand {
    /// Diagnóstico: el agente contesta que está vivo, sin tocar el LCU.
    Ping,
    /// Aceptar la partida encontrada.
    AcceptReadyCheck,
    /// Rechazar la partida encontrada.
    DeclineReadyCheck,
    /// Marcar (hover) un campeón en el ban o pick en curso del jugador. La acción la
    /// busca el agente: nunca llega de afuera.
    HoverChampion(ChampionId),
    /// Confirmar (lock) un campeón en el ban o pick en curso del jugador.
    LockChampion(ChampionId),
    /// Poner los dos hechizos de invocador en la champ select.
    SetSummonerSpells(SummonerSpells),
    /// Escribir la página de runas "Shibals" y dejarla como actual.
    SetRunePage(RunePage),
    /// Elegir una skin o un chroma del campeón confirmado. Solo si está entre los
    /// desbloqueados del carrusel: si no, nunca llega al cliente.
    SelectSkin(SkinId),
    /// Escribir en la página "Shibals" la recomendación `index` del cliente de LoL.
    /// Las runas salen del estado del propio agente: de afuera llega solo el índice.
    ApplyRecommendedRunes(RecommendationIndex),
    /// Armar la partida: lobby, líneas, amigos y búsqueda.
    Lobby(LobbyCommand),
}

/// Comandos para armar la partida. Nada de lo que traen va directo al LCU: la cola y los amigos
/// se buscan en lo que leyó el agente y la personalizada sale de una plantilla fija.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LobbyCommand {
    /// Leer las colas (una vez por sesión del cliente) y los amigos invitables, y mandarlos en
    /// el estado.
    LoadOptions,
    /// Crear el lobby de una cola. Solo si está entre las disponibles que leyó el agente.
    Create(QueueId),
    /// Crear una partida personalizada con una de las plantillas fijas del agente.
    CreateCustom(CustomLobbyTemplate),
    /// Elegir las dos líneas en el lobby.
    SetPositions(PositionChoice),
    /// Invitar amigos por sus ids opacos. Solo los del mapa del agente.
    InviteFriends(FriendIds),
    /// Buscar partida (solo el líder).
    StartMatchmaking,
    /// Cancelar la búsqueda.
    StopMatchmaking,
    /// Salir del lobby.
    Leave,
}

/// Por qué un comando no se ejecutó. Cada uno tiene su `errorCode` del contrato con el server
/// (`AGENT_ERROR_CODES` en `shibals-server`).
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum CommandError {
    /// No está en la lista blanca (o no tiene la forma esperada). Puede ser de un server más
    /// nuevo que el agente.
    #[error("comando desconocido")]
    Unknown,
    /// El cliente de LoL está cerrado (o el agente todavía no se conectó a él).
    #[error("el cliente de LoL está cerrado")]
    ClientClosed,
    /// El comando no corresponde a la fase actual (por ejemplo, aceptar sin ready check).
    #[error("el comando no corresponde a la fase")]
    WrongPhase,
    /// El LCU no hizo lo pedido (no contestó o contestó un error).
    #[error("el cliente de LoL no pudo hacerlo")]
    LcuFailed,
    /// Hay demasiados comandos esperando: se descarta este.
    #[error("hay demasiados comandos esperando")]
    Busy,
    /// En la champ select, el jugador no tiene un ban ni un pick en curso.
    #[error("no es el turno del jugador")]
    NotYourTurn,
    /// El campeón no está entre los permitidos para el ban o pick en curso.
    #[error("el campeón no está permitido")]
    ChampionNotAllowed,
    /// No existe la página "Shibals" y no hay lugar para crearla: el agente no borra ninguna
    /// página del jugador.
    #[error("no hay lugar para otra página de runas")]
    RunePagesFull,
    /// La skin o el chroma no está entre los desbloqueados del campeón confirmado.
    #[error("la skin no está desbloqueada")]
    SkinNotOwned,
    /// No hay una recomendación en ese índice para el campeón del jugador.
    #[error("no hay esa recomendación de runas")]
    RecommendationNotFound,
    /// La cola no está entre las disponibles que leyó el agente.
    #[error("la cola no está disponible")]
    QueueNotAvailable,
    /// El id no está en la lista de amigos invitables del agente.
    #[error("el amigo no está en la lista")]
    FriendNotFound,
    /// Buscar partida o cambiarla es solo del líder del lobby.
    #[error("no es el líder del lobby")]
    NotLobbyLeader,
    /// La cola del lobby no pide elegir líneas.
    #[error("la cola no usa posiciones")]
    PositionsNotUsed,
    /// Falta elegir las líneas antes de buscar partida.
    #[error("faltan elegir las líneas")]
    PositionsMissing,
}

impl CommandError {
    /// El `errorCode` (kebab-case) que se le devuelve al server.
    #[must_use]
    pub const fn error_code(self) -> &'static str {
        match self {
            Self::Unknown => "unknown-command",
            Self::ClientClosed => "client-closed",
            Self::WrongPhase => "wrong-phase",
            Self::LcuFailed => "lcu-failed",
            Self::Busy => "busy",
            Self::NotYourTurn => "not-your-turn",
            Self::ChampionNotAllowed => "champion-not-allowed",
            Self::RunePagesFull => "rune-pages-full",
            Self::SkinNotOwned => "skin-not-owned",
            Self::RecommendationNotFound => "recommendation-not-found",
            Self::QueueNotAvailable => "queue-not-available",
            Self::FriendNotFound => "friend-not-found",
            Self::NotLobbyLeader => "not-lobby-leader",
            Self::PositionsNotUsed => "positions-not-used",
            Self::PositionsMissing => "positions-missing",
        }
    }
}

impl AgentCommand {
    /// Valida un comando que llegó por la red: el agente lo vuelve a chequear aunque el server
    /// ya lo hizo (lista blanca en las dos puntas).
    ///
    /// # Errors
    ///
    /// [`CommandError::Unknown`] si no es un objeto con un `type` de la lista blanca, o si es un
    /// comando de campeón sin un `championId` válido, de hechizos y runas sin la forma esperada,
    /// de skin sin un `skinId` válido, de runas recomendadas sin un `index` de 0 a 2, o del lobby
    /// sin una cola, plantilla, líneas o amigos con la forma esperada.
    pub fn parse(raw: &Value) -> Result<Self, CommandError> {
        match raw.get("type").and_then(Value::as_str) {
            Some("ping") => Ok(Self::Ping),
            Some("accept-ready-check") => Ok(Self::AcceptReadyCheck),
            Some("decline-ready-check") => Ok(Self::DeclineReadyCheck),
            Some("hover-champion") => champion_in(raw).map(Self::HoverChampion),
            Some("lock-champion") => champion_in(raw).map(Self::LockChampion),
            Some("set-summoner-spells") => SummonerSpells::parse(raw)
                .map(Self::SetSummonerSpells)
                .map_err(malformed),
            Some("set-rune-page") => RunePage::parse(raw)
                .map(Self::SetRunePage)
                .map_err(malformed),
            Some("select-skin") => raw
                .get("skinId")
                .and_then(Value::as_i64)
                .and_then(SkinId::from_lcu)
                .map(Self::SelectSkin)
                .ok_or(CommandError::Unknown),
            Some("apply-recommended-runes") => raw
                .get("index")
                .and_then(Value::as_i64)
                .and_then(RecommendationIndex::from_command)
                .map(Self::ApplyRecommendedRunes)
                .ok_or(CommandError::Unknown),
            Some(name) => LobbyCommand::parse(name, raw).map(Self::Lobby),
            None => Err(CommandError::Unknown),
        }
    }

    /// Si el comando necesita el cliente de LoL (todos menos `ping`).
    #[must_use]
    pub const fn needs_client(self) -> bool {
        !matches!(self, Self::Ping)
    }
}

impl LobbyCommand {
    /// Valida un comando del lobby por su `type`.
    fn parse(name: &str, raw: &Value) -> Result<Self, CommandError> {
        match name {
            "load-lobby-options" => Ok(Self::LoadOptions),
            "create-lobby" => raw
                .get("queueId")
                .and_then(Value::as_i64)
                .and_then(QueueId::from_lcu)
                .map(Self::Create)
                .ok_or(CommandError::Unknown),
            "create-custom-lobby" => raw
                .get("template")
                .and_then(Value::as_str)
                .and_then(CustomLobbyTemplate::parse)
                .map(Self::CreateCustom)
                .ok_or(CommandError::Unknown),
            "set-positions" => positions_in(raw).map(Self::SetPositions),
            "invite-friends" => friends_in(raw).map(Self::InviteFriends),
            "start-matchmaking" => Ok(Self::StartMatchmaking),
            "stop-matchmaking" => Ok(Self::StopMatchmaking),
            "leave-lobby" => Ok(Self::Leave),
            _ => Err(CommandError::Unknown),
        }
    }
}

/// Hechizos o runas que no tienen la forma esperada se rechazan como un comando desconocido: el
/// server valida lo mismo antes, así que no debería llegar (y quien lo enruta lo registra).
const fn malformed(_error: SelectionError) -> CommandError {
    CommandError::Unknown
}

/// El `championId` de un comando de campeón: entero de 1 a 65 535.
fn champion_in(raw: &Value) -> Result<ChampionId, CommandError> {
    raw.get("championId")
        .and_then(Value::as_i64)
        .and_then(ChampionId::from_lcu)
        .ok_or(CommandError::Unknown)
}

/// Las dos líneas de `set-positions`.
fn positions_in(raw: &Value) -> Result<PositionChoice, CommandError> {
    let position = |key: &str| {
        raw.get(key)
            .and_then(Value::as_str)
            .and_then(LobbyPosition::parse)
    };
    position("first")
        .zip(position("second"))
        .and_then(|(first, second)| PositionChoice::new(first, second))
        .ok_or(CommandError::Unknown)
}

/// Los amigos de `invite-friends`: de 1 a 9 ids opacos válidos y sin repetidos.
fn friends_in(raw: &Value) -> Result<FriendIds, CommandError> {
    let ids = raw
        .get("friendIds")
        .and_then(Value::as_array)
        .filter(|ids| (1..=MAX_FRIENDS_PER_INVITE).contains(&ids.len()))
        .ok_or(CommandError::Unknown)?;
    let mut friends = FriendIds::new();
    for id in ids {
        let friend = id
            .as_str()
            .and_then(FriendId::parse)
            .ok_or(CommandError::Unknown)?;
        if friends.contains(&friend) {
            return Err(CommandError::Unknown);
        }
        friends.push(friend).map_err(|_| CommandError::Unknown)?;
    }
    Ok(friends)
}

/// Un comando ya validado, con su `commandId` para casar la respuesta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRequest {
    /// El `commandId` del server.
    pub command_id: String,
    /// El comando.
    pub command: AgentCommand,
}

/// Cómo terminó un comando: el cuerpo del `command-result`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandReply {
    /// El `commandId` del server.
    pub command_id: String,
    /// Hecho, o por qué no.
    pub result: Result<(), CommandError>,
}

impl CommandReply {
    /// El mensaje `command-result` para el server.
    #[must_use]
    pub fn into_message(self) -> AgentMessage {
        AgentMessage::CommandResult {
            command_id: self.command_id,
            ok: self.result.is_ok(),
            error_code: self.result.err().map(|error| error.error_code().to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{AgentCommand, CommandError, CommandReply, LobbyCommand};
    use crate::link_messages::AgentMessage;

    #[test]
    fn acepta_los_comandos_de_la_lista_blanca() {
        for (name, command) in [
            ("ping", AgentCommand::Ping),
            ("accept-ready-check", AgentCommand::AcceptReadyCheck),
            ("decline-ready-check", AgentCommand::DeclineReadyCheck),
        ] {
            assert_eq!(
                AgentCommand::parse(&json!({ "type": name })),
                Ok(command),
                "{name}"
            );
        }
    }

    #[test]
    fn rechaza_un_comando_fuera_de_la_lista_blanca() {
        for raw in [
            json!({ "type": "buy-skin" }),
            json!({ "type": "accept-ready-check " }),
            json!({ "type": "ACCEPT-READY-CHECK" }),
            json!({ "type": 7 }),
            json!({ "method": "POST", "path": "/lol-matchmaking/v1/ready-check/accept" }),
            json!("ping"),
            json!(null),
            json!([]),
        ] {
            assert_eq!(AgentCommand::parse(&raw), Err(CommandError::Unknown));
        }
    }

    #[test]
    fn acepta_los_comandos_de_campeon_con_su_campeon() {
        let ahri = crate::champion_id::ChampionId::from_lcu(103).unwrap();

        assert_eq!(
            AgentCommand::parse(&json!({ "type": "hover-champion", "championId": 103 })),
            Ok(AgentCommand::HoverChampion(ahri))
        );
        assert_eq!(
            AgentCommand::parse(
                &json!({ "type": "lock-champion", "championId": 103, "actionId": 9 })
            ),
            Ok(AgentCommand::LockChampion(ahri))
        );
    }

    #[test]
    fn acepta_hechizos_y_runas_con_sus_datos() {
        let spells = AgentCommand::parse(&json!({
            "type": "set-summoner-spells", "spell1Id": 4, "spell2Id": 14,
        }));
        let page = AgentCommand::parse(&json!({
            "type": "set-rune-page",
            "primaryStyleId": 8000,
            "subStyleId": 8300,
            "selectedPerkIds": [8005, 9111, 9104, 8014, 8347, 8304, 5008, 5008, 5001],
        }));

        assert!(matches!(spells, Ok(AgentCommand::SetSummonerSpells(_))));
        assert!(matches!(page, Ok(AgentCommand::SetRunePage(_))));
    }

    #[test]
    fn hechizos_o_runas_sin_la_forma_esperada_se_rechazan_como_desconocidos() {
        for raw in [
            json!({ "type": "set-summoner-spells", "spell1Id": 4, "spell2Id": 4 }),
            json!({ "type": "set-summoner-spells" }),
            json!({ "type": "set-rune-page", "primaryStyleId": 8000, "subStyleId": 8300 }),
        ] {
            assert_eq!(
                AgentCommand::parse(&raw),
                Err(CommandError::Unknown),
                "{raw}"
            );
        }
    }

    #[test]
    fn rechaza_un_comando_de_campeon_sin_un_campeon_valido() {
        for raw in [
            json!({ "type": "lock-champion" }),
            json!({ "type": "lock-champion", "championId": 0 }),
            json!({ "type": "hover-champion", "championId": -3 }),
            json!({ "type": "hover-champion", "championId": 1.5 }),
            json!({ "type": "hover-champion", "championId": "103" }),
            json!({ "type": "hover-champion", "championId": 70_000 }),
        ] {
            assert_eq!(
                AgentCommand::parse(&raw),
                Err(CommandError::Unknown),
                "{raw}"
            );
        }
    }

    #[test]
    fn solo_el_ping_no_necesita_el_cliente() {
        assert!(!AgentCommand::Ping.needs_client());
        assert!(AgentCommand::AcceptReadyCheck.needs_client());
        assert!(AgentCommand::DeclineReadyCheck.needs_client());
    }

    #[test]
    fn los_codigos_de_error_son_los_del_contrato() {
        assert_eq!(CommandError::Unknown.error_code(), "unknown-command");
        assert_eq!(CommandError::ClientClosed.error_code(), "client-closed");
        assert_eq!(CommandError::WrongPhase.error_code(), "wrong-phase");
        assert_eq!(CommandError::LcuFailed.error_code(), "lcu-failed");
        assert_eq!(CommandError::Busy.error_code(), "busy");
        assert_eq!(CommandError::NotYourTurn.error_code(), "not-your-turn");
        assert_eq!(
            CommandError::ChampionNotAllowed.error_code(),
            "champion-not-allowed"
        );
        assert_eq!(CommandError::RunePagesFull.error_code(), "rune-pages-full");
        assert_eq!(CommandError::SkinNotOwned.error_code(), "skin-not-owned");
        assert_eq!(
            CommandError::RecommendationNotFound.error_code(),
            "recommendation-not-found"
        );
        assert_eq!(
            CommandError::QueueNotAvailable.error_code(),
            "queue-not-available"
        );
        assert_eq!(
            CommandError::FriendNotFound.error_code(),
            "friend-not-found"
        );
        assert_eq!(
            CommandError::NotLobbyLeader.error_code(),
            "not-lobby-leader"
        );
        assert_eq!(
            CommandError::PositionsNotUsed.error_code(),
            "positions-not-used"
        );
        assert_eq!(
            CommandError::PositionsMissing.error_code(),
            "positions-missing"
        );
    }

    #[test]
    fn acepta_apply_recommended_runes_con_un_indice_de_0_a_2() {
        let first = crate::recommended_runes::RecommendationIndex::FIRST;

        assert_eq!(
            AgentCommand::parse(&json!({ "type": "apply-recommended-runes", "index": 0 })),
            Ok(AgentCommand::ApplyRecommendedRunes(first))
        );
        for raw in [
            json!({ "type": "apply-recommended-runes" }),
            json!({ "type": "apply-recommended-runes", "index": 3 }),
            json!({ "type": "apply-recommended-runes", "index": -1 }),
            json!({ "type": "apply-recommended-runes", "index": "0" }),
            json!({ "type": "apply-recommended-runes", "index": 0.5 }),
            json!({ "type": "apply-recommended-runes", "selectedPerkIds": [8021] }),
        ] {
            assert_eq!(
                AgentCommand::parse(&raw),
                Err(CommandError::Unknown),
                "{raw}"
            );
        }
    }

    #[test]
    fn acepta_select_skin_con_su_skin_y_rechaza_un_id_invalido() {
        let skin = crate::skins::SkinId::from_lcu(202_002).unwrap();

        assert_eq!(
            AgentCommand::parse(&json!({ "type": "select-skin", "skinId": 202_002 })),
            Ok(AgentCommand::SelectSkin(skin))
        );
        for raw in [
            json!({ "type": "select-skin" }),
            json!({ "type": "select-skin", "skinId": 0 }),
            json!({ "type": "select-skin", "skinId": "202002" }),
            json!({ "type": "select-skin", "skinId": 2.5 }),
            json!({ "type": "select-skin", "skinId": 100_000_000 }),
        ] {
            assert_eq!(
                AgentCommand::parse(&raw),
                Err(CommandError::Unknown),
                "{raw}"
            );
        }
    }

    #[test]
    fn acepta_los_comandos_del_lobby_con_sus_datos() {
        use crate::custom_lobby_template::CustomLobbyTemplate;
        use crate::position::{LobbyPosition, PositionChoice};
        use crate::queue_catalog::QueueId;

        let cases = [
            (
                json!({ "type": "load-lobby-options" }),
                LobbyCommand::LoadOptions,
            ),
            (
                json!({ "type": "start-matchmaking" }),
                LobbyCommand::StartMatchmaking,
            ),
            (
                json!({ "type": "stop-matchmaking" }),
                LobbyCommand::StopMatchmaking,
            ),
            (json!({ "type": "leave-lobby" }), LobbyCommand::Leave),
            (
                json!({ "type": "create-lobby", "queueId": 440 }),
                LobbyCommand::Create(QueueId::from_lcu(440).unwrap()),
            ),
            (
                json!({ "type": "create-custom-lobby", "template": "custom-aram" }),
                LobbyCommand::CreateCustom(CustomLobbyTemplate::Aram),
            ),
            (
                json!({ "type": "set-positions", "first": "FILL", "second": "UNSELECTED" }),
                LobbyCommand::SetPositions(
                    PositionChoice::new(LobbyPosition::Fill, LobbyPosition::Unselected).unwrap(),
                ),
            ),
        ];
        for (raw, command) in cases {
            assert_eq!(
                AgentCommand::parse(&raw),
                Ok(AgentCommand::Lobby(command)),
                "{raw}"
            );
        }
        let invite = AgentCommand::parse(
            &json!({ "type": "invite-friends", "friendIds": ["K7Q4MZAB", "R2D2C3PO"] }),
        );
        assert!(
            matches!(invite, Ok(AgentCommand::Lobby(LobbyCommand::InviteFriends(ids))) if ids.len() == 2)
        );
    }

    #[test]
    fn rechaza_los_comandos_del_lobby_sin_la_forma_esperada() {
        let ten: Vec<String> = (0..10).map(|_| "K7Q4MZAB".to_owned()).collect();
        for raw in [
            json!({ "type": "create-lobby" }),
            json!({ "type": "create-lobby", "queueId": 0 }),
            json!({ "type": "create-lobby", "queueId": "440" }),
            json!({ "type": "create-custom-lobby", "template": "urf" }),
            json!({ "type": "create-custom-lobby", "configuration": { "gameMode": "CLASSIC" } }),
            json!({ "type": "set-positions", "first": "TOP", "second": "TOP" }),
            json!({ "type": "set-positions", "first": "UNSELECTED", "second": "TOP" }),
            json!({ "type": "set-positions", "first": "top", "second": "jungle" }),
            json!({ "type": "invite-friends", "friendIds": [] }),
            json!({ "type": "invite-friends", "friendIds": ten }),
            json!({ "type": "invite-friends", "friendIds": ["K7Q4MZAB", "K7Q4MZAB"] }),
            json!({ "type": "invite-friends", "friendIds": [12_882_539] }),
            json!({ "type": "invite-friends", "friendIds": ["0387c8b5-4e18-5d05"] }),
        ] {
            assert_eq!(
                AgentCommand::parse(&raw),
                Err(CommandError::Unknown),
                "{raw}"
            );
        }
    }

    #[test]
    fn la_respuesta_se_escribe_como_command_result() {
        let done = CommandReply {
            command_id: "c1".to_owned(),
            result: Ok(()),
        };
        let failed = CommandReply {
            command_id: "c2".to_owned(),
            result: Err(CommandError::WrongPhase),
        };

        assert_eq!(
            done.into_message(),
            AgentMessage::CommandResult {
                command_id: "c1".to_owned(),
                ok: true,
                error_code: None,
            }
        );
        assert_eq!(
            failed.into_message(),
            AgentMessage::CommandResult {
                command_id: "c2".to_owned(),
                ok: false,
                error_code: Some("wrong-phase".to_owned()),
            }
        );
    }
}
