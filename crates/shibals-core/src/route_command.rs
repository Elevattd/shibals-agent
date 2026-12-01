//! Caso de uso: validar un comando que llegó del server y decidir quién lo atiende.
//!
//! El server ya lo validó con el mismo parser; el agente lo vuelve a validar porque es la última
//! puerta antes del cliente de LoL. Lo que no está en [`AgentCommand`] no se ejecuta, y nunca se
//! reenvía un método o una ruta del LCU que llegue por la red.
//!
//! `ping` lo contesta el canal mismo. Los que necesitan el cliente van al vigilante del LCU
//! ([`crate::client_command`]), salvo que el cliente esté cerrado: ahí se contesta al instante,
//! sin encolar nada.

use serde_json::Value;
use shibals_domain::agent_command::{AgentCommand, CommandError, CommandReply, CommandRequest};
use shibals_domain::game_phase::AgentMode;

/// Quién atiende el comando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandRoute {
    /// Ya está la respuesta: se manda al server.
    Reply(CommandReply),
    /// Lo ejecuta el vigilante del LCU.
    ToClient(CommandRequest),
}

/// Valida el comando y dice quién lo atiende, según el modo actual del agente.
#[must_use]
pub fn route_command(command_id: String, raw_command: &Value, mode: AgentMode) -> CommandRoute {
    let command = match AgentCommand::parse(raw_command) {
        Ok(command) => command,
        Err(error) => {
            tracing::warn!(%error, "se rechazó un comando fuera de la lista blanca");
            return reply(command_id, Err(error));
        }
    };
    if !command.needs_client() {
        return reply(command_id, Ok(()));
    }
    if mode == AgentMode::Waiting {
        return reply(command_id, Err(CommandError::ClientClosed));
    }
    CommandRoute::ToClient(CommandRequest {
        command_id,
        command,
    })
}

const fn reply(command_id: String, result: Result<(), CommandError>) -> CommandRoute {
    CommandRoute::Reply(CommandReply { command_id, result })
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shibals_domain::agent_command::{AgentCommand, CommandError, CommandReply, CommandRequest};
    use shibals_domain::game_phase::AgentMode;

    use super::{CommandRoute, route_command};

    fn replied(command_id: &str, result: Result<(), CommandError>) -> CommandRoute {
        CommandRoute::Reply(CommandReply {
            command_id: command_id.to_owned(),
            result,
        })
    }

    #[test]
    fn el_ping_lo_contesta_el_canal_aunque_el_cliente_este_cerrado() {
        let route = route_command(
            "c1".to_owned(),
            &json!({ "type": "ping" }),
            AgentMode::Waiting,
        );

        assert_eq!(route, replied("c1", Ok(())));
    }

    #[test]
    fn un_comando_desconocido_se_rechaza_con_unknown_command() {
        let route = route_command(
            "c2".to_owned(),
            &json!({ "type": "buy-skin" }),
            AgentMode::Attentive,
        );

        assert_eq!(route, replied("c2", Err(CommandError::Unknown)));
    }

    #[test]
    fn un_metodo_y_una_ruta_del_lcu_no_se_reenvian() {
        let raw = json!({ "method": "POST", "path": "/lol-matchmaking/v1/ready-check/accept" });

        let route = route_command("c3".to_owned(), &raw, AgentMode::Attentive);

        assert_eq!(route, replied("c3", Err(CommandError::Unknown)));
    }

    #[test]
    fn aceptar_con_el_cliente_cerrado_se_contesta_sin_encolar() {
        let route = route_command(
            "c4".to_owned(),
            &json!({ "type": "accept-ready-check" }),
            AgentMode::Waiting,
        );

        assert_eq!(route, replied("c4", Err(CommandError::ClientClosed)));
    }

    #[test]
    fn aceptar_y_rechazar_con_el_cliente_abierto_van_al_vigilante() {
        for (name, command) in [
            ("accept-ready-check", AgentCommand::AcceptReadyCheck),
            ("decline-ready-check", AgentCommand::DeclineReadyCheck),
        ] {
            let route = route_command(
                "c5".to_owned(),
                &json!({ "type": name }),
                AgentMode::Attentive,
            );

            assert_eq!(
                route,
                CommandRoute::ToClient(CommandRequest {
                    command_id: "c5".to_owned(),
                    command,
                })
            );
        }
    }
}
