//! Caso de uso: mantener la PC vinculada y conectada con el server.
//!
//! El ciclo de vida, entero:
//!
//! 1. Sin token guardado, **vincula** (código de dispositivo, [`pair_device`]) y guarda el token.
//! 2. Con token, **conecta** el WebSocket, saluda (`hello`), cuenta el estado y se queda
//!    atendiendo: comandos del server, cambios de estado y el latido.
//! 3. Si se corta, reintenta con espera creciente y azar ([`ReconnectPolicy`]). Si el server dice
//!    que la PC ya no está vinculada (401 o cierre `4401`), borra el token y vuelve al paso 1.
//!
//! Los comandos que necesitan el cliente de LoL y la configuración de la cuenta se
//! los pasa al vigilante del LCU por el [`LcuRelay`], y le devuelve al server cada respuesta.
//!
//! No tiene más timers que el latido y la ventana de 50 ms de [`StateReporter`]: durante la
//! partida (modo dormido) el único es el ping cada 60 s.

use std::time::{Duration, Instant};

use shibals_domain::agent_command::CommandReply;
use shibals_domain::agent_settings::AutoAcceptSetting;
use shibals_domain::device_token::DeviceToken;
use shibals_domain::game_phase::AgentMode;
use shibals_domain::link_messages::{AgentMessage, ServerMessage};

use crate::heartbeat_policy::heartbeat_interval;
use crate::pair_device::{PairError, pair_device};
use crate::ports::{
    Clock, Desktop, LcuRelay, LinkError, PairingApi, ServerLink, StatusFeed, TokenVault,
};
use crate::race::{Either, race};
use crate::reconnect_policy::ReconnectPolicy;
use crate::report_state::{StateReporter, game_state_of};
use crate::route_command::{CommandRoute, route_command};

/// Una conexión que duró al menos esto se considera sana: la espera de reconexión vuelve a
/// empezar desde 1 s. Una que se cae enseguida (por ejemplo, el server la cierra al conectar) no
/// reinicia la espera y no se vuelve un ciclo apretado.
const STABLE_AFTER: Duration = Duration::from_secs(60);

/// En qué paso está la vinculación y el canal, para mostrarlo en la bandeja y la ventana.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkStatus {
    /// Sin vincular: pidiendo un código al server.
    RequestingCode,
    /// Esperando que el dueño confirme este código en la web.
    WaitingConfirmation {
        /// El código para mostrar (`K7Q-4MZ`).
        user_code: String,
        /// La página de la web donde se confirma.
        verification_url: String,
    },
    /// Vinculada, abriendo la conexión con el server.
    Connecting,
    /// Conectada con el server.
    Connected,
    /// Vinculada pero sin conexión: se reintenta.
    Disconnected,
}

/// Quién es esta PC ante el server.
#[derive(Debug, Clone)]
pub struct LinkIdentity {
    /// Nombre de la PC (el que ve el dueño al confirmar).
    pub device_name: String,
    /// Versión del agente (va en el `hello`).
    pub agent_version: String,
}

/// Los puertos que necesita el supervisor.
#[derive(Debug)]
pub struct LinkDeps<V, P, D, S, F, R, C> {
    /// Dónde vive el token.
    pub vault: V,
    /// El HTTP de la vinculación.
    pub pairing: P,
    /// El navegador y las ventanas.
    pub desktop: D,
    /// El WebSocket con el server.
    pub link: S,
    /// Los cambios de estado del agente.
    pub feed: F,
    /// El paso de comandos y configuración al vigilante del LCU.
    pub relay: R,
    /// El reloj.
    pub clock: C,
}

/// Cómo terminó una conexión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionEnd {
    /// El agente terminó (se cerró la fuente de estado).
    Shutdown,
    /// El server dice que la PC ya no está vinculada.
    Unlinked,
    /// La misma PC abrió otra conexión.
    Replaced,
    /// Se cortó, o no se pudo conectar. `stable`: duró lo suficiente para empezar la espera de
    /// cero.
    Lost { stable: bool },
}

/// Mantiene la PC vinculada y conectada. Ver el módulo.
pub struct LinkSupervisor<V, P, D, S, F, R, C> {
    deps: LinkDeps<V, P, D, S, F, R, C>,
    identity: LinkIdentity,
    policy: ReconnectPolicy,
    browser_opened: bool,
}

