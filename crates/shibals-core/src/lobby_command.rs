//! Caso de uso: armar la partida desde el celular (lobby, líneas, amigos y búsqueda).
//!
//! Nada de lo que llega de afuera va directo a una ruta o a un cuerpo del LCU: la cola tiene que
//! estar entre las que el agente leyó del cliente, los amigos se buscan en su mapa de ids opacos
//! y la personalizada sale de una plantilla fija. Con la fase o el líder equivocados se contesta
//! sin tocar el LCU.

use shibals_domain::agent_command::{CommandError, FriendIds, LobbyCommand};
use shibals_domain::custom_lobby_template::CustomLobbyRequest;
use shibals_domain::friend_directory::Invitees;
use shibals_domain::game_phase::GamePhase;
use shibals_domain::lobby::Lobby;
use shibals_domain::position::PositionPair;
use shibals_domain::queue_catalog::QueueCatalog;

use crate::client_command::command_error_of;
use crate::lobby_memory::LobbyMemory;
use crate::ports::{LcuError, LcuPort};
use crate::watch_client::AgentStatus;

/// Fases en las que se pueden pedir las colas y los amigos.
pub const OPTIONS_PHASES: [GamePhase; 3] =
    [GamePhase::Idle, GamePhase::Lobby, GamePhase::Matchmaking];

/// Fases en las que se puede crear (o cambiar) el lobby.
const CREATE_PHASES: [GamePhase; 2] = [GamePhase::Idle, GamePhase::Lobby];

/// Ejecuta un comando del lobby.
///
/// # Errors
///
/// [`CommandError::WrongPhase`] fuera de la fase del comando (o sin lobby),
/// [`CommandError::QueueNotAvailable`] con una cola que no está entre las del cliente,
/// [`CommandError::FriendNotFound`] con un id que no está en el mapa de amigos,
/// [`CommandError::NotLobbyLeader`] si buscar no le toca, [`CommandError::PositionsNotUsed`] o
/// [`CommandError::PositionsMissing`] según las líneas, o [`CommandError::LcuFailed`] si el LCU
/// no lo hizo.
pub async fn run_lobby_command<L: LcuPort>(
    lcu: &mut L,
    status: &AgentStatus,
    memory: &mut LobbyMemory,
    command: LobbyCommand,
) -> Result<(), CommandError> {
    let done = match command {
        LobbyCommand::LoadOptions => return load_options(lcu, status, memory).await,
        LobbyCommand::Create(queue) => {
            in_phase(status, &CREATE_PHASES)?;
            if catalog_of(lcu, memory).await?.find(queue).is_none() {
                return Err(CommandError::QueueNotAvailable);
            }
            leave_someone_elses_lobby(lcu, status).await?;
            lcu.create_lobby(queue).await
        }
        LobbyCommand::CreateCustom(template) => {
            in_phase(status, &CREATE_PHASES)?;
            leave_someone_elses_lobby(lcu, status).await?;
            let request = CustomLobbyRequest::new(template, memory.next_random());
            lcu.create_custom_lobby(request).await
        }
        LobbyCommand::SetPositions(choice) => {
            let lobby = lobby_in(status, GamePhase::Lobby)?;
            if !lobby.uses_positions {
                return Err(CommandError::PositionsNotUsed);
            }
            lcu.set_positions(choice.pair()).await
        }
        LobbyCommand::InviteFriends(friends) => {
            lobby_in(status, GamePhase::Lobby)?;
            let invitees = invitees_of(memory, friends)?;
            lcu.invite(invitees).await
        }
        LobbyCommand::StartMatchmaking => {
            ready_to_search(&lobby_in(status, GamePhase::Lobby)?)?;
            lcu.start_matchmaking().await
        }
        LobbyCommand::StopMatchmaking => {
            in_phase(status, &[GamePhase::Matchmaking])?;
            lcu.stop_matchmaking().await
        }
        LobbyCommand::Leave => {
            in_phase(status, &[GamePhase::Lobby])?;
            lcu.leave_lobby().await
        }
    };
    done.map_err(|error| lcu_failure(error, command))
}

