//! Las colas con matchmaking que ofrece el cliente (`GET /lol-game-queues/v1/queues`), reducidas a
//! lo que necesita la pantalla "Jugar" del celular. Puro: sin E/S.
//!
//! La respuesta del LCU es grande (~155 KB, 90 colas): se lee una vez por sesión del cliente y se
//! guarda solo lo mínimo de las disponibles, con tope.

use serde::{Deserialize, Serialize};

use crate::bounded_list::BoundedList;
use crate::bounded_text::BoundedText;

/// Tope de colas que se guardan y se mandan (el 01/12/2026 había 16 disponibles).
pub const MAX_QUEUES: usize = 40;

/// Tope de un id de cola (hoy el mayor es de 4 dígitos; lo mismo acepta el server).
const MAX_QUEUE_ID: i64 = 99_999;

/// Tope de un id de mapa (lo mismo acepta el server).
const MAX_MAP_ID: i64 = 9_999;

/// Tope de jugadores de una cola (Arena llega a 18; lo mismo acepta el server).
const MAX_PLAYERS: i64 = 40;

/// `gameSelectCategory` de las colas contra jugadores.
const PVP_CATEGORY: &str = "kPvP";

/// `gameSelectCategory` de las colas contra IA. No sirve `category`: la cola "Jade" contra IA
/// viene con `category: "PvP"` (cliente real, 01/12/2026).
const VS_AI_CATEGORY: &str = "kVersusAI";

/// `queueAvailability` de una cola que se puede jugar ahora.
const AVAILABLE: &str = "Available";

/// `gameMode` de Teamfight Tactics: es otro juego (sin champ select ni líneas), queda afuera.
const TFT_GAME_MODE: &str = "TFT";

/// Nombre del tipo de partida, en el idioma del cliente.
pub type QueueName = BoundedText<48>;

/// Modo del LCU (`CLASSIC`, `ARAM`, `SWIFTPLAY`…): solo mayúsculas, dígitos y `_`.
pub type GameMode = BoundedText<24>;

/// Id de una cola del LCU (de 1 a 99 999).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QueueId(u32);

impl QueueId {
    /// El id si es de 1 a 99 999.
    #[must_use]
    pub fn from_lcu(raw: i64) -> Option<Self> {
        (1..=MAX_QUEUE_ID)
            .contains(&raw)
            .then(|| u32::try_from(raw).ok().map(Self))
            .flatten()
    }

    /// El número.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Pestaña de la pantalla "Jugar": contra jugadores o contra IA.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum QueueCategory {
    /// Jugador contra jugador.
    #[default]
    #[serde(rename = "pvp")]
    Pvp,
    /// Cooperativo contra IA.
    #[serde(rename = "vs-ai")]
    VsAi,
}

impl QueueCategory {
    fn from_lcu(raw: &str) -> Option<Self> {
        match raw {
            PVP_CATEGORY => Some(Self::Pvp),
            VS_AI_CATEGORY => Some(Self::VsAi),
            _ => None,
        }
    }
}

/// Una cola que se puede elegir: lo que se manda en `lobbyOptions.queues`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueOption {
    /// Id de la cola.
    pub queue_id: QueueId,
    /// Tipo de partida ("Draft Pick", "ARAM"…), en el idioma del cliente.
    pub name: QueueName,
    /// Pestaña.
    pub category: QueueCategory,
    /// Modo del LCU: agrupa las colas en tarjetas.
    pub game_mode: GameMode,
    /// Mapa.
    pub map_id: u16,
    /// Si es clasificatoria.
    pub ranked: bool,
    /// Si pide elegir dos líneas (`showPositionSelector`).
    pub uses_positions: bool,
    /// Cuántos jugadores entran en el lobby (`maximumParticipantListSize`).
    pub max_players: u8,
}

/// Las colas que se pueden elegir.
pub type QueueList = BoundedList<QueueOption, MAX_QUEUES>;

