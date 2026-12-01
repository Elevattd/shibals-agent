//! La vinculación de la PC con una cuenta, como la ve el agente (flujo de código de dispositivo,
//! RFC 8628).

use std::time::Duration;

use secrecy::SecretString;

use crate::device_token::DeviceToken;

/// Lo que devuelve el server al pedir un código: qué mostrar y cómo consultar.
#[derive(Debug, Clone)]
pub struct PairingTicket {
    /// Identificador de la vinculación, para consultar.
    pub pairing_id: String,
    /// El código para mostrar, con guion (`K7Q-4MZ`).
    pub user_code: String,
    /// Secreto para consultar (`Authorization: Bearer`); se borra al soltarlo.
    pub poll_secret: SecretString,
    /// Cada cuánto consultar.
    pub interval: Duration,
    /// Página de la web donde se confirma, con el código ya puesto.
    pub verification_url: String,
}

/// La respuesta a una consulta de la vinculación.
#[derive(Debug)]
pub enum PairingPoll {
    /// El dueño todavía no confirmó.
    Pending,
    /// Confirmó: este es el token de la PC (el server lo entrega una sola vez).
    Confirmed(DeviceToken),
    /// La vinculación ya no existe: venció, ya entregó el token o el secreto no es el suyo.
    Gone,
}