/// Lee las colas (si todavía no las tiene) y los amigos, con ids nuevos.
async fn load_options<L: LcuPort>(
    lcu: &mut L,
    status: &AgentStatus,
    memory: &mut LobbyMemory,
) -> Result<(), CommandError> {
    in_phase(status, &OPTIONS_PHASES)?;
    catalog_of(lcu, memory).await?;
    let friends = lcu
        .friends()
        .await
        .map_err(|error| lcu_failure(error, LobbyCommand::LoadOptions))?;
    tracing::debug!(friends = friends.len(), "amigos invitables");
    memory.remember_friends(&friends);
    Ok(())
}

/// Las colas del cliente: las de la memoria o, la primera vez en la sesión, las del LCU.
async fn catalog_of<L: LcuPort>(
    lcu: &mut L,
    memory: &mut LobbyMemory,
) -> Result<QueueCatalog, CommandError> {
    if let Some(catalog) = memory.catalog() {
        return Ok(*catalog);
    }
    let catalog = lcu
        .queues()
        .await
        .map_err(|error| lcu_failure(error, LobbyCommand::LoadOptions))?;
    tracing::debug!(queues = catalog.queues().len(), "colas disponibles");
    memory.remember_catalog(catalog);
    Ok(catalog)
}

/// Si el jugador está en el lobby de otro, sale primero: el LCU no deja crear uno siendo
/// miembro (la web ya le avisó que iba a salir).
async fn leave_someone_elses_lobby<L: LcuPort>(
    lcu: &mut L,
    status: &AgentStatus,
) -> Result<(), CommandError> {
    match status.lobby.as_deref() {
        Some(lobby) if !lobby.is_leader => lcu
            .leave_lobby()
            .await
            .map_err(|error| lcu_failure(error, LobbyCommand::Leave)),
        _ => Ok(()),
    }
}

/// Los `summonerId` de los amigos pedidos, todos del mapa del agente; si falta uno, no se invita
/// a nadie.
fn invitees_of(memory: &LobbyMemory, friends: FriendIds) -> Result<Invitees, CommandError> {
    let directory = memory.directory().ok_or(CommandError::FriendNotFound)?;
    let mut invitees = Invitees::new();
    for friend in friends.as_slice() {
        let summoner = directory
            .summoner_of(*friend)
            .ok_or(CommandError::FriendNotFound)?;
        invitees
            .push(summoner)
            .map_err(|_| CommandError::FriendNotFound)?;
    }
    Ok(invitees)
}

/// Buscar es del líder, con sus líneas elegidas si la cola las pide.
fn ready_to_search(lobby: &Lobby) -> Result<(), CommandError> {
    if !lobby.is_leader {
        return Err(CommandError::NotLobbyLeader);
    }
    let my_positions_complete = lobby
        .me()
        .and_then(|me| me.positions)
        .is_some_and(PositionPair::is_complete);
    if lobby.uses_positions && (!my_positions_complete || !lobby.can_search) {
        return Err(CommandError::PositionsMissing);
    }
    Ok(())
}

/// El lobby actual, si el cliente está en esa fase.
fn lobby_in(status: &AgentStatus, phase: GamePhase) -> Result<Lobby, CommandError> {
    in_phase(status, &[phase])?;
    status
        .lobby
        .as_deref()
        .copied()
        .ok_or(CommandError::WrongPhase)
}

fn in_phase(status: &AgentStatus, phases: &[GamePhase]) -> Result<(), CommandError> {
    match status.phase {
        Some(phase) if phases.contains(&phase) => Ok(()),
        _ => Err(CommandError::WrongPhase),
    }
}

