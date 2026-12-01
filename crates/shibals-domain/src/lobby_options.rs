//! Lo que se puede elegir para armar la partida: el `lobbyOptions` del mensaje `state`. Se manda
//! solo después de que el celular lo pidió, y solo fuera de la partida y de la champ select.

use serde::{Deserialize, Serialize};

use crate::friend_directory::InvitableFriends;
use crate::queue_catalog::QueueList;

/// Colas disponibles y amigos invitables (con sus ids opacos).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LobbyOptions {
    /// Colas con matchmaking, en el orden del cliente.
    pub queues: QueueList,
    /// Amigos invitables, por estado y nombre.
    pub friends: InvitableFriends,
}
