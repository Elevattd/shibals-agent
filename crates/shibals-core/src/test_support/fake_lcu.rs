//! LCU falso: anota cada llamada y contesta lo que el test preparó.

use std::collections::VecDeque;

use shibals_domain::champ_select::{AllowedChampions, ChampSelect};
use shibals_domain::champion_id::ChampionId;
use shibals_domain::custom_lobby_template::{CustomLobbyRequest, CustomLobbyTemplate};
use shibals_domain::friend_directory::{FriendList, Invitees};
use shibals_domain::game_phase::GamePhase;
use shibals_domain::lcu_credentials::LcuCredentials;
use shibals_domain::lcu_event::{LcuEvent, LcuTopic};
use shibals_domain::lobby::Lobby;
use shibals_domain::my_action::ActionKind;
use shibals_domain::position::PositionPair;
use shibals_domain::queue_catalog::{QueueCatalog, QueueId};
use shibals_domain::recommended_runes::{MapId, RecommendationKey, RecommendedRunes};
use shibals_domain::rune_page::{RunePage, RunePageSlot, SummonerSpells};
use shibals_domain::skins::{MySkins, SkinId};

use crate::ports::{LcuError, LcuPort};

/// Una llamada al LCU, para comparar en los tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LcuCall {
    Connect(u16),
    Disconnect,
    Subscribe(LcuTopic),
    Unsubscribe(LcuTopic),
    CurrentPhase,
    QueueSeconds,
    AcceptReadyCheck,
    DeclineReadyCheck,
    ChampSelect,
    AllowedChampions(ActionKind),
    HoverChampion(u32, ChampionId),
    LockChampion(u32, ChampionId),
    SetSummonerSpells(SummonerSpells),
    RunePages,
    CanAddRunePage,
    UpdateRunePage(u64, RunePage),
    CreateRunePage(RunePage),
    SkinCarousel,
    SelectSkin(SkinId),
    CurrentMap,
    RecommendedRunes(RecommendationKey),
    Queues,
    Friends,
    Lobby,
    CreateLobby(QueueId),
    CreateCustomLobby(CustomLobbyTemplate),
    SetPositions(PositionPair),
    Invite(Invitees),
    StartMatchmaking,
    StopMatchmaking,
    LeaveLobby,
}

/// LCU en memoria.
#[derive(Debug)]
pub struct FakeLcu {
    /// Llamadas recibidas, en orden.
    pub calls: Vec<LcuCall>,
    /// Lo que contesta `current_phase`.
    pub phase: GamePhase,
    /// Cuántos `connect` fallan antes del primero que anda.
    pub failing_connects: usize,
    /// Eventos que entrega `next_event`; sin eventos, espera para siempre.
    pub events: VecDeque<Result<LcuEvent, LcuError>>,
    /// Lo que contesta `queue_seconds`.
    pub queue_seconds: Result<u32, LcuError>,
    /// Lo que contestan aceptar, rechazar, marcar, confirmar, los hechizos y escribir una página.
    pub command_result: Result<(), LcuError>,
    /// Lo que contesta `champ_select`.
    pub champ_select: Result<Option<ChampSelect>, LcuError>,
    /// Lo que contesta `allowed_champions`.
    pub allowed: Result<AllowedChampions, LcuError>,
    /// Las páginas de runas del jugador.
    pub rune_pages: Vec<RunePageSlot>,
    /// Si hay lugar para otra página.
    pub can_add_rune_page: bool,
    /// Lo que contesta `skin_carousel`.
    pub skins: Result<MySkins, LcuError>,
    /// Lo que contesta `current_map`.
    pub map: Result<MapId, LcuError>,
    /// Lo que contesta `recommended_runes`.
    pub recommended: Result<RecommendedRunes, LcuError>,
    /// Lo que contesta `queues`.
    pub queues: Box<Result<QueueCatalog, LcuError>>,
    /// Lo que contesta `friends`.
    pub friends: Box<Result<FriendList, LcuError>>,
    /// Lo que contesta `lobby`.
    pub lobby: Box<Result<Option<Lobby>, LcuError>>,
}

impl FakeLcu {
    /// Un LCU que contesta esta fase.
    pub fn in_phase(phase: GamePhase) -> Self {
        Self {
            calls: Vec::new(),
            phase,
            failing_connects: 0,
            events: VecDeque::new(),
            queue_seconds: Ok(0),
            command_result: Ok(()),
            champ_select: Ok(None),
            allowed: Ok(AllowedChampions::new()),
            rune_pages: Vec::new(),
            can_add_rune_page: true,
            skins: Ok(MySkins::new()),
            map: Ok(MapId::SUMMONERS_RIFT),
            recommended: Ok(RecommendedRunes::new()),
            queues: Box::new(Ok(QueueCatalog::default())),
            friends: Box::new(Ok(FriendList::new())),
            lobby: Box::new(Ok(None)),
        }
    }
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "doble de test síncrono que cumple un trait async"
)]
impl LcuPort for FakeLcu {
    async fn connect(&mut self, credentials: &LcuCredentials) -> Result<(), LcuError> {
        self.calls.push(LcuCall::Connect(credentials.port()));
        if self.failing_connects > 0 {
            self.failing_connects = self.failing_connects.saturating_sub(1);
            return Err(LcuError::Unreachable);
        }
        Ok(())
    }

    fn disconnect(&mut self) {
        self.calls.push(LcuCall::Disconnect);
    }

