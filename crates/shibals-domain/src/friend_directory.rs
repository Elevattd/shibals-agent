//! Los amigos que se pueden invitar al lobby (`GET /lol-chat/v1/friends`), con un id opaco que
//! inventa el agente. Puro: sin E/S.
//!
//! Privacidad: afuera salen solo el id opaco, el Riot ID y el estado. El `summonerId` (con el que
//! se invita) queda en el mapa en memoria del agente y nunca sale de la PC; el `puuid`, las notas
//! y los grupos ni se leen.

use std::cmp::Ordering;

use serde::de::Visitor;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::bounded_list::BoundedList;
use crate::bounded_text::BoundedText;

/// Tope de amigos invitables que se guardan y se mandan.
pub const MAX_FRIENDS: usize = 50;

/// Largo de un id opaco de amigo.
const FRIEND_ID_LENGTH: usize = 8;

/// Alfabeto de los ids opacos (base32 de RFC 4648, en mayúsculas).
const FRIEND_ID_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Bits que consume cada carácter del id.
const BITS_PER_CHAR: u32 = 5;

/// Intentos para inventar un id que no esté repetido (con 40 bits casi nunca hace falta otro).
const MAX_ID_ATTEMPTS: usize = 8;

/// Semilla de reemplazo para el 0 (xorshift se queda clavado en 0).
const FALLBACK_SEED: u64 = 0x2545_F491_4F6C_DD1D;

/// `product` de los que están en el cliente de LoL (también jugando TFT, que es el mismo
/// cliente). Los demás (por ejemplo VALORANT) no se pueden invitar.
const LOL_PRODUCTS: [&str; 2] = ["league_of_legends", "teamfighttactics"];

/// Riot ID (`Nombre#TAG`), hasta 64 bytes.
pub type PlayerName = BoundedText<64>;

/// El Riot ID con el nombre y el tag del LCU (sin tag, solo el nombre).
#[must_use]
pub fn riot_id(game_name: &str, tag: &str) -> PlayerName {
    if tag.is_empty() {
        return PlayerName::truncated(game_name);
    }
    PlayerName::truncated(&format!("{game_name}#{tag}"))
}

/// `summonerId` de una cuenta: con él se invita. Nunca sale de la PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SummonerId(u64);

impl SummonerId {
    /// El id si es positivo (los amigos de otra región vienen con 0).
    #[must_use]
    pub const fn from_lcu(raw: u64) -> Option<Self> {
        if raw == 0 { None } else { Some(Self(raw)) }
    }

    /// El número.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Tope de invitados de una invitación (un lobby de 10 menos el jugador).
pub const MAX_INVITEES: usize = 9;

/// Los `summonerId` a invitar: los arma el agente con su mapa, nunca llegan de afuera.
pub type Invitees = BoundedList<SummonerId, MAX_INVITEES>;

/// Cómo está un amigo, en el orden en que se muestra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FriendStatus {
    /// Conectado y libre (`chat`).
    #[default]
    Available,
    /// Buscando partida.
    InQueue,
    /// En la champ select o en partida.
    InGame,
    /// No molestar (`dnd`).
    Busy,
    /// Ausente (`away`).
    Away,
}

/// Id opaco de un amigo: 8 caracteres base32 al azar. Vale hasta que se vuelvan a pedir los
/// amigos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FriendId([u8; FRIEND_ID_LENGTH]);

impl FriendId {
    /// El id si tiene la forma de los que inventa el agente.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let bytes: [u8; FRIEND_ID_LENGTH] = raw.as_bytes().try_into().ok()?;
        bytes
            .iter()
            .all(|byte| FRIEND_ID_ALPHABET.contains(byte))
            .then_some(Self(bytes))
    }

    /// El texto.
    #[must_use]
    pub fn as_str(&self) -> &str {
        // Siempre es ASCII: sale del alfabeto o lo validó `parse`.
        std::str::from_utf8(&self.0).unwrap_or("")
    }
}

impl Serialize for FriendId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for FriendId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(FriendIdVisitor)
    }
}

struct FriendIdVisitor;

