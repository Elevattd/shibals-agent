//! Configuración de la cuenta que manda el server (mensaje `settings`).

/// Si el agente acepta solo la partida encontrada. Arranca apagado hasta que el server mande la
/// configuración de la cuenta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AutoAcceptSetting {
    /// No acepta solo (lo de fábrica).
    #[default]
    Off,
    /// Acepta solo a los 2 s de saltar el ready check, si el jugador no respondió.
    On,
}

impl AutoAcceptSetting {
    /// Desde el `autoAccept` del mensaje `settings`.
    #[must_use]
    pub const fn from_wire(auto_accept: bool) -> Self {
        if auto_accept { Self::On } else { Self::Off }
    }
}

#[cfg(test)]
mod tests {
    use super::AutoAcceptSetting;

    #[test]
    fn arranca_apagado() {
        assert_eq!(AutoAcceptSetting::default(), AutoAcceptSetting::Off);
    }

    #[test]
    fn lee_el_auto_accept_del_mensaje_settings() {
        assert_eq!(AutoAcceptSetting::from_wire(true), AutoAcceptSetting::On);
        assert_eq!(AutoAcceptSetting::from_wire(false), AutoAcceptSetting::Off);
    }
}
