//! Cuándo mandar el estado al server: al cambiar, sin demora, juntando las ráfagas.

use std::time::{Duration, Instant};

use shibals_domain::champ_select::ChampSelectState;
use shibals_domain::game_phase::AgentMode;
use shibals_domain::game_state::{ClientState, GameState};

use crate::watch_client::AgentStatus;

/// Ventana en la que los cambios que siguen al primero se juntan en un solo envío.
pub const BURST_WINDOW: Duration = Duration::from_millis(50);

/// El estado que ve la web, a partir del estado del agente.
///
/// Con el agente esperando (cliente cerrado) no hay fase; con el cliente abierto van también el
/// ready check y el tiempo en cola y la champ select con las skins del
/// jugador y sus runas recomendadas, si los hay.
#[must_use]
pub fn game_state_of(status: AgentStatus) -> GameState {
    match (status.mode, status.phase) {
        (AgentMode::Waiting, _) | (_, None) => GameState::CLOSED,
        (AgentMode::Attentive | AgentMode::Asleep, Some(phase)) => GameState {
            client_state: ClientState::Open,
            phase: Some(phase),
            ready_check: status.ready_check,
            queue_seconds: status.queue_seconds,
            champ_select: status.champ_select.map(|champ_select| {
                ChampSelectState::new(
                    champ_select,
                    status.my_skins.unwrap_or_default(),
                    status.recommended_runes.unwrap_or_default(),
                )
            }),
            lobby: status.lobby,
            lobby_options: status.lobby_options,
        },
    }
}

/// Decide cuándo sale cada estado. No manda nada ni mira el reloj: recibe la hora y dice qué
/// hacer, así se prueba sin esperar.
///
/// - El primer cambio sale **al instante** (el ready check no puede esperar).
/// - Los que llegan dentro de los [`BURST_WINDOW`] siguientes se juntan: al terminar la ventana
///   sale solo el último.
/// - Nunca se repite el estado que ya salió.
#[derive(Debug, Default)]
pub struct StateReporter {
    last_sent: Option<GameState>,
    pending: Option<GameState>,
    window_ends: Option<Instant>,
}

