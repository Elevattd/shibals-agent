//! Caso de uso: ejecutar en el cliente de LoL un comando que llegó del server.
//!
//! Lo corre el vigilante del LCU ([`crate::watch_client`]), que es el dueño de la conexión. Antes
//! de tocar el LCU mira el estado: con el cliente cerrado o fuera de la fase que corresponde no
//! pide nada. En la champ select, la acción es la del jugador local que encontró el agente (nunca
//! llega de afuera) y el campeón tiene que estar entre los permitidos que contesta el LCU.

use shibals_domain::agent_command::{AgentCommand, CommandError};
use shibals_domain::champion_id::ChampionId;
use shibals_domain::game_phase::{AgentMode, GamePhase};
use shibals_domain::my_action::MyAction;

use crate::apply_recommended_runes::{ApplyRecommendedRunesError, apply_recommended_runes};
use crate::apply_rune_page::{ApplyRunePageError, apply_rune_page};
use crate::lobby_command::run_lobby_command;
use crate::lobby_memory::LobbyMemory;
use crate::ports::{LcuError, LcuPort};
use crate::select_skin::{SelectSkinError, select_skin};
use crate::watch_client::AgentStatus;

/// Ejecuta el comando con el estado actual del agente.
///
/// # Errors
///
/// [`CommandError::ClientClosed`] sin cliente, [`CommandError::WrongPhase`] fuera de la fase
/// del comando, [`CommandError::NotYourTurn`] sin ban ni pick en curso,
/// [`CommandError::ChampionNotAllowed`] con un campeón que no se permite,
/// [`CommandError::RunePagesFull`] si no hay lugar para la página "Shibals",
/// [`CommandError::SkinNotOwned`] con una skin que no está desbloqueada,
/// [`CommandError::RecommendationNotFound`] sin la recomendación pedida, los del lobby (ver
/// [`run_lobby_command`]), o [`CommandError::LcuFailed`] si el LCU no lo hizo.
pub async fn run_client_command<L: LcuPort>(
    lcu: &mut L,
    status: &AgentStatus,
    lobby: &mut LobbyMemory,
    command: AgentCommand,
) -> Result<(), CommandError> {
    if status.mode == AgentMode::Waiting {
        return Err(CommandError::ClientClosed);
    }
    let done = match command {
        AgentCommand::Ping => return Ok(()),
        AgentCommand::AcceptReadyCheck => {
            in_ready_check(status)?;
            lcu.accept_ready_check().await
        }
        AgentCommand::DeclineReadyCheck => {
            in_ready_check(status)?;
            lcu.decline_ready_check().await
        }
        AgentCommand::HoverChampion(champion) => {
            let action = my_allowed_action(lcu, status, champion).await?;
            lcu.hover_champion(action.action_id, champion).await
        }
        AgentCommand::LockChampion(champion) => {
            let action = my_allowed_action(lcu, status, champion).await?;
            lcu.lock_champion(action.action_id, champion).await
        }
        AgentCommand::SetSummonerSpells(spells) => {
            in_champ_select(status)?;
            lcu.set_summoner_spells(spells).await
        }
        AgentCommand::SetRunePage(page) => {
            in_champ_select(status)?;
            return apply_rune_page(lcu, page)
                .await
                .map_err(|error| rune_page_error_of(error, command));
        }
        AgentCommand::SelectSkin(skin) => {
            in_champ_select(status)?;
            return select_skin(lcu, status.my_skins.as_ref(), skin)
                .await
                .map_err(|error| skin_error_of(error, command));
        }
        AgentCommand::ApplyRecommendedRunes(index) => {
            in_champ_select(status)?;
            return apply_recommended_runes(lcu, status.recommended_runes.as_ref(), index)
                .await
                .map_err(|error| recommendation_error_of(error, command));
        }
        AgentCommand::Lobby(command) => {
            return run_lobby_command(lcu, status, lobby, command).await;
        }
    };
    done.map_err(|error| lcu_failure(error, command))
}

/// Hechizos, runas, skins y runas recomendadas: solo en la
/// champ select.
fn in_champ_select(status: &AgentStatus) -> Result<(), CommandError> {
    if status.phase == Some(GamePhase::ChampSelect) {
        Ok(())
    } else {
        Err(CommandError::WrongPhase)
    }
}

