//! A mesa aparece no sistema mas nao abre: o programa tenta de novo a cada 3 s. Cada
//! tentativa que falha precisa desligar a rede que ligou, senao os envios se acumulam.
#![cfg(target_os = "linux")]
use aoip_core::state::{Config, Shared};
use std::sync::Arc;
use std::time::Duration;

fn threads() -> usize {
    std::fs::read_dir("/proc/self/task").unwrap().count()
}

#[test]
fn failed_attempts_do_not_pile_up() {
    std::env::set_var("AOIP_SELFTEST", "1"); // relogio local: envia sem precisar de PTP
    let shared = Arc::new(Shared::new(Config::default(), std::env::temp_dir().join("aoip-vazamento.conf")));
    let cfg = Config { device: "mesa".into(), ..Config::default() };
    let before = threads();
    for _ in 0..10 {
        let net = aoip_engine::start_network(&shared, &cfg, std::net::Ipv4Addr::LOCALHOST, 32, 32, 48_000, 0).unwrap();
        drop(net); // o que acontece quando a placa recusa abrir
    }
    std::thread::sleep(Duration::from_millis(2500));
    let sent = || shared.tx_diag.packets.load(std::sync::atomic::Ordering::Relaxed);
    let a = sent();
    std::thread::sleep(Duration::from_secs(1));
    let (extra, rate) = (threads() - before, sent() - a);
    println!("threads sobrando: {extra}; pacotes por segundo: {rate}");
    assert_eq!((extra, rate), (0, 0), "a rede das tentativas que falharam continua ligada");
}
