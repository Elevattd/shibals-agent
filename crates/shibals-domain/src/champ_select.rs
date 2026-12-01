//! La champ select que ve la web: la sesión del LCU convertida al `champSelect` del
//! mensaje `state`. Puro: sin E/S.
//!
//! Privacidad: de cada jugador salen solo su celda, su posición y su campeón.

use serde::{Deserialize, Serialize};

use crate::bounded_list::BoundedList;
use crate::champ_select_session::{LcuAction, LcuMember, LcuSession};
use crate::champion_id::ChampionId;
use crate::my_action::{ActionKind, MyAction, find_my_action};
use crate::recommended_runes::RecommendedRunes;
use crate::skins::{MySkins, SkinId};

/// Jugadores por equipo como máximo.
pub const MAX_TEAM_SIZE: usize = 5;

/// Bans por equipo como máximo (5 en la selección de torneo; holgura para colas nuevas).
pub const MAX_BANS_PER_TEAM: usize = 10;

/// Tope de la lista de permitidos (hoy hay ~170 campeones).
pub const MAX_ALLOWED_CHAMPIONS: usize = 400;

/// Tope del tiempo de una etapa: una hora (el resto es holgura; lo mismo acepta el server).
const MAX_TIME_LEFT_MS: f64 = 3_600_000.0;

/// Campeones permitidos para la acción en curso (`pickable-` o `bannable-champion-ids`).
pub type AllowedChampions = BoundedList<ChampionId, MAX_ALLOWED_CHAMPIONS>;

/// Un equipo.
pub type Team = BoundedList<Member, MAX_TEAM_SIZE>;

/// Los bans de un equipo.
pub type TeamBans = BoundedList<ChampionId, MAX_BANS_PER_TEAM>;

/// Etapa de la selección, armada con el `timer.phase` del LCU y la acción en curso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    /// `PLANNING`: declarar la intención.
    Planning,
    /// `BAN_PICK` con un ban en curso.
    Bans,
    /// `BAN_PICK` sin bans en curso.
    Picks,
    /// `FINALIZATION`: ya eligieron todos.
    Finalization,
    /// `GAME_STARTING`: arranca la partida.
    Starting,
    /// Una etapa que el agente no conoce (no rompe nada).
    #[default]
    Unknown,
}

/// Posición asignada, con los nombres del LCU (`utility` es el soporte).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    /// Top.
    Top,
    /// Jungla.
    Jungle,
    /// Medio.
    Middle,
    /// Tirador.
    Bottom,
    /// Soporte.
    Utility,
}

impl Position {
    /// Interpreta la posición del LCU; vacía o desconocida es `None`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "top" => Some(Self::Top),
            "jungle" => Some(Self::Jungle),
            "middle" => Some(Self::Middle),
            "bottom" => Some(Self::Bottom),
            "utility" => Some(Self::Utility),
            _ => None,
        }
    }
}

/// Qué tan firme es el campeón de una celda.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PickState {
    /// Sin campeón.
    #[default]
    None,
    /// Lo declaró antes de su turno.
    Intent,
    /// Lo marcó en su turno (hover).
    Hovering,
    /// Lo confirmó.
    Locked,
}

/// Un jugador: celda, posición y campeón (nada de su cuenta).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    /// Celda.
    pub cell_id: u8,
    /// Posición asignada, si la cola asigna.
    pub position: Option<Position>,
    /// Campeón, si hay.
    pub champion_id: Option<ChampionId>,
    /// Qué tan firme es.
    pub pick_state: PickState,
}

/// Campeones baneados por cada equipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bans {
    /// Del equipo del jugador.
    pub my_team: TeamBans,
    /// Del rival.
    pub their_team: TeamBans,
}