fn rune_page_error_of(error: ApplyRunePageError, command: AgentCommand) -> CommandError {
    match error {
        ApplyRunePageError::PagesFull => {
            tracing::info!("no hay lugar para la página de runas Shibals; no se borra ninguna");
            CommandError::RunePagesFull
        }
        ApplyRunePageError::Lcu(error) => lcu_failure(error, command),
    }
}

fn recommendation_error_of(
    error: ApplyRecommendedRunesError,
    command: AgentCommand,
) -> CommandError {
    match error {
        ApplyRecommendedRunesError::NotFound => CommandError::RecommendationNotFound,
        ApplyRecommendedRunesError::RunePage(error) => rune_page_error_of(error, command),
    }
}

fn skin_error_of(error: SelectSkinError, command: AgentCommand) -> CommandError {
    match error {
        SelectSkinError::NotOwned => CommandError::SkinNotOwned,
        SelectSkinError::Lcu(error) => lcu_failure(error, command),
    }
}

fn lcu_failure(error: LcuError, command: AgentCommand) -> CommandError {
    tracing::warn!(%error, ?command, "el LCU no pudo ejecutar el comando");
    command_error_of(error)
}

fn in_ready_check(status: &AgentStatus) -> Result<(), CommandError> {
    if status.phase == Some(GamePhase::ReadyCheck) {
        Ok(())
    } else {
        Err(CommandError::WrongPhase)
    }
}

/// La acción en curso del jugador, si el campeón está permitido para ella. La lista se pide al
/// LCU en el momento (no la que se mandó a la web), así un campeón que alguien acaba de elegir se
/// rechaza sin tocar la acción. Un campeón baneado o confirmado se rechaza siempre: el LCU lo
/// deja en sus listas y, si se lo mandan, contesta 2xx sin hacer nada. Una lista sin campeones
/// (el `[-1]` del LCU al empezar los bans) no limita: decide el LCU.
async fn my_allowed_action<L: LcuPort>(
    lcu: &mut L,
    status: &AgentStatus,
    champion: ChampionId,
) -> Result<MyAction, CommandError> {
    if status.phase != Some(GamePhase::ChampSelect) {
        return Err(CommandError::WrongPhase);
    }
    let champ_select = status
        .champ_select
        .as_ref()
        .ok_or(CommandError::NotYourTurn)?;
    let action = champ_select.my_action.ok_or(CommandError::NotYourTurn)?;
    if champ_select.is_taken(champion) {
        return Err(CommandError::ChampionNotAllowed);
    }
    let allowed = lcu
        .allowed_champions(action.kind)
        .await
        .map_err(command_error_of)?;
    if !allowed.is_empty() && !allowed.contains(&champion) {
        return Err(CommandError::ChampionNotAllowed);
    }
    Ok(action)
}

