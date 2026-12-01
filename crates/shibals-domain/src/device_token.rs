//! El token de la PC vinculada: la llave con la que el agente se identifica ante el server.

use secrecy::{ExposeSecret, SecretString};
use thiserror::Error;

/// Largo máximo que se acepta (el token del server mide 43 caracteres).
pub const MAX_TOKEN_CHARS: usize = 256;

/// Por qué un texto no sirve como token.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum DeviceTokenError {
    /// Está vacío.
    #[error("el token está vacío")]
    Empty,
    /// Es más largo que [`MAX_TOKEN_CHARS`].
    #[error("el token es demasiado largo")]
    TooLong,
    /// Tiene caracteres que un token nunca usa (se mandaría en un encabezado HTTP).
    #[error("el token tiene caracteres inválidos")]
    InvalidCharacters,
}

/// Token de la PC. Es un secreto: no se imprime y se borra de la memoria al soltarlo.
#[derive(Debug, Clone)]
pub struct DeviceToken(SecretString);

impl DeviceToken {
    /// Valida el texto que mandó el server (o el que se leyó del disco).
    ///
    /// # Errors
    ///
    /// [`DeviceTokenError`] si está vacío, es muy largo o no es ASCII visible.
    pub fn new(raw: String) -> Result<Self, DeviceTokenError> {
        if raw.is_empty() {
            return Err(DeviceTokenError::Empty);
        }
        if raw.len() > MAX_TOKEN_CHARS {
            return Err(DeviceTokenError::TooLong);
        }
        if !raw.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(DeviceTokenError::InvalidCharacters);
        }
        Ok(Self(SecretString::from(raw)))
    }

    /// El texto del token, para armar el `Authorization` o cifrarlo. Usarlo lo justo.
    #[must_use]
    pub fn expose(&self) -> &str {
        self.0.expose_secret()
    }
}

#[cfg(test)]
mod tests {
    use super::{DeviceToken, DeviceTokenError};

    #[test]
    fn acepta_un_token_en_base64url() {
        let token = DeviceToken::new("abc-DEF_123".to_owned()).unwrap();

        assert_eq!(token.expose(), "abc-DEF_123");
    }

    #[test]
    fn rechaza_vacio_largo_y_caracteres_raros() {
        assert_eq!(
            DeviceToken::new(String::new()).unwrap_err(),
            DeviceTokenError::Empty
        );
        assert_eq!(
            DeviceToken::new("a".repeat(257)).unwrap_err(),
            DeviceTokenError::TooLong
        );
        for raw in ["con espacio", "salto\r\nde linea", "ñandú"] {
            assert_eq!(
                DeviceToken::new(raw.to_owned()).unwrap_err(),
                DeviceTokenError::InvalidCharacters
            );
        }
    }

    #[test]
    fn el_debug_no_muestra_el_token() {
        let token = DeviceToken::new("secreto-que-no-sale".to_owned()).unwrap();

        assert!(!format!("{token:?}").contains("secreto"));
    }
}