/// Las colas disponibles del cliente: con ellas se arma la lista del celular y se valida cada
/// `create-lobby` (una cola que no está acá nunca llega al LCU).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct QueueCatalog {
    queues: QueueList,
}

impl QueueCatalog {
    /// Lee la respuesta de `/lol-game-queues/v1/queues`: se queda con las disponibles y visibles
    /// de las pestañas contra jugadores y contra IA (sin TFT ni personalizadas), ordenadas como el
    /// cliente (`gameSelectPriority` de mayor a menor) y con tope.
    ///
    /// # Errors
    ///
    /// El error de `serde_json` si la respuesta no es una lista de colas.
    pub fn from_lcu(body: &[u8]) -> Result<Self, serde_json::Error> {
        let raw: Vec<LcuQueue> = serde_json::from_slice(body)?;
        let mut selected: Vec<(i64, QueueOption)> = raw
            .iter()
            .filter_map(|queue| queue.option().map(|option| (queue.priority, option)))
            .collect();
        selected.sort_by(|(left_priority, left), (right_priority, right)| {
            right_priority
                .cmp(left_priority)
                .then(left.queue_id.get().cmp(&right.queue_id.get()))
        });
        Ok(Self {
            queues: QueueList::truncated_from(selected.into_iter().map(|(_, option)| option)),
        })
    }

    /// La cola con ese id, si está entre las disponibles.
    #[must_use]
    pub fn find(&self, queue_id: QueueId) -> Option<QueueOption> {
        self.queues
            .as_slice()
            .iter()
            .find(|queue| queue.queue_id == queue_id)
            .copied()
    }

    /// Las colas, en el orden del cliente.
    #[must_use]
    pub const fn queues(&self) -> QueueList {
        self.queues
    }
}

/// Lo que se lee de cada cola del LCU (el resto, que es mucho, se descarta).
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct LcuQueue {
    id: i64,
    name: String,
    description: String,
    short_name: String,
    game_mode: String,
    map_id: i64,
    queue_availability: String,
    is_visible: bool,
    is_ranked: bool,
    maximum_participant_list_size: i64,
    show_position_selector: bool,
    game_select_category: String,
    #[serde(rename = "gameSelectPriority")]
    priority: i64,
}

impl LcuQueue {
    /// La cola como opción, si se puede elegir.
    fn option(&self) -> Option<QueueOption> {
        if self.queue_availability != AVAILABLE
            || !self.is_visible
            || self.game_mode == TFT_GAME_MODE
            || !is_game_mode(&self.game_mode)
        {
            return None;
        }
        Some(QueueOption {
            queue_id: QueueId::from_lcu(self.id)?,
            name: QueueName::truncated(self.display_name()),
            category: QueueCategory::from_lcu(&self.game_select_category)?,
            game_mode: GameMode::exact(&self.game_mode)?,
            map_id: in_range(self.map_id, MAX_MAP_ID)?,
            ranked: self.is_ranked,
            uses_positions: self.show_position_selector,
            max_players: in_range(self.maximum_participant_list_size, MAX_PLAYERS)?,
        })
    }

    /// El nombre del tipo de partida: `description` es el más preciso ("Draft Pick" cuando
    /// `name` es "Normal"); si falta, `name` o `shortName`.
    fn display_name(&self) -> &str {
        [&self.description, &self.name, &self.short_name]
            .into_iter()
            .find(|text| !text.trim().is_empty())
            .map_or("", String::as_str)
    }
}

/// Si es un `gameMode` con la forma esperada: mayúsculas, dígitos y `_`, de 1 a 24.
fn is_game_mode(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 24
        && raw
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
}