/// La champ select en curso: el `champSelect` del mensaje `state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampSelect {
    /// Etapa.
    pub stage: Stage,
    /// Milisegundos que le quedan a la etapa al leerla, o `None` si no tiene tope.
    pub time_left_ms: Option<u32>,
    /// Celda del jugador.
    pub my_cell_id: u8,
    /// El ban o pick que le toca ahora.
    pub my_action: Option<MyAction>,
    /// Equipo del jugador.
    pub my_team: Team,
    /// Equipo rival.
    pub their_team: Team,
    /// Bans.
    pub bans: Bans,
    /// Permitidos para `my_action` (vacía sin acción; la llena el core con el LCU). `None` es
    /// "sin límite": el LCU todavía no armó la lista (al empezar los bans contesta
    /// `[-1]`); la web muestra todos y el LCU valida.
    pub allowed_champion_ids: Option<AllowedChampions>,
    /// Skin (o chroma) elegida por el jugador, en la PC o desde el celular. Sale en el
    /// mensaje por [`ChampSelectState`], después de las skins.
    #[serde(skip)]
    pub selected_skin_id: Option<SkinId>,
    /// Cuántas acciones están hechas: si cambia, la lista de permitidos puede haber cambiado.
    /// No se manda al server.
    #[serde(skip)]
    pub completed_actions: u16,
}

impl ChampSelect {
    /// Convierte la sesión del LCU. `now_epoch_ms` es la hora de la PC (ms desde 1970), para
    /// llevar el tiempo de la etapa a este instante. `None` si la celda del jugador no es válida
    /// (la sesión todavía no está armada).
    #[must_use]
    pub fn from_session(session: &LcuSession<'_>, now_epoch_ms: u64) -> Option<Self> {
        let my_cell_id = u8::try_from(session.local_player_cell_id).ok()?;
        Some(Self {
            stage: stage_of(session),
            time_left_ms: time_left_of(session, now_epoch_ms),
            my_cell_id,
            my_action: find_my_action(session),
            my_team: team_of(session, &session.my_team),
            their_team: team_of(session, &session.their_team),
            bans: bans_of(session),
            allowed_champion_ids: Some(AllowedChampions::new()),
            selected_skin_id: my_member(session)
                .and_then(|member| SkinId::from_lcu(member.selected_skin_id)),
            completed_actions: u16::try_from(
                session
                    .all_actions()
                    .filter(|action| action.completed)
                    .count(),
            )
            .unwrap_or(u16::MAX),
        })
    }

    /// La misma champ select con esta lista de permitidos (`None`: sin límite).
    #[must_use]
    pub const fn with_allowed(self, allowed: Option<AllowedChampions>) -> Self {
        Self {
            allowed_champion_ids: allowed,
            ..self
        }
    }

    /// El campeón confirmado del jugador: con él se piden sus skins. En ARAM es el
    /// asignado (sin picks), y cambia con un reroll.
    #[must_use]
    pub fn my_locked_champion(&self) -> Option<ChampionId> {
        self.me()
            .filter(|member| member.pick_state == PickState::Locked)
            .and_then(|member| member.champion_id)
    }

    /// El jugador: su posición y su campeón, sea intención, marcado o confirmado (con él se
    /// piden las runas recomendadas). `None` si su celda no está en su equipo.
    #[must_use]
    pub fn me(&self) -> Option<Member> {
        self.my_team
            .as_slice()
            .iter()
            .find(|member| member.cell_id == self.my_cell_id)
            .copied()
    }

    /// Si el campeón ya está baneado o confirmado por alguien. Las listas del LCU
    /// (`pickable-`/`bannable-champion-ids`) **no** los sacan, y marcar o confirmar uno de esos
    /// contesta 2xx sin hacer nada (probado con el cliente real el 30/11/2026).
    #[must_use]
    pub fn is_taken(&self, champion: ChampionId) -> bool {
        self.bans.my_team.contains(&champion)
            || self.bans.their_team.contains(&champion)
            || self
                .my_team
                .as_slice()
                .iter()
                .chain(self.their_team.as_slice())
                .any(|member| {
                    member.pick_state == PickState::Locked && member.champion_id == Some(champion)
                })
    }