impl Visitor<'_> for FriendIdVisitor {
    type Value = FriendId;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("un id de amigo de 8 caracteres base32")
    }

    fn visit_str<E: serde::de::Error>(self, raw: &str) -> Result<Self::Value, E> {
        FriendId::parse(raw).ok_or_else(|| E::custom("id de amigo inválido"))
    }
}

/// Fuente de azar para los ids opacos y los nombres de lobby: xorshift64 con semilla inyectada.
///
/// Los tests la fijan; el agente la siembra al arrancar. No es un secreto: el id solo evita que
/// el `summonerId` salga de la PC, y el agente acepta únicamente ids de su propio mapa.
#[derive(Debug, Clone)]
pub struct FriendIdSource {
    state: u64,
}

impl FriendIdSource {
    /// Arranca con esta semilla (cualquier valor sirve).
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 { FALLBACK_SEED } else { seed },
        }
    }

    /// El próximo número al azar.
    pub const fn next_u64(&mut self) -> u64 {
        let mut value = self.state;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.state = value;
        value
    }

    /// Un id nuevo (40 bits de azar).
    pub fn next_id(&mut self) -> FriendId {
        let random = self.next_u64();
        let mut id = [0_u8; FRIEND_ID_LENGTH];
        for (index, slot) in id.iter_mut().enumerate() {
            let shift = u32::try_from(index)
                .unwrap_or(0)
                .saturating_mul(BITS_PER_CHAR);
            let bits = random.checked_shr(shift).unwrap_or(0) & 0x1F;
            *slot = FRIEND_ID_ALPHABET
                .get(usize::try_from(bits).unwrap_or(0))
                .copied()
                .unwrap_or(b'A');
        }
        FriendId(id)
    }
}

/// Un amigo invitable tal como lo leyó el agente (con el `summonerId`, que no sale).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Friend {
    /// Riot ID.
    pub name: PlayerName,
    /// Cómo está.
    pub status: FriendStatus,
    /// Con qué se lo invita.
    pub summoner_id: SummonerId,
}

/// Los amigos invitables, ordenados por estado y nombre.
pub type FriendList = BoundedList<Friend, MAX_FRIENDS>;

/// Lee `/lol-chat/v1/friends` y se queda con los invitables.
///
/// Invitables: conectados en el cliente de LoL (no `offline` ni `mobile`, ni en otro juego de
/// Riot), con `summonerId` y nombre. Ordenados por estado y nombre, con tope.
///
/// # Errors
///
/// El error de `serde_json` si la respuesta no es una lista de amigos.
pub fn parse_friends(body: &[u8]) -> Result<FriendList, serde_json::Error> {
    let raw: Vec<LcuFriend> = serde_json::from_slice(body)?;
    let mut friends: Vec<Friend> = raw.iter().filter_map(LcuFriend::invitable).collect();
    friends.sort_by(by_status_and_name);
    Ok(FriendList::truncated_from(friends))
}

/// Disponibles primero; dentro de cada estado, por nombre sin mayúsculas.
fn by_status_and_name(left: &Friend, right: &Friend) -> Ordering {
    left.status.cmp(&right.status).then_with(|| {
        left.name
            .as_str()
            .to_lowercase()
            .cmp(&right.name.as_str().to_lowercase())
    })
}

/// Un amigo como lo manda la web: id opaco, Riot ID y estado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvitableFriend {
    /// Id opaco.
    pub friend_id: FriendId,
    /// Riot ID.
    pub name: PlayerName,
    /// Cómo está.
    pub status: FriendStatus,
}

/// Los amigos que se mandan en `lobbyOptions.friends`.
pub type InvitableFriends = BoundedList<InvitableFriend, MAX_FRIENDS>;

/// Una entrada del mapa: el id opaco y el amigo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Entry {
    friend_id: FriendId,
    friend: Friend,
}

/// El mapa en memoria de id opaco → amigo. Se arma de nuevo (con ids nuevos) cada vez que el
/// celular pide los amigos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FriendDirectory {
    entries: BoundedList<Entry, MAX_FRIENDS>,
}

