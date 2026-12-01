//! Dominio puro del agente de Shibals Lobby: las fases del cliente de LoL, el modo en que tiene
//! que estar el agente, las credenciales del LCU, la lista blanca de comandos, el ready check, la
//! champ select (con hechizos, runas, runas recomendadas y skins), el lobby (colas, amigos invitables,
//! partidas personalizadas y líneas) y los mensajes del canal con el server.
//!
//! Sin E/S, sin `tokio` y sin `unsafe`.
#![forbid(unsafe_code)]

pub mod agent_command;
pub mod agent_settings;
pub mod bounded_list;
pub mod bounded_text;
pub mod champ_select;
pub mod champ_select_session;
pub mod champion_id;
pub mod custom_lobby_template;
pub mod device_token;
pub mod friend_directory;
pub mod game_phase;
pub mod game_state;
pub mod lcu_credentials;
pub mod lcu_event;
pub mod link_messages;
pub mod lobby;
pub mod lobby_options;
pub mod my_action;
pub mod pairing;
pub mod position;
pub mod queue_catalog;
pub mod ready_check;
pub mod recommended_runes;
pub mod rune_page;
pub mod skins;
