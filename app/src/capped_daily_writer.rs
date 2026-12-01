//! Tope de bytes por día para los logs: `tracing-appender` rota por día pero no por tamaño.

use std::io::{self, Write};
use std::time::{SystemTime, UNIX_EPOCH};

/// Segundos de un día (la rotación de `tracing-appender` es por día UTC, igual que esto).
const SECONDS_PER_DAY: u64 = 86_400;

/// Línea que se escribe una vez cuando se llega al tope del día.
const CAP_REACHED: &[u8] = b"-- tope diario de logs alcanzado: se descarta el resto del dia --\n";

/// Escritor que deja pasar hasta `cap` bytes por día y descarta el resto.
pub struct CappedDailyWriter<W> {
    inner: W,
    cap: u64,
    today: fn() -> u64,
    day: u64,
    written: u64,
    cap_reported: bool,
}

impl<W: Write> CappedDailyWriter<W> {
    /// Envuelve `inner` con un tope de `cap` bytes por día UTC.
    pub fn new(inner: W, cap: u64) -> Self {
        Self::with_day_source(inner, cap, utc_day)
    }

    fn with_day_source(inner: W, cap: u64, today: fn() -> u64) -> Self {
        Self {
            inner,
            cap,
            today,
            day: today(),
            written: 0,
            cap_reported: false,
        }
    }

    fn roll_day(&mut self) {
        let today = (self.today)();
        if today != self.day {
            self.day = today;
            self.written = 0;
            self.cap_reported = false;
        }
    }

    fn report_cap(&mut self) -> io::Result<()> {
        if self.cap_reported {
            return Ok(());
        }
        self.cap_reported = true;
        self.inner.write_all(CAP_REACHED)
    }
}

impl<W: Write> Write for CappedDailyWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.roll_day();
        let length = u64::try_from(buf.len()).unwrap_or(u64::MAX);
        let after = self.written.saturating_add(length);
        if after > self.cap {
            self.report_cap()?;
            return Ok(buf.len());
        }
        self.written = after;
        self.inner.write_all(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn utc_day() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            since.as_secs().checked_div(SECONDS_PER_DAY).unwrap_or(0)
        })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::{CAP_REACHED, CappedDailyWriter};

    fn day_one() -> u64 {
        1
    }

    #[test]
    fn deja_pasar_hasta_el_tope_y_avisa_una_vez() {
        let mut writer = CappedDailyWriter::with_day_source(Vec::new(), 10, day_one);

        writer.write_all(b"12345").unwrap();
        writer.write_all(b"67890").unwrap();
        writer.write_all(b"x").unwrap();
        writer.write_all(b"y").unwrap();

        let mut expected = b"1234567890".to_vec();
        expected.extend_from_slice(CAP_REACHED);
        assert_eq!(writer.inner, expected);
    }

    #[test]
    fn el_tope_vuelve_a_cero_al_cambiar_el_dia() {
        let mut writer = CappedDailyWriter::with_day_source(Vec::new(), 3, day_one);
        writer.write_all(b"abc").unwrap();
        writer.day = 0;

        writer.write_all(b"def").unwrap();

        assert_eq!(writer.inner, b"abcdef");
    }
}
