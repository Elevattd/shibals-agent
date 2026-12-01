//! Sesiones de la champ select del LCU (`tests/fixtures/champ-select/`) → el `champSelect` que ve
//! la web: bans, picks, turno de otro y finalización.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::fs;
use std::path::PathBuf;

use shibals_domain::champ_select::{ChampSelect, PickState, Position, Stage};
use shibals_domain::champ_select_session::LcuSession;
use shibals_domain::champion_id::ChampionId;
use shibals_domain::my_action::ActionKind;

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/champ-select")
        .join(format!("{name}.json"));
    fs::read_to_string(path).unwrap()
}

fn champ_select(name: &str) -> ChampSelect {
    let raw = fixture(name);
    let session: LcuSession<'_> = serde_json::from_str(&raw).unwrap();
    // Con una hora anterior a la del LCU, el tiempo queda tal cual lo dice la sesión.
    ChampSelect::from_session(&session, 0).unwrap()
}

fn champion(id: i64) -> ChampionId {
    ChampionId::from_lcu(id).unwrap()
}

#[test]
fn en_los_bans_encuentra_mi_ban_con_el_campeon_marcado() {
    let state = champ_select("bans-my-turn");

    assert_eq!(state.stage, Stage::Bans);
    assert_eq!(state.time_left_ms, Some(24_512));
    let action = state.my_action.unwrap();
    assert_eq!(
        (action.action_id, action.kind, action.champion_id),
        (3, ActionKind::Ban, Some(champion(157)))
    );
    assert!(state.bans.my_team.is_empty());
    assert_eq!(state.my_team.len(), 5);
    assert_eq!(
        state.my_team.as_slice()[4].position,
        Some(Position::Utility)
    );
}

#[test]
fn en_el_turno_de_otro_no_hay_accion_y_se_ven_los_bans_y_mi_intencion() {
    let state = champ_select("picks-other-turn");

    assert_eq!(state.stage, Stage::Picks);
    assert_eq!(state.my_action, None);
    assert_eq!(
        state.bans.my_team.as_slice(),
        &[champion(157), champion(238)]
    );
    assert_eq!(state.bans.their_team.as_slice(), &[champion(11)]);
    let members = state.my_team.as_slice();
    assert_eq!(
        (members[0].champion_id, members[0].pick_state),
        (Some(champion(86)), PickState::Hovering)
    );
    assert_eq!(
        (members[2].champion_id, members[2].pick_state),
        (Some(champion(103)), PickState::Intent)
    );
}

#[test]
fn en_mi_pick_se_ve_mi_hover_y_los_confirmados_de_los_dos_equipos() {
    let state = champ_select("picks-my-turn");

    let action = state.my_action.unwrap();
    assert_eq!(
        (action.action_id, action.kind, action.champion_id),
        (15, ActionKind::Pick, Some(champion(103)))
    );
    let mine = state.my_team.as_slice();
    assert_eq!(mine[0].pick_state, PickState::Locked);
    assert_eq!(mine[2].pick_state, PickState::Hovering);
    let theirs = state.their_team.as_slice();
    assert_eq!(
        (
            theirs[0].champion_id,
            theirs[0].pick_state,
            theirs[0].position
        ),
        (Some(champion(157)), PickState::Locked, None)
    );
}

#[test]
fn en_la_finalizacion_no_hay_accion_ni_tope() {
    let state = champ_select("finalization");

    assert_eq!(state.stage, Stage::Finalization);
    assert_eq!(state.time_left_ms, None);
    assert_eq!(state.my_action, None);
    assert_eq!(state.my_team.as_slice()[0].pick_state, PickState::Locked);
}

#[test]
fn de_las_sesiones_no_sale_nada_de_la_cuenta() {
    for name in [
        "bans-my-turn",
        "picks-other-turn",
        "picks-my-turn",
        "finalization",
        "real-bans-start",
        "real-bans-hovering",
        "real-picks-hovering",
        "real-finalization",
    ] {
        let json = serde_json::to_string(&champ_select(name)).unwrap();

        for leaked in [
            "JUGADOR",
            "TAG",
            "puuid",
            "summonerId",
            "sala",
            "gameId",
            "1001",
        ] {
            assert!(!json.contains(leaked), "{name}: {leaked}");
        }
    }
}

// Sesiones reales (del cliente, 30/11/2026): personalizada con draft, el jugador en la celda 0 y
// cuatro bots en su equipo, que ya tienen campeón y no tienen acciones.

#[test]
fn real_al_empezar_los_bans_ignora_la_transicion_y_encuentra_mi_ban() {
    let state = champ_select("real-bans-start");

    assert_eq!(state.stage, Stage::Bans);
    assert_eq!(state.time_left_ms, Some(34_000));
    let action = state.my_action.unwrap();
    assert_eq!(
        (action.action_id, action.kind, action.champion_id),
        (0, ActionKind::Ban, None)
    );
}

#[test]
fn real_mi_ban_marcado_y_los_bots_confirmados() {
    let state = champ_select("real-bans-hovering");

    assert_eq!(state.my_action.unwrap().champion_id, Some(champion(950)));
    let bots = &state.my_team.as_slice()[1..];
    assert!(
        bots.iter()
            .all(|member| member.pick_state == PickState::Locked && member.champion_id.is_some())
    );
}

#[test]
fn real_mi_pick_marcado_despues_de_banear() {
    let state = champ_select("real-picks-hovering");

    assert_eq!(state.stage, Stage::Picks);
    let action = state.my_action.unwrap();
    assert_eq!(
        (action.action_id, action.kind, action.champion_id),
        (6, ActionKind::Pick, Some(champion(62)))
    );
    assert_eq!(state.my_team.as_slice()[0].pick_state, PickState::Hovering);
    assert_eq!(state.bans.my_team.as_slice(), &[champion(950)]);
}

#[test]
fn real_finalizacion_con_mi_campeon_confirmado() {
    let state = champ_select("real-finalization");

    assert_eq!(state.stage, Stage::Finalization);
    assert_eq!(state.time_left_ms, Some(60_000));
    assert_eq!(state.my_action, None);
    let me = state.my_team.as_slice()[0];
    assert_eq!(
        (me.champion_id, me.pick_state),
        (Some(champion(62)), PickState::Locked)
    );
}