    /// Los permitidos del LCU sin los baneados ni los confirmados ([`Self::is_taken`]).
    #[must_use]
    pub fn untaken(&self, allowed: &AllowedChampions) -> AllowedChampions {
        AllowedChampions::truncated_from(
            allowed
                .as_slice()
                .iter()
                .copied()
                .filter(|champion| !self.is_taken(*champion)),
        )
    }

    /// Lo que decide si hay que volver a pedir la lista de permitidos: la acción en curso y
    /// cuántas acciones están hechas. `None` sin acción en curso (no hace falta lista).
    #[must_use]
    pub fn allowed_key(&self) -> Option<AllowedKey> {
        self.my_action.map(|action| AllowedKey {
            action_id: action.action_id,
            kind: action.kind,
            completed_actions: self.completed_actions,
        })
    }
}

/// El `champSelect` del mensaje `state`: la champ select más las skins y chromas desbloqueados
/// del campeón confirmado y la elegida y las runas recomendadas del campeón del
/// jugador.
///
/// Las skins y las recomendadas no viajan en [`ChampSelect`] porque esa va en cada evento del LCU
/// (y ahí siempre estarían vacías): el core las guarda aparte, una vez por campeón, y las suma
/// recién al armar el mensaje. Así el estado que se copia por evento no crece.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampSelectState {
    /// La champ select.
    #[serde(flatten)]
    pub champ_select: ChampSelect,
    /// Skins y chromas desbloqueados del campeón confirmado: vacía antes de confirmar.
    #[serde(default)]
    pub my_skins: MySkins,
    /// Skin (o chroma) elegida.
    #[serde(default)]
    pub selected_skin_id: Option<SkinId>,
    /// Runas recomendadas por el cliente de LoL para el campeón del jugador: vacía
    /// sin campeón o mientras no llegan.
    #[serde(default)]
    pub recommended_runes: RecommendedRunes,
}

impl ChampSelectState {
    /// Junta la champ select con las skins y las runas recomendadas del jugador.
    #[must_use]
    pub const fn new(
        champ_select: ChampSelect,
        my_skins: MySkins,
        recommended_runes: RecommendedRunes,
    ) -> Self {
        Self {
            champ_select,
            my_skins,
            selected_skin_id: champ_select.selected_skin_id,
            recommended_runes,
        }
    }
}

/// Clave de la lista de permitidos: mientras no cambie, la lista que ya se pidió sirve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllowedKey {
    /// Acción en curso.
    pub action_id: u32,
    /// Ban o pick.
    pub kind: ActionKind,
    /// Acciones hechas.
    pub completed_actions: u16,
}

fn stage_of(session: &LcuSession<'_>) -> Stage {
    match session.timer.phase {
        "PLANNING" => Stage::Planning,
        "BAN_PICK" if any_ban_in_progress(session) => Stage::Bans,
        "BAN_PICK" => Stage::Picks,
        "FINALIZATION" => Stage::Finalization,
        "GAME_STARTING" => Stage::Starting,
        _ => Stage::Unknown,
    }
}

fn any_ban_in_progress(session: &LcuSession<'_>) -> bool {
    session
        .all_actions()
        .any(|action| action.is_in_progress && !action.completed && action.kind == "ban")
}

/// Lo que le queda a la etapa **ahora**: el LCU da lo que quedaba en `internalNowInEpochMs`, que
/// no se actualiza en cada evento (confirmado con el cliente real). Si la hora de la PC es
/// anterior (o el LCU no la manda), vale lo que dice el LCU.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "el valor ya está recortado a [0, 3600000] y sin decimales: entra en un u32; una hora               en ms entra sin pérdida en un f64"
)]
fn time_left_of(session: &LcuSession<'_>, now_epoch_ms: u64) -> Option<u32> {
    let timer = &session.timer;
    if timer.is_infinite {
        return None;
    }
    let elapsed = (now_epoch_ms as f64 - timer.internal_now_in_epoch_ms).max(0.0);
    let elapsed = if timer.internal_now_in_epoch_ms > 0.0 {
        elapsed
    } else {
        0.0
    };
    let left = timer.adjusted_time_left_in_phase - elapsed;
    if left.is_nan() || left <= 0.0 {
        return Some(0);
    }
    Some(left.min(MAX_TIME_LEFT_MS).round() as u32)
}

