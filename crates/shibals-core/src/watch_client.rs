//! Caso de uso: vigilar el cliente de LoL y pasar por los modos Esperando → Atento → Dormido.
//!
//! Con el ready check, el tiempo en cola, auto-aceptar y los comandos del server, la
//! champ select con su lista de permitidos, las skins del campeón confirmado y las
//! runas recomendadas del campeón del jugador, y el lobby con lo que se puede elegir para
//! armar la partida.

use std::future::poll_fn;
use std::pin::pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use shibals_domain::agent_command::{CommandReply, CommandRequest};
use shibals_domain::agent_settings::AutoAcceptSetting;
use shibals_domain::champ_select::{AllowedChampions, AllowedKey, ChampSelect, Member};
use shibals_domain::champion_id::ChampionId;
use shibals_domain::game_phase::{AgentMode, GamePhase};
use shibals_domain::lcu_credentials::LcuCredentials;
use shibals_domain::lcu_event::{LcuEvent, LcuTopic};
use shibals_domain::lobby::Lobby;
use shibals_domain::lobby_options::LobbyOptions;
use shibals_domain::ready_check::ReadyCheck;
use shibals_domain::recommended_runes::{MapId, RecommendationKey, RecommendedRunes};
use shibals_domain::skins::MySkins;

use crate::auto_accept::AutoAccept;
use crate::client_command::run_client_command;
use crate::lobby_command::OPTIONS_PHASES;
use crate::lobby_memory::LobbyMemory;
use crate::ports::{
    Clock, LcuError, LcuLocator, LcuPort, LocatorEvent, PowerControl, RelayInbox, RelayRequest,
};
use crate::recommendations_cache::RecommendationsCache;

/// Esperas entre reintentos de conexión: el `lockfile` aparece antes de que el LCU acepte
/// conexiones (con el cliente real tardó 18 s, y en Windows cada intento rechazado se lleva ~2 s
/// más), y el WebSocket a veces se corta cuando la interfaz del cliente se reinicia. Arranca
/// rápido, sigue cada [`STEADY_RETRY_DELAY`] y tiene tope: ~90 s de
/// espera en total y se rinde.
const FIRST_RETRY_DELAYS: [Duration; 4] = [
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

/// Espera entre reintentos después de los primeros.
const STEADY_RETRY_DELAY: Duration = Duration::from_secs(4);

/// Cuántos reintentos se hacen con [`STEADY_RETRY_DELAY`].
const STEADY_RETRIES: usize = 21;

/// Fases en las que hay un lobby.
const LOBBY_PHASES: [GamePhase; 2] = [GamePhase::Lobby, GamePhase::Matchmaking];

/// Semilla de los ids opacos de amigos si nadie pone otra (los tests la dejan fija; el agente la
/// siembra al arrancar con [`WatchClient::with_seed`]).
const DEFAULT_SEED: u64 = 0x5EED_1DB0;

/// Todas las esperas entre reintentos, en orden.
fn retry_delays() -> impl Iterator<Item = Duration> {
    FIRST_RETRY_DELAYS
        .into_iter()
        .chain(std::iter::repeat_n(STEADY_RETRY_DELAY, STEADY_RETRIES))
}

/// Lo que se muestra del agente y lo que se le manda al server: su modo, la última fase
/// conocida, el ready check, el tiempo en cola y si auto-aceptar está activo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentStatus {
    /// Modo actual.
    pub mode: AgentMode,
    /// Última fase leída del cliente (`None` con el cliente cerrado).
    pub phase: Option<GamePhase>,
    /// Ready check en curso (solo atento; `None` si no hay).
    pub ready_check: Option<ReadyCheck>,
    /// Segundos en cola al entrar a `Matchmaking` (se lee una vez; la web sigue la cuenta).
    pub queue_seconds: Option<u32>,
    /// Si auto-aceptar está activo (lo manda el server).
    pub auto_accept: AutoAcceptSetting,
    /// Champ select en curso, con los permitidos de la acción del jugador (solo atento en
    /// `ChampSelect`).
    pub champ_select: Option<ChampSelect>,
    /// Skins y chromas desbloqueados del campeón confirmado: `None` sin campeón
    /// confirmado. Van aparte de la champ select para no copiarlos en cada evento.
    pub my_skins: Option<MySkins>,
    /// Runas recomendadas por el cliente para el campeón del jugador: `None` sin
    /// campeón o si no se pudieron leer. Van aparte de la champ select, como las skins.
    pub recommended_runes: Option<RecommendedRunes>,
    /// El lobby actual (solo atento en `Lobby` y `Matchmaking`).
    pub lobby: Option<Arc<Lobby>>,
    /// Colas y amigos invitables: solo después de `load-lobby-options` y fuera de la champ
    /// select y de la partida.
    pub lobby_options: Option<Arc<LobbyOptions>>,
}

impl AgentStatus {
    /// Cliente cerrado, con auto-aceptar apagado.
    pub const WAITING: Self = Self {
        mode: AgentMode::Waiting,
        phase: None,
        ready_check: None,
        queue_seconds: None,
        auto_accept: AutoAcceptSetting::Off,
        champ_select: None,
        my_skins: None,
        recommended_runes: None,
        lobby: None,
        lobby_options: None,
    };

    /// Cliente cerrado, conservando la configuración de auto-aceptar.
    #[must_use]
    pub const fn waiting_with(auto_accept: AutoAcceptSetting) -> Self {
        Self {
            auto_accept,
            ..Self::WAITING
        }
    }
}

/// Algo que le pasó al agente: del `lockfile`, del LCU, del server o de su propio reloj.
#[expect(
    clippy::large_enum_variant,
    reason = "la champ select (~1 kB, listas acotadas) va en el stack a propósito: sin asignar por evento"
)]
#[derive(Debug)]
pub enum WatchInput {
    /// Cambió el `lockfile`.
    Locator(LocatorEvent),
    /// Llegó un evento del LCU, o se cortó la conexión.
    Lcu(Result<LcuEvent, LcuError>),
    /// El canal con el server pasó un comando o la configuración de la cuenta.
    Relay(RelayRequest),
    /// Pasaron los 2 s de auto-aceptar.
    AutoAcceptDue,
}

/// La máquina de estados del agente.
///
/// Solo reacciona a eventos: no tiene timers propios salvo las esperas acotadas entre reintentos
/// y los 2 s de auto-aceptar (solo con un ready check sin responder y la opción activa).
pub struct WatchClient<L, P, C> {
    lcu: L,
    power: P,
    clock: C,
    credentials: Option<LcuCredentials>,
    status: AgentStatus,
    auto_accept: AutoAccept,
    /// La última lista de permitidos que se pidió y para qué acción: mientras la acción en curso
    /// y las acciones hechas no cambien, no se vuelve a pedir.
    allowed_cache: Option<(AllowedKey, AllowedChampions)>,
    /// Las skins del campeón confirmado: se piden **una vez por campeón** (otra si cambia, por
    /// ejemplo con un reroll de ARAM) y se sueltan al salir de la selección.
    skins_cache: Option<(ChampionId, MySkins)>,
    /// Las runas recomendadas de las últimas combinaciones de campeón, posición y mapa de esta
    /// selección: se piden **una vez por combinación** y se olvidan al salir.
    recommendations: RecommendationsCache,
    /// El mapa de esta selección: se lee una vez, con el primer campeón.
    map: Option<MapId>,
    /// Las colas del cliente (una vez por sesión del cliente) y el mapa de amigos con sus ids
    /// opacos (hasta la champ select o la partida).
    lobby_memory: LobbyMemory,
    /// El lobby tal como llegó del LCU: el del estado se arma con él y la lista de amigos (si se
    /// pide después, le pone nombre a las invitaciones que no lo traían).
    lobby_seen: Option<Box<Lobby>>,
}

impl<L: LcuPort, P: PowerControl, C: Clock> WatchClient<L, P, C> {
    /// Arranca en Esperando, sin conexión.
    pub const fn new(lcu: L, power: P, clock: C) -> Self {
        Self {
            lcu,
            power,
            clock,
            credentials: None,
            status: AgentStatus::WAITING,
            auto_accept: AutoAccept::OFF,
            allowed_cache: None,
            skins_cache: None,
            recommendations: RecommendationsCache::new(),
            map: None,
            lobby_memory: LobbyMemory::new(DEFAULT_SEED),
            lobby_seen: None,
        }
    }