/// Lo que se le contesta al server cuando falla el LCU.
pub(crate) const fn command_error_of(error: LcuError) -> CommandError {
    match error {
        LcuError::NotConnected | LcuError::Disconnected => CommandError::ClientClosed,
        LcuError::Unreachable | LcuError::Rejected | LcuError::UnexpectedResponse => {
            CommandError::LcuFailed
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shibals_domain::agent_command::{AgentCommand, CommandError};
    use shibals_domain::champ_select::{
        AllowedChampions, Bans, ChampSelect, Stage, Team, TeamBans,
    };
    use shibals_domain::champion_id::ChampionId;
    use shibals_domain::game_phase::{AgentMode, GamePhase};
    use shibals_domain::my_action::{ActionKind, MyAction};
    use shibals_domain::recommended_runes::{RecommendationIndex, RecommendedRunes};
    use shibals_domain::rune_page::{RunePage, SummonerSpells};
    use shibals_domain::skins::{MySkins, SkinId};

    use crate::lobby_memory::LobbyMemory;
    use crate::ports::LcuError;
    use crate::test_support::fake_lcu::{FakeLcu, LcuCall};
    use crate::watch_client::AgentStatus;

    /// `run_client_command` sin nada del lobby en memoria.
    async fn run_client_command(
        lcu: &mut FakeLcu,
        status: &AgentStatus,
        command: AgentCommand,
    ) -> Result<(), CommandError> {
        super::run_client_command(lcu, status, &mut LobbyMemory::new(1), command).await
    }

    fn attentive_in(phase: GamePhase) -> AgentStatus {
        AgentStatus {
            mode: AgentMode::Attentive,
            phase: Some(phase),
            ..AgentStatus::WAITING
        }
    }

    fn champion(id: i64) -> ChampionId {
        ChampionId::from_lcu(id).unwrap()
    }

    /// En la champ select con mi pick (acción 8) en curso, o sin acción.
    fn in_champ_select(kind: Option<ActionKind>) -> AgentStatus {
        AgentStatus {
            champ_select: Some(ChampSelect {
                stage: Stage::Picks,
                time_left_ms: Some(20_000),
                my_cell_id: 2,
                my_action: kind.map(|kind| MyAction {
                    action_id: 8,
                    kind,
                    champion_id: None,
                }),
                my_team: Team::new(),
                their_team: Team::new(),
                bans: Bans::default(),
                allowed_champion_ids: Some(AllowedChampions::new()),
                selected_skin_id: None,
                completed_actions: 0,
            }),
            ..attentive_in(GamePhase::ChampSelect)
        }
    }

    fn lcu_allowing(ids: &[i64]) -> FakeLcu {
        let mut lcu = FakeLcu::in_phase(GamePhase::ChampSelect);
        lcu.allowed = Ok(AllowedChampions::truncated_from(
            ids.iter().map(|id| champion(*id)),
        ));
        lcu
    }

    #[tokio::test]
    async fn hover_y_lock_usan_mi_accion_y_validan_con_los_permitidos_del_lcu() {
        let mut lcu = lcu_allowing(&[103, 222]);
        let status = in_champ_select(Some(ActionKind::Pick));

        let hover = run_client_command(
            &mut lcu,
            &status,
            AgentCommand::HoverChampion(champion(103)),
        )
        .await;
        let lock =
            run_client_command(&mut lcu, &status, AgentCommand::LockChampion(champion(103))).await;

        assert_eq!((hover, lock), (Ok(()), Ok(())));
        assert_eq!(
            lcu.calls,
            vec![
                LcuCall::AllowedChampions(ActionKind::Pick),
                LcuCall::HoverChampion(8, champion(103)),
                LcuCall::AllowedChampions(ActionKind::Pick),
                LcuCall::LockChampion(8, champion(103)),
            ]
        );
    }

    #[tokio::test]
    async fn un_ban_pide_la_lista_de_baneables() {
        let mut lcu = lcu_allowing(&[157]);

        let result = run_client_command(
            &mut lcu,
            &in_champ_select(Some(ActionKind::Ban)),
            AgentCommand::LockChampion(champion(157)),
        )
        .await;

        assert_eq!(result, Ok(()));
        assert_eq!(
            lcu.calls.first(),
            Some(&LcuCall::AllowedChampions(ActionKind::Ban))
        );
    }

    #[tokio::test]
    async fn lock_sin_turno_da_not_your_turn_sin_llamar_al_lcu() {
        let mut lcu = lcu_allowing(&[103]);

        let result = run_client_command(
            &mut lcu,
            &in_champ_select(None),
            AgentCommand::LockChampion(champion(103)),
        )
        .await;

        assert_eq!(result, Err(CommandError::NotYourTurn));
        assert_eq!(lcu.calls, Vec::new());
    }

    #[tokio::test]
    async fn un_campeon_fuera_de_los_permitidos_no_toca_la_accion() {
        let mut lcu = lcu_allowing(&[222]);

        let result = run_client_command(
            &mut lcu,
            &in_champ_select(Some(ActionKind::Pick)),
            AgentCommand::HoverChampion(champion(103)),
        )
        .await;

        assert_eq!(result, Err(CommandError::ChampionNotAllowed));
        assert_eq!(lcu.calls, vec![LcuCall::AllowedChampions(ActionKind::Pick)]);
    }

    #[tokio::test]
    async fn si_el_lcu_todavia_no_armo_la_lista_decide_el_lcu() {
        let mut lcu = lcu_allowing(&[]);

        let result = run_client_command(
            &mut lcu,
            &in_champ_select(Some(ActionKind::Ban)),
            AgentCommand::HoverChampion(champion(950)),
        )
        .await;

        assert_eq!(result, Ok(()));
        assert_eq!(
            lcu.calls.last(),
            Some(&LcuCall::HoverChampion(8, champion(950)))
        );
    }

    #[tokio::test]
    async fn un_campeon_baneado_se_rechaza_aunque_el_lcu_lo_liste_sin_tocar_el_lcu() {
        let mut lcu = lcu_allowing(&[266, 84]);
        let mut status = in_champ_select(Some(ActionKind::Pick));
        if let Some(champ_select) = status.champ_select.as_mut() {
            champ_select.bans.my_team = TeamBans::truncated_from([champion(266)]);
        }

        let result =
            run_client_command(&mut lcu, &status, AgentCommand::LockChampion(champion(266))).await;

        assert_eq!(result, Err(CommandError::ChampionNotAllowed));
        assert_eq!(lcu.calls, Vec::new());
    }

    #[tokio::test]
    async fn marcar_fuera_de_la_champ_select_da_wrong_phase() {
        let mut lcu = lcu_allowing(&[103]);

        let result = run_client_command(
            &mut lcu,
            &attentive_in(GamePhase::Lobby),
            AgentCommand::HoverChampion(champion(103)),
        )
        .await;

        assert_eq!(result, Err(CommandError::WrongPhase));
        assert_eq!(lcu.calls, Vec::new());
    }

    #[tokio::test]
    async fn en_el_ready_check_acepta_y_rechaza_en_el_lcu() {
        let mut lcu = FakeLcu::in_phase(GamePhase::ReadyCheck);
        let status = attentive_in(GamePhase::ReadyCheck);

        let accepted = run_client_command(&mut lcu, &status, AgentCommand::AcceptReadyCheck).await;
        let declined = run_client_command(&mut lcu, &status, AgentCommand::DeclineReadyCheck).await;

        assert_eq!((accepted, declined), (Ok(()), Ok(())));
        assert_eq!(
            lcu.calls,
            vec![LcuCall::AcceptReadyCheck, LcuCall::DeclineReadyCheck]
        );
    }

    #[tokio::test]
    async fn fuera_del_ready_check_no_toca_el_lcu() {
        let mut lcu = FakeLcu::in_phase(GamePhase::Lobby);

        let result = run_client_command(
            &mut lcu,
            &attentive_in(GamePhase::Matchmaking),
            AgentCommand::AcceptReadyCheck,
        )
        .await;

        assert_eq!(result, Err(CommandError::WrongPhase));
        assert_eq!(lcu.calls, Vec::new());
    }

    #[tokio::test]
    async fn con_el_cliente_cerrado_contesta_client_closed() {
        let mut lcu = FakeLcu::in_phase(GamePhase::ReadyCheck);

        let result = run_client_command(
            &mut lcu,
            &AgentStatus::WAITING,
            AgentCommand::DeclineReadyCheck,
        )
        .await;

        assert_eq!(result, Err(CommandError::ClientClosed));
        assert_eq!(lcu.calls, Vec::new());
    }

    #[tokio::test]
    async fn si_el_lcu_falla_contesta_lcu_failed() {
        let mut lcu = FakeLcu::in_phase(GamePhase::ReadyCheck);
        lcu.command_result = Err(LcuError::UnexpectedResponse);

        let result = run_client_command(
            &mut lcu,
            &attentive_in(GamePhase::ReadyCheck),
            AgentCommand::AcceptReadyCheck,
        )
        .await;

        assert_eq!(result, Err(CommandError::LcuFailed));
    }

    fn spells() -> SummonerSpells {
        SummonerSpells::parse(&json!({ "spell1Id": 4, "spell2Id": 14 })).unwrap()
    }

    fn page() -> RunePage {
        RunePage::parse(&json!({
            "primaryStyleId": 8000,
            "subStyleId": 8300,
            "selectedPerkIds": [8005, 9111, 9104, 8014, 8347, 8304, 5008, 5008, 5001],
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn en_la_champ_select_pone_los_hechizos() {
        let mut lcu = FakeLcu::in_phase(GamePhase::ChampSelect);

        let result = run_client_command(
            &mut lcu,
            &attentive_in(GamePhase::ChampSelect),
            AgentCommand::SetSummonerSpells(spells()),
        )
        .await;

        assert_eq!(result, Ok(()));
        assert_eq!(lcu.calls, vec![LcuCall::SetSummonerSpells(spells())]);
    }

    #[tokio::test]
    async fn hechizos_y_runas_fuera_de_la_champ_select_no_tocan_el_lcu() {
        let mut lcu = FakeLcu::in_phase(GamePhase::Lobby);
        let status = attentive_in(GamePhase::Lobby);

        let set_spells = AgentCommand::SetSummonerSpells(spells());
        let spells_result = run_client_command(&mut lcu, &status, set_spells).await;
        let runes_result =
            run_client_command(&mut lcu, &status, AgentCommand::SetRunePage(page())).await;

        assert_eq!(spells_result, Err(CommandError::WrongPhase));
        assert_eq!(runes_result, Err(CommandError::WrongPhase));
        assert_eq!(lcu.calls, Vec::new());
    }

    #[tokio::test]
    async fn elegir_una_skin_valida_contra_las_desbloqueadas_y_fuera_de_la_seleccion_no() {
        let mut lcu = FakeLcu::in_phase(GamePhase::ChampSelect);
        let mut status = in_champ_select(None);
        status.my_skins =
            Some(MySkins::from_carousel(br#"[{"id": 222001, "unlocked": true}]"#).unwrap());
        let owned = SkinId::from_lcu(222_001).unwrap();
        let locked = SkinId::from_lcu(222_002).unwrap();

        let chosen = run_client_command(&mut lcu, &status, AgentCommand::SelectSkin(owned)).await;
        let refused = run_client_command(&mut lcu, &status, AgentCommand::SelectSkin(locked)).await;
        let in_lobby = run_client_command(
            &mut lcu,
            &attentive_in(GamePhase::Lobby),
            AgentCommand::SelectSkin(owned),
        )
        .await;

        assert_eq!(chosen, Ok(()));
        assert_eq!(refused, Err(CommandError::SkinNotOwned));
        assert_eq!(in_lobby, Err(CommandError::WrongPhase));
        assert_eq!(lcu.calls, vec![LcuCall::SelectSkin(owned)]);
    }

    #[tokio::test]
    async fn con_las_paginas_llenas_contesta_rune_pages_full() {
        let mut lcu = FakeLcu {
            can_add_rune_page: false,
            ..FakeLcu::in_phase(GamePhase::ChampSelect)
        };

        let result = run_client_command(
            &mut lcu,
            &attentive_in(GamePhase::ChampSelect),
            AgentCommand::SetRunePage(page()),
        )
        .await;

        assert_eq!(result, Err(CommandError::RunePagesFull));
    }

    #[tokio::test]
    async fn aplica_una_recomendada_del_estado_y_sin_ella_no_toca_el_lcu() {
        let mut lcu = FakeLcu::in_phase(GamePhase::ChampSelect);
        let mut status = attentive_in(GamePhase::ChampSelect);
        status.recommended_runes = Some(
            RecommendedRunes::from_lcu(
                br#"[{"primaryPerkStyleId": 8100, "secondaryPerkStyleId": 8300,
                      "perks": [{"id": 9923}, {"id": 8126}, {"id": 8137}, {"id": 8106},
                                {"id": 8347}, {"id": 8321}, {"id": 5008}, {"id": 5008},
                                {"id": 5001}]}]"#,
            )
            .unwrap(),
        );
        let first = RecommendationIndex::from_command(0).unwrap();
        let second = RecommendationIndex::from_command(1).unwrap();

        let applied = run_client_command(
            &mut lcu,
            &status,
            AgentCommand::ApplyRecommendedRunes(first),
        )
        .await;
        let missing = run_client_command(
            &mut lcu,
            &status,
            AgentCommand::ApplyRecommendedRunes(second),
        )
        .await;
        let in_lobby = run_client_command(
            &mut lcu,
            &attentive_in(GamePhase::Lobby),
            AgentCommand::ApplyRecommendedRunes(first),
        )
        .await;

        let expected = status
            .recommended_runes
            .unwrap()
            .get(first)
            .unwrap()
            .runes();
        assert_eq!(applied, Ok(()));
        assert_eq!(missing, Err(CommandError::RecommendationNotFound));
        assert_eq!(in_lobby, Err(CommandError::WrongPhase));
        assert_eq!(
            lcu.calls,
            vec![
                LcuCall::RunePages,
                LcuCall::CanAddRunePage,
                LcuCall::CreateRunePage(expected)
            ]
        );
    }
}
