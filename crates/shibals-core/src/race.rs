//! Esperar dos futuros a la vez sin `select!` de `tokio` (el core no depende de `tokio`).

use std::future::{Future, poll_fn};
use std::pin::pin;
use std::task::Poll;

/// Cuál de los dos futuros terminó primero.
#[derive(Debug, PartialEq, Eq)]
pub enum Either<A, B> {
    /// Terminó el primero.
    First(A),
    /// Terminó el segundo.
    Second(B),
}

/// Espera el primero que termine; si los dos están listos, gana el primero. El que pierde se
/// descarta: tiene que ser seguro cancelarlo (un stream, un canal o un timer).
pub async fn race<A: Future, B: Future>(first: A, second: B) -> Either<A::Output, B::Output> {
    let mut first = pin!(first);
    let mut second = pin!(second);
    poll_fn(|context| {
        if let Poll::Ready(output) = first.as_mut().poll(context) {
            return Poll::Ready(Either::First(output));
        }
        second.as_mut().poll(context).map(Either::Second)
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::future::{pending, ready};

    use super::{Either, race};

    #[tokio::test]
    async fn gana_el_que_esta_listo() {
        assert_eq!(race(pending::<u8>(), ready(2_u8)).await, Either::Second(2));
        assert_eq!(race(ready(1_u8), pending::<u8>()).await, Either::First(1));
    }

    #[tokio::test]
    async fn si_estan_los_dos_listos_gana_el_primero() {
        assert_eq!(race(ready(1_u8), ready(2_u8)).await, Either::First(1));
    }
}