/// El número si es de 1 a `max`.
fn in_range<T: TryFrom<i64>>(raw: i64, max: i64) -> Option<T> {
    (1..=max)
        .contains(&raw)
        .then(|| T::try_from(raw).ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{QueueCatalog, QueueCategory, QueueId};

    fn queue(id: i64, extra: &serde_json::Value) -> serde_json::Value {
        let mut base = json!({
            "id": id,
            "name": "Normal",
            "description": "Draft Pick",
            "gameMode": "CLASSIC",
            "mapId": 11,
            "queueAvailability": "Available",
            "isVisible": true,
            "isRanked": false,
            "maximumParticipantListSize": 5,
            "showPositionSelector": true,
            "gameSelectCategory": "kPvP",
            "gameSelectPriority": 30,
            "puuid": "no se lee",
        });
        if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
            base.extend(extra.clone());
        }
        base
    }

    fn catalog(queues: &[serde_json::Value]) -> QueueCatalog {
        QueueCatalog::from_lcu(&serde_json::to_vec(queues).unwrap()).unwrap()
    }

    #[test]
    fn se_queda_con_lo_minimo_de_una_cola_disponible() {
        let queues = catalog(&[queue(400, &json!({}))]);
        let draft = queues.find(QueueId::from_lcu(400).unwrap()).unwrap();

        assert_eq!(draft.name.as_str(), "Draft Pick");
        assert_eq!(draft.category, QueueCategory::Pvp);
        assert_eq!(draft.game_mode.as_str(), "CLASSIC");
        assert_eq!((draft.map_id, draft.max_players), (11, 5));
        assert!(draft.uses_positions && !draft.ranked);
        assert_eq!(
            serde_json::to_string(&draft).unwrap(),
            r#"{"queueId":400,"name":"Draft Pick","category":"pvp","gameMode":"CLASSIC","mapId":11,"ranked":false,"usesPositions":true,"maxPlayers":5}"#
        );
    }

    #[test]
    fn filtra_las_no_disponibles_ocultas_tft_y_personalizadas() {
        let queues = catalog(&[
            queue(400, &json!({})),
            queue(430, &json!({ "queueAvailability": "PlatformDisabled" })),
            queue(700, &json!({ "isVisible": false })),
            queue(6110, &json!({ "gameMode": "TFT", "mapId": 22 })),
            queue(3100, &json!({ "gameSelectCategory": "CreateCustom" })),
            queue(3140, &json!({ "gameSelectCategory": "kTraining" })),
            queue(9, &json!({ "gameMode": "classic mode" })),
        ]);

        let ids: Vec<u32> = queues
            .queues()
            .as_slice()
            .iter()
            .map(|queue| queue.queue_id.get())
            .collect();
        assert_eq!(ids, [400]);
    }

    #[test]
    fn la_pestania_sale_de_game_select_category() {
        let queues = catalog(&[queue(
            4320,
            &json!({ "category": "PvP", "gameSelectCategory": "kVersusAI" }),
        )]);

        assert_eq!(queues.queues().as_slice()[0].category, QueueCategory::VsAi);
    }

    #[test]
    fn ordena_como_el_cliente_y_acota_a_40() {
        let many: Vec<serde_json::Value> = (1..=50)
            .map(|id| queue(id, &json!({ "gameSelectPriority": id % 3 })))
            .collect();

        let queues = catalog(&many).queues();

        assert_eq!(queues.len(), 40);
        let first = queues.as_slice()[0];
        assert_eq!(first.queue_id.get(), 2);
    }

    #[test]
    fn no_acepta_una_cola_que_no_esta_en_la_lista() {
        let queues = catalog(&[queue(400, &json!({}))]);

        assert!(queues.find(QueueId::from_lcu(420).unwrap()).is_none());
        assert!(QueueId::from_lcu(0).is_none());
        assert!(QueueId::from_lcu(100_000).is_none());
    }

    #[test]
    fn sin_descripcion_usa_el_nombre() {
        let queues = catalog(&[queue(450, &json!({ "description": "", "name": "ARAM" }))]);

        assert_eq!(queues.queues().as_slice()[0].name.as_str(), "ARAM");
    }
}