fn lcu_failure(error: LcuError, command: LobbyCommand) -> CommandError {
    tracing::warn!(%error, ?command, "el LCU no pudo ejecutar el comando del lobby");
    command_error_of(error)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use shibals_domain::agent_command::{CommandError, FriendIds, LobbyCommand};
    use shibals_domain::custom_lobby_template::CustomLobbyTemplate;
    use shibals_domain::friend_directory::{
        Friend, FriendId, FriendList, FriendStatus, Invitees, PlayerName, SummonerId,
    };
    use shibals_domain::game_phase::{AgentMode, GamePhase};
    use shibals_domain::lobby::{Lobby, LobbyMember, LobbyMembers};
    use shibals_domain::position::{LobbyPosition, PositionChoice, PositionPair};
    use shibals_domain::queue_catalog::{QueueCatalog, QueueId};

    use super::run_lobby_command;
    use crate::lobby_memory::LobbyMemory;
    use crate::test_support::fake_lcu::{FakeLcu, LcuCall};
    use crate::watch_client::AgentStatus;

    fn queue(id: i64) -> QueueId {
        QueueId::from_lcu(id).unwrap()
    }

    /// Un catálogo con Reclutamiento (400) y ARAM (450).
    fn catalog() -> QueueCatalog {
        let raw = serde_json::json!([
            {
                "id": 400, "description": "Draft Pick", "gameMode": "CLASSIC", "mapId": 11,
                "queueAvailability": "Available", "isVisible": true,
                "maximumParticipantListSize": 5, "showPositionSelector": true,
                "gameSelectCategory": "kPvP",
            },
            {
                "id": 450, "description": "ARAM", "gameMode": "ARAM", "mapId": 12,
                "queueAvailability": "Available", "isVisible": true,
                "maximumParticipantListSize": 5, "gameSelectCategory": "kPvP",
            },
        ]);
        QueueCatalog::from_lcu(&serde_json::to_vec(&raw).unwrap()).unwrap()
    }

    fn friends() -> FriendList {
        FriendList::truncated_from([Friend {
            name: PlayerName::truncated("Amigo#LAS"),
            status: FriendStatus::Available,
            summoner_id: SummonerId::from_lcu(77).unwrap(),
        }])
    }

    fn lcu_in(phase: GamePhase) -> FakeLcu {
        let mut lcu = FakeLcu::in_phase(phase);
        *lcu.queues = Ok(catalog());
        *lcu.friends = Ok(friends());
        lcu
    }

    fn status_in(phase: GamePhase, lobby: Option<&Lobby>) -> AgentStatus {
        AgentStatus {
            mode: AgentMode::Attentive,
            phase: Some(phase),
            lobby: lobby.map(|lobby| std::sync::Arc::new(*lobby)),
            ..AgentStatus::WAITING
        }
    }

    /// Un lobby de Flex con el jugador; `leader` y `positions` a elección.
    fn lobby(leader: bool, positions: PositionPair) -> Lobby {
        Lobby {
            queue_id: Some(queue(440)),
            map_id: Some(11),
            custom: false,
            uses_positions: true,
            max_players: 5,
            is_leader: leader,
            can_search: positions.is_complete(),
            members: LobbyMembers::truncated_from([LobbyMember {
                name: PlayerName::truncated("Yo#LAS"),
                is_me: true,
                is_leader: leader,
                positions: Some(positions),
                summoner_id: SummonerId::from_lcu(11),
            }]),
            ..Lobby::default()
        }
    }

    fn mid_top() -> PositionPair {
        PositionPair {
            first: LobbyPosition::Middle,
            second: LobbyPosition::Top,
        }
    }

    async fn run(
        lcu: &mut FakeLcu,
        status: &AgentStatus,
        memory: &mut LobbyMemory,
        command: LobbyCommand,
    ) -> Result<(), CommandError> {
        run_lobby_command(lcu, status, memory, command).await
    }

    /// La memoria después de `load-lobby-options`, con su id del amigo.
    async fn loaded() -> (LobbyMemory, FriendId) {
        let mut memory = LobbyMemory::new(5);
        let mut lcu = lcu_in(GamePhase::Idle);
        run(
            &mut lcu,
            &status_in(GamePhase::Idle, None),
            &mut memory,
            LobbyCommand::LoadOptions,
        )
        .await
        .unwrap();
        let id = memory.options().unwrap().friends.as_slice()[0].friend_id;
        (memory, id)
    }

    #[tokio::test]
    async fn load_lee_las_colas_una_vez_y_los_amigos_cada_vez() {
        let mut memory = LobbyMemory::new(5);
        let mut lcu = lcu_in(GamePhase::Idle);
        let status = status_in(GamePhase::Idle, None);

        run(&mut lcu, &status, &mut memory, LobbyCommand::LoadOptions)
            .await
            .unwrap();
        let first = memory.options().unwrap().friends.as_slice()[0].friend_id;
        run(&mut lcu, &status, &mut memory, LobbyCommand::LoadOptions)
            .await
            .unwrap();
        let second = memory.options().unwrap().friends.as_slice()[0].friend_id;

        assert_eq!(
            lcu.calls,
            [LcuCall::Queues, LcuCall::Friends, LcuCall::Friends]
        );
        assert_ne!(first, second);
        assert_eq!(memory.options().unwrap().queues.len(), 2);
    }

    #[tokio::test]
    async fn crea_el_lobby_de_una_cola_disponible() {
        let mut memory = LobbyMemory::new(5);
        let mut lcu = lcu_in(GamePhase::Idle);

        let result = run(
            &mut lcu,
            &status_in(GamePhase::Idle, None),
            &mut memory,
            LobbyCommand::Create(queue(450)),
        )
        .await;

        assert_eq!(result, Ok(()));
        assert_eq!(
            lcu.calls,
            [LcuCall::Queues, LcuCall::CreateLobby(queue(450))]
        );
    }

    #[tokio::test]
    async fn una_cola_que_no_esta_no_llega_al_lcu() {
        let mut memory = LobbyMemory::new(5);
        let mut lcu = lcu_in(GamePhase::Idle);

        let result = run(
            &mut lcu,
            &status_in(GamePhase::Idle, None),
            &mut memory,
            LobbyCommand::Create(queue(1090)),
        )
        .await;

        assert_eq!(result, Err(CommandError::QueueNotAvailable));
        assert_eq!(lcu.calls, [LcuCall::Queues]);
    }

    #[tokio::test]
    async fn en_el_lobby_de_otro_sale_antes_de_crear() {
        let mut memory = LobbyMemory::new(5);
        let mut lcu = lcu_in(GamePhase::Lobby);
        let status = status_in(GamePhase::Lobby, Some(&lobby(false, mid_top())));

        let result = run(
            &mut lcu,
            &status,
            &mut memory,
            LobbyCommand::CreateCustom(CustomLobbyTemplate::PracticeTool),
        )
        .await;

        assert_eq!(result, Ok(()));
        assert_eq!(
            lcu.calls,
            [
                LcuCall::LeaveLobby,
                LcuCall::CreateCustomLobby(CustomLobbyTemplate::PracticeTool)
            ]
        );
    }

    #[tokio::test]
    async fn con_la_fase_equivocada_no_toca_el_lcu() {
        let mut memory = LobbyMemory::new(5);
        let cases = [
            (GamePhase::ChampSelect, LobbyCommand::LoadOptions),
            (GamePhase::Matchmaking, LobbyCommand::Create(queue(400))),
            (
                GamePhase::InProgress,
                LobbyCommand::CreateCustom(CustomLobbyTemplate::Aram),
            ),
            (GamePhase::Idle, LobbyCommand::StartMatchmaking),
            (GamePhase::Lobby, LobbyCommand::StopMatchmaking),
            (GamePhase::Matchmaking, LobbyCommand::Leave),
            (
                GamePhase::Idle,
                LobbyCommand::SetPositions(
                    PositionChoice::new(LobbyPosition::Top, LobbyPosition::Middle).unwrap(),
                ),
            ),
        ];
        for (phase, command) in cases {
            let mut lcu = lcu_in(phase);

            let result = run(&mut lcu, &status_in(phase, None), &mut memory, command).await;

            assert_eq!(result, Err(CommandError::WrongPhase), "{command:?}");
            assert_eq!(lcu.calls, [], "{command:?}");
        }
    }

    #[tokio::test]
    async fn buscar_es_del_lider_con_sus_lineas() {
        let mut memory = LobbyMemory::new(5);
        let unselected = PositionPair::default();
        let cases = [
            (lobby(false, mid_top()), Err(CommandError::NotLobbyLeader)),
            (lobby(true, unselected), Err(CommandError::PositionsMissing)),
            (lobby(true, mid_top()), Ok(())),
        ];
        for (current, expected) in cases {
            let mut lcu = lcu_in(GamePhase::Lobby);
            let status = status_in(GamePhase::Lobby, Some(&current));

            let result = run(
                &mut lcu,
                &status,
                &mut memory,
                LobbyCommand::StartMatchmaking,
            )
            .await;

            assert_eq!(result, expected);
            let searched = lcu.calls == [LcuCall::StartMatchmaking];
            assert_eq!(searched, expected.is_ok());
        }
    }

    #[tokio::test]
    async fn las_lineas_solo_en_una_cola_que_las_pide() {
        let mut memory = LobbyMemory::new(5);
        let choice = PositionChoice::new(LobbyPosition::Fill, LobbyPosition::Fill).unwrap();
        let aram = Lobby {
            uses_positions: false,
            ..lobby(true, mid_top())
        };
        let mut lcu = lcu_in(GamePhase::Lobby);

        let refused = run(
            &mut lcu,
            &status_in(GamePhase::Lobby, Some(&aram)),
            &mut memory,
            LobbyCommand::SetPositions(choice),
        )
        .await;
        let chosen = run(
            &mut lcu,
            &status_in(GamePhase::Lobby, Some(&lobby(false, mid_top()))),
            &mut memory,
            LobbyCommand::SetPositions(choice),
        )
        .await;

        assert_eq!(refused, Err(CommandError::PositionsNotUsed));
        assert_eq!(chosen, Ok(()));
        assert_eq!(lcu.calls, [LcuCall::SetPositions(choice.pair())]);
    }

    #[tokio::test]
    async fn invita_por_el_mapa_del_agente() {
        let (mut memory, id) = Box::pin(loaded()).await;
        let mut lcu = lcu_in(GamePhase::Lobby);
        let status = status_in(GamePhase::Lobby, Some(&lobby(true, mid_top())));

        let result = run(
            &mut lcu,
            &status,
            &mut memory,
            LobbyCommand::InviteFriends(FriendIds::truncated_from([id])),
        )
        .await;

        assert_eq!(result, Ok(()));
        assert_eq!(
            lcu.calls,
            [LcuCall::Invite(Invitees::truncated_from([
                SummonerId::from_lcu(77).unwrap()
            ]))]
        );
    }

    #[tokio::test]
    async fn un_amigo_desconocido_no_invita_a_nadie() {
        let (mut memory, id) = Box::pin(loaded()).await;
        let unknown = FriendId::parse("ZZZZZZZZ").unwrap();
        let mut lcu = lcu_in(GamePhase::Lobby);
        let status = status_in(GamePhase::Lobby, Some(&lobby(true, mid_top())));

        let result = run(
            &mut lcu,
            &status,
            &mut memory,
            LobbyCommand::InviteFriends(FriendIds::truncated_from([id, unknown])),
        )
        .await;

        assert_eq!(result, Err(CommandError::FriendNotFound));
        assert_eq!(lcu.calls, []);
    }

    #[tokio::test]
    async fn sin_pedir_los_amigos_no_se_puede_invitar() {
        let mut memory = LobbyMemory::new(5);
        let mut lcu = lcu_in(GamePhase::Lobby);
        let status = status_in(GamePhase::Lobby, Some(&lobby(true, mid_top())));

        let result = run(
            &mut lcu,
            &status,
            &mut memory,
            LobbyCommand::InviteFriends(FriendIds::truncated_from([
                FriendId::parse("K7Q4MZAB").unwrap()
            ])),
        )
        .await;

        assert_eq!(result, Err(CommandError::FriendNotFound));
        assert_eq!(lcu.calls, []);
    }

    proptest! {
        /// Un `friendId` o un `queueId` al azar (que no está en lo que leyó el agente) nunca
        /// llega a una ruta ni a un cuerpo del LCU.
        #[test]
        fn un_id_al_azar_nunca_llega_al_lcu(
            raw_friend in "[A-Z2-7]{8}",
            raw_queue in 1_i64..=99_999,
        ) {
            let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
            runtime.block_on(async {
                let (mut memory, known) = Box::pin(loaded()).await;
                let friend = FriendId::parse(&raw_friend).unwrap();
                let queue_id = QueueId::from_lcu(raw_queue).unwrap();
                let status = status_in(GamePhase::Lobby, Some(&lobby(true, mid_top())));
                let mut lcu = lcu_in(GamePhase::Lobby);

                let invited = run(
                    &mut lcu,
                    &status,
                    &mut memory,
                    LobbyCommand::InviteFriends(FriendIds::truncated_from([friend])),
                )
                .await;
                let created = run(&mut lcu, &status, &mut memory, LobbyCommand::Create(queue_id))
                    .await;

                let invite_reached = lcu.calls.iter().any(|call| matches!(call, LcuCall::Invite(_)));
                let create_reached = lcu
                    .calls
                    .iter()
                    .any(|call| matches!(call, LcuCall::CreateLobby(_)));
                prop_assert_eq!(invite_reached, friend == known);
                prop_assert_eq!(invited.is_ok(), friend == known);
                let available = [400, 450].contains(&raw_queue);
                prop_assert_eq!(create_reached, available);
                prop_assert_eq!(created.is_ok(), available);
                Ok(())
            })?;
        }
    }
}
