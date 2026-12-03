//! Vigia da placa de som: percebe quando a placa some ou para de mandar audio (cabo solto,
//! mesa reiniciando) e diz quando tentar abrir de novo. Sem audio aqui: so a decisao.
use std::time::{Duration, Instant};

/// Sem nenhuma chamada da placa por este tempo, a placa caiu.
pub const STALL: Duration = Duration::from_secs(2);
/// Tempo que a placa tem para comecar a tocar depois de aberta (o ASIO pode demorar).
pub const START_GRACE: Duration = Duration::from_secs(5);
/// Intervalo entre tentativas de abrir a placa quando ela nao esta la.
pub const RETRY_EVERY: Duration = Duration::from_secs(3);

/// Acompanha o contador de chamadas da placa (entrada + saida).
pub struct CardWatch {
    count: u64,
    changed: Instant,
    started: Instant,
    seen_audio: bool,
}

impl CardWatch {
    /// Placa acabou de abrir; `count` e o contador agora.
    pub fn new(count: u64, now: Instant) -> Self {
        Self { count, changed: now, started: now, seen_audio: false }
    }

    /// `count`: chamadas da placa ate agora; `gone`: o sistema avisou que a placa sumiu.
    /// Devolve true quando a placa caiu.
    pub fn lost(&mut self, count: u64, gone: bool, now: Instant) -> bool {
        if gone {
            return true;
        }
        if count != self.count {
            self.count = count;
            self.changed = now;
            self.seen_audio = true;
            return false;
        }
        let limit = if self.seen_audio { STALL } else { START_GRACE.max(STALL) };
        let since = if self.seen_audio { self.changed } else { self.started };
        now.duration_since(since) > limit
    }
}

/// Quando tentar de novo (a primeira tentativa e na hora).
pub struct Retry {
    next: Option<Instant>,
}

impl Retry {
    pub fn new() -> Self {
        Self { next: None }
    }

    /// true = tentar agora (e marca a proxima para daqui a `RETRY_EVERY`).
    pub fn due(&mut self, now: Instant) -> bool {
        if self.next.is_some_and(|t| now < t) {
            return false;
        }
        self.next = Some(now + RETRY_EVERY);
        true
    }
}

impl Default for Retry {
    fn default() -> Self {
        Self::new()
    }
}

/// O erro ao abrir pode passar sozinho (placa desligada, ainda ligando)? Os que dependem de o
/// usuario escolher outra coisa (nenhuma placa escolhida, o driver deste programa) nao.
pub fn worth_retrying(device: &str, own_drivers: &[&str]) -> bool {
    let d = device.trim();
    !d.is_empty() && !own_drivers.iter().any(|o| o.eq_ignore_ascii_case(d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_audio_is_fine_and_a_stall_is_a_loss() {
        let t0 = Instant::now();
        let mut w = CardWatch::new(0, t0);
        for i in 1..=50u64 {
            assert!(!w.lost(i * 10, false, t0 + Duration::from_millis(i * 250)), "tocando");
        }
        let last = t0 + Duration::from_millis(50 * 250);
        assert!(!w.lost(500, false, last + Duration::from_millis(1900)), "parou ha menos de 2 s");
        assert!(w.lost(500, false, last + Duration::from_millis(2100)), "parou ha mais de 2 s");
    }

    #[test]
    fn slow_start_gets_grace_and_system_notice_is_immediate() {
        let t0 = Instant::now();
        let mut w = CardWatch::new(7, t0);
        assert!(!w.lost(7, false, t0 + Duration::from_secs(4)), "ASIO ainda comecando");
        assert!(w.lost(7, false, t0 + Duration::from_secs(6)), "nunca tocou");
        let mut w = CardWatch::new(0, t0);
        assert!(w.lost(3, true, t0 + Duration::from_millis(10)), "o sistema avisou que sumiu");
    }

    #[test]
    fn retry_every_few_seconds() {
        let t0 = Instant::now();
        let mut r = Retry::new();
        assert!(r.due(t0), "primeira tentativa na hora");
        assert!(!r.due(t0 + Duration::from_secs(1)));
        assert!(r.due(t0 + RETRY_EVERY));
        assert!(!r.due(t0 + RETRY_EVERY + Duration::from_secs(2)));
    }

    #[test]
    fn what_is_worth_retrying() {
        let own = ["AoIP Bridge ASIO", "AoIP Bridge"];
        assert!(worth_retrying("Soundcraft USB Ui24r Asio", &own));
        assert!(!worth_retrying("", &own), "nenhuma placa escolhida");
        assert!(!worth_retrying("aoip bridge asio", &own), "driver deste programa");
    }
}
