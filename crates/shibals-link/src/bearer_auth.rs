//! El `Authorization: Bearer` con un secreto, armado sin dejar copias en memoria.

use hyper::header::HeaderValue;
use zeroize::Zeroizing;

use crate::error::LinkAdapterError;

/// `Bearer <secreto>`, marcado como sensible (no se imprime).
///
/// El texto intermedio se borra de la memoria al soltarlo. El `HeaderValue` en sí no se puede
/// borrar (es de `hyper`): vive lo que dura el pedido o la conexión.
///
/// # Errors
///
/// [`LinkAdapterError::InvalidHeader`] si el secreto tiene caracteres que un encabezado no admite.
pub fn bearer_authorization(secret: &str) -> Result<HeaderValue, LinkAdapterError> {
    let mut value = Zeroizing::new(String::with_capacity(secret.len().saturating_add(7)));
    value.push_str("Bearer ");
    value.push_str(secret);
    let mut header =
        HeaderValue::from_str(value.as_str()).map_err(|_| LinkAdapterError::InvalidHeader)?;
    header.set_sensitive(true);
    Ok(header)
}

#[cfg(test)]
mod tests {
    use super::bearer_authorization;

    #[test]
    fn arma_el_bearer_y_lo_marca_como_sensible() {
        let header = bearer_authorization("abc").unwrap();

        assert_eq!(header.to_str().unwrap(), "Bearer abc");
        assert!(header.is_sensitive());
    }

    #[test]
    fn rechaza_un_secreto_con_saltos_de_linea() {
        assert!(bearer_authorization("abc\r\nX-Evil: 1").is_err());
    }
}