impl FriendDirectory {
    /// Le inventa un id a cada amigo (sin repetidos).
    #[must_use]
    pub fn assign(friends: &FriendList, ids: &mut FriendIdSource) -> Self {
        let mut entries = BoundedList::new();
        for friend in friends.as_slice() {
            let fresh = (0..MAX_ID_ATTEMPTS)
                .map(|_| ids.next_id())
                .find(|candidate| {
                    !entries
                        .as_slice()
                        .iter()
                        .any(|entry: &Entry| entry.friend_id == *candidate)
                });
            if let Some(friend_id) = fresh {
                // No falla: hay a lo sumo tantos amigos como entradas.
                let _ = entries.push(Entry {
                    friend_id,
                    friend: *friend,
                });
            }
        }
        Self { entries }
    }

    /// Los amigos para la web, sin `summonerId`.
    #[must_use]
    pub fn invitable(&self) -> InvitableFriends {
        InvitableFriends::truncated_from(self.entries.as_slice().iter().map(|entry| {
            InvitableFriend {
                friend_id: entry.friend_id,
                name: entry.friend.name,
                status: entry.friend.status,
            }
        }))
    }

    /// El `summonerId` del amigo con ese id, si está en el mapa.
    #[must_use]
    pub fn summoner_of(&self, friend_id: FriendId) -> Option<SummonerId> {
        self.entries
            .as_slice()
            .iter()
            .find(|entry| entry.friend_id == friend_id)
            .map(|entry| entry.friend.summoner_id)
    }

    /// El Riot ID del amigo con ese `summonerId`, si está en el mapa.
    #[must_use]
    pub fn name_of(&self, summoner_id: SummonerId) -> Option<PlayerName> {
        self.entries
            .as_slice()
            .iter()
            .find(|entry| entry.friend.summoner_id == summoner_id)
            .map(|entry| entry.friend.name)
    }
}

/// Lo que se lee de cada amigo del LCU (nada de notas, grupos, íconos ni `puuid`).
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct LcuFriend {
    availability: String,
    game_name: String,
    game_tag: String,
    product: String,
    summoner_id: u64,
    lol: LcuPresence,
}

/// La parte de LoL de la presencia de un amigo.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct LcuPresence {
    game_status: String,
}

impl LcuFriend {
    /// El amigo, si se lo puede invitar.
    fn invitable(&self) -> Option<Friend> {
        if !LOL_PRODUCTS.contains(&self.product.as_str()) || self.game_name.trim().is_empty() {
            return None;
        }
        Some(Friend {
            name: riot_id(&self.game_name, &self.game_tag),
            status: self.status()?,
            summoner_id: SummonerId::from_lcu(self.summoner_id)?,
        })
    }

