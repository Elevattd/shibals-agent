//! La acción en curso del jugador local en la champ select: el agente la busca él
//! mismo en `actions[][]`, **nunca** recibe un `actionId` de afuera.

use serde::{Deserialize, Serialize};

use crate::champ_select_session::{LcuAction, LcuSession};
use crate::champion_id::ChampionId;

/// Ban o pick (los demás tipos del LCU, como `ten_bans_reveal`, no son del jugador).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    /// Banear.
    #[default]
    Ban,
    /// Elegir.
    Pick,
}

impl ActionKind {
    /// Interpreta el `type` del LCU.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ban" => Some(Self::Ban),
            "pick" => Some(Self::Pick),
            _ => None,
        }
    }
}

/// El ban o pick que el jugador tiene en curso: el `myAction` del estado, más el id que usa el
/// adaptador (ese no sale de la PC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MyAction {
    /// Id de la acción en el LCU. No se manda al server.
    #[serde(skip)]
    pub action_id: u32,
    /// Ban o pick.
    #[serde(rename = "type")]
    pub kind: ActionKind,
    /// Campeón marcado en esa acción, si hay.
    pub champion_id: Option<ChampionId>,
}

/// Busca la acción en curso del jugador: de su celda, en curso, sin hacer y de tipo ban o pick.
/// Si el LCU marcara más de una (no debería), vale la primera.
#[must_use]
pub fn find_my_action(session: &LcuSession<'_>) -> Option<MyAction> {
    session
        .all_actions()
        .filter(|action| is_mine_in_progress(action, session.local_player_cell_id))
        .find_map(my_action_of)
}

const fn is_mine_in_progress(action: &LcuAction<'_>, my_cell: i64) -> bool {
    action.actor_cell_id == my_cell && action.is_in_progress && !action.completed
}

fn my_action_of(action: &LcuAction<'_>) -> Option<MyAction> {
    Some(MyAction {
        action_id: u32::try_from(action.id).ok()?,
        kind: ActionKind::parse(action.kind)?,
        champion_id: ChampionId::from_lcu(action.champion_id),
    })
}

#[cfg(test)]
mod tests {
    use super::{ActionKind, MyAction, find_my_action};
    use crate::champ_select_session::LcuSession;
    use crate::champion_id::ChampionId;

    fn session(json: &str) -> LcuSession<'_> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn encuentra_la_accion_en_curso_del_jugador_en_los_turnos_anidados() {
        let raw = r#"{
            "localPlayerCellId": 2,
            "actions": [
                [{"id": 1, "actorCellId": 2, "type": "ban", "completed": true, "championId": 157}],
                [{"id": 7, "actorCellId": 0, "type": "pick", "isInProgress": true},
                 {"id": 8, "actorCellId": 2, "type": "pick", "isInProgress": true, "championId": 103}]
            ]
        }"#;

        assert_eq!(
            find_my_action(&session(raw)),
            Some(MyAction {
                action_id: 8,
                kind: ActionKind::Pick,
                champion_id: ChampionId::from_lcu(103),
            })
        );
    }

    #[test]
    fn sin_turno_no_hay_accion() {
        let raw = r#"{
            "localPlayerCellId": 2,
            "actions": [[{"id": 3, "actorCellId": 4, "type": "pick", "isInProgress": true},
                         {"id": 4, "actorCellId": 2, "type": "pick", "isInProgress": false}]]
        }"#;

        assert_eq!(find_my_action(&session(raw)), None);
    }

    #[test]
    fn una_accion_ya_hecha_o_de_otro_tipo_no_cuenta() {
        let raw = r#"{
            "localPlayerCellId": 0,
            "actions": [[{"id": 5, "actorCellId": 0, "type": "ban", "isInProgress": true, "completed": true},
                         {"id": 6, "actorCellId": 0, "type": "ten_bans_reveal", "isInProgress": true}]]
        }"#;

        assert_eq!(find_my_action(&session(raw)), None);
    }
}
