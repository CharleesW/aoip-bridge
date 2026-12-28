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

/// Vigia do proprio programa. O driver da placa pode travar dentro de uma chamada (abrir,
/// fechar, listar) e segurar o laco principal para sempre, com o painel ainda respondendo.
/// Quem confere e outra thread, uma vez por segundo. Conta as conferencias, e nao o relogio:
/// se o computador inteiro parar (ou dormir), a contagem para junto e nao ha alarme falso.
pub struct HangWatch {
    beat: u64,
    misses: u32,
}

impl HangWatch {
    pub fn new() -> Self {
        Self { beat: 0, misses: 0 }
    }

    /// `beat`: contador que o laco principal soma a cada volta; `limit`: conferencias
    /// seguidas sem mudar que ainda sao normais. Devolve true quando travou.
    pub fn stuck(&mut self, beat: u64, limit: u32) -> bool {
        if beat != self.beat {
            (self.beat, self.misses) = (beat, 0);
            return false;
        }
        self.misses += 1;
        self.misses > limit
    }
}

impl Default for HangWatch {
    fn default() -> Self {
        Self::new()
    }
}

/// Conferencias (segundos) sem resposta: abrir a placa e listar drivers pode demorar.
/// No Mac o sistema pode perguntar do microfone nessa hora, e a pessoa demora a responder.
pub const HANG_OPENING: u32 = if cfg!(windows) { 30 } else { 120 };
/// Com a placa ja aberta, ou fechando.
pub const HANG_RUNNING: u32 = 10;
/// Tocando firme por este tempo, a proxima queda conta como a primeira.
pub const STEADY: Duration = Duration::from_secs(60);

/// Espera antes de reabrir a placa depois de `drops` quedas seguidas. A primeira e na hora;
/// se ela abre e cai de novo, espera cada vez mais, para nao martelar um driver com defeito.
pub fn reopen_delay(drops: u32) -> Duration {
    Duration::from_secs(match drops {
        0 | 1 => 0,
        n => (3u64 << (n - 2).min(5)).min(60),
    })
}

/// A placa toca, mas so manda silencio absoluto (zeros)? Avisa uma vez quando comeca e uma
/// quando o sinal volta. So avisa: canais mudos na mesa tambem dao zeros, entao nao reinicia.
pub struct SilenceWatch {
    count: u64,
    changed: Option<Instant>,
    silent: bool,
}

/// Silencio absoluto por este tempo, depois de ja ter havido som, vira aviso.
pub const SILENCE: Duration = Duration::from_secs(10);

impl SilenceWatch {
    pub fn new(count: u64) -> Self {
        Self { count, changed: None, silent: false }
    }

    /// `count`: blocos da entrada com algum som ate agora. Some(true) = emudeceu agora;
    /// Some(false) = o som voltou agora.
    pub fn check(&mut self, count: u64, now: Instant) -> Option<bool> {
        if count != self.count {
            (self.count, self.changed) = (count, Some(now));
            return std::mem::replace(&mut self.silent, false).then_some(false);
        }
        if !self.silent && self.changed.is_some_and(|t| now.duration_since(t) > SILENCE) {
            self.silent = true;
            return Some(true);
        }
        None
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
    fn main_loop_hang() {
        let mut h = HangWatch::new();
        for b in 1..100 {
            assert!(!h.stuck(b, 3), "andando");
        }
        assert!(!h.stuck(99, 3) && !h.stuck(99, 3) && !h.stuck(99, 3), "demora normal");
        assert!(h.stuck(99, 3), "travou");
        assert!(!h.stuck(100, 3), "voltou a andar");
        assert!(!h.stuck(100, 3), "a contagem recomeca");
    }

    #[test]
    fn repeated_drops_wait_longer() {
        let d: Vec<u64> = (0..=9).map(|n| reopen_delay(n).as_secs()).collect();
        assert_eq!(d, [0, 0, 3, 6, 12, 24, 48, 60, 60, 60]);
        assert_eq!(reopen_delay(u32::MAX).as_secs(), 60);
    }

    #[test]
    fn silence_only_after_sound_and_once() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let mut w = SilenceWatch::new(0);
        assert_eq!(w.check(0, at(60)), None, "nunca teve som: nada a avisar");
        assert_eq!(w.check(5, at(61)), None);
        assert_eq!(w.check(5, at(70)), None);
        assert_eq!(w.check(5, at(72)), Some(true));
        assert_eq!(w.check(5, at(90)), None, "avisa uma vez so");
        assert_eq!(w.check(6, at(91)), Some(false));
        assert_eq!(w.check(7, at(92)), None);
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