    /// El estado: en cola o en partida según la presencia de LoL; si no, según `availability`
    /// (`offline` y `mobile` no se pueden invitar).
    fn status(&self) -> Option<FriendStatus> {
        let base = match self.availability.as_str() {
            "chat" => FriendStatus::Available,
            "away" => FriendStatus::Away,
            "dnd" => FriendStatus::Busy,
            _ => return None,
        };
        Some(match self.lol.game_status.as_str() {
            "inQueue" => FriendStatus::InQueue,
            "championSelect" | "inGame" => FriendStatus::InGame,
            _ => base,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        FriendDirectory, FriendId, FriendIdSource, FriendStatus, MAX_FRIENDS, SummonerId,
        parse_friends,
    };

    fn friend(name: &str, availability: &str, game_status: &str) -> serde_json::Value {
        json!({
            "availability": availability,
            "gameName": name,
            "gameTag": "LAS",
            "product": "league_of_legends",
            "summonerId": name.len().saturating_add(1_000),
            "puuid": "no-se-lee",
            "note": "no se lee",
            "lol": { "gameStatus": game_status },
        })
    }

    fn list(friends: &[serde_json::Value]) -> super::FriendList {
        parse_friends(&serde_json::to_vec(friends).unwrap()).unwrap()
    }

    #[test]
    fn descarta_desconectados_del_celular_y_de_otro_juego() {
        let mut valorant = friend("Valo", "chat", "");
        valorant["product"] = json!("valorant");
        let mut other_region = friend("Lejos", "chat", "");
        other_region["summonerId"] = json!(0);

        let friends = list(&[
            friend("Conectado", "chat", "outOfGame"),
            friend("Apagado", "offline", ""),
            friend("Celu", "mobile", ""),
            valorant,
            other_region,
        ]);

        assert_eq!(friends.len(), 1);
        assert_eq!(friends.as_slice()[0].name.as_str(), "Conectado#LAS");
    }

    #[test]
    fn el_estado_sale_de_la_presencia_y_ordena_la_lista() {
        let friends = list(&[
            friend("zeta", "away", ""),
            friend("Beta", "chat", "inGame"),
            friend("alfa", "chat", "inQueue"),
            friend("Omega", "dnd", ""),
            friend("Delta", "chat", "hosting_RANKED_FLEX_SR"),
        ]);

        let order: Vec<(&str, FriendStatus)> = friends
            .as_slice()
            .iter()
            .map(|friend| (friend.name.as_str(), friend.status))
            .collect();
        assert_eq!(
            order,
            [
                ("Delta#LAS", FriendStatus::Available),
                ("alfa#LAS", FriendStatus::InQueue),
                ("Beta#LAS", FriendStatus::InGame),
                ("Omega#LAS", FriendStatus::Busy),
                ("zeta#LAS", FriendStatus::Away),
            ]
        );
    }

    #[test]
    fn acota_a_50() {
        let many: Vec<serde_json::Value> = (0..60)
            .map(|index| friend(&format!("A{index:02}"), "chat", ""))
            .collect();

        assert_eq!(list(&many).len(), MAX_FRIENDS);
    }

    #[test]
    fn inventa_ids_distintos_y_los_renueva() {
        let friends = list(&[friend("Uno", "chat", ""), friend("Dos", "chat", "")]);
        let mut ids = FriendIdSource::new(7);

        let first = FriendDirectory::assign(&friends, &mut ids).invitable();
        let second = FriendDirectory::assign(&friends, &mut ids).invitable();

        let first_ids: Vec<FriendId> = first.as_slice().iter().map(|f| f.friend_id).collect();
        let second_ids: Vec<FriendId> = second.as_slice().iter().map(|f| f.friend_id).collect();
        assert_ne!(first_ids[0], first_ids[1]);
        assert_ne!(first_ids, second_ids);
        assert!(FriendId::parse(first_ids[0].as_str()).is_some());
    }

    #[test]
    fn el_mapa_lleva_del_id_al_summoner_y_rechaza_uno_desconocido() {
        let friends = list(&[friend("Uno", "chat", "")]);
        let directory = FriendDirectory::assign(&friends, &mut FriendIdSource::new(3));
        let known = directory.invitable().as_slice()[0].friend_id;

        assert_eq!(directory.summoner_of(known), SummonerId::from_lcu(1_003));
        assert_eq!(
            directory.summoner_of(FriendId::parse("ZZZZZZZZ").unwrap()),
            None
        );
        assert_eq!(
            directory
                .name_of(SummonerId::from_lcu(1_003).unwrap())
                .unwrap()
                .as_str(),
            "Uno#LAS"
        );
    }

    #[test]
    fn lo_que_sale_no_lleva_summoner_id_ni_puuid() {
        let friends = list(&[friend("Uno", "chat", "")]);
        let directory = FriendDirectory::assign(&friends, &mut FriendIdSource::new(3));

        let json = serde_json::to_string(&directory.invitable()).unwrap();

        assert!(!json.contains("1003") && !json.contains("puuid") && !json.contains("summoner"));
        assert!(json.contains("\"friendId\"") && json.contains("\"status\":\"available\""));
    }

    #[test]
    fn el_id_opaco_tiene_la_forma_esperada() {
        assert!(FriendId::parse("K7Q4MZAB").is_some());
        for raw in ["k7q4mzab", "K7Q4MZA", "K7Q4MZAB1", "K7Q4MZA0", "12882539"] {
            assert!(FriendId::parse(raw).is_none(), "{raw}");
        }
    }
}