impl<V, P, D, S, F, R, C> LinkSupervisor<V, P, D, S, F, R, C>
where
    V: TokenVault,
    P: PairingApi,
    D: Desktop,
    S: ServerLink,
    F: StatusFeed,
    R: LcuRelay,
    C: Clock,
{
    /// Arma el supervisor. No hace nada hasta [`Self::run`].
    pub const fn new(
        deps: LinkDeps<V, P, D, S, F, R, C>,
        identity: LinkIdentity,
        policy: ReconnectPolicy,
    ) -> Self {
        Self {
            deps,
            identity,
            policy,
            browser_opened: false,
        }
    }

    /// Corre hasta que el agente termine. `on_status` recibe cada paso (para la bandeja y la
    /// ventana de vinculación).
    pub async fn run(&mut self, mut on_status: impl FnMut(LinkStatus)) {
        loop {
            let token = self.obtain_token(&mut on_status).await;
            match self.session(&token, &mut on_status).await {
                SessionEnd::Shutdown => return,
                SessionEnd::Unlinked => {
                    tracing::info!("la PC ya no está vinculada: se pide un código nuevo");
                    if let Err(error) = self.deps.vault.clear() {
                        tracing::warn!(%error, "no se pudo borrar el token");
                    }
                }
                SessionEnd::Replaced => {
                    tracing::warn!("otra conexión de esta misma PC tomó el lugar");
                    on_status(LinkStatus::Disconnected);
                    self.wait_before_retry(true).await;
                }
                SessionEnd::Lost { stable } => {
                    if stable {
                        self.policy.reset();
                    }
                    on_status(LinkStatus::Disconnected);
                    let relaxed = self.nobody_is_waiting();
                    self.wait_before_retry(relaxed).await;
                }
            }
        }
    }

    /// El token guardado o, si no hay, uno nuevo después de vincular.
    async fn obtain_token(&mut self, on_status: &mut impl FnMut(LinkStatus)) -> DeviceToken {
        match self.deps.vault.load() {
            Ok(Some(token)) => return token,
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "no se pudo leer el token: se vincula de nuevo"),
        }
        self.browser_opened = false;
        loop {
            on_status(LinkStatus::RequestingCode);
            let open_browser = !self.browser_opened;
            self.browser_opened = true;
            let paired = pair_device(
                &mut self.deps.pairing,
                &self.deps.desktop,
                &self.deps.clock,
                &self.identity.device_name,
                open_browser,
                |ticket| {
                    on_status(LinkStatus::WaitingConfirmation {
                        user_code: ticket.user_code.clone(),
                        verification_url: ticket.verification_url.clone(),
                    });
                },
            )
            .await;
            match paired {
                Ok(token) => {
                    if let Err(error) = self.deps.vault.save(&token) {
                        tracing::error!(%error, "no se pudo guardar el token: se pierde al cerrar");
                    }
                    self.policy.reset();
                    return token;
                }
                Err(PairError::Expired) => tracing::info!("el código venció: se pide otro"),
                Err(PairError::Start(error)) => {
                    tracing::warn!(%error, "no se pudo pedir un código");
                    let relaxed = self.nobody_is_waiting();
                    self.wait_before_retry(relaxed).await;
                }
            }
        }
    }

    /// Una conexión, de abrirla a perderla.
    async fn session(
        &mut self,
        token: &DeviceToken,
        on_status: &mut impl FnMut(LinkStatus),
    ) -> SessionEnd {
        on_status(LinkStatus::Connecting);
        if let Err(error) = self.deps.link.connect(token).await {
            tracing::warn!(%error, "no se pudo conectar con el server");
            self.deps.link.disconnect();
            return Self::end_of(error, false);
        }
        let started = self.deps.clock.now();
        on_status(LinkStatus::Connected);
        let served = self.serve().await;
        self.deps.link.disconnect();
        let stable = self.deps.clock.now().saturating_duration_since(started) >= STABLE_AFTER;
        match served {
            Ok(()) => SessionEnd::Shutdown,
            Err(error) => {
                tracing::warn!(%error, "se perdió la conexión con el server");
                Self::end_of(error, stable)
            }
        }
    }

    const fn end_of(error: LinkError, stable: bool) -> SessionEnd {
        match error {
            LinkError::Unauthorized | LinkError::Revoked => SessionEnd::Unlinked,
            LinkError::Replaced => SessionEnd::Replaced,
            LinkError::Unreachable | LinkError::Disconnected => SessionEnd::Lost { stable },
        }
    }

    /// Atiende la conexión abierta: saluda, cuenta el estado y espera lo que pase primero (un
    /// mensaje del server, la respuesta de un comando, un cambio de estado o un timer). `Ok` si
    /// el agente terminó.
    async fn serve(&mut self) -> Result<(), LinkError> {
        let mut reporter = StateReporter::new();
        self.deps
            .link
            .send(&AgentMessage::Hello {
                agent_version: self.identity.agent_version.clone(),
            })
            .await?;
        let mut last_ping = self.deps.clock.now();
        self.offer_current(&mut reporter).await?;
        loop {
            let ping_at = self.next_ping_at(last_ping);
            let wake_at = reporter
                .next_deadline()
                .map_or(ping_at, |deadline| deadline.min(ping_at));
            let wait = wake_at.saturating_duration_since(self.deps.clock.now());
            let event = race(
                self.deps.link.next_message(),
                race(
                    self.deps.relay.next_reply(),
                    race(self.deps.feed.changed(), self.deps.clock.sleep(wait)),
                ),
            )
            .await;
            match event {
                Either::First(message) => self.answer(message?).await?,
                Either::Second(Either::First(reply)) => self.send_reply(reply).await?,
                Either::Second(Either::Second(Either::First(None))) => return Ok(()),
                Either::Second(Either::Second(Either::First(Some(_)))) => {
                    self.offer_current(&mut reporter).await?;
                }
                Either::Second(Either::Second(Either::Second(()))) => {
                    let now = self.deps.clock.now();
                    if now >= ping_at {
                        self.deps.link.ping().await?;
                        last_ping = now;
                    }
                    self.flush_due(&mut reporter).await?;
                }
            }
        }
    }

    /// Ofrece el estado actual al `reporter` y manda lo que salga al instante.
    async fn offer_current(&mut self, reporter: &mut StateReporter) -> Result<(), LinkError> {
        let state = game_state_of(self.deps.feed.current());
        let now = self.deps.clock.now();
        match reporter.offer(state, now) {
            Some(state) => self.deps.link.send(&AgentMessage::State(state)).await,
            None => Ok(()),
        }
    }

    /// Manda lo juntado en la ventana de 50 ms, si ya terminó.
    async fn flush_due(&mut self, reporter: &mut StateReporter) -> Result<(), LinkError> {
        let now = self.deps.clock.now();
        match reporter.due(now) {
            Some(state) => self.deps.link.send(&AgentMessage::State(state)).await,
            None => Ok(()),
        }
    }

    /// Atiende un mensaje del server: la configuración pasa al vigilante del LCU; un comando se
    /// contesta acá o se le pasa, según [`route_command`].
    async fn answer(&mut self, message: ServerMessage) -> Result<(), LinkError> {
        let (command_id, command) = match message {
            ServerMessage::Settings { auto_accept } => {
                self.deps
                    .relay
                    .configure(AutoAcceptSetting::from_wire(auto_accept));
                return Ok(());
            }
            ServerMessage::Command {
                command_id,
                command,
            } => (command_id, command),
        };
        let mode = self.deps.feed.current().mode;
        match route_command(command_id, &command, mode) {
            CommandRoute::Reply(reply) => self.send_reply(reply).await,
            CommandRoute::ToClient(request) => {
                let command_id = request.command_id.clone();
                match self.deps.relay.submit(request) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        tracing::warn!(%error, "no se pudo pasar el comando al vigilante");
                        let result = Err(error);
                        self.send_reply(CommandReply { command_id, result }).await
                    }
                }
            }
        }
    }

    /// Manda al server la respuesta de un comando.
    async fn send_reply(&mut self, reply: CommandReply) -> Result<(), LinkError> {
        self.deps.link.send(&reply.into_message()).await
    }

    /// Cuándo toca el próximo ping: el intervalo depende del modo (60 s dormido).
    fn next_ping_at(&self, last_ping: Instant) -> Instant {
        let interval = heartbeat_interval(self.deps.feed.current().mode);
        last_ping.checked_add(interval).unwrap_or(last_ping)
    }

    /// Cliente de LoL cerrado y ninguna ventana abierta: nadie está esperando la conexión.
    fn nobody_is_waiting(&self) -> bool {
        self.deps.feed.current().mode == AgentMode::Waiting && !self.deps.desktop.window_is_open()
    }

    async fn wait_before_retry(&mut self, relaxed: bool) {
        let delay = self.policy.next_delay(relaxed);
        tracing::info!(
            secs = delay.as_secs(),
            "se reintenta con el server más tarde"
        );
        self.deps.clock.sleep(delay).await;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;
    use shibals_domain::agent_command::{AgentCommand, CommandError, CommandRequest};
    use shibals_domain::agent_settings::AutoAcceptSetting;
    use shibals_domain::game_phase::{AgentMode, GamePhase};
    use shibals_domain::game_state::GameState;
    use shibals_domain::link_messages::{AgentMessage, ServerMessage};
    use shibals_domain::pairing::PairingPoll;

    use super::{LinkDeps, LinkIdentity, LinkStatus, LinkSupervisor, SessionEnd};
    use crate::ports::{LinkError, PairingError};
    use crate::reconnect_policy::ReconnectPolicy;
    use crate::test_support::fake_desktop::FakeDesktop;
    use crate::test_support::fake_lcu_relay::FakeLcuRelay;
    use crate::test_support::fake_pairing_api::{FakePairingApi, ticket};
    use crate::test_support::fake_server_link::{FakeServerLink, LinkCall};
    use crate::test_support::fake_status_feed::FakeStatusFeed;
    use crate::test_support::fake_token_vault::FakeTokenVault;
    use crate::test_support::manual_clock::ManualClock;
    use crate::watch_client::AgentStatus;

    type Supervisor = LinkSupervisor<
        FakeTokenVault,
        FakePairingApi,
        FakeDesktop,
        FakeServerLink,
        FakeStatusFeed,
        FakeLcuRelay,
        ManualClock,
    >;

    const LOBBY: AgentStatus = AgentStatus {
        mode: AgentMode::Attentive,
        phase: Some(GamePhase::Lobby),
        ..AgentStatus::WAITING
    };
    const MATCHMAKING: AgentStatus = AgentStatus {
        mode: AgentMode::Attentive,
        phase: Some(GamePhase::Matchmaking),
        ..AgentStatus::WAITING
    };
    const IN_GAME: AgentStatus = AgentStatus {
        mode: AgentMode::Asleep,
        phase: Some(GamePhase::InProgress),
        ..AgentStatus::WAITING
    };

    fn supervisor(vault: FakeTokenVault, feed: FakeStatusFeed) -> Supervisor {
        LinkSupervisor::new(
            LinkDeps {
                vault,
                pairing: FakePairingApi::default(),
                desktop: FakeDesktop::default(),
                link: FakeServerLink::default(),
                feed,
                relay: FakeLcuRelay::default(),
                clock: ManualClock::default(),
            },
            LinkIdentity {
                device_name: "PC-DE-JUAN".to_owned(),
                agent_version: "0.1.0".to_owned(),
            },
            ReconnectPolicy::new(42),
        )
    }

    fn paired() -> FakeTokenVault {
        FakeTokenVault::with_token("tok-guardado")
    }

    async fn run_collecting(supervisor: &mut Supervisor) -> Vec<LinkStatus> {
        let mut statuses = Vec::new();
        supervisor.run(|status| statuses.push(status)).await;
        statuses
    }

    fn hello() -> AgentMessage {
        AgentMessage::Hello {
            agent_version: "0.1.0".to_owned(),
        }
    }

    fn command(command_id: &str, command: serde_json::Value) -> ServerMessage {
        ServerMessage::Command {
            command_id: command_id.to_owned(),
            command,
        }
    }

    #[tokio::test]
    async fn con_el_token_guardado_conecta_saluda_y_cuenta_el_estado() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::closing(LOBBY));

        let statuses = run_collecting(&mut supervisor).await;

        assert_eq!(
            statuses,
            vec![LinkStatus::Connecting, LinkStatus::Connected]
        );
        assert_eq!(
            supervisor.deps.link.calls,
            vec![
                LinkCall::Connect("tok-guardado".to_owned()),
                LinkCall::Send(hello()),
                LinkCall::Send(AgentMessage::State(GameState::open_in(GamePhase::Lobby))),
                LinkCall::Disconnect,
            ]
        );
        assert_eq!(supervisor.deps.pairing.started_with.len(), 0);
    }

    #[tokio::test]
    async fn sin_token_vincula_muestra_el_codigo_y_guarda_el_token() {
        let mut supervisor = supervisor(FakeTokenVault::default(), FakeStatusFeed::closing(LOBBY));
        supervisor
            .deps
            .pairing
            .tickets
            .push_back(Ok(ticket("K7Q-4MZ")));
        supervisor
            .deps
            .pairing
            .polls
            .push_back(Ok(PairingPoll::Confirmed(
                shibals_domain::device_token::DeviceToken::new("tok-nuevo".to_owned()).unwrap(),
            )));

        let statuses = run_collecting(&mut supervisor).await;

        assert_eq!(
            statuses,
            vec![
                LinkStatus::RequestingCode,
                LinkStatus::WaitingConfirmation {
                    user_code: "K7Q-4MZ".to_owned(),
                    verification_url: "http://web.test/vincular?code=K7Q-4MZ".to_owned(),
                },
                LinkStatus::Connecting,
                LinkStatus::Connected,
            ]
        );
        assert_eq!(
            supervisor
                .deps
                .vault
                .stored
                .borrow()
                .as_ref()
                .map(|t| t.expose().to_owned()),
            Some("tok-nuevo".to_owned())
        );
        assert_eq!(
            supervisor.deps.link.calls.first(),
            Some(&LinkCall::Connect("tok-nuevo".to_owned()))
        );
        assert_eq!(
            supervisor.deps.pairing.started_with,
            vec!["PC-DE-JUAN".to_owned()]
        );
    }

    #[tokio::test]
    async fn si_el_token_guardado_no_se_puede_leer_vincula_de_nuevo() {
        let vault = paired();
        vault.load_fails.set(true);
        let mut supervisor = supervisor(vault, FakeStatusFeed::closing(LOBBY));
        supervisor
            .deps
            .pairing
            .tickets
            .push_back(Ok(ticket("K7Q-4MZ")));
        supervisor
            .deps
            .pairing
            .polls
            .push_back(Ok(PairingPoll::Confirmed(
                shibals_domain::device_token::DeviceToken::new("tok-nuevo".to_owned()).unwrap(),
            )));

        run_collecting(&mut supervisor).await;

        assert_eq!(supervisor.deps.pairing.started_with.len(), 1);
    }

    #[tokio::test]
    async fn si_el_server_rechaza_el_token_lo_borra_y_vuelve_a_pedir_un_codigo() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::closing(LOBBY));
        supervisor
            .deps
            .link
            .connect_results
            .push_back(Err(LinkError::Unauthorized));
        supervisor
            .deps
            .pairing
            .tickets
            .push_back(Ok(ticket("K7Q-4MZ")));
        supervisor
            .deps
            .pairing
            .polls
            .push_back(Ok(PairingPoll::Confirmed(
                shibals_domain::device_token::DeviceToken::new("tok-nuevo".to_owned()).unwrap(),
            )));

        run_collecting(&mut supervisor).await;

        assert_eq!(supervisor.deps.vault.clears.get(), 1);
        assert_eq!(supervisor.deps.pairing.started_with.len(), 1);
        let connects: Vec<_> = supervisor
            .deps
            .link
            .calls
            .iter()
            .filter_map(|call| match call {
                LinkCall::Connect(token) => Some(token.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(connects, vec!["tok-guardado", "tok-nuevo"]);
        assert_eq!(supervisor.deps.desktop.opened.borrow().len(), 1);
    }

    #[tokio::test]
    async fn si_revocan_la_pc_en_pleno_servicio_vuelve_a_pedir_un_codigo() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::closing(LOBBY));
        supervisor
            .deps
            .link
            .incoming
            .push_back(Err(LinkError::Revoked));
        supervisor
            .deps
            .pairing
            .tickets
            .push_back(Ok(ticket("K7Q-4MZ")));
        supervisor
            .deps
            .pairing
            .polls
            .push_back(Ok(PairingPoll::Confirmed(
                shibals_domain::device_token::DeviceToken::new("tok-nuevo".to_owned()).unwrap(),
            )));

        run_collecting(&mut supervisor).await;

        assert_eq!(supervisor.deps.vault.clears.get(), 1);
        assert_eq!(supervisor.deps.pairing.started_with.len(), 1);
    }

    #[tokio::test]
    async fn el_codigo_que_vence_se_renueva_sin_abrir_otra_pestana() {
        let mut supervisor = supervisor(FakeTokenVault::default(), FakeStatusFeed::closing(LOBBY));
        supervisor
            .deps
            .pairing
            .tickets
            .push_back(Ok(ticket("AAA-111")));
        supervisor
            .deps
            .pairing
            .tickets
            .push_back(Ok(ticket("BBB-222")));
        supervisor
            .deps
            .pairing
            .polls
            .push_back(Ok(PairingPoll::Gone));
        supervisor
            .deps
            .pairing
            .polls
            .push_back(Ok(PairingPoll::Confirmed(
                shibals_domain::device_token::DeviceToken::new("tok-nuevo".to_owned()).unwrap(),
            )));

        let statuses = run_collecting(&mut supervisor).await;

        let codes: Vec<_> = statuses
            .iter()
            .filter_map(|status| match status {
                LinkStatus::WaitingConfirmation { user_code, .. } => Some(user_code.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(codes, vec!["AAA-111", "BBB-222"]);
        assert_eq!(
            *supervisor.deps.desktop.opened.borrow(),
            vec!["http://web.test/vincular?code=AAA-111".to_owned()]
        );
    }

    #[tokio::test]
    async fn si_no_puede_pedir_el_codigo_espera_y_reintenta() {
        let mut supervisor = supervisor(FakeTokenVault::default(), FakeStatusFeed::closing(LOBBY));
        supervisor
            .deps
            .pairing
            .tickets
            .push_back(Err(PairingError::Unreachable));
        supervisor
            .deps
            .pairing
            .tickets
            .push_back(Ok(ticket("K7Q-4MZ")));
        supervisor
            .deps
            .pairing
            .polls
            .push_back(Ok(PairingPoll::Confirmed(
                shibals_domain::device_token::DeviceToken::new("tok-nuevo".to_owned()).unwrap(),
            )));

        run_collecting(&mut supervisor).await;

        assert_eq!(supervisor.deps.pairing.started_with.len(), 2);
        let first_wait = supervisor.deps.clock.sleeps.borrow()[0];
        assert!(first_wait <= Duration::from_secs(1), "{first_wait:?}");
    }

    #[tokio::test]
    async fn reintenta_la_conexion_con_espera_creciente() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::closing(LOBBY));
        for _ in 0..3 {
            supervisor
                .deps
                .link
                .connect_results
                .push_back(Err(LinkError::Unreachable));
        }

        run_collecting(&mut supervisor).await;

        assert_eq!(supervisor.deps.link.connects(), 4);
        let waits = supervisor.deps.clock.sleeps.borrow().clone();
        assert_eq!(waits.len(), 3);
        for (wait, base_ms) in waits.iter().zip([1_000_u64, 2_000, 4_000]) {
            assert!(
                *wait <= Duration::from_millis(base_ms)
                    && *wait >= Duration::from_millis(base_ms * 3 / 4),
                "{wait:?} vs {base_ms} ms"
            );
        }
    }

    #[tokio::test]
    async fn con_el_cliente_cerrado_y_sin_ventana_no_se_apura_en_reconectar() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::closing(AgentStatus::WAITING));
        supervisor
            .deps
            .link
            .connect_results
            .push_back(Err(LinkError::Unreachable));

        run_collecting(&mut supervisor).await;

        let wait = supervisor.deps.clock.sleeps.borrow()[0];
        assert!(wait >= Duration::from_secs(45), "{wait:?}");
    }

    #[tokio::test]
    async fn con_una_ventana_abierta_si_se_apura_aunque_el_cliente_este_cerrado() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::closing(AgentStatus::WAITING));
        supervisor.deps.desktop.window_open.set(true);
        supervisor
            .deps
            .link
            .connect_results
            .push_back(Err(LinkError::Unreachable));

        run_collecting(&mut supervisor).await;

        let wait = supervisor.deps.clock.sleeps.borrow()[0];
        assert!(wait <= Duration::from_secs(1), "{wait:?}");
    }

    #[tokio::test]
    async fn si_otra_conexion_de_la_misma_pc_toma_el_lugar_espera_mucho() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::closing(LOBBY));
        supervisor
            .deps
            .link
            .incoming
            .push_back(Err(LinkError::Replaced));

        run_collecting(&mut supervisor).await;

        assert_eq!(supervisor.deps.vault.clears.get(), 0);
        let wait = supervisor.deps.clock.sleeps.borrow()[0];
        assert!(wait >= Duration::from_secs(45), "{wait:?}");
    }

    #[tokio::test]
    async fn contesta_el_ping_del_server_con_ok() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::closing(LOBBY));
        supervisor
            .deps
            .link
            .incoming
            .push_back(Ok(command("c1", json!({ "type": "ping" }))));

        run_collecting(&mut supervisor).await;

        assert!(
            supervisor
                .deps
                .link
                .sent()
                .contains(&AgentMessage::CommandResult {
                    command_id: "c1".to_owned(),
                    ok: true,
                    error_code: None,
                })
        );
    }

    #[tokio::test]
    async fn un_comando_fuera_de_la_lista_blanca_se_rechaza_sin_cortar_la_conexion() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::closing(LOBBY));
        supervisor
            .deps
            .link
            .incoming
            .push_back(Ok(command("c2", json!({ "type": "buy-skin" }))));
        supervisor
            .deps
            .link
            .incoming
            .push_back(Ok(command("c3", json!({ "type": "ping" }))));

        run_collecting(&mut supervisor).await;

        let results: Vec<_> = supervisor
            .deps
            .link
            .sent()
            .into_iter()
            .filter_map(|message| match message {
                AgentMessage::CommandResult {
                    command_id,
                    ok,
                    error_code,
                } => Some((command_id, ok, error_code)),
                _ => None,
            })
            .collect();
        assert_eq!(
            results,
            vec![
                ("c2".to_owned(), false, Some("unknown-command".to_owned())),
                ("c3".to_owned(), true, None),
            ]
        );
        assert_eq!(supervisor.deps.link.connects(), 1);
    }

    #[tokio::test]
    async fn manda_el_ping_cada_30_segundos_con_el_cliente_abierto() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::idle(LOBBY));
        supervisor.deps.link.fail_ping_after = Some(2);
        let token = shibals_domain::device_token::DeviceToken::new("tok".to_owned()).unwrap();

        let end = supervisor.session(&token, &mut |_| {}).await;

        assert_eq!(supervisor.deps.link.pings(), 3);
        assert_eq!(
            *supervisor.deps.clock.sleeps.borrow(),
            vec![Duration::from_secs(30); 3]
        );
        assert_eq!(end, SessionEnd::Lost { stable: true });
    }

    #[tokio::test]
    async fn en_modo_dormido_el_ping_es_cada_60_segundos() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::idle(IN_GAME));
        supervisor.deps.link.fail_ping_after = Some(1);
        let token = shibals_domain::device_token::DeviceToken::new("tok".to_owned()).unwrap();

        supervisor.session(&token, &mut |_| {}).await;

        assert_eq!(
            *supervisor.deps.clock.sleeps.borrow(),
            vec![Duration::from_secs(60); 2]
        );
    }

    #[tokio::test]
    async fn una_conexion_que_se_cae_enseguida_no_es_estable() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::idle(LOBBY));
        supervisor.deps.link.fail_ping_after = Some(0);
        let token = shibals_domain::device_token::DeviceToken::new("tok".to_owned()).unwrap();

        let end = supervisor.session(&token, &mut |_| {}).await;

        assert_eq!(end, SessionEnd::Lost { stable: false });
    }

    #[tokio::test]
    async fn el_primer_cambio_sale_al_instante_y_la_rafaga_se_junta() {
        let mut feed = FakeStatusFeed::idle(AgentStatus::WAITING);
        feed.changes.push_back(LOBBY);
        feed.changes.push_back(MATCHMAKING);
        let mut supervisor = supervisor(paired(), feed);
        supervisor.deps.link.fail_ping_after = Some(0);
        let token = shibals_domain::device_token::DeviceToken::new("tok".to_owned()).unwrap();

        supervisor.session(&token, &mut |_| {}).await;

        // El cliente cerrado sale en el saludo; después, de la ráfaga Lobby → Matchmaking dentro
        // de los 50 ms, solo sale la última (Lobby se junta y se pisa).
        assert_eq!(
            supervisor.deps.link.sent(),
            vec![
                hello(),
                AgentMessage::State(GameState::CLOSED),
                AgentMessage::State(GameState::open_in(GamePhase::Matchmaking)),
            ]
        );
        assert_eq!(
            supervisor.deps.clock.sleeps.borrow()[0],
            Duration::from_millis(50)
        );
    }

    #[tokio::test]
    async fn no_repite_un_estado_que_no_cambio() {
        let mut feed = FakeStatusFeed::idle(LOBBY);
        feed.changes.push_back(LOBBY);
        let mut supervisor = supervisor(paired(), feed);
        supervisor.deps.link.fail_ping_after = Some(0);
        let token = shibals_domain::device_token::DeviceToken::new("tok".to_owned()).unwrap();

        supervisor.session(&token, &mut |_| {}).await;

        assert_eq!(supervisor.deps.link.sent().len(), 2);
    }

    fn command_results(supervisor: &Supervisor) -> Vec<(String, bool, Option<String>)> {
        supervisor
            .deps
            .link
            .sent()
            .into_iter()
            .filter_map(|message| match message {
                AgentMessage::CommandResult {
                    command_id,
                    ok,
                    error_code,
                } => Some((command_id, ok, error_code)),
                _ => None,
            })
            .collect()
    }

    const READY_CHECK: AgentStatus = AgentStatus {
        mode: AgentMode::Attentive,
        phase: Some(GamePhase::ReadyCheck),
        ..AgentStatus::WAITING
    };

    #[tokio::test]
    async fn aceptar_pasa_al_vigilante_y_su_respuesta_vuelve_al_server() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::idle(READY_CHECK));
        supervisor.deps.link.fail_ping_after = Some(0);
        supervisor
            .deps
            .link
            .incoming
            .push_back(Ok(command("c1", json!({ "type": "accept-ready-check" }))));
        let token = shibals_domain::device_token::DeviceToken::new("tok".to_owned()).unwrap();

        supervisor.session(&token, &mut |_| {}).await;

        assert_eq!(
            supervisor.deps.relay.submitted,
            vec![CommandRequest {
                command_id: "c1".to_owned(),
                command: AgentCommand::AcceptReadyCheck,
            }]
        );
        assert_eq!(
            command_results(&supervisor),
            vec![("c1".to_owned(), true, None)]
        );
    }

    #[tokio::test]
    async fn el_error_del_vigilante_vuelve_al_server_con_su_codigo() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::idle(LOBBY));
        supervisor.deps.link.fail_ping_after = Some(0);
        supervisor.deps.relay.answer = Err(CommandError::WrongPhase);
        supervisor
            .deps
            .link
            .incoming
            .push_back(Ok(command("c2", json!({ "type": "decline-ready-check" }))));
        let token = shibals_domain::device_token::DeviceToken::new("tok".to_owned()).unwrap();

        supervisor.session(&token, &mut |_| {}).await;

        assert_eq!(
            command_results(&supervisor),
            vec![("c2".to_owned(), false, Some("wrong-phase".to_owned()))]
        );
    }

    #[tokio::test]
    async fn con_el_cliente_cerrado_aceptar_se_contesta_sin_pasar_al_vigilante() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::closing(AgentStatus::WAITING));
        supervisor
            .deps
            .link
            .incoming
            .push_back(Ok(command("c3", json!({ "type": "accept-ready-check" }))));

        run_collecting(&mut supervisor).await;

        assert_eq!(supervisor.deps.relay.submitted, Vec::new());
        assert_eq!(
            command_results(&supervisor),
            vec![("c3".to_owned(), false, Some("client-closed".to_owned()))]
        );
    }

    #[tokio::test]
    async fn con_la_cola_llena_contesta_busy() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::closing(READY_CHECK));
        supervisor.deps.relay.full = true;
        supervisor
            .deps
            .link
            .incoming
            .push_back(Ok(command("c4", json!({ "type": "accept-ready-check" }))));

        run_collecting(&mut supervisor).await;

        assert_eq!(
            command_results(&supervisor),
            vec![("c4".to_owned(), false, Some("busy".to_owned()))]
        );
    }

    #[tokio::test]
    async fn la_configuracion_de_la_cuenta_pasa_al_vigilante_sin_contestar() {
        let mut supervisor = supervisor(paired(), FakeStatusFeed::closing(LOBBY));
        supervisor
            .deps
            .link
            .incoming
            .push_back(Ok(ServerMessage::Settings { auto_accept: true }));
        supervisor
            .deps
            .link
            .incoming
            .push_back(Ok(ServerMessage::Settings { auto_accept: false }));

        run_collecting(&mut supervisor).await;

        assert_eq!(
            supervisor.deps.relay.settings,
            vec![AutoAcceptSetting::On, AutoAcceptSetting::Off]
        );
        assert_eq!(command_results(&supervisor), Vec::new());
    }
}