    /// El mismo vigilante con otra semilla para los ids opacos de amigos.
    #[must_use]
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.lobby_memory = LobbyMemory::new(seed);
        self
    }

    /// El estado actual.
    #[must_use]
    pub const fn status(&self) -> &AgentStatus {
        &self.status
    }

    /// Atiende eventos hasta que el vigilante del `lockfile` deje de funcionar. Llama a
    /// `on_status` al arrancar y cada vez que cambia el estado, y devuelve por `inbox` la
    /// respuesta de cada comando.
    pub async fn run<Loc: LcuLocator, In: RelayInbox>(
        &mut self,
        locator: &mut Loc,
        inbox: &mut In,
        mut on_status: impl FnMut(AgentStatus),
    ) {
        on_status(self.status.clone());
        while let Some(input) = self.next_input(locator, inbox).await {
            let before = self.status.clone();
            let started = self.clock.now();
            if let Some(reply) = self.handle(input).await {
                inbox.reply(reply);
            }
            let elapsed = self.clock.now().saturating_duration_since(started);
            tracing::debug!(elapsed_us = elapsed.as_micros(), "evento atendido");
            if self.status != before {
                on_status(self.status.clone());
            }
        }
        tracing::warn!("el vigilante del lockfile dejó de funcionar");
    }

    /// Atiende un evento. Si es un comando, devuelve su respuesta.
    pub async fn handle(&mut self, input: WatchInput) -> Option<CommandReply> {
        match input {
            WatchInput::Locator(LocatorEvent::Appeared(credentials)) => {
                self.on_client_opened(credentials).await;
            }
            WatchInput::Locator(LocatorEvent::Removed) => self.on_client_closed(),
            WatchInput::Lcu(Ok(LcuEvent::PhaseChanged(phase))) => {
                self.on_phase_changed(phase).await;
            }
            WatchInput::Lcu(Ok(LcuEvent::ReadyCheckChanged(ready_check))) => {
                self.on_ready_check_changed(ready_check);
            }
            WatchInput::Lcu(Ok(LcuEvent::ChampSelectChanged(champ_select))) => {
                self.on_champ_select_changed(champ_select.as_ref()).await;
            }
            WatchInput::Lcu(Ok(LcuEvent::LobbyChanged(lobby))) => {
                self.on_lobby_changed(lobby.as_deref());
            }
            WatchInput::Lcu(Err(error)) => self.on_connection_lost(error).await,
            WatchInput::Relay(RelayRequest::Command(request)) => {
                return Some(self.on_command(request).await);
            }
            WatchInput::Relay(RelayRequest::Settings(setting)) => self.on_settings(setting),
            WatchInput::AutoAcceptDue => self.on_auto_accept_due().await,
        }
        None
    }

    /// Espera lo primero que pase: un evento del LCU, los 2 s de auto-aceptar (si hay algo
    /// programado), un pedido del canal o un cambio del `lockfile` (en ese orden si llegan
    /// juntos). Las esperas se pueden cancelar sin perder nada (un stream, un timer que se vuelve
    /// a armar y dos canales).
    async fn next_input<Loc: LcuLocator, In: RelayInbox>(
        &mut self,
        locator: &mut Loc,
        inbox: &mut In,
    ) -> Option<WatchInput> {
        let wait = self
            .auto_accept
            .due_at()
            .map(|due| due.saturating_duration_since(self.clock.now()));
        let clock = &self.clock;
        let mut received = pin!(self.lcu.next_event());
        let mut due = pin!(async move {
            match wait {
                Some(duration) => clock.sleep(duration).await,
                None => std::future::pending::<()>().await,
            }
        });
        let mut requested = pin!(inbox.next_request());
        let mut located = pin!(locator.next_change());
        poll_fn(|context| {
            if let Poll::Ready(event) = received.as_mut().poll(context) {
                return Poll::Ready(Some(WatchInput::Lcu(event)));
            }
            if due.as_mut().poll(context).is_ready() {
                return Poll::Ready(Some(WatchInput::AutoAcceptDue));
            }
            if let Poll::Ready(request) = requested.as_mut().poll(context) {
                return Poll::Ready(Some(WatchInput::Relay(request)));
            }
            located
                .as_mut()
                .poll(context)
                .map(|change| change.map(WatchInput::Locator))
        })
        .await
    }

    async fn on_client_opened(&mut self, credentials: LcuCredentials) {
        tracing::info!(port = credentials.port(), "se abrió el cliente de LoL");
        self.lcu.disconnect();
        self.credentials = Some(credentials);
        self.attach_with_retries().await;
    }

    fn on_client_closed(&mut self) {
        tracing::info!("se cerró el cliente de LoL");
        self.lcu.disconnect();
        self.enter_waiting();
    }

    async fn on_phase_changed(&mut self, phase: GamePhase) {
        let previous = self.status.mode;
        if previous == AgentMode::Waiting {
            return;
        }
        self.status.phase = Some(phase);
        if phase != GamePhase::ReadyCheck {
            self.set_ready_check(None);
        }
        self.refresh_queue_seconds(phase).await;
        self.refresh_champ_select(phase).await;
        self.refresh_lobby(phase).await;
        match (previous, phase.agent_mode()) {
            (AgentMode::Attentive, AgentMode::Asleep) => self.fall_asleep().await,
            (AgentMode::Asleep, AgentMode::Attentive) => self.wake_up().await,
            _ => {}
        }
    }

    /// Cambió el ready check (solo cuenta estando atento: dormido no hay).
    fn on_ready_check_changed(&mut self, ready_check: Option<ReadyCheck>) {
        if self.status.mode == AgentMode::Attentive {
            self.set_ready_check(ready_check);
        }
    }

    /// Cambió la champ select (solo cuenta estando atento en la fase `ChampSelect`).
    async fn on_champ_select_changed(&mut self, champ_select: Option<&ChampSelect>) {
        if self.status.mode == AgentMode::Attentive
            && self.status.phase == Some(GamePhase::ChampSelect)
        {
            self.set_champ_select(champ_select).await;
        }
    }

    /// Cambió el lobby (solo cuenta estando atento en `Lobby` o `Matchmaking`: un evento que
    /// llega antes que la fase lo vuelve a leer `refresh_lobby`).
    fn on_lobby_changed(&mut self, lobby: Option<&Lobby>) {
        let in_lobby = self
            .status
            .phase
            .is_some_and(|phase| LOBBY_PHASES.contains(&phase));
        if self.status.mode == AgentMode::Attentive && in_lobby {
            self.set_lobby(lobby);
        }
    }

    /// En `Lobby` y `Matchmaking` lee el lobby si todavía no lo tiene; fuera, lo borra. Fuera de
    /// las fases para armar la partida olvida los amigos (sus ids dejan de valer).
    async fn refresh_lobby(&mut self, phase: GamePhase) {
        if !OPTIONS_PHASES.contains(&phase) {
            self.lobby_memory.forget_friends();
        }
        self.sync_lobby_options();
        if !LOBBY_PHASES.contains(&phase) || self.status.mode != AgentMode::Attentive {
            self.set_lobby(None);
            return;
        }
        if self.status.lobby.is_some() {
            return;
        }
        match self.lcu.lobby().await {
            Ok(lobby) => self.set_lobby(lobby.as_ref()),
            Err(error) => tracing::warn!(%error, "no se pudo leer el lobby"),
        }
    }

    /// Anota el lobby que llegó del LCU.
    fn set_lobby(&mut self, lobby: Option<&Lobby>) {
        self.lobby_seen = lobby.map(|lobby| Box::new(*lobby));
        self.name_lobby();
    }

    /// Arma el lobby del estado con los nombres que falten sacados de la lista de amigos.
    fn name_lobby(&mut self) {
        self.status.lobby = self
            .lobby_seen
            .as_deref()
            .map(|lobby| Arc::new(lobby.with_names_from(self.lobby_memory.directory())));
    }

    /// Pone en el estado las colas y los amigos que ya se leyeron, si la fase es para armar la
    /// partida.
    fn sync_lobby_options(&mut self) {
        let in_options_phase = self.status.mode == AgentMode::Attentive
            && self
                .status
                .phase
                .is_some_and(|phase| OPTIONS_PHASES.contains(&phase));
        self.status.lobby_options = if in_options_phase {
            self.lobby_memory.options().map(Arc::new)
        } else {
            None
        };
    }

    /// En la champ select lee la sesión si todavía no la tiene (al entrar a la fase o al conectar
    /// en el medio: el evento puede haber llegado antes que la fase); fuera de ella la borra.
    async fn refresh_champ_select(&mut self, phase: GamePhase) {
        if phase != GamePhase::ChampSelect || self.status.mode != AgentMode::Attentive {
            self.forget_champ_select();
            return;
        }
        if self.status.champ_select.is_some() {
            return;
        }
        match self.lcu.champ_select().await {
            Ok(champ_select) => self.set_champ_select(champ_select.as_ref()).await,
            Err(error) => tracing::warn!(%error, "no se pudo leer la champ select"),
        }
    }

    /// Anota la champ select con la lista de permitidos de la acción del jugador. La lista se
    /// pide solo si cambió la acción o alguien hizo la suya (si no, sirve la anterior).
    async fn set_champ_select(&mut self, champ_select: Option<&ChampSelect>) {
        let Some(champ_select) = champ_select else {
            self.status.champ_select = None;
            self.status.my_skins = None;
            self.status.recommended_runes = None;
            return;
        };
        let allowed = match champ_select.allowed_key() {
            Some(key) => self
                .allowed_for(key)
                .await
                .map(|allowed| champ_select.untaken(&allowed)),
            None => Some(AllowedChampions::new()),
        };
        self.refresh_skins(champ_select.my_locked_champion()).await;
        self.status.recommended_runes = self.recommendations_for(champ_select.me()).await;
        self.status.champ_select = Some(champ_select.with_allowed(allowed));
        self.status.my_skins = self.skins_cache.map(|(_, skins)| skins);
    }

    /// Las runas recomendadas para el campeón del jugador (intención, marcado o confirmado), su
    /// posición y el mapa: las de la caché o, si es una combinación nueva, las del LCU. Sin
    /// campeón no hay. Si el LCU falla, no se guarda nada y se vuelve a pedir en el próximo
    /// evento; una lista vacía sí se guarda (es la respuesta del cliente para ese campeón).
    async fn recommendations_for(&mut self, me: Option<Member>) -> Option<RecommendedRunes> {
        let me = me?;
        let champion = me.champion_id?;
        let map = self.map_of_selection().await?;
        let key = RecommendationKey {
            champion,
            position: me.position,
            map,
        };
        if let Some(cached) = self.recommendations.get(key) {
            return Some(cached);
        }
        match self.lcu.recommended_runes(key).await {
            Ok(runes) => {
                tracing::debug!(
                    champion = champion.get(),
                    count = runes.len(),
                    "runas recomendadas"
                );
                self.recommendations.insert(key, runes);
                Some(runes)
            }
            Err(error) => {
                tracing::warn!(%error, "no se pudieron leer las runas recomendadas");
                None
            }
        }
    }

    /// El mapa de esta selección: se lee una vez del LCU y se guarda hasta salir. Si falla, se
    /// vuelve a pedir en el próximo evento.
    async fn map_of_selection(&mut self) -> Option<MapId> {
        if self.map.is_none() {
            self.map = match self.lcu.current_map().await {
                Ok(map) => Some(map),
                Err(error) => {
                    tracing::warn!(%error, "no se pudo leer el mapa de la partida");
                    None
                }
            };
        }
        self.map
    }

    /// Olvida la champ select y todo lo que se guardó para ella: permitidos, skins, recomendadas
    /// y el mapa.
    const fn forget_champ_select(&mut self) {
        self.status.champ_select = None;
        self.status.my_skins = None;
        self.status.recommended_runes = None;
        self.allowed_cache = None;
        self.skins_cache = None;
        self.recommendations.clear();
        self.map = None;
    }

    /// Deja en la caché las skins del campeón confirmado: si es el mismo campeón no hace nada; si
    /// no, las pide al carrusel del LCU. Sin campeón confirmado no hay skins (y se suelta la
    /// caché). Una lista vacía (el carrusel todavía no se armó) o un error no se guardan: se
    /// vuelve a pedir en el próximo evento.
    async fn refresh_skins(&mut self, champion: Option<ChampionId>) {
        let Some(champion) = champion else {
            self.skins_cache = None;
            return;
        };
        if self
            .skins_cache
            .as_ref()
            .is_some_and(|(cached, _)| *cached == champion)
        {
            return;
        }
        self.skins_cache = None;
        match self.lcu.skin_carousel().await {
            Ok(skins) if skins.is_empty() => {}
            Ok(skins) => {
                tracing::debug!(
                    skins = skins.skin_count(),
                    chromas = skins.chroma_count(),
                    "skins del campeón confirmado"
                );
                self.skins_cache = Some((champion, skins));
            }
            Err(error) => tracing::warn!(%error, "no se pudieron leer las skins"),
        }
    }

    /// Los permitidos para la acción en curso: los de la caché si la clave no cambió, o los del
    /// LCU. Una lista sin campeones (el `[-1]` del LCU al empezar los bans) es "sin límite" y no
    /// se guarda: se vuelve a pedir en el próximo evento. Si el LCU no contesta, la lista queda
    /// vacía (la web no muestra campeones) y también se vuelve a pedir.
    async fn allowed_for(&mut self, key: AllowedKey) -> Option<AllowedChampions> {
        if let Some((cached_key, allowed)) = self.allowed_cache
            && cached_key == key
        {
            return Some(allowed);
        }
        self.allowed_cache = None;
        match self.lcu.allowed_champions(key.kind).await {
            Ok(allowed) if allowed.is_empty() => None,
            Ok(allowed) => {
                self.allowed_cache = Some((key, allowed));
                Some(allowed)
            }
            Err(error) => {
                tracing::warn!(%error, "no se pudo leer la lista de campeones permitidos");
                Some(AllowedChampions::new())
            }
        }
    }

    /// Un comando del server: lo ejecuta con el estado actual y devuelve la respuesta.
    async fn on_command(&mut self, request: CommandRequest) -> CommandReply {
        let CommandRequest {
            command_id,
            command,
        } = request;
        let result =
            run_client_command(&mut self.lcu, &self.status, &mut self.lobby_memory, command).await;
        tracing::info!(?command, ok = result.is_ok(), "comando del server");
        self.sync_lobby_options();
        self.name_lobby();
        CommandReply { command_id, result }
    }

    /// El server mandó la configuración de la cuenta.
    fn on_settings(&mut self, setting: AutoAcceptSetting) {
        tracing::info!(?setting, "configuración de auto-aceptar");
        self.status.auto_accept = setting;
        self.auto_accept
            .configure(setting, self.status.ready_check, self.clock.now());
    }

    /// Pasaron los 2 s: acepta si sigue activo y el jugador todavía no respondió.
    async fn on_auto_accept_due(&mut self) {
        let still_pending = self.status.ready_check.is_some_and(ReadyCheck::is_pending);
        if !self.auto_accept.fire() || !still_pending {
            return;
        }
        tracing::info!("auto-aceptar: se acepta la partida");
        if let Err(error) = self.lcu.accept_ready_check().await {
            tracing::warn!(%error, "auto-aceptar no pudo aceptar la partida");
        }
    }

    /// Anota el ready check y se lo muestra a auto-aceptar.
    fn set_ready_check(&mut self, ready_check: Option<ReadyCheck>) {
        self.status.ready_check = ready_check;
        self.auto_accept.observe(ready_check, self.clock.now());
    }

    /// En la cola lee una vez cuánto lleva (la web sigue la cuenta); fuera de la cola lo borra.
    /// Si el LCU no contesta, se sigue sin el tiempo.
    async fn refresh_queue_seconds(&mut self, phase: GamePhase) {
        if phase != GamePhase::Matchmaking {
            self.status.queue_seconds = None;
            return;
        }
        if self.status.queue_seconds.is_some() {
            return;
        }
        self.status.queue_seconds = match self.lcu.queue_seconds().await {
            Ok(seconds) => Some(seconds),
            Err(error) => {
                tracing::warn!(%error, "no se pudo leer el tiempo en cola");
                None
            }
        };
    }

    async fn on_connection_lost(&mut self, error: LcuError) {
        tracing::warn!(%error, "se cortó la conexión con el LCU");
        self.lcu.disconnect();
        self.reset_to_waiting();
        if self.credentials.is_none() {
            return;
        }
        self.attach_with_retries().await;
    }

    async fn attach_with_retries(&mut self) {
        if self.try_attach().await {
            return;
        }
        for delay in retry_delays() {
            self.clock.sleep(delay).await;
            if self.try_attach().await {
                return;
            }
        }
        tracing::warn!("el LCU no contestó: se espera a que cambie el lockfile");
        self.enter_waiting();
    }

    async fn try_attach(&mut self) -> bool {
        let Err(error) = self.attach().await else {
            return true;
        };
        tracing::warn!(%error, "no se pudo conectar con el LCU");
        self.lcu.disconnect();
        false
    }

    /// Conecta, se suscribe a la fase, la lee y se acomoda en el modo que le toca. Se suscribe
    /// antes de leer para no perder un cambio de fase entre las dos cosas.
    async fn attach(&mut self) -> Result<(), LcuError> {
        let credentials = self.credentials.as_ref().ok_or(LcuError::NotConnected)?;
        self.lcu.connect(credentials).await?;
        self.lcu.subscribe(LcuTopic::GameflowPhase).await?;
        let phase = self.lcu.current_phase().await?;
        self.settle_in(phase).await
    }

    async fn settle_in(&mut self, phase: GamePhase) -> Result<(), LcuError> {
        let mode = phase.agent_mode();
        if mode == AgentMode::Attentive {
            for topic in LcuTopic::AWAKE_ONLY {
                self.lcu.subscribe(topic).await?;
            }
        }
        self.status.mode = mode;
        self.status.phase = Some(phase);
        self.set_ready_check(None);
        self.status.queue_seconds = None;
        self.refresh_queue_seconds(phase).await;
        self.status.champ_select = None;
        self.refresh_champ_select(phase).await;
        self.set_lobby(None);
        self.refresh_lobby(phase).await;
        if mode == AgentMode::Asleep {
            self.power.trim_memory();
        }
        Ok(())
    }

    async fn fall_asleep(&mut self) {
        tracing::info!("arrancó la partida: el agente se duerme");
        for topic in LcuTopic::AWAKE_ONLY {
            if let Err(error) = self.lcu.unsubscribe(topic).await {
                tracing::warn!(%error, ?topic, "no se pudo desuscribir");
            }
        }
        self.status.mode = AgentMode::Asleep;
        self.set_ready_check(None);
        self.forget_champ_select();
        self.set_lobby(None);
        self.status.lobby_options = None;
        self.lobby_memory.forget_friends();
        self.power.trim_memory();
    }

    async fn wake_up(&mut self) {
        tracing::info!("terminó la partida: el agente se despierta");
        let resumed = match self.lcu.current_phase().await {
            Ok(phase) => self.settle_in(phase).await,
            Err(error) => Err(error),
        };
        if let Err(error) = resumed {
            self.on_connection_lost(error).await;
        }
    }

    fn enter_waiting(&mut self) {
        self.credentials = None;
        self.reset_to_waiting();
    }

    /// Vuelve a Esperando sin ready check ni cola, conservando la configuración de auto-aceptar.
    fn reset_to_waiting(&mut self) {
        self.status = AgentStatus::waiting_with(self.status.auto_accept);
        self.forget_champ_select();
        self.lobby_memory.forget();
        self.lobby_seen = None;
        self.auto_accept.observe(None, self.clock.now());
    }
}

