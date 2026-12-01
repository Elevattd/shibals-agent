//! El `Authorization: Basic` del LCU, armado sin dejar copias de la clave en memoria.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hyper::header::HeaderValue;
use secrecy::{ExposeSecret, SecretString};
use zeroize::Zeroizing;

use crate::error::LcuAdapterError;

/// Usuario fijo del LCU.
const LCU_USER: &str = "riot";

/// `Basic base64("riot:<clave>")`, marcado como sensible (no se imprime).
///
/// Los textos intermedios se borran de la memoria al soltarlos. El `HeaderValue` en sí no se
/// puede borrar (es de `hyper`): vive lo que dura la sesión con el LCU, que es local y cambia
/// la clave en cada apertura del cliente.
pub fn basic_authorization(password: &SecretString) -> Result<HeaderValue, LcuAdapterError> {
    let mut plain = Zeroizing::new(String::with_capacity(64));
    plain.push_str(LCU_USER);
    plain.push(':');
    plain.push_str(password.expose_secret());
    let mut value = Zeroizing::new(String::from("Basic "));
    STANDARD.encode_string(plain.as_bytes(), &mut value);
    let mut header =
        HeaderValue::from_str(value.as_str()).map_err(|_| LcuAdapterError::InvalidHeader)?;
    header.set_sensitive(true);
    Ok(header)
}

#[cfg(test)]
mod tests {
    use secrecy::SecretString;

    use super::basic_authorization;

    #[test]
    fn arma_el_basic_con_el_usuario_riot() {
        let header = basic_authorization(&SecretString::from("abc".to_owned())).unwrap();

        assert_eq!(header.to_str().unwrap(), "Basic cmlvdDphYmM=");
        assert!(header.is_sensitive());
    }
}
