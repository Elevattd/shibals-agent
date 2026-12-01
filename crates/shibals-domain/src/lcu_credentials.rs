//! Credenciales del LCU: el puerto y la clave que el cliente escribe en su `lockfile`.

use secrecy::SecretString;
use thiserror::Error;

/// Tamaño máximo de un `lockfile` que se acepta leer. El real mide unos 60 bytes.
pub const MAX_LOCKFILE_BYTES: usize = 256;

/// Protocolo que tiene que traer el `lockfile` (el LCU solo habla HTTPS).
const EXPECTED_PROTOCOL: &str = "https";

/// Por qué un `lockfile` no se pudo interpretar.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum LockfileError {
    /// Es más largo que [`MAX_LOCKFILE_BYTES`].
    #[error("el lockfile es demasiado largo")]
    TooLong,
    /// No es UTF-8.
    #[error("el lockfile no es UTF-8")]
    NotUtf8,
    /// No tiene los cinco campos `nombre:pid:puerto:clave:protocolo`.
    #[error("el lockfile no tiene cinco campos")]
    WrongFieldCount,
    /// El PID no es un número válido.
    #[error("el PID del lockfile no es válido")]
    InvalidPid,
    /// El puerto no es un número entre 1 y 65535.
    #[error("el puerto del lockfile no es válido")]
    InvalidPort,
    /// La clave está vacía o tiene caracteres que el LCU nunca usa.
    #[error("la clave del lockfile no es válida")]
    InvalidPassword,
    /// El protocolo no es `https`.
    #[error("el lockfile no es de HTTPS")]
    UnsupportedProtocol,
}

/// Identifica una sesión del cliente sin tocar la clave: el mismo proceso en el mismo puerto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LcuSessionId {
    /// PID de `LeagueClient.exe`.
    pub pid: u32,
    /// Puerto local de la LCU API.
    pub port: u16,
}

/// Puerto y clave para hablar con el LCU. La clave es un secreto: no se imprime y se borra de la
/// memoria al soltarla.
#[derive(Debug)]
pub struct LcuCredentials {
    session: LcuSessionId,
    password: SecretString,
}

impl LcuCredentials {
    /// Interpreta el contenido del `lockfile` (`LeagueClient:<pid>:<puerto>:<clave>:https`).
    ///
    /// # Errors
    ///
    /// Devuelve un [`LockfileError`] si el contenido no tiene esa forma. Nunca entra en pánico,
    /// sea cual sea la entrada.
    pub fn parse_lockfile(raw: &[u8]) -> Result<Self, LockfileError> {
        if raw.len() > MAX_LOCKFILE_BYTES {
            return Err(LockfileError::TooLong);
        }
        let text = std::str::from_utf8(raw).map_err(|_| LockfileError::NotUtf8)?;
        let mut fields = text.trim_end().split(':');
        let (Some(_name), Some(pid), Some(port), Some(password), Some(protocol), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            return Err(LockfileError::WrongFieldCount);
        };
        let session = LcuSessionId {
            pid: parse_pid(pid)?,
            port: parse_port(port)?,
        };
        let password = parse_password(password)?;
        if protocol != EXPECTED_PROTOCOL {
            return Err(LockfileError::UnsupportedProtocol);
        }
        Ok(Self { session, password })
    }

    /// La sesión del cliente (PID y puerto), para saber si el `lockfile` cambió.
    #[must_use]
    pub const fn session(&self) -> LcuSessionId {
        self.session
    }

    /// Puerto local de la LCU API.
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.session.port
    }

    /// La clave del LCU. Solo la usa el adaptador para armar el `Authorization`.
    #[must_use]
    pub const fn password(&self) -> &SecretString {
        &self.password
    }
}

fn parse_pid(raw: &str) -> Result<u32, LockfileError> {
    raw.parse::<u32>().map_err(|_| LockfileError::InvalidPid)
}

fn parse_port(raw: &str) -> Result<u16, LockfileError> {
    match raw.parse::<u16>() {
        Ok(0) | Err(_) => Err(LockfileError::InvalidPort),
        Ok(port) => Ok(port),
    }
}

fn parse_password(raw: &str) -> Result<SecretString, LockfileError> {
    let valid = !raw.is_empty() && raw.bytes().all(is_password_byte);
    if !valid {
        return Err(LockfileError::InvalidPassword);
    }
    Ok(SecretString::from(raw.to_owned()))
}