#[cfg(test)]
mod tests {
    use shibals_domain::agent_command::{AgentCommand, CommandError, CommandReply, CommandRequest};
    use shibals_domain::agent_settings::AutoAcceptSetting;
    use shibals_domain::champ_select::{
        AllowedChampions, Bans, ChampSelect, Member, PickState, Position, Stage, Team,
    };
    use shibals_domain::champion_id::ChampionId;
    use shibals_domain::game_phase::{AgentMode, GamePhase};
    use shibals_domain::lcu_credentials::LcuCredentials;
    use shibals_domain::lcu_event::{LcuEvent, LcuTopic};
    use shibals_domain::my_action::{ActionKind, MyAction};
    use shibals_domain::ready_check::{PlayerResponse, ReadyCheck};
    use shibals_domain::recommended_runes::{
        MapId, RecommendationIndex, RecommendationKey, RecommendedRunes,
    };
    use shibals_domain::skins::{MySkins, SkinId};

    use std::time::Duration;

    use super::{AgentStatus, WatchClient, WatchInput, retry_delays};
    use crate::auto_accept::AUTO_ACCEPT_DELAY;
    use crate::ports::{LcuError, LocatorEvent, RelayRequest};
    use crate::test_support::fake_clock::FakeClock;
    use crate::test_support::fake_lcu::{FakeLcu, LcuCall};
    use crate::test_support::fake_lcu_locator::FakeLcuLocator;
    use crate::test_support::fake_power_control::FakePowerControl;
    use crate::test_support::fake_relay_inbox::FakeRelayInbox;