    async fn subscribe(&mut self, topic: LcuTopic) -> Result<(), LcuError> {
        self.calls.push(LcuCall::Subscribe(topic));
        Ok(())
    }

    async fn unsubscribe(&mut self, topic: LcuTopic) -> Result<(), LcuError> {
        self.calls.push(LcuCall::Unsubscribe(topic));
        Ok(())
    }

    async fn current_phase(&mut self) -> Result<GamePhase, LcuError> {
        self.calls.push(LcuCall::CurrentPhase);
        Ok(self.phase)
    }

    async fn queue_seconds(&mut self) -> Result<u32, LcuError> {
        self.calls.push(LcuCall::QueueSeconds);
        self.queue_seconds
    }

    async fn accept_ready_check(&mut self) -> Result<(), LcuError> {
        self.calls.push(LcuCall::AcceptReadyCheck);
        self.command_result
    }

    async fn decline_ready_check(&mut self) -> Result<(), LcuError> {
        self.calls.push(LcuCall::DeclineReadyCheck);
        self.command_result
    }

    async fn champ_select(&mut self) -> Result<Option<ChampSelect>, LcuError> {
        self.calls.push(LcuCall::ChampSelect);
        self.champ_select
    }

    async fn allowed_champions(&mut self, kind: ActionKind) -> Result<AllowedChampions, LcuError> {
        self.calls.push(LcuCall::AllowedChampions(kind));
        self.allowed
    }

    async fn hover_champion(
        &mut self,
        action_id: u32,
        champion: ChampionId,
    ) -> Result<(), LcuError> {
        self.calls.push(LcuCall::HoverChampion(action_id, champion));
        self.command_result
    }

    async fn lock_champion(
        &mut self,
        action_id: u32,
        champion: ChampionId,
    ) -> Result<(), LcuError> {
        self.calls.push(LcuCall::LockChampion(action_id, champion));
        self.command_result
    }

    async fn set_summoner_spells(&mut self, spells: SummonerSpells) -> Result<(), LcuError> {
        self.calls.push(LcuCall::SetSummonerSpells(spells));
        self.command_result
    }

    async fn rune_pages(&mut self) -> Result<Vec<RunePageSlot>, LcuError> {
        self.calls.push(LcuCall::RunePages);
        Ok(self.rune_pages.clone())
    }

    async fn can_add_rune_page(&mut self) -> Result<bool, LcuError> {
        self.calls.push(LcuCall::CanAddRunePage);
        Ok(self.can_add_rune_page)
    }

    async fn update_rune_page(&mut self, page_id: u64, page: RunePage) -> Result<(), LcuError> {
        self.calls.push(LcuCall::UpdateRunePage(page_id, page));
        self.command_result
    }

    async fn create_rune_page(&mut self, page: RunePage) -> Result<(), LcuError> {
        self.calls.push(LcuCall::CreateRunePage(page));
        self.command_result
    }

    async fn skin_carousel(&mut self) -> Result<MySkins, LcuError> {
        self.calls.push(LcuCall::SkinCarousel);
        self.skins
    }

    async fn select_skin(&mut self, skin: SkinId) -> Result<(), LcuError> {
        self.calls.push(LcuCall::SelectSkin(skin));
        self.command_result
    }

    async fn current_map(&mut self) -> Result<MapId, LcuError> {
        self.calls.push(LcuCall::CurrentMap);
        self.map
    }

    async fn recommended_runes(
        &mut self,
        key: RecommendationKey,
    ) -> Result<RecommendedRunes, LcuError> {
        self.calls.push(LcuCall::RecommendedRunes(key));
        self.recommended
    }

    async fn queues(&mut self) -> Result<QueueCatalog, LcuError> {
        self.calls.push(LcuCall::Queues);
        *self.queues
    }

    async fn friends(&mut self) -> Result<FriendList, LcuError> {
        self.calls.push(LcuCall::Friends);
        *self.friends
    }

    async fn lobby(&mut self) -> Result<Option<Lobby>, LcuError> {
        self.calls.push(LcuCall::Lobby);
        *self.lobby
    }

    async fn create_lobby(&mut self, queue: QueueId) -> Result<(), LcuError> {
        self.calls.push(LcuCall::CreateLobby(queue));
        self.command_result
    }

    async fn create_custom_lobby(&mut self, request: CustomLobbyRequest) -> Result<(), LcuError> {
        self.calls
            .push(LcuCall::CreateCustomLobby(request.template()));
        self.command_result
    }

    async fn set_positions(&mut self, positions: PositionPair) -> Result<(), LcuError> {
        self.calls.push(LcuCall::SetPositions(positions));
        self.command_result
    }

    async fn invite(&mut self, invitees: Invitees) -> Result<(), LcuError> {
        self.calls.push(LcuCall::Invite(invitees));
        self.command_result
    }

    async fn start_matchmaking(&mut self) -> Result<(), LcuError> {
        self.calls.push(LcuCall::StartMatchmaking);
        self.command_result
    }

    async fn stop_matchmaking(&mut self) -> Result<(), LcuError> {
        self.calls.push(LcuCall::StopMatchmaking);
        self.command_result
    }

    async fn leave_lobby(&mut self) -> Result<(), LcuError> {
        self.calls.push(LcuCall::LeaveLobby);
        self.command_result
    }

    async fn next_event(&mut self) -> Result<LcuEvent, LcuError> {
        match self.events.pop_front() {
            Some(event) => event,
            None => std::future::pending().await,
        }
    }
}
