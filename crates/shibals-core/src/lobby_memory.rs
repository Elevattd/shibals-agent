//! Lo que el agente recuerda para armar la partida: las colas del cliente (una vez por sesión
//! del cliente) y el mapa de amigos con sus ids opacos (hasta salir del lobby).
//!
//! Van en el heap (~4 KB cada uno): se asignan una vez por lectura, no por evento, y así el
//! vigilante y sus futuros siguen chicos.

use shibals_domain::friend_directory::{FriendDirectory, FriendIdSource, FriendList};
use shibals_domain::lobby_options::LobbyOptions;
use shibals_domain::queue_catalog::QueueCatalog;

/// Colas, amigos y la fuente de azar de los ids opacos y los nombres de lobby.
#[derive(Debug, Clone)]
pub struct LobbyMemory {
    catalog: Option<Box<QueueCatalog>>,
    directory: Option<Box<FriendDirectory>>,
    ids: FriendIdSource,
}

impl LobbyMemory {
    /// Sin colas ni amigos. `seed` alimenta el azar de los ids (cualquier valor sirve).
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self {
            catalog: None,
            directory: None,
            ids: FriendIdSource::new(seed),
        }
    }

    /// Las colas, si ya se leyeron en esta sesión del cliente.
    #[must_use]
    pub fn catalog(&self) -> Option<&QueueCatalog> {
        self.catalog.as_deref()
    }

    /// Guarda las colas leídas.
    pub fn remember_catalog(&mut self, catalog: QueueCatalog) {
        self.catalog = Some(Box::new(catalog));
    }

    /// Arma el mapa de amigos con ids nuevos (los anteriores dejan de valer).
    pub fn remember_friends(&mut self, friends: &FriendList) {
        self.directory = Some(Box::new(FriendDirectory::assign(friends, &mut self.ids)));
    }

    /// El mapa de amigos, si el celular los pidió.
    #[must_use]
    pub fn directory(&self) -> Option<&FriendDirectory> {
        self.directory.as_deref()
    }

    /// Lo que se manda en `lobbyOptions`: solo con las colas y los amigos ya leídos.
    #[must_use]
    pub fn options(&self) -> Option<LobbyOptions> {
        let catalog = self.catalog.as_deref()?;
        let directory = self.directory.as_deref()?;
        Some(LobbyOptions {
            queues: catalog.queues(),
            friends: directory.invitable(),
        })
    }

    /// Un número al azar (para el nombre de una personalizada).
    pub const fn next_random(&mut self) -> u64 {
        self.ids.next_u64()
    }

    /// Olvida los amigos (al entrar a la champ select o a la partida). Las colas quedan.
    pub fn forget_friends(&mut self) {
        self.directory = None;
    }

    /// Olvida todo (se cerró el cliente: la próxima sesión vuelve a leer las colas).
    pub fn forget(&mut self) {
        self.catalog = None;
        self.directory = None;
    }
}