    type Client = WatchClient<FakeLcu, FakePowerControl, FakeClock>;

    fn credentials() -> LcuCredentials {
        LcuCredentials::parse_lockfile(b"LeagueClient:100:54321:abc:https").unwrap()
    }

    fn client_in(phase: GamePhase) -> Client {
        WatchClient::new(
            FakeLcu::in_phase(phase),
            FakePowerControl::default(),
            FakeClock::default(),
        )
    }

    async fn opened_in(phase: GamePhase) -> Client {
        let mut client = client_in(phase);
        client
            .handle(WatchInput::Locator(LocatorEvent::Appeared(credentials())))
            .await;
        client.lcu.calls.clear();
        client
    }

    async fn phase_changes_to(client: &mut Client, phase: GamePhase) {
        client
            .handle(WatchInput::Lcu(Ok(LcuEvent::PhaseChanged(phase))))
            .await;
    }

    async fn ready_check_changes_to(client: &mut Client, ready_check: Option<ReadyCheck>) {
        client
            .handle(WatchInput::Lcu(Ok(LcuEvent::ReadyCheckChanged(
                ready_check,
            ))))
            .await;
    }

    async fn settings_to(client: &mut Client, setting: AutoAcceptSetting) {
        client
            .handle(WatchInput::Relay(RelayRequest::Settings(setting)))
            .await;
    }

    async fn command(client: &mut Client, command: AgentCommand) -> Option<CommandReply> {
        client
            .handle(WatchInput::Relay(RelayRequest::Command(CommandRequest {
                command_id: "c1".to_owned(),
                command,
            })))
            .await
    }

    const fn pending_ready_check() -> ReadyCheck {
        ReadyCheck {
            player_response: PlayerResponse::Pending,
            seconds_left: 10,
        }
    }

    #[tokio::test]
    async fn arranca_en_esperando() {
        let client = client_in(GamePhase::Lobby);

        assert_eq!(*client.status(), AgentStatus::WAITING);
    }

    #[tokio::test]
    async fn al_aparecer_el_lockfile_conecta_se_suscribe_a_todo_y_lee_la_fase() {
        let mut client = client_in(GamePhase::Lobby);

        client
            .handle(WatchInput::Locator(LocatorEvent::Appeared(credentials())))
            .await;

        assert_eq!(
            client.lcu.calls,
            vec![
                LcuCall::Disconnect,
                LcuCall::Connect(54321),
                LcuCall::Subscribe(LcuTopic::GameflowPhase),
                LcuCall::CurrentPhase,
                LcuCall::Subscribe(LcuTopic::ReadyCheck),
                LcuCall::Subscribe(LcuTopic::ChampSelectSession),
                LcuCall::Subscribe(LcuTopic::Lobby),
                LcuCall::Lobby,
            ]
        );
        assert_eq!(
            *client.status(),
            AgentStatus {
                mode: AgentMode::Attentive,
                phase: Some(GamePhase::Lobby),
                ..AgentStatus::WAITING
            }
        );
    }

    #[tokio::test]
    async fn si_el_cliente_ya_estaba_en_partida_arranca_dormido_y_recorta_memoria() {
        let mut client = client_in(GamePhase::InProgress);

        client
            .handle(WatchInput::Locator(LocatorEvent::Appeared(credentials())))
            .await;

        assert_eq!(client.status().mode, AgentMode::Asleep);
        assert!(
            !client
                .lcu
                .calls
                .contains(&LcuCall::Subscribe(LcuTopic::ReadyCheck))
        );
        assert_eq!(client.power.trims.get(), 1);
    }

    #[tokio::test]
    async fn al_borrarse_el_lockfile_se_desconecta_y_vuelve_a_esperando() {
        let mut client = opened_in(GamePhase::Lobby).await;

        client
            .handle(WatchInput::Locator(LocatorEvent::Removed))
            .await;

        assert_eq!(client.lcu.calls, vec![LcuCall::Disconnect]);
        assert_eq!(*client.status(), AgentStatus::WAITING);
    }

