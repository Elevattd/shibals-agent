//! El paso de comandos y configuración entre el canal con el server y el vigilante del LCU.
//! Los dos corren en el mismo hilo del agente: son canales de `tokio`, sin hilos ni
//! timers propios.
//!
//! - Comandos: una cola acotada de [`COMMAND_QUEUE`]; si se llena, el canal contesta `busy`.
//! - Configuración: un `watch` (la última gana; no se encola).
//! - Respuestas: otra cola acotada de vuelta; si se llena, se descarta (el server ya contestó
//!   "Tu PC no respondió" a los 5 s).

use std::future::pending;

use shibals_core::ports::{LcuRelay, RelayInbox, RelayRequest};
use shibals_domain::agent_command::{CommandError, CommandReply, CommandRequest};
use shibals_domain::agent_settings::AutoAcceptSetting;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, watch};

/// Cuántos comandos pueden esperar al vigilante (y cuántas respuestas al canal). Aceptar o
/// rechazar llega de a uno: con 4 sobra.
pub const COMMAND_QUEUE: usize = 4;

/// Las dos puntas: la del canal con el server y la del vigilante del LCU.
pub fn channel() -> (ChannelRelay, ChannelInbox) {
    let (commands_tx, commands_rx) = mpsc::channel(COMMAND_QUEUE);
    let (replies_tx, replies_rx) = mpsc::channel(COMMAND_QUEUE);
    let (settings_tx, settings_rx) = watch::channel(AutoAcceptSetting::Off);
    (
        ChannelRelay {
            commands: commands_tx,
            settings: settings_tx,
            replies: replies_rx,
        },
        ChannelInbox {
            commands: commands_rx,
            settings: settings_rx,
            replies: replies_tx,
        },
    )
}

/// La punta del canal con el server.
pub struct ChannelRelay {
    commands: mpsc::Sender<CommandRequest>,
    settings: watch::Sender<AutoAcceptSetting>,
    replies: mpsc::Receiver<CommandReply>,
}

impl LcuRelay for ChannelRelay {
    fn submit(&mut self, request: CommandRequest) -> Result<(), CommandError> {
        self.commands
            .try_send(request)
            .map_err(|error| match error {
                TrySendError::Full(_) => CommandError::Busy,
                TrySendError::Closed(_) => CommandError::ClientClosed,
            })
    }

    fn configure(&mut self, setting: AutoAcceptSetting) {
        self.settings.send_replace(setting);
    }

    async fn next_reply(&mut self) -> CommandReply {
        match self.replies.recv().await {
            Some(reply) => reply,
            None => pending().await,
        }
    }
}

/// La punta del vigilante del LCU.
pub struct ChannelInbox {
    commands: mpsc::Receiver<CommandRequest>,
    settings: watch::Receiver<AutoAcceptSetting>,
    replies: mpsc::Sender<CommandReply>,
}

impl RelayInbox for ChannelInbox {
    async fn next_request(&mut self) -> RelayRequest {
        tokio::select! {
            biased;
            Some(request) = self.commands.recv() => RelayRequest::Command(request),
            Ok(()) = self.settings.changed() => {
                RelayRequest::Settings(*self.settings.borrow_and_update())
            }
            else => pending().await,
        }
    }

    fn reply(&mut self, reply: CommandReply) {
        if let Err(error) = self.replies.try_send(reply) {
            tracing::warn!(%error, "se descartó la respuesta de un comando");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::poll_fn;
    use std::pin::pin;
    use std::task::Poll;

    use shibals_core::ports::{LcuRelay, RelayInbox, RelayRequest};
    use shibals_domain::agent_command::{AgentCommand, CommandError, CommandReply, CommandRequest};
    use shibals_domain::agent_settings::AutoAcceptSetting;

    use super::{COMMAND_QUEUE, channel};

    fn accept(command_id: &str) -> CommandRequest {
        CommandRequest {
            command_id: command_id.to_owned(),
            command: AgentCommand::AcceptReadyCheck,
        }
    }

    /// Si el futuro está listo al primer intento (sin esperar).
    async fn is_ready<F: Future>(future: F) -> bool {
        let mut future = pin!(future);
        poll_fn(|context| Poll::Ready(future.as_mut().poll(context).is_ready())).await
    }

    #[tokio::test]
    async fn el_comando_llega_al_vigilante_y_la_respuesta_vuelve_al_canal() {
        let (mut relay, mut inbox) = channel();

        relay.submit(accept("c1")).unwrap();
        let request = inbox.next_request().await;
        inbox.reply(CommandReply {
            command_id: "c1".to_owned(),
            result: Ok(()),
        });

        assert_eq!(request, RelayRequest::Command(accept("c1")));
        assert_eq!(relay.next_reply().await.command_id, "c1");
    }

    #[tokio::test]
    async fn con_la_cola_llena_el_comando_se_rechaza_con_busy() {
        let (mut relay, _inbox) = channel();
        for index in 0..COMMAND_QUEUE {
            relay.submit(accept(&index.to_string())).unwrap();
        }

        assert_eq!(relay.submit(accept("de-mas")), Err(CommandError::Busy));
    }

    #[tokio::test]
    async fn sin_vigilante_el_comando_se_rechaza_con_client_closed() {
        let (mut relay, inbox) = channel();
        drop(inbox);

        assert_eq!(relay.submit(accept("c1")), Err(CommandError::ClientClosed));
    }

    #[tokio::test]
    async fn de_la_configuracion_llega_la_ultima() {
        let (mut relay, mut inbox) = channel();

        relay.configure(AutoAcceptSetting::On);
        relay.configure(AutoAcceptSetting::Off);
        relay.configure(AutoAcceptSetting::On);

        assert_eq!(
            inbox.next_request().await,
            RelayRequest::Settings(AutoAcceptSetting::On)
        );
        assert!(!is_ready(inbox.next_request()).await);
    }

    #[tokio::test]
    async fn si_el_canal_termina_el_vigilante_espera_sin_girar() {
        let (relay, mut inbox) = channel();
        drop(relay);

        assert!(!is_ready(inbox.next_request()).await);
    }
}