/// La celda del jugador en la sesión.
fn my_member<'a>(session: &'a LcuSession<'_>) -> Option<&'a LcuMember<'a>> {
    session
        .my_team
        .iter()
        .find(|member| member.cell_id == session.local_player_cell_id)
}

fn team_of(session: &LcuSession<'_>, members: &[LcuMember<'_>]) -> Team {
    Team::truncated_from(
        members
            .iter()
            .filter_map(|member| member_of(session, member)),
    )
}

fn member_of(session: &LcuSession<'_>, member: &LcuMember<'_>) -> Option<Member> {
    let cell_id = u8::try_from(member.cell_id).ok()?;
    let (champion_id, pick_state) = pick_of(session, member);
    Some(Member {
        cell_id,
        position: Position::parse(member.assigned_position),
        champion_id,
        pick_state,
    })
}

/// El campeón de una celda y qué tan firme es: confirmado en un pick hecho, marcado en el pick
/// en curso, la intención declarada o, en colas sin picks (ARAM), el campeón asignado.
fn pick_of(session: &LcuSession<'_>, member: &LcuMember<'_>) -> (Option<ChampionId>, PickState) {
    let picks = || {
        session
            .all_actions()
            .filter(|action| action.actor_cell_id == member.cell_id && action.kind == "pick")
    };
    let locked = picks()
        .find(|action| action.completed)
        .and_then(champion_of);
    if let Some(champion) = locked {
        return (Some(champion), PickState::Locked);
    }
    let hovering = picks()
        .find(|action| action.is_in_progress)
        .and_then(champion_of);
    if let Some(champion) = hovering {
        return (Some(champion), PickState::Hovering);
    }
    if let Some(intent) = ChampionId::from_lcu(member.champion_pick_intent) {
        return (Some(intent), PickState::Intent);
    }
    match ChampionId::from_lcu(member.champion_id) {
        Some(champion) if picks().next().is_none() => (Some(champion), PickState::Locked),
        Some(champion) => (Some(champion), PickState::Hovering),
        None => (None, PickState::None),
    }
}

fn champion_of(action: &LcuAction<'_>) -> Option<ChampionId> {
    ChampionId::from_lcu(action.champion_id)
}

/// Bans de cada equipo: los que el LCU ya reveló en `bans` y los de las acciones hechas (sin
/// repetir; los bans salteados tienen campeón 0 y no cuentan).
fn bans_of(session: &LcuSession<'_>) -> Bans {
    let banned_by = |ally: bool| {
        session
            .all_actions()
            .filter(move |action| {
                action.kind == "ban" && action.completed && action.is_ally_action == ally
            })
            .map(|action| action.champion_id)
    };
    Bans {
        my_team: unique_bans(
            session
                .bans
                .my_team_bans
                .iter()
                .copied()
                .chain(banned_by(true)),
        ),
        their_team: unique_bans(
            session
                .bans
                .their_team_bans
                .iter()
                .copied()
                .chain(banned_by(false)),
        ),
    }
}

fn unique_bans(raw: impl Iterator<Item = i64>) -> TeamBans {
    let mut bans = TeamBans::new();
    for champion in raw.filter_map(ChampionId::from_lcu) {
        if !bans.contains(&champion) && bans.push(champion).is_err() {
            break;
        }
    }
    bans
}

#[cfg(test)]
mod tests {
    use super::{ChampSelect, PickState, Position, Stage};
    use crate::champ_select_session::LcuSession;
    use crate::champion_id::ChampionId;
    use crate::my_action::ActionKind;

    fn champ_select(json: &str) -> ChampSelect {
        let session: LcuSession<'_> = serde_json::from_str(json).unwrap();
        ChampSelect::from_session(&session, 0).unwrap()
    }

    fn champion(id: i64) -> Option<ChampionId> {
        ChampionId::from_lcu(id)
    }