    #[tokio::test]
    async fn en_partida_desuscribe_todo_menos_la_fase_y_recorta_memoria() {
        let mut client = opened_in(GamePhase::ChampSelect).await;

        phase_changes_to(&mut client, GamePhase::InProgress).await;

        assert_eq!(
            client.lcu.calls,
            vec![
                LcuCall::Unsubscribe(LcuTopic::ReadyCheck),
                LcuCall::Unsubscribe(LcuTopic::ChampSelectSession),
                LcuCall::Unsubscribe(LcuTopic::Lobby),
            ]
        );
        assert_eq!(client.status().mode, AgentMode::Asleep);
        assert_eq!(client.power.trims.get(), 1);
    }

    #[tokio::test]
    async fn dormido_no_hace_nada_mientras_siga_en_partida() {
        let mut client = opened_in(GamePhase::GameStart).await;

        phase_changes_to(&mut client, GamePhase::InProgress).await;

        assert_eq!(client.lcu.calls, Vec::new());
        assert_eq!(client.status().phase, Some(GamePhase::InProgress));
    }

    #[tokio::test]
    async fn al_salir_de_la_partida_se_vuelve_a_suscribir_y_lee_la_fase_una_vez() {
        let mut client = opened_in(GamePhase::InProgress).await;
        client.lcu.phase = GamePhase::EndOfGame;

        phase_changes_to(&mut client, GamePhase::WaitingForStats).await;

        assert_eq!(
            client.lcu.calls,
            vec![
                LcuCall::CurrentPhase,
                LcuCall::Subscribe(LcuTopic::ReadyCheck),
                LcuCall::Subscribe(LcuTopic::ChampSelectSession),
                LcuCall::Subscribe(LcuTopic::Lobby),
            ]
        );
        assert_eq!(
            *client.status(),
            AgentStatus {
                mode: AgentMode::Attentive,
                phase: Some(GamePhase::EndOfGame),
                ..AgentStatus::WAITING
            }
        );
    }

    #[tokio::test]
    async fn fuera_de_partida_un_cambio_de_fase_solo_actualiza_el_estado() {
        let mut client = opened_in(GamePhase::Lobby).await;

        phase_changes_to(&mut client, GamePhase::ReadyCheck).await;

        assert_eq!(client.lcu.calls, Vec::new());
        assert_eq!(client.status().phase, Some(GamePhase::ReadyCheck));
    }

    fn champ_select_with_my(kind: Option<ActionKind>, completed_actions: u16) -> ChampSelect {
        ChampSelect {
            stage: Stage::Picks,
            time_left_ms: Some(25_000),
            my_cell_id: 2,
            my_action: kind.map(|kind| MyAction {
                action_id: 8,
                kind,
                champion_id: None,
            }),
            my_team: Team::new(),
            their_team: Team::new(),
            bans: Bans::default(),
            allowed_champion_ids: Some(AllowedChampions::new()),
            selected_skin_id: None,
            completed_actions,
        }
    }

    /// Sin acción en curso y con este campeón confirmado en mi celda (la 2).
    fn champ_select_locked(champion: i64) -> ChampSelect {
        ChampSelect {
            my_team: Team::truncated_from([Member {
                cell_id: 2,
                position: None,
                champion_id: ChampionId::from_lcu(champion),
                pick_state: PickState::Locked,
            }]),
            ..champ_select_with_my(None, 0)
        }
    }

    /// Las llamadas al LCU sin las de las runas recomendadas, para los tests de skins.
    fn skin_calls(client: &Client) -> Vec<LcuCall> {
        client
            .lcu
            .calls
            .iter()
            .copied()
            .filter(|call| !matches!(call, LcuCall::CurrentMap | LcuCall::RecommendedRunes(_)))
            .collect()
    }

    /// Con este campeón marcado (sin confirmar) en mi celda (la 2), en esta posición.
    fn champ_select_hovering(champion: i64, position: Option<Position>) -> ChampSelect {
        ChampSelect {
            my_team: Team::truncated_from([Member {
                cell_id: 2,
                position,
                champion_id: ChampionId::from_lcu(champion),
                pick_state: PickState::Hovering,
            }]),
            ..champ_select_with_my(None, 0)
        }
    }

    fn recommendation_key(champion: i64, position: Option<Position>) -> RecommendationKey {
        RecommendationKey {
            champion: ChampionId::from_lcu(champion).unwrap(),
            position,
            map: MapId::SUMMONERS_RIFT,
        }
    }

    /// Una recomendación válida (Pantheon top del cliente real, sin hechizos).
    fn pantheon_runes() -> RecommendedRunes {
        RecommendedRunes::from_lcu(
            br#"[{"primaryPerkStyleId": 8000, "secondaryPerkStyleId": 8200,
                  "perks": [{"id": 8005}, {"id": 8009}, {"id": 9105}, {"id": 8299},
                            {"id": 8237}, {"id": 8210}, {"id": 5008}, {"id": 5008},
                            {"id": 5001}]}]"#,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn con_mi_campeon_marcado_pide_el_mapa_y_las_recomendadas_una_vez_por_combinacion() {
        let mut client = opened_in(GamePhase::ChampSelect).await;
        client.lcu.recommended = Ok(pantheon_runes());
        let top = Some(Position::Top);

        champ_select_changes_to(&mut client, Some(champ_select_hovering(80, top))).await;
        champ_select_changes_to(&mut client, Some(champ_select_hovering(80, top))).await;
        champ_select_changes_to(&mut client, Some(champ_select_hovering(81, top))).await;
        champ_select_changes_to(&mut client, Some(champ_select_hovering(80, top))).await;
        champ_select_changes_to(&mut client, Some(champ_select_locked(80))).await;