/// Caracteres que usa el LCU en su clave (base64 "url-safe" sin relleno).
const fn is_password_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

#[cfg(test)]
mod tests {
    use super::{LcuCredentials, LcuSessionId, LockfileError};
    use proptest::prelude::*;
    use secrecy::ExposeSecret;

    /// Expone la clave solo para compararla, sin imprimirla.
    fn exposed(credentials: &LcuCredentials) -> &str {
        credentials.password.expose_secret()
    }

    const VALID: &[u8] = b"LeagueClient:12345:54321:Ab-c_D3fGh:https";

    #[test]
    fn lee_pid_puerto_y_clave_del_lockfile() {
        let credentials = LcuCredentials::parse_lockfile(VALID).unwrap();

        assert_eq!(
            credentials.session(),
            LcuSessionId {
                pid: 12345,
                port: 54321
            }
        );
        assert_eq!(credentials.port(), 54321);
        assert_eq!(exposed(&credentials), "Ab-c_D3fGh");
    }

    #[test]
    fn tolera_un_salto_de_linea_al_final() {
        let credentials = LcuCredentials::parse_lockfile(b"LeagueClient:1:2:abc:https\r\n");

        assert!(credentials.is_ok());
    }

    #[test]
    fn rechaza_un_lockfile_vacio() {
        let result = LcuCredentials::parse_lockfile(b"");

        assert_eq!(result.unwrap_err(), LockfileError::WrongFieldCount);
    }

    #[test]
    fn rechaza_campos_de_mas() {
        let result = LcuCredentials::parse_lockfile(b"LeagueClient:1:2:abc:https:extra");

        assert_eq!(result.unwrap_err(), LockfileError::WrongFieldCount);
    }

    #[test]
    fn rechaza_el_puerto_cero_y_los_que_no_entran_en_16_bits() {
        for raw in [
            &b"L:1:0:abc:https"[..],
            b"L:1:70000:abc:https",
            b"L:1:-1:abc:https",
        ] {
            assert_eq!(
                LcuCredentials::parse_lockfile(raw).unwrap_err(),
                LockfileError::InvalidPort
            );
        }
    }

    #[test]
    fn rechaza_un_pid_que_no_es_numero() {
        let result = LcuCredentials::parse_lockfile(b"L:abc:2:abc:https");

        assert_eq!(result.unwrap_err(), LockfileError::InvalidPid);
    }

    #[test]
    fn rechaza_una_clave_vacia_o_con_caracteres_raros() {
        for raw in [&b"L:1:2::https"[..], b"L:1:2:a b:https", b"L:1:2:a/b:https"] {
            assert_eq!(
                LcuCredentials::parse_lockfile(raw).unwrap_err(),
                LockfileError::InvalidPassword
            );
        }
    }

    #[test]
    fn rechaza_lo_que_no_es_https() {
        let result = LcuCredentials::parse_lockfile(b"L:1:2:abc:http");

        assert_eq!(result.unwrap_err(), LockfileError::UnsupportedProtocol);
    }

    #[test]
    fn rechaza_un_lockfile_gigante_sin_leerlo() {
        let huge = vec![b'a'; 4096];

        assert_eq!(
            LcuCredentials::parse_lockfile(&huge).unwrap_err(),
            LockfileError::TooLong
        );
    }

    #[test]
    fn rechaza_bytes_que_no_son_utf8() {
        let result = LcuCredentials::parse_lockfile(&[0xff, 0xfe, b':']);

        assert_eq!(result.unwrap_err(), LockfileError::NotUtf8);
    }

    #[test]
    fn el_debug_no_muestra_la_clave() {
        let credentials = LcuCredentials::parse_lockfile(VALID).unwrap();

        assert!(!format!("{credentials:?}").contains("Ab-c_D3fGh"));
    }

    proptest! {
        #[test]
        fn ningun_lockfile_al_azar_lo_hace_entrar_en_panico(raw in proptest::collection::vec(any::<u8>(), 0..512)) {
            let _ = LcuCredentials::parse_lockfile(&raw);
        }

        #[test]
        fn ningun_texto_con_dos_puntos_lo_hace_entrar_en_panico(raw in "[a-zA-Z0-9:_\\- ]{0,300}") {
            let _ = LcuCredentials::parse_lockfile(raw.as_bytes());
        }
    }
}