    #[test]
    fn en_bans_con_mi_ban_en_curso() {
        let state = champ_select(
            r#"{
            "localPlayerCellId": 1,
            "myTeam": [{"cellId": 0, "assignedPosition": "top"}, {"cellId": 1, "assignedPosition": "jungle"}],
            "theirTeam": [{"cellId": 5}],
            "actions": [[
                {"id": 1, "actorCellId": 1, "type": "ban", "isInProgress": true, "championId": 157, "isAllyAction": true},
                {"id": 2, "actorCellId": 5, "type": "ban", "isInProgress": true, "completed": true, "championId": 238}
            ]],
            "timer": {"phase": "BAN_PICK", "adjustedTimeLeftInPhase": 24512.7, "isInfinite": false}
        }"#,
        );

        assert_eq!(state.stage, Stage::Bans);
        assert_eq!(state.time_left_ms, Some(24_513));
        assert_eq!(state.my_cell_id, 1);
        let action = state.my_action.unwrap();
        assert_eq!(
            (action.kind, action.champion_id, action.action_id),
            (ActionKind::Ban, champion(157), 1)
        );
        assert_eq!(state.bans.their_team.as_slice(), &[champion(238).unwrap()]);
        assert!(state.bans.my_team.is_empty());
        assert_eq!(state.my_team.as_slice()[1].position, Some(Position::Jungle));
    }

    #[test]
    fn en_picks_distingue_confirmado_marcado_e_intencion() {
        let state = champ_select(
            r#"{
            "localPlayerCellId": 3,
            "myTeam": [
                {"cellId": 0, "championId": 86},
                {"cellId": 1, "championId": 64},
                {"cellId": 2, "championPickIntent": 222},
                {"cellId": 3}
            ],
            "actions": [
                [{"id": 10, "actorCellId": 0, "type": "pick", "completed": true, "championId": 86}],
                [{"id": 11, "actorCellId": 1, "type": "pick", "isInProgress": true, "championId": 64}],
                [{"id": 12, "actorCellId": 2, "type": "pick"}, {"id": 13, "actorCellId": 3, "type": "pick"}]
            ],
            "timer": {"phase": "BAN_PICK", "adjustedTimeLeftInPhase": 1000}
        }"#,
        );

        let states: Vec<_> = state
            .my_team
            .as_slice()
            .iter()
            .map(|member| (member.champion_id, member.pick_state))
            .collect();
        assert_eq!(
            states,
            vec![
                (champion(86), PickState::Locked),
                (champion(64), PickState::Hovering),
                (champion(222), PickState::Intent),
                (None, PickState::None),
            ]
        );
        assert_eq!(state.stage, Stage::Picks);
        assert_eq!(state.my_action, None, "no es el turno de la celda 3");
    }

    #[test]
    fn el_tiempo_se_lleva_al_instante_actual_con_la_hora_del_lcu() {
        let raw = r#"{"localPlayerCellId": 0, "timer": {"phase": "BAN_PICK",
            "adjustedTimeLeftInPhase": 34000, "internalNowInEpochMs": 1000000}}"#;
        let session: LcuSession<'_> = serde_json::from_str(raw).unwrap();

        let four_seconds_later = ChampSelect::from_session(&session, 1_004_000).unwrap();
        let way_later = ChampSelect::from_session(&session, 2_000_000).unwrap();
        let clock_behind = ChampSelect::from_session(&session, 999_000).unwrap();

        assert_eq!(four_seconds_later.time_left_ms, Some(30_000));
        assert_eq!(way_later.time_left_ms, Some(0));
        assert_eq!(clock_behind.time_left_ms, Some(34_000));
    }

    #[test]
    fn sin_tope_no_hay_tiempo_y_la_finalizacion_se_reconoce() {
        let state = champ_select(
            r#"{"localPlayerCellId": 0, "timer": {"phase": "FINALIZATION", "isInfinite": true}}"#,
        );

        assert_eq!(state.stage, Stage::Finalization);
        assert_eq!(state.time_left_ms, None);
    }

    #[test]
    fn una_etapa_nueva_es_unknown_y_un_tiempo_negativo_es_cero() {
        let state = champ_select(
            r#"{"localPlayerCellId": 0, "timer": {"phase": "SWAP_2027", "adjustedTimeLeftInPhase": -5}}"#,
        );

        assert_eq!((state.stage, state.time_left_ms), (Stage::Unknown, Some(0)));
    }

    #[test]
    fn un_campeon_baneado_o_confirmado_esta_tomado() {
        let state = champ_select(
            r#"{
            "localPlayerCellId": 0,
            "myTeam": [{"cellId": 0}, {"cellId": 1, "championId": 86}],
            "actions": [
                [{"actorCellId": 0, "type": "ban", "completed": true, "championId": 266, "isAllyAction": true}],
                [{"actorCellId": 1, "type": "pick", "completed": true, "championId": 86}],
                [{"id": 6, "actorCellId": 0, "type": "pick", "isInProgress": true}]
            ]
        }"#,
        );
        let allowed = super::AllowedChampions::truncated_from(
            [266, 86, 84].into_iter().filter_map(ChampionId::from_lcu),
        );

        assert!(state.is_taken(champion(266).unwrap()));
        assert!(state.is_taken(champion(86).unwrap()));
        assert_eq!(state.untaken(&allowed).as_slice(), &[champion(84).unwrap()]);
    }

    #[test]
    fn lee_la_skin_elegida_y_el_campeon_confirmado_de_mi_celda() {
        let locked = champ_select(
            r#"{
            "localPlayerCellId": 0,
            "myTeam": [{"cellId": 0, "championId": 202, "selectedSkinId": 202034},
                       {"cellId": 1, "championId": 86, "selectedSkinId": 86001}],
            "actions": [[{"id": 3, "actorCellId": 0, "type": "pick", "completed": true, "championId": 202}]]
        }"#,
        );
        let hovering = champ_select(
            r#"{
            "localPlayerCellId": 0,
            "myTeam": [{"cellId": 0, "championId": 202}],
            "actions": [[{"id": 3, "actorCellId": 0, "type": "pick", "isInProgress": true, "championId": 202}]]
        }"#,
        );

        assert_eq!(
            locked.selected_skin_id,
            crate::skins::SkinId::from_lcu(202_034)
        );
        assert_eq!(locked.my_locked_champion(), champion(202));
        assert_eq!(hovering.my_locked_champion(), None);
        assert_eq!(hovering.selected_skin_id, None);
    }

    #[test]
    fn sin_celda_valida_no_hay_champ_select() {
        let session: LcuSession<'_> = serde_json::from_str(r#"{"localPlayerCellId": -1}"#).unwrap();

        assert_eq!(ChampSelect::from_session(&session, 0), None);
    }

    #[test]
    fn los_bans_no_se_repiten_y_los_salteados_no_cuentan() {
        let state = champ_select(
            r#"{
            "localPlayerCellId": 0,
            "bans": {"myTeamBans": [157], "theirTeamBans": []},
            "actions": [[
                {"actorCellId": 0, "type": "ban", "completed": true, "championId": 157, "isAllyAction": true},
                {"actorCellId": 1, "type": "ban", "completed": true, "championId": 0, "isAllyAction": true}
            ]]
        }"#,
        );

        assert_eq!(state.bans.my_team.as_slice(), &[champion(157).unwrap()]);
    }

    #[test]
    fn no_salen_ids_de_cuenta_ni_el_id_de_la_accion() {
        let state = champ_select(
            r#"{
            "localPlayerCellId": 0,
            "myTeam": [{"cellId": 0, "puuid": "secreto", "gameName": "Nombre", "summonerId": 99}],
            "actions": [[{"id": 77, "actorCellId": 0, "type": "pick", "isInProgress": true}]],
            "chatDetails": {"multiUserChatId": "sala"}
        }"#,
        );

        let json = serde_json::to_string(&state).unwrap();

        for leaked in ["secreto", "Nombre", "99", "77", "sala", "completed"] {
            assert!(!json.contains(leaked), "{leaked} en {json}");
        }
    }
}
