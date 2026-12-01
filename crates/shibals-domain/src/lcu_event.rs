//! A qué eventos del LCU se suscribe el agente y qué le llega de cada uno.

use crate::champ_select::ChampSelect;
use crate::game_phase::GamePhase;
use crate::lobby::Lobby;
use crate::ready_check::ReadyCheck;

/// Tema del LCU al que el agente se puede suscribir. El nombre del evento WAMP de cada uno vive
/// en el adaptador (`shibals-lcu`), no acá.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LcuTopic {
    /// Cambios de fase (`/lol-gameflow/v1/gameflow-phase`). Es el único que queda en partida.
    GameflowPhase,
    /// Partida encontrada (`/lol-matchmaking/v1/ready-check`).
    ReadyCheck,
    /// Selección de campeones (`/lol-champ-select/v1/session`).
    ChampSelectSession,
    /// El lobby actual (`/lol-lobby/v2/lobby`). Solo cambia estando en un lobby: en reposo no
    /// llega nada.
    Lobby,
}

impl LcuTopic {
    /// Los temas que se sueltan al dormir y se retoman al despertar (todos menos la fase).
    pub const AWAKE_ONLY: [Self; 3] = [Self::ReadyCheck, Self::ChampSelectSession, Self::Lobby];
}

/// Lo que le llega al agente del LCU, ya interpretado.
#[expect(
    clippy::large_enum_variant,
    reason = "la champ select (~1 kB, listas acotadas) va en el stack a propósito: sin asignar por evento"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LcuEvent {
    /// Cambió la fase del cliente.
    PhaseChanged(GamePhase),
    /// Cambió el ready check. `None` si ya no hay uno en curso (se borró o pasó de
    /// `InProgress`).
    ReadyCheckChanged(Option<ReadyCheck>),
    /// Cambió la champ select, sin la lista de permitidos (la pide el core). `None` si
    /// se borró la sesión o no tiene una celda válida.
    ChampSelectChanged(Option<ChampSelect>),
    /// Cambió el lobby (en el heap: ~2 KB que solo llegan estando en un lobby). `None` si se
    /// borró (el jugador salió).
    LobbyChanged(Option<Box<Lobby>>),
}
