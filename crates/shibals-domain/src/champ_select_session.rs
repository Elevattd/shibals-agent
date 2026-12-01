//! La sesión de la champ select tal como la manda el LCU.
//!
//! Viene de `GET /lol-champ-select/v1/session` y de su evento. Solo se leen
//! los campos que usa el agente: nombres, ids de cuenta, chat y demás **ni se leen**
//! (privacidad).
//!
//! Los textos se prestan del JSON recibido (no se copian). Las listas sí asignan: es solo
//! durante la champ select (un par de minutos por partida), nunca en reposo ni en partida.

use serde::Deserialize;

/// La sesión de la champ select del LCU.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LcuSession<'a> {
    /// Celda del jugador local.
    pub local_player_cell_id: i64,
    /// Equipo del jugador.
    #[serde(borrow)]
    pub my_team: Vec<LcuMember<'a>>,
    /// Equipo rival.
    #[serde(borrow)]
    pub their_team: Vec<LcuMember<'a>>,
    /// Acciones por turno: cada turno tiene sus acciones simultáneas.
    #[serde(borrow)]
    pub actions: Vec<Vec<LcuAction<'a>>>,
    /// Bans ya revelados de cada equipo.
    pub bans: LcuBans,
    /// Temporizador de la etapa.
    #[serde(borrow)]
    pub timer: LcuTimer<'a>,
}

/// Un jugador de la sesión. De todo lo que trae (`puuid`, `summonerId`, `gameName`…) solo se
/// leen la celda, la posición, el campeón y la skin.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LcuMember<'a> {
    /// Celda.
    pub cell_id: i64,
    /// Posición asignada (`top`, `jungle`, `middle`, `bottom`, `utility` o vacía).
    pub assigned_position: &'a str,
    /// Campeón marcado o confirmado (0 si ninguno).
    pub champion_id: i64,
    /// Campeón que declaró antes de su turno (0 si ninguno).
    pub champion_pick_intent: i64,
    /// Skin (o chroma) elegida (0 si ninguna).
    pub selected_skin_id: i64,
}

/// Una acción (ban o pick) de una celda.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LcuAction<'a> {
    /// Id de la acción (va en la ruta de `PATCH …/actions/{id}`; nunca llega de afuera).
    pub id: i64,
    /// Celda que la hace.
    pub actor_cell_id: i64,
    /// Campeón (0 si ninguno).
    pub champion_id: i64,
    /// `ban`, `pick` u otros que el agente no usa (`ten_bans_reveal`…).
    #[serde(rename = "type")]
    pub kind: &'a str,
    /// Si está en curso.
    pub is_in_progress: bool,
    /// Si ya se hizo.
    pub completed: bool,
    /// Si es del equipo del jugador.
    pub is_ally_action: bool,
}

/// Bans ya revelados.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LcuBans {
    /// Del equipo del jugador.
    pub my_team_bans: Vec<i64>,
    /// Del rival.
    pub their_team_bans: Vec<i64>,
}

/// Temporizador de la etapa.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LcuTimer<'a> {
    /// `PLANNING`, `BAN_PICK`, `FINALIZATION`, `GAME_STARTING`…
    pub phase: &'a str,
    /// Milisegundos que le quedaban a la etapa en el instante [`Self::internal_now_in_epoch_ms`]
    /// (no en el del evento: el LCU no lo actualiza en cada evento).
    pub adjusted_time_left_in_phase: f64,
    /// Instante (ms desde 1970, reloj de la PC) en el que vale `adjusted_time_left_in_phase`.
    pub internal_now_in_epoch_ms: f64,
    /// Si la etapa no tiene tope.
    pub is_infinite: bool,
}

impl LcuSession<'_> {
    /// Todas las acciones, sin los turnos.
    pub fn all_actions(&self) -> impl Iterator<Item = &LcuAction<'_>> {
        self.actions.iter().flatten()
    }
}
