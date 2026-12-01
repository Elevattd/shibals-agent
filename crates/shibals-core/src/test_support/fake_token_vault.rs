//! Bóveda del token en memoria.

use std::cell::{Cell, RefCell};

use shibals_domain::device_token::DeviceToken;

use crate::ports::{TokenVault, VaultError};

/// Guarda el token en una variable.
#[derive(Debug, Default)]
pub struct FakeTokenVault {
    /// El token guardado, si hay.
    pub stored: RefCell<Option<DeviceToken>>,
    /// Si leer falla (archivo dañado).
    pub load_fails: Cell<bool>,
    /// Cuántas veces se borró.
    pub clears: Cell<usize>,
}

impl FakeTokenVault {
    /// Bóveda con un token ya guardado.
    pub fn with_token(raw: &str) -> Self {
        let vault = Self::default();
        *vault.stored.borrow_mut() = DeviceToken::new(raw.to_owned()).ok();
        vault
    }
}

impl TokenVault for FakeTokenVault {
    fn load(&self) -> Result<Option<DeviceToken>, VaultError> {
        if self.load_fails.get() {
            return Err(VaultError::Corrupt);
        }
        Ok(self.stored.borrow().clone())
    }

    fn save(&self, token: &DeviceToken) -> Result<(), VaultError> {
        *self.stored.borrow_mut() = Some(token.clone());
        Ok(())
    }

    fn clear(&self) -> Result<(), VaultError> {
        self.stored.borrow_mut().take();
        self.clears.set(self.clears.get().saturating_add(1));
        Ok(())
    }
}