impl StateReporter {
    /// Arranca sin nada mandado: el primer estado siempre sale (una conexión nueva tiene que
    /// contarle todo al server).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            last_sent: None,
            pending: None,
            window_ends: None,
        }
    }

    /// Llegó un estado. Devuelve el que hay que mandar **ahora**, si corresponde.
    pub fn offer(&mut self, state: GameState, now: Instant) -> Option<GameState> {
        if self.window_is_open(now) {
            self.pending = (!self.already_sent(&state)).then_some(state);
            return None;
        }
        self.window_ends = None;
        self.pending = None;
        if self.already_sent(&state) {
            return None;
        }
        Some(self.sent(state, now))
    }

    /// Terminó el tiempo de espera: devuelve el estado juntado que hay que mandar, si lo hay.
    pub fn due(&mut self, now: Instant) -> Option<GameState> {
        if self.window_is_open(now) {
            return None;
        }
        self.window_ends = None;
        let state = self.pending.take()?;
        (!self.already_sent(&state)).then(|| self.sent(state, now))
    }

    /// Cuándo hay que volver a llamar a [`Self::due`] (si hay algo esperando).
    #[must_use]
    pub fn next_deadline(&self) -> Option<Instant> {
        self.pending.as_ref().and(self.window_ends)
    }

    fn window_is_open(&self, now: Instant) -> bool {
        self.window_ends.is_some_and(|ends| now < ends)
    }

    fn already_sent(&self, state: &GameState) -> bool {
        self.last_sent.as_ref() == Some(state)
    }

    fn sent(&mut self, state: GameState, now: Instant) -> GameState {
        self.last_sent = Some(state.clone());
        self.window_ends = now.checked_add(BURST_WINDOW);
        state
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use shibals_domain::game_phase::{AgentMode, GamePhase};
    use shibals_domain::game_state::GameState;
    use shibals_domain::ready_check::{PlayerResponse, ReadyCheck};

    use super::{BURST_WINDOW, StateReporter, game_state_of};
    use crate::watch_client::AgentStatus;

    const LOBBY: GameState = GameState::open_in(GamePhase::Lobby);
    const MATCHMAKING: GameState = GameState::open_in(GamePhase::Matchmaking);
    const READY_CHECK: GameState = GameState::open_in(GamePhase::ReadyCheck);

    fn after(start: Instant, millis: u64) -> Instant {
        start.checked_add(Duration::from_millis(millis)).unwrap()
    }

    #[test]
    fn el_primer_cambio_sale_al_instante() {
        let start = Instant::now();
        let mut reporter = StateReporter::new();

        assert_eq!(reporter.offer(LOBBY, start), Some(LOBBY));
    }

    #[test]
    fn los_cambios_dentro_de_la_ventana_se_juntan_y_sale_el_ultimo() {
        let start = Instant::now();
        let mut reporter = StateReporter::new();
        reporter.offer(LOBBY, start);

        assert_eq!(reporter.offer(MATCHMAKING, after(start, 10)), None);
        assert_eq!(reporter.offer(READY_CHECK, after(start, 30)), None);
        assert_eq!(reporter.due(after(start, 49)), None);
        assert_eq!(reporter.due(after(start, 50)), Some(READY_CHECK));
        assert_eq!(reporter.due(after(start, 200)), None);
    }

    #[test]
    fn avisa_cuando_hay_que_volver_a_mirar() {
        let start = Instant::now();
        let mut reporter = StateReporter::new();
        reporter.offer(LOBBY, start);
        assert_eq!(reporter.next_deadline(), None);

        reporter.offer(MATCHMAKING, after(start, 10));

        assert_eq!(reporter.next_deadline(), Some(start + BURST_WINDOW));
    }

    #[test]
    fn no_repite_el_estado_que_ya_salio() {
        let start = Instant::now();
        let mut reporter = StateReporter::new();
        reporter.offer(LOBBY, start);

        assert_eq!(reporter.offer(LOBBY, after(start, 500)), None);
    }

    #[test]
    fn si_dentro_de_la_ventana_vuelve_al_estado_mandado_no_manda_nada() {
        let start = Instant::now();
        let mut reporter = StateReporter::new();
        reporter.offer(LOBBY, start);

        reporter.offer(MATCHMAKING, after(start, 10));
        reporter.offer(LOBBY, after(start, 20));

        assert_eq!(reporter.due(after(start, 60)), None);
        assert_eq!(reporter.next_deadline(), None);
    }

    #[test]
    fn pasada_la_ventana_el_siguiente_cambio_vuelve_a_salir_al_instante() {
        let start = Instant::now();
        let mut reporter = StateReporter::new();
        reporter.offer(LOBBY, start);

        assert_eq!(
            reporter.offer(MATCHMAKING, after(start, 300)),
            Some(MATCHMAKING)
        );
    }

    #[test]
    fn despues_de_mandar_lo_juntado_se_abre_otra_ventana() {
        let start = Instant::now();
        let mut reporter = StateReporter::new();
        reporter.offer(LOBBY, start);
        reporter.offer(MATCHMAKING, after(start, 10));
        reporter.due(after(start, 50));

        assert_eq!(reporter.offer(READY_CHECK, after(start, 60)), None);
        assert_eq!(reporter.due(after(start, 100)), Some(READY_CHECK));
    }

    #[test]
    fn con_el_cliente_cerrado_no_hay_fase() {
        assert_eq!(game_state_of(AgentStatus::WAITING), GameState::CLOSED);
    }

    #[test]
    fn con_el_cliente_abierto_o_en_partida_va_la_fase() {
        for (mode, phase) in [
            (AgentMode::Attentive, GamePhase::Lobby),
            (AgentMode::Asleep, GamePhase::InProgress),
        ] {
            let status = AgentStatus {
                mode,
                phase: Some(phase),
                ..AgentStatus::WAITING
            };

            assert_eq!(game_state_of(status), GameState::open_in(phase));
        }
    }

    #[test]
    fn con_el_cliente_abierto_van_el_ready_check_y_el_tiempo_en_cola() {
        let ready_check = ReadyCheck {
            player_response: PlayerResponse::Accepted,
            seconds_left: 6,
        };
        let status = AgentStatus {
            mode: AgentMode::Attentive,
            phase: Some(GamePhase::ReadyCheck),
            ready_check: Some(ready_check),
            queue_seconds: Some(30),
            ..AgentStatus::WAITING
        };

        let state = game_state_of(status);

        assert_eq!(state.ready_check, Some(ready_check));
        assert_eq!(state.queue_seconds, Some(30));
    }
}