        assert_eq!(
            skin_free_calls(&client),
            vec![
                LcuCall::CurrentMap,
                LcuCall::RecommendedRunes(recommendation_key(80, top)),
                LcuCall::RecommendedRunes(recommendation_key(81, top)),
                LcuCall::RecommendedRunes(recommendation_key(80, None)),
            ]
        );
        assert_eq!(client.status().recommended_runes, Some(pantheon_runes()));
    }

    /// Las llamadas al LCU sin las del carrusel de skins.
    fn skin_free_calls(client: &Client) -> Vec<LcuCall> {
        client
            .lcu
            .calls
            .iter()
            .copied()
            .filter(|call| *call != LcuCall::SkinCarousel)
            .collect()
    }

    #[tokio::test]
    async fn sin_campeon_no_hay_recomendadas_ni_se_piden() {
        let mut client = opened_in(GamePhase::ChampSelect).await;

        champ_select_changes_to(&mut client, Some(champ_select_with_my(None, 0))).await;

        assert_eq!(client.lcu.calls, Vec::new());
        assert_eq!(client.status().recommended_runes, None);
    }

    #[tokio::test]
    async fn si_el_lcu_falla_las_recomendadas_se_vuelven_a_pedir_en_el_proximo_evento() {
        let mut client = opened_in(GamePhase::ChampSelect).await;
        client.lcu.map = Err(LcuError::UnexpectedResponse);
        let hovering = champ_select_hovering(80, None);

        champ_select_changes_to(&mut client, Some(hovering)).await;
        client.lcu.map = Ok(MapId::SUMMONERS_RIFT);
        client.lcu.recommended = Err(LcuError::UnexpectedResponse);
        champ_select_changes_to(&mut client, Some(hovering)).await;
        let after_failures = client.status().recommended_runes;
        client.lcu.recommended = Ok(pantheon_runes());
        champ_select_changes_to(&mut client, Some(hovering)).await;

        assert_eq!(after_failures, None);
        assert_eq!(
            client.lcu.calls,
            vec![
                LcuCall::CurrentMap,
                LcuCall::CurrentMap,
                LcuCall::RecommendedRunes(recommendation_key(80, None)),
                LcuCall::RecommendedRunes(recommendation_key(80, None)),
            ]
        );
        assert_eq!(client.status().recommended_runes, Some(pantheon_runes()));
    }

    #[tokio::test]
    async fn al_salir_de_la_seleccion_olvida_las_recomendadas_y_el_mapa() {
        let mut client = opened_in(GamePhase::ChampSelect).await;
        client.lcu.recommended = Ok(pantheon_runes());
        champ_select_changes_to(&mut client, Some(champ_select_hovering(80, None))).await;

        phase_changes_to(&mut client, GamePhase::Lobby).await;
        let in_lobby = client.status().recommended_runes;
        client.lcu.champ_select = Ok(Some(champ_select_hovering(80, None)));
        phase_changes_to(&mut client, GamePhase::ChampSelect).await;

        assert_eq!(in_lobby, None);
        assert_eq!(
            client.lcu.calls,
            vec![
                LcuCall::CurrentMap,
                LcuCall::RecommendedRunes(recommendation_key(80, None)),
                LcuCall::Lobby,
                LcuCall::ChampSelect,
                LcuCall::CurrentMap,
                LcuCall::RecommendedRunes(recommendation_key(80, None)),
            ]
        );
    }

    #[tokio::test]
    async fn apply_recommended_runes_usa_las_del_estado() {
        let mut client = opened_in(GamePhase::ChampSelect).await;
        client.lcu.recommended = Ok(pantheon_runes());
        champ_select_changes_to(&mut client, Some(champ_select_hovering(80, None))).await;
        client.lcu.calls.clear();
        let first = RecommendationIndex::FIRST;

        let reply = command(&mut client, AgentCommand::ApplyRecommendedRunes(first)).await;

        let expected = pantheon_runes().get(first).unwrap().runes();
        assert_eq!(reply.unwrap().result, Ok(()));
        assert_eq!(
            client.lcu.calls,
            vec![
                LcuCall::RunePages,
                LcuCall::CanAddRunePage,
                LcuCall::CreateRunePage(expected)
            ]
        );
    }

    fn carousel(raw: &[u8]) -> MySkins {
        MySkins::from_carousel(raw).unwrap()
    }

    fn allowed(ids: &[i64]) -> AllowedChampions {
        AllowedChampions::truncated_from(ids.iter().filter_map(|id| ChampionId::from_lcu(*id)))
    }

    #[allow(clippy::large_types_passed_by_value, reason = "helper de test")]
    async fn champ_select_changes_to(client: &mut Client, champ_select: Option<ChampSelect>) {
        client
            .handle(WatchInput::Lcu(Ok(LcuEvent::ChampSelectChanged(
                champ_select,
            ))))
            .await;
    }

    #[tokio::test]
    async fn al_entrar_a_la_champ_select_lee_la_sesion_y_los_permitidos_de_mi_accion() {
        let mut client = opened_in(GamePhase::Lobby).await;
        client.lcu.champ_select = Ok(Some(champ_select_with_my(Some(ActionKind::Pick), 0)));
        client.lcu.allowed = Ok(allowed(&[103, 222]));

        phase_changes_to(&mut client, GamePhase::ChampSelect).await;

        assert_eq!(
            client.lcu.calls,
            vec![
                LcuCall::ChampSelect,
                LcuCall::AllowedChampions(ActionKind::Pick)
            ]
        );
        let champ_select = client.status().champ_select.unwrap();
        assert_eq!(
            champ_select.allowed_champion_ids,
            Some(allowed(&[103, 222]))
        );
    }

    #[tokio::test]
    async fn los_permitidos_se_piden_de_nuevo_solo_si_cambia_la_accion_o_alguien_elige() {
        let mut client = opened_in(GamePhase::ChampSelect).await;
        client.lcu.allowed = Ok(allowed(&[1]));

        champ_select_changes_to(
            &mut client,
            Some(champ_select_with_my(Some(ActionKind::Pick), 3)),
        )
        .await;
        champ_select_changes_to(
            &mut client,
            Some(champ_select_with_my(Some(ActionKind::Pick), 3)),
        )
        .await;
        champ_select_changes_to(
            &mut client,
            Some(champ_select_with_my(Some(ActionKind::Pick), 4)),
        )
        .await;

        assert_eq!(
            client.lcu.calls,
            vec![
                LcuCall::AllowedChampions(ActionKind::Pick),
                LcuCall::AllowedChampions(ActionKind::Pick)
            ]
        );
    }

    #[tokio::test]
    async fn sin_accion_en_curso_no_pide_permitidos_y_la_lista_va_vacia() {
        let mut client = opened_in(GamePhase::ChampSelect).await;

        champ_select_changes_to(&mut client, Some(champ_select_with_my(None, 0))).await;

        assert_eq!(client.lcu.calls, Vec::new());
        assert!(
            client
                .status()
                .champ_select
                .unwrap()
                .allowed_champion_ids
                .is_some_and(|allowed| allowed.is_empty())
        );
    }

    #[tokio::test]
    async fn una_lista_sin_campeones_es_sin_limite_y_se_vuelve_a_pedir() {
        let mut client = opened_in(GamePhase::ChampSelect).await;
        client.lcu.allowed = Ok(allowed(&[-1]));

        champ_select_changes_to(
            &mut client,
            Some(champ_select_with_my(Some(ActionKind::Ban), 0)),
        )
        .await;
        let first = client.status().champ_select.unwrap().allowed_champion_ids;
        client.lcu.allowed = Ok(allowed(&[157]));
        champ_select_changes_to(
            &mut client,
            Some(champ_select_with_my(Some(ActionKind::Ban), 0)),
        )
        .await;

        assert_eq!(first, None);
        assert_eq!(
            client.status().champ_select.unwrap().allowed_champion_ids,
            Some(allowed(&[157]))
        );
    }

    #[tokio::test]
    async fn al_salir_de_la_champ_select_la_olvida() {
        let mut client = opened_in(GamePhase::ChampSelect).await;
        champ_select_changes_to(&mut client, Some(champ_select_with_my(None, 0))).await;

        phase_changes_to(&mut client, GamePhase::Lobby).await;

        assert_eq!(client.status().champ_select, None);
    }

    #[tokio::test]
    async fn con_mi_campeon_confirmado_pide_las_skins_una_sola_vez_por_campeon() {
        let mut client = opened_in(GamePhase::ChampSelect).await;
        let jhin =
            carousel(br#"[{"id": 202000, "unlocked": true}, {"id": 202001, "unlocked": true}]"#);
        client.lcu.skins = Ok(jhin);

        champ_select_changes_to(&mut client, Some(champ_select_with_my(None, 0))).await;
        champ_select_changes_to(&mut client, Some(champ_select_locked(202))).await;
        champ_select_changes_to(&mut client, Some(champ_select_locked(202))).await;
        let after_jhin = client.status().my_skins;
        client.lcu.skins = Ok(carousel(br#"[{"id": 222000, "unlocked": true}]"#));
        champ_select_changes_to(&mut client, Some(champ_select_locked(222))).await;

        assert_eq!(after_jhin, Some(jhin));
        assert_eq!(
            skin_calls(&client),
            vec![LcuCall::SkinCarousel, LcuCall::SkinCarousel]
        );
        assert!(
            client
                .status()
                .my_skins
                .unwrap()
                .contains(SkinId::from_lcu(222_000).unwrap())
        );
    }

    #[tokio::test]
    async fn un_carrusel_vacio_o_un_error_se_vuelven_a_pedir_en_el_proximo_evento() {
        let mut client = opened_in(GamePhase::ChampSelect).await;
        client.lcu.skins = Err(LcuError::UnexpectedResponse);

        champ_select_changes_to(&mut client, Some(champ_select_locked(202))).await;
        client.lcu.skins = Ok(MySkins::new());
        champ_select_changes_to(&mut client, Some(champ_select_locked(202))).await;
        client.lcu.skins = Ok(carousel(br#"[{"id": 202000, "unlocked": true}]"#));
        champ_select_changes_to(&mut client, Some(champ_select_locked(202))).await;

        assert_eq!(skin_calls(&client), vec![LcuCall::SkinCarousel; 3]);
        assert_eq!(client.status().my_skins.unwrap().skin_count(), 1);
    }

    #[tokio::test]
    async fn sin_campeon_confirmado_no_hay_skins_ni_se_piden() {
        let mut client = opened_in(GamePhase::ChampSelect).await;

        champ_select_changes_to(&mut client, Some(champ_select_with_my(None, 0))).await;

        assert_eq!(client.lcu.calls, Vec::new());
        assert_eq!(client.status().my_skins, None);
    }

    #[tokio::test]
    async fn al_salir_de_la_seleccion_suelta_las_skins_y_la_proxima_las_vuelve_a_pedir() {
        let mut client = opened_in(GamePhase::ChampSelect).await;
        client.lcu.skins = Ok(carousel(br#"[{"id": 202000, "unlocked": true}]"#));
        champ_select_changes_to(&mut client, Some(champ_select_locked(202))).await;

        phase_changes_to(&mut client, GamePhase::Lobby).await;
        client.lcu.champ_select = Ok(Some(champ_select_locked(202)));
        phase_changes_to(&mut client, GamePhase::ChampSelect).await;

        assert_eq!(
            skin_calls(&client),
            vec![
                LcuCall::SkinCarousel,
                LcuCall::Lobby,
                LcuCall::ChampSelect,
                LcuCall::SkinCarousel
            ]
        );
    }

    #[tokio::test]
    async fn select_skin_elige_una_desbloqueada_y_rechaza_otra_sin_tocar_el_lcu() {
        let mut client = opened_in(GamePhase::ChampSelect).await;
        client.lcu.skins = Ok(carousel(br#"[{"id": 202000, "unlocked": true}]"#));
        champ_select_changes_to(&mut client, Some(champ_select_locked(202))).await;
        client.lcu.calls.clear();
        let base = SkinId::from_lcu(202_000).unwrap();
        let locked = SkinId::from_lcu(202_005).unwrap();

        let chosen = command(&mut client, AgentCommand::SelectSkin(base)).await;
        let refused = command(&mut client, AgentCommand::SelectSkin(locked)).await;

        assert_eq!(chosen.unwrap().result, Ok(()));
        assert_eq!(refused.unwrap().result, Err(CommandError::SkinNotOwned));
        assert_eq!(client.lcu.calls, vec![LcuCall::SelectSkin(base)]);
    }

    #[tokio::test]
    async fn una_champ_select_fuera_de_la_fase_se_ignora() {
        let mut client = opened_in(GamePhase::Lobby).await;

        champ_select_changes_to(&mut client, Some(champ_select_with_my(None, 0))).await;

        assert_eq!(client.status().champ_select, None);
    }

    #[tokio::test]
    async fn lock_champion_sin_turno_contesta_not_your_turn_sin_tocar_el_lcu() {
        let mut client = opened_in(GamePhase::ChampSelect).await;
        champ_select_changes_to(&mut client, Some(champ_select_with_my(None, 0))).await;
        let ahri = ChampionId::from_lcu(103).unwrap();

        let reply = command(&mut client, AgentCommand::LockChampion(ahri)).await;

        assert_eq!(reply.unwrap().result, Err(CommandError::NotYourTurn));
        assert_eq!(client.lcu.calls, Vec::new());
    }

    #[tokio::test]
    async fn al_entrar_a_la_cola_lee_una_vez_el_tiempo_en_cola_y_al_salir_lo_borra() {
        let mut client = opened_in(GamePhase::Lobby).await;
        client.lcu.queue_seconds = Ok(151);

        phase_changes_to(&mut client, GamePhase::Matchmaking).await;
        phase_changes_to(&mut client, GamePhase::Matchmaking).await;
        let in_queue = client.status().queue_seconds;
        phase_changes_to(&mut client, GamePhase::ReadyCheck).await;

        assert_eq!(
            client.lcu.calls,
            vec![LcuCall::QueueSeconds, LcuCall::Lobby, LcuCall::Lobby]
        );
        assert_eq!(in_queue, Some(151));
        assert_eq!(client.status().queue_seconds, None);
    }

    #[tokio::test]
    async fn si_no_puede_leer_el_tiempo_en_cola_sigue_sin_el() {
        let mut client = opened_in(GamePhase::Lobby).await;
        client.lcu.queue_seconds = Err(LcuError::UnexpectedResponse);

        phase_changes_to(&mut client, GamePhase::Matchmaking).await;

        assert_eq!(client.status().phase, Some(GamePhase::Matchmaking));
        assert_eq!(client.status().queue_seconds, None);
    }

    #[tokio::test]
    async fn muestra_el_ready_check_y_lo_borra_al_salir_de_la_fase() {
        let mut client = opened_in(GamePhase::Matchmaking).await;

        phase_changes_to(&mut client, GamePhase::ReadyCheck).await;
        ready_check_changes_to(&mut client, Some(pending_ready_check())).await;
        let shown = client.status().ready_check;
        phase_changes_to(&mut client, GamePhase::ChampSelect).await;

        assert_eq!(shown, Some(pending_ready_check()));
        assert_eq!(client.status().ready_check, None);
    }

    #[tokio::test]
    async fn con_auto_aceptar_activo_acepta_a_los_2_s_del_ready_check() {
        let mut client = opened_in(GamePhase::ReadyCheck).await;
        settings_to(&mut client, AutoAcceptSetting::On).await;
        client
            .lcu
            .events
            .push_back(Ok(LcuEvent::ReadyCheckChanged(Some(pending_ready_check()))));
        let mut locator = FakeLcuLocator::with(vec![]);

        client
            .run(&mut locator, &mut FakeRelayInbox::default(), |_| {})
            .await;

        assert_eq!(client.lcu.calls, vec![LcuCall::AcceptReadyCheck]);
        let waited = client.clock.sleeps.borrow().last().copied().unwrap();
        assert!(
            waited <= AUTO_ACCEPT_DELAY && waited > Duration::from_millis(1_900),
            "{waited:?}"
        );
        assert_eq!(client.status().auto_accept, AutoAcceptSetting::On);
    }

    #[tokio::test]
    async fn con_auto_aceptar_apagado_no_acepta() {
        let mut client = opened_in(GamePhase::ReadyCheck).await;
        client
            .lcu
            .events
            .push_back(Ok(LcuEvent::ReadyCheckChanged(Some(pending_ready_check()))));
        let mut locator = FakeLcuLocator::with(vec![]);

        client
            .run(&mut locator, &mut FakeRelayInbox::default(), |_| {})
            .await;

        assert_eq!(client.lcu.calls, Vec::new());
        assert!(client.clock.sleeps.borrow().is_empty());
    }

    #[tokio::test]
    async fn si_el_jugador_ya_respondio_auto_aceptar_no_hace_nada() {
        let mut client = opened_in(GamePhase::ReadyCheck).await;
        settings_to(&mut client, AutoAcceptSetting::On).await;
        ready_check_changes_to(&mut client, Some(pending_ready_check())).await;
        let declined = ReadyCheck {
            player_response: PlayerResponse::Declined,
            seconds_left: 8,
        };

        ready_check_changes_to(&mut client, Some(declined)).await;
        client.handle(WatchInput::AutoAcceptDue).await;

        assert_eq!(client.lcu.calls, Vec::new());
    }

    #[tokio::test]
    async fn si_se_cierra_el_cliente_conserva_auto_aceptar_y_olvida_el_ready_check() {
        let mut client = opened_in(GamePhase::ReadyCheck).await;
        settings_to(&mut client, AutoAcceptSetting::On).await;
        ready_check_changes_to(&mut client, Some(pending_ready_check())).await;

        client
            .handle(WatchInput::Locator(LocatorEvent::Removed))
            .await;
        client.handle(WatchInput::AutoAcceptDue).await;

        assert_eq!(
            *client.status(),
            AgentStatus::waiting_with(AutoAcceptSetting::On)
        );
        assert!(!client.lcu.calls.contains(&LcuCall::AcceptReadyCheck));
    }

    #[tokio::test]
    async fn un_comando_del_server_acepta_en_el_lcu_y_devuelve_la_respuesta() {
        let mut client = opened_in(GamePhase::ReadyCheck).await;

        let reply = command(&mut client, AgentCommand::AcceptReadyCheck).await;

        assert_eq!(
            reply,
            Some(CommandReply {
                command_id: "c1".to_owned(),
                result: Ok(()),
            })
        );
        assert_eq!(client.lcu.calls, vec![LcuCall::AcceptReadyCheck]);
    }

    #[tokio::test]
    async fn rechazar_fuera_del_ready_check_contesta_wrong_phase() {
        let mut client = opened_in(GamePhase::Lobby).await;

        let reply = command(&mut client, AgentCommand::DeclineReadyCheck).await;

        assert_eq!(
            reply.map(|reply| reply.result),
            Some(Err(CommandError::WrongPhase))
        );
        assert_eq!(client.lcu.calls, Vec::new());
    }

    #[tokio::test]
    async fn run_devuelve_por_el_canal_la_respuesta_de_cada_comando() {
        let mut client = opened_in(GamePhase::ReadyCheck).await;
        let mut inbox = FakeRelayInbox::with(vec![RelayRequest::Command(CommandRequest {
            command_id: "c9".to_owned(),
            command: AgentCommand::DeclineReadyCheck,
        })]);
        let mut locator = FakeLcuLocator::with(vec![]);

        client.run(&mut locator, &mut inbox, |_| {}).await;

        assert_eq!(
            inbox.replies,
            vec![CommandReply {
                command_id: "c9".to_owned(),
                result: Ok(()),
            }]
        );
        assert_eq!(client.lcu.calls, vec![LcuCall::DeclineReadyCheck]);
    }

    #[tokio::test]
    async fn reintenta_con_espera_creciente_si_el_lcu_todavia_no_contesta() {
        let mut client = client_in(GamePhase::Lobby);
        client.lcu.failing_connects = 2;

        client
            .handle(WatchInput::Locator(LocatorEvent::Appeared(credentials())))
            .await;

        assert_eq!(
            *client.clock.sleeps.borrow(),
            retry_delays().take(2).collect::<Vec<_>>()
        );
        assert_eq!(client.status().mode, AgentMode::Attentive);
    }

    #[test]
    fn los_reintentos_esperan_al_lcu_al_menos_un_minuto_y_tienen_tope() {
        let total: Duration = retry_delays().sum();

        assert!(total >= Duration::from_secs(60));
        assert!(total <= Duration::from_secs(120));
    }

    #[tokio::test]
    async fn se_rinde_despues_del_ultimo_reintento_y_vuelve_a_esperando() {
        let mut client = client_in(GamePhase::Lobby);
        client.lcu.failing_connects = usize::MAX;

        client
            .handle(WatchInput::Locator(LocatorEvent::Appeared(credentials())))
            .await;

        assert_eq!(
            *client.clock.sleeps.borrow(),
            retry_delays().collect::<Vec<_>>()
        );
        assert_eq!(*client.status(), AgentStatus::WAITING);
    }

    #[tokio::test]
    async fn si_se_corta_el_websocket_se_reconecta_con_las_mismas_credenciales() {
        let mut client = opened_in(GamePhase::Lobby).await;

        client
            .handle(WatchInput::Lcu(Err(LcuError::Disconnected)))
            .await;

        assert!(client.lcu.calls.contains(&LcuCall::Connect(54321)));
        assert_eq!(client.status().mode, AgentMode::Attentive);
    }

    #[tokio::test]
    async fn run_atiende_el_lockfile_y_avisa_cada_cambio_de_estado() {
        let mut client = client_in(GamePhase::Lobby);
        let mut locator = FakeLcuLocator::with(vec![
            LocatorEvent::Appeared(credentials()),
            LocatorEvent::Removed,
        ]);
        let mut seen = Vec::new();

        client
            .run(&mut locator, &mut FakeRelayInbox::default(), |status| {
                seen.push(status.mode);
            })
            .await;

        assert_eq!(
            seen,
            vec![AgentMode::Waiting, AgentMode::Attentive, AgentMode::Waiting]
        );
    }

    #[tokio::test]
    async fn run_atiende_los_eventos_del_lcu() {
        let mut client = opened_in(GamePhase::Lobby).await;
        client
            .lcu
            .events
            .push_back(Ok(LcuEvent::PhaseChanged(GamePhase::InProgress)));
        let mut locator = FakeLcuLocator::with(vec![]);
        let mut seen = Vec::new();

        client
            .run(&mut locator, &mut FakeRelayInbox::default(), |status| {
                seen.push(status.mode);
            })
            .await;

        assert_eq!(seen, vec![AgentMode::Attentive, AgentMode::Asleep]);
    }

    fn lobby_led_by_me() -> shibals_domain::lobby::Lobby {
        use shibals_domain::friend_directory::{PlayerName, SummonerId};
        use shibals_domain::lobby::{
            Lobby, LobbyMember, LobbyMembers, PendingInvite, PendingInvites,
        };

        Lobby {
            is_leader: true,
            max_players: 5,
            members: LobbyMembers::truncated_from([LobbyMember {
                name: PlayerName::truncated("Yo#LAS"),
                is_me: true,
                is_leader: true,
                positions: None,
                summoner_id: SummonerId::from_lcu(11),
            }]),
            pending_invites: PendingInvites::truncated_from([PendingInvite {
                name: PlayerName::new(),
                state: shibals_domain::lobby::InviteState::Pending,
                summoner_id: SummonerId::from_lcu(77),
            }]),
            ..Lobby::default()
        }
    }

    fn friends_77() -> shibals_domain::friend_directory::FriendList {
        use shibals_domain::friend_directory::{
            Friend, FriendList, FriendStatus, PlayerName, SummonerId,
        };

        FriendList::truncated_from([Friend {
            name: PlayerName::truncated("Amigo#LAS"),
            status: FriendStatus::Available,
            summoner_id: SummonerId::from_lcu(77).unwrap(),
        }])
    }

    #[tokio::test]
    async fn en_el_lobby_lo_lee_una_vez_lo_sigue_por_eventos_y_al_salir_lo_borra() {
        let mut client = opened_in(GamePhase::Idle).await;
        *client.lcu.lobby = Ok(Some(lobby_led_by_me()));

        phase_changes_to(&mut client, GamePhase::Lobby).await;
        let mut changed = lobby_led_by_me();
        changed.can_search = true;
        client
            .handle(WatchInput::Lcu(Ok(LcuEvent::LobbyChanged(Some(Box::new(
                changed,
            ))))))
            .await;
        let in_lobby = client.status().lobby.clone();
        phase_changes_to(&mut client, GamePhase::Idle).await;

        assert_eq!(client.lcu.calls, vec![LcuCall::Lobby]);
        assert!(in_lobby.unwrap().can_search);
        assert_eq!(client.status().lobby, None);
    }

    #[tokio::test]
    async fn un_evento_del_lobby_fuera_de_la_fase_se_ignora() {
        let mut client = opened_in(GamePhase::ChampSelect).await;

        client
            .handle(WatchInput::Lcu(Ok(LcuEvent::LobbyChanged(Some(Box::new(
                lobby_led_by_me(),
            ))))))
            .await;

        assert_eq!(client.status().lobby, None);
    }

    #[tokio::test]
    async fn load_lobby_options_pone_colas_y_amigos_y_nombra_las_invitaciones() {
        use shibals_domain::agent_command::LobbyCommand;

        let mut client = opened_in(GamePhase::Lobby).await;
        *client.lcu.friends = Ok(friends_77());
        client
            .handle(WatchInput::Lcu(Ok(LcuEvent::LobbyChanged(Some(Box::new(
                lobby_led_by_me(),
            ))))))
            .await;
        let unnamed = client.status().lobby.clone().unwrap().pending_invites.len();

        let reply = command(&mut client, AgentCommand::Lobby(LobbyCommand::LoadOptions)).await;

        assert_eq!(reply.unwrap().result, Ok(()));
        assert_eq!(unnamed, 0);
        let options = client.status().lobby_options.clone().unwrap();
        assert_eq!(options.friends.as_slice()[0].name.as_str(), "Amigo#LAS");
        let invites = client.status().lobby.clone().unwrap().pending_invites;
        assert_eq!(invites.as_slice()[0].name.as_str(), "Amigo#LAS");
    }

    #[tokio::test]
    async fn en_la_champ_select_olvida_los_amigos_y_sus_ids_dejan_de_valer() {
        use shibals_domain::agent_command::{FriendIds, LobbyCommand};

        let mut client = opened_in(GamePhase::Lobby).await;
        *client.lcu.friends = Ok(friends_77());
        client
            .handle(WatchInput::Lcu(Ok(LcuEvent::LobbyChanged(Some(Box::new(
                lobby_led_by_me(),
            ))))))
            .await;
        command(&mut client, AgentCommand::Lobby(LobbyCommand::LoadOptions)).await;
        let id = client
            .status()
            .lobby_options
            .clone()
            .unwrap()
            .friends
            .as_slice()[0]
            .friend_id;

        phase_changes_to(&mut client, GamePhase::ChampSelect).await;
        let options_in_champ_select = client.status().lobby_options.clone();
        *client.lcu.lobby = Ok(Some(lobby_led_by_me()));
        phase_changes_to(&mut client, GamePhase::Lobby).await;
        client.lcu.calls.clear();
        let reply = command(
            &mut client,
            AgentCommand::Lobby(LobbyCommand::InviteFriends(FriendIds::truncated_from([id]))),
        )
        .await;

        assert_eq!(options_in_champ_select, None);
        assert_eq!(reply.unwrap().result, Err(CommandError::FriendNotFound));
        assert!(
            !client
                .lcu
                .calls
                .iter()
                .any(|call| matches!(call, LcuCall::Invite(_)))
        );
    }
}
