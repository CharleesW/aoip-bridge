//! Ponte entre uma placa de audio (ASIO no Windows, CoreAudio no macOS) e a rede AES67,
//! controlada por um painel no navegador (http://127.0.0.1:8787).
//!
//!   entradas da placa -> matriz TX -> fluxos AES67 (visiveis no Dante Controller)
//!   fluxos AES67 da rede -> matriz RX -> saidas da placa
//!
//! A parte de rede fica no crate `aoip-engine`; aqui fica so a placa (cpal).
use aoip_core::state::{Shared, SYSTEM_OUTPUT};
use aoip_core::{ui, RATE};
use aoip_engine::{mesa, open_browser, refresh_ifaces, refresh_status, report, report_stats, resolve_iface, selftest, start_network, Network, Res};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;

/// Os drivers virtuais deste mesmo projeto: eles ja sao a ponte com a rede, entao nao entra
/// na lista de placas (abri-lo aqui so colocaria um segundo remetente no fluxo dele).
const OWN_DRIVERS: [&str; 2] = ["AoIP Bridge ASIO", "AoIP Bridge"]; // Windows, macOS

/// Chamadas da placa (entrada + saida) e aviso do sistema de que ela sumiu: o vigia
/// (`aoip_core::card`) usa para perceber cabo solto ou mesa reiniciando.
static CALLS: AtomicU64 = AtomicU64::new(0);
static GONE: AtomicBool = AtomicBool::new(false);

fn stream_error(what: &str, e: cpal::StreamError) {
    eprintln!("erro na {what} de audio: {e}");
    if matches!(e, cpal::StreamError::DeviceNotAvailable) {
        GONE.store(true, Relaxed);
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A Mesa usa ASIO no Windows (baixa latencia, todos os canais da mesa). O Monitor toca nas
/// saidas normais do Windows (WASAPI: caixas, fone, HDMI), que e o que se escolhe para ouvir.
fn audio_host(monitor: bool) -> cpal::Host {
    #[cfg(windows)]
    if !monitor {
        if let Ok(h) = cpal::host_from_id(cpal::HostId::Asio) {
            return h;
        }
    }
    let _ = monitor;
    cpal::default_host()
}

/// Nome da saida padrao do sistema agora ("" = nenhuma).
fn default_output_name(host: &cpal::Host) -> String {
    host.default_output_device().and_then(|d| d.name().ok()).unwrap_or_default()
}

fn list_devices(host: &cpal::Host) -> Vec<(String, usize, usize)> {
    let Ok(devices) = host.devices() else { return vec![] };
    let mut out: Vec<(String, usize, usize)> = Vec::new();
    if aoip_engine::monitor_mode() {
        if let Some(d) = host.default_output_device() {
            let outs = d.default_output_config().map(|c| c.channels() as usize).unwrap_or(2);
            out.push((SYSTEM_OUTPUT.to_string(), 0, outs));
        }
    }
    for d in devices {
        let Ok(name) = d.name() else { continue };
        if OWN_DRIVERS.contains(&name.as_str()) {
            continue;
        }
        let ins = d.default_input_config().map(|c| c.channels() as usize).unwrap_or(0);
        let outs = d.default_output_config().map(|c| c.channels() as usize).unwrap_or(0);
        match out.iter_mut().find(|x| x.0 == name) {
            Some(x) => {
                x.1 = x.1.max(ins);
                x.2 = x.2.max(outs);
            }
            None => out.push((name, ins, outs)),
        }
    }
    out
}

fn find_device(host: &cpal::Host, name: &str, input: bool) -> Option<cpal::Device> {
    if name == SYSTEM_OUTPUT {
        return if input { None } else { host.default_output_device() };
    }
    let usable = |d: &cpal::Device| if input { d.default_input_config().is_ok() } else { d.default_output_config().is_ok() };
    find_by_name(|| host.devices().ok(), |d| d.name().ok(), usable, name)
}

/// Procura um aparelho pelo nome: primeiro o nome exato, depois um nome que contenha o pedido.
///
/// No ASIO so um driver fica carregado por vez, e cada item da lista carrega o seu driver.
/// Por isso os itens sao testados um de cada vez e o que nao serve e solto antes de abrir o
/// proximo. (Guardar todos numa lista deixava preso o primeiro driver do computador, por
/// exemplo o "AoIP Bridge ASIO", e a placa de verdade nao abria: "placa nao encontrada".)
fn find_by_name<D, I: Iterator<Item = D>>(
    open: impl Fn() -> Option<I>,
    name_of: impl Fn(&D) -> Option<String>,
    usable: impl Fn(&D) -> bool,
    want: &str,
) -> Option<D> {
    let lower = want.to_lowercase();
    let pick = |hit: &dyn Fn(&str) -> bool| {
        for d in open()? {
            let Some(n) = name_of(&d) else { continue };
            if OWN_DRIVERS.contains(&n.as_str()) {
                continue;
            }
            if hit(&n) && usable(&d) {
                return Some(d);
            }
        }
        None
    };
    pick(&|n| n == want).or_else(|| pick(&|n| n.to_lowercase().contains(&lower)))
}

/// Escolhe como abrir a placa. `want` = taxa pedida; a primeira que a placa aceitar vale.
/// Entre as opcoes da placa naquela taxa, fica a de mais canais (e, no empate, o mesmo
/// formato de amostra que a placa usa por padrao).
fn pick_config(dev: &cpal::Device, input: bool, want: &[u32]) -> Res<cpal::SupportedStreamConfig> {
    let default = if input { dev.default_input_config()? } else { dev.default_output_config()? };
    let ranges: Vec<cpal::SupportedStreamConfigRange> =
        if input { dev.supported_input_configs()?.collect() } else { dev.supported_output_configs()?.collect() };
    for &rate in want {
        if rate == default.sample_rate().0 {
            return Ok(default); // ja esta nessa taxa
        }
        let best = ranges.iter()
            .filter(|r| r.min_sample_rate().0 <= rate && rate <= r.max_sample_rate().0)
            .max_by_key(|r| (r.channels(), r.sample_format() == default.sample_format()));
        if let Some(r) = best {
            return Ok(r.clone().with_sample_rate(cpal::SampleRate(rate)));
        }
    }
    let mut rates: Vec<u32> = [44_100, 48_000, 88_200, 96_000].into_iter()
        .filter(|&x| ranges.iter().any(|r| r.min_sample_rate().0 <= x && x <= r.max_sample_rate().0))
        .collect();
    rates.dedup();
    let list = rates.iter().map(|r| r.to_string()).collect::<Vec<_>>().join(", ");
    Err(format!(
        "A placa nao aceita {} Hz na {}. Taxas aceitas: {}. Escolha outra em Configuracao > Taxa de amostragem da placa.",
        want.first().copied().unwrap_or(0), if input { "entrada" } else { "saida" }, if list.is_empty() { "desconhecidas".into() } else { list }
    ).into())
}

fn input_stream<T>(dev: &cpal::Device, cfg: &cpal::StreamConfig, mut f: impl FnMut(&[f32]) + Send + 'static) -> Res<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let mut buf: Vec<f32> = Vec::new();
    Ok(dev.build_input_stream(
        cfg,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            CALLS.fetch_add(1, Relaxed);
            buf.clear();
            buf.extend(data.iter().map(|s| f32::from_sample_(*s)));
            f(&buf);
        },
        |e| stream_error("entrada", e),
        None,
    )?)
}

fn output_stream<T>(dev: &cpal::Device, cfg: &cpal::StreamConfig, mut f: impl FnMut(&mut [f32]) + Send + 'static) -> Res<cpal::Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let mut buf: Vec<f32> = Vec::new();
    Ok(dev.build_output_stream(
        cfg,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            CALLS.fetch_add(1, Relaxed);
            buf.resize(data.len(), 0.0);
            f(&mut buf);
            for (d, s) in data.iter_mut().zip(&buf) {
                *d = T::from_sample_(*s);
            }
        },
        |e| stream_error("saida", e),
        None,
    )?)
}

struct Engine {
    _input: Option<cpal::Stream>,
    _output: Option<cpal::Stream>,
    network: Network,
}

fn start_engine(shared: &Arc<Shared>, host: &cpal::Host) -> Res<Engine> {
    let cfg = shared.config.lock().unwrap().clone();
    if cfg.device.is_empty() {
        return Err("".into()); // primeira execucao: o painel pede a configuracao
    }
    if let Some(own) = OWN_DRIVERS.iter().find(|d| d.eq_ignore_ascii_case(cfg.device.trim())) {
        return Err(format!("\"{own}\" e o driver virtual deste mesmo programa e nao pode ser usado como placa aqui. Escolha a placa de som de verdade em Configuracao, ou feche este programa e use o driver direto no REAPER.").into());
    }
    let iface = resolve_iface(shared, &cfg)?;

    // Placa so de entrada (ex.: NDI Audio, microfone) so envia; so de saida so recebe. O
    // Monitor so toca: nem abre a entrada (assim o Mac nem pede o microfone).
    let in_dev = if aoip_engine::monitor_mode() { None } else { find_device(host, &cfg.device, true) };
    // A mesma placa aberta UMA vez para entrada e saida. No ASIO o driver so tem um conjunto
    // de buffers: abrir a saida num segundo "aparelho" refazia os buffers e a entrada ficava
    // lendo os antigos, muda (a Ui24R chegava em silencio na rede, mas tocava pela saida).
    let out_dev = match &in_dev {
        Some(d) if d.default_output_config().is_ok() => Some(d.clone()),
        _ => find_device(host, &cfg.device, false),
    };
    if cfg.device == SYSTEM_OUTPUT {
        let now = default_output_name(host);
        if OWN_DRIVERS.iter().any(|o| o.eq_ignore_ascii_case(&now)) {
            return Err(format!("A saida padrao do sistema agora e \"{now}\", a placa virtual deste programa: o som voltaria para a rede. Escolha as caixas ou o fone na lista, ou mude a saida padrao do sistema.").into());
        }
    }
    if in_dev.is_none() && out_dev.is_none() {
        return Err(format!("A placa \"{}\" nao foi encontrada. Confira se esta ligada e escolha de novo em Configuracao.", cfg.device).into());
    }
    // Taxa da placa: a escolhida em Configuracao; no automatico, 48000 Hz se a placa aceitar
    // e, senao, a taxa em que ela ja esta. A rede e sempre 48000 Hz: quando a placa fica em
    // outra taxa, as filas convertem.
    let current = match (&in_dev, &out_dev) {
        (Some(d), _) => d.default_input_config()?.sample_rate().0,
        (None, Some(d)) => d.default_output_config()?.sample_rate().0,
        (None, None) => RATE,
    };
    let want: Vec<u32> = if cfg.rate != 0 { vec![cfg.rate] } else { vec![RATE, current] };
    let in_def = in_dev.as_ref().map(|d| pick_config(d, true, &want)).transpose()?;
    let dev_rate = in_def.as_ref().map(|c| c.sample_rate().0);
    let out_want = dev_rate.map_or(want.clone(), |r| vec![r]); // a saida segue a entrada
    let out_def = out_dev.as_ref().map(|d| pick_config(d, false, &out_want)).transpose()?;
    let dev_rate = dev_rate.or(out_def.as_ref().map(|c| c.sample_rate().0)).unwrap_or(RATE);
    let dev_ins = in_def.as_ref().map_or(0, |c| c.channels() as usize);
    let dev_outs = out_def.as_ref().map_or(0, |c| c.channels() as usize);
    let (network, capture, playback) = start_network(shared, &cfg, iface, dev_ins, dev_outs, dev_rate, 0)?;

    use cpal::SampleFormat::{F32, I16, I32};
    let input = match (&in_dev, &in_def) {
        (Some(dev), Some(def)) => {
            let c = def.config();
            Some(match def.sample_format() {
                F32 => input_stream::<f32>(dev, &c, capture)?,
                I32 => input_stream::<i32>(dev, &c, capture)?,
                I16 => input_stream::<i16>(dev, &c, capture)?,
                other => return Err(format!("formato de entrada nao suportado: {other}").into()),
            })
        }
        _ => None,
    };
    let output = match (&out_dev, &out_def) {
        (Some(dev), Some(def)) => {
            let c = def.config();
            Some(match def.sample_format() {
                F32 => output_stream::<f32>(dev, &c, playback)?,
                I32 => output_stream::<i32>(dev, &c, playback)?,
                I16 => output_stream::<i16>(dev, &c, playback)?,
                other => return Err(format!("formato de saida nao suportado: {other}").into()),
            })
        }
        _ => None,
    };
    if let Some(s) = &input {
        s.play()?;
    }
    if let Some(s) = &output {
        s.play()?;
    }
    let in_dev = in_dev.or(out_dev);

    let mut st = shared.status.lock().unwrap();
    st.running = true;
    st.device = in_dev.and_then(|d| d.name().ok()).unwrap_or_default();
    (st.ins, st.outs, st.net_tx, st.rate) = (dev_ins, dev_outs, network.net_tx, dev_rate);
    drop(st);
    Ok(Engine { _input: input, _output: output, network })
}

fn main() {
    aoip_engine::high_priority_process();
    let args: Vec<String> = std::env::args().collect();
    let no_browser = args.iter().any(|a| a == "--no-browser");
    let port: u16 = args.iter().position(|a| a == "--port").and_then(|i| args.get(i + 1)?.parse().ok()).unwrap_or(8787);
    let url = format!("http://127.0.0.1:{port}");
    let monitor = args.iter().any(|a| a == "--monitor");
    // Aberto a mao: mostra a janela unica (a placa virtual passa a cuidar deste programa). Sem
    // a placa virtual, ou em teste, o painel proprio no navegador.
    let show = || {
        if port == mesa::MESA_PORT && !monitor && !selftest() && mesa::adopt(mesa::APP_PORT) {
            mesa::open_window(&mesa::app_url(mesa::APP_PORT));
        } else {
            open_browser(&url);
        }
    };

    // Depois de um reinicio a porta pode levar um instante para liberar.
    let listener = (0..25).find_map(|_| {
        TcpListener::bind(("127.0.0.1", port)).ok().or_else(|| {
            std::thread::sleep(Duration::from_millis(200));
            None
        })
    });
    let Some(listener) = listener else {
        // Ja esta aberto: so mostra o painel (a nao ser que outro programa o tenha aberto).
        if !no_browser {
            show();
        }
        return;
    };

    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
    if monitor {
        aoip_engine::set_monitor_mode();
    }
    let conf = if monitor { ".aoip-monitor.conf" } else { ".aoip-bridge.conf" };
    let shared = Arc::new(Shared::load(std::path::Path::new(&home).join(conf)));
    let host = audio_host(monitor);
    *shared.devices.lock().unwrap() = list_devices(&host);
    refresh_ifaces(&shared);
    if let Some(ip) = aoip_engine::net::guess_iface() {
        shared.status.lock().unwrap().iface = ip.to_string();
    }
    shared.status.lock().unwrap().auto_name = aoip_core::state::auto_name(&aoip_engine::net::computer_name(), "");
    ui::serve(shared.clone(), listener);
    aoip_engine::update::spawn(shared.clone(), aoip_engine::update::Program::Bridge);
    println!("painel: {url}");
    if selftest() {
        report(&format!("AUTOTESTE ({}): tom de teste e relogio local; nada sai para a rede.", std::env::consts::OS));
    }
    if !no_browser {
        show();
    }

    // Se a mesa caiu antes (o processo anterior reiniciou por isso), guarda a hora.
    let lost_at = args.iter().position(|a| a == "--placa-caiu").and_then(|i| args.get(i + 1)?.parse::<u64>().ok()).unwrap_or(0);
    shared.status.lock().unwrap().card_lost_at = lost_at;
    shared.status.lock().unwrap().mode = if monitor { "monitor" } else { "mesa" }.into();

    // A placa pode nao estar la ao abrir (a mesa ainda ligando): tenta de novo a cada 3 s.
    // Se ela cair depois (cabo solto, mesa reiniciando), este programa reabre do zero e volta
    // a esperar por ela; quando ela volta, a rede retoma sozinha com as mesmas rotas.
    let mut engine: Option<Engine> = None;
    let mut watch: Option<aoip_core::card::CardWatch> = None;
    let mut retry = aoip_core::card::Retry::new();
    let mut tries = 0u32;
    let mut ticks = 0u32;
    loop {
        if engine.is_none() && retry.due(std::time::Instant::now()) {
            let device = shared.config.lock().unwrap().device.clone();
            let first = tries == 0;
            if first || aoip_core::card::worth_retrying(&device, &OWN_DRIVERS) {
                tries += 1;
                if !first {
                    *shared.devices.lock().unwrap() = list_devices(&host);
                }
                GONE.store(false, Relaxed);
                match start_engine(&shared, &host) {
                    Ok(e) => {
                        engine = Some(e);
                        watch = Some(aoip_core::card::CardWatch::new(CALLS.load(Relaxed), std::time::Instant::now()));
                        let mut st = shared.status.lock().unwrap();
                        st.error.clear();
                        if st.card_lost_at != 0 {
                            st.card_back_at = unix_now();
                        }
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        let again = aoip_core::card::worth_retrying(&device, &OWN_DRIVERS) && !msg.is_empty();
                        shared.status.lock().unwrap().error = if again {
                            format!("{msg} Tentando de novo a cada 3 segundos: quando a placa voltar, o som volta sozinho.")
                        } else {
                            msg
                        };
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(250));
        ticks += 1;
        if selftest() && ticks % 20 == 0 {
            match &engine {
                Some(e) => report_stats(&shared, &e.network),
                None => {
                    let err = shared.status.lock().unwrap().error.clone();
                    report(&format!("autoteste: motor parado. {}", if err.is_empty() { "Escolha a placa no painel e clique em Salvar e iniciar." } else { err.as_str() }));
                }
            }
        }
        if shared.quit.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(300)); // deixa a resposta HTTP sair
            return;
        }
        // A placa caiu: solta tudo e reabre este programa do zero (no Windows o driver ASIO
        // da placa que sumiu nao volta a tocar no mesmo processo).
        let card_lost = watch.as_mut().is_some_and(|w| w.lost(CALLS.load(Relaxed), GONE.load(Relaxed), std::time::Instant::now()));
        if card_lost {
            let device = shared.config.lock().unwrap().device.clone();
            report(&format!("A placa \"{device}\" parou de responder. Reabrindo e esperando ela voltar..."));
            shared.status.lock().unwrap().error = format!("A placa \"{device}\" desconectou. Esperando ela voltar...");
            drop(engine.take());
            relaunch(&args, Some(unix_now()));
            return;
        }
        if shared.restart.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(300));
            relaunch(&args, None);
            return;
        }
        // "Saida padrao do sistema": se o sistema trocou de saida (fone ligado, HDMI), reabre
        // nela. Confere a cada ~2 s.
        if ticks % 8 == 0 && engine.is_some() && shared.config.lock().unwrap().device == SYSTEM_OUTPUT {
            let now = default_output_name(&host);
            let playing = shared.status.lock().unwrap().device.clone();
            if !now.is_empty() && now != playing {
                report(&format!("A saida padrao do sistema mudou para \"{now}\": reabrindo nela."));
                drop(engine.take());
                relaunch(&args, None);
                return;
            }
        }
        if let Some(e) = &engine {
            refresh_status(&shared, &e.network);
        } else {
            if shared.devices.lock().unwrap().is_empty() {
                *shared.devices.lock().unwrap() = list_devices(&host);
            }
            if ticks % 20 == 0 {
                refresh_ifaces(&shared);
            }
        }
    }
}

/// Abre este programa de novo com os mesmos argumentos (e a hora em que a placa caiu).
fn relaunch(args: &[String], lost_at: Option<u64>) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut keep: Vec<String> = Vec::new();
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        if a == "--placa-caiu" {
            it.next();
        } else if a != "--no-browser" {
            keep.push(a.clone());
        }
    }
    let mut c = std::process::Command::new(exe);
    c.arg("--no-browser").args(&keep);
    if let Some(t) = lost_at {
        c.args(["--placa-caiu", &t.to_string()]);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // sem janela preta
    }
    let _ = c.spawn();
}

#[cfg(test)]
mod tests {
    use super::find_by_name;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Imita o ASIO: so um driver carregado por vez; com outro carregado, o item e pulado
    /// (como o cpal faz quando o asio-sys recusa carregar um segundo driver).
    struct Fake {
        name: String,
        loaded: Rc<RefCell<Option<String>>>,
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            *self.loaded.borrow_mut() = None;
        }
    }

    /// Lista preguicosa, como o iterador do cpal: carrega cada driver ao avancar.
    fn drivers(names: &'static [&'static str]) -> impl Fn() -> Option<Box<dyn Iterator<Item = Fake>>> {
        let loaded = Rc::new(RefCell::new(None::<String>));
        move || {
            let l = loaded.clone();
            Some(Box::new(names.iter().filter_map(move |n| {
                let mut cur = l.borrow_mut();
                if cur.as_deref().is_some_and(|x| x != *n) {
                    return None;
                }
                *cur = Some(n.to_string());
                Some(Fake { name: n.to_string(), loaded: l.clone() })
            })))
        }
    }

    fn name(d: &Fake) -> Option<String> {
        Some(d.name.clone())
    }

    const PC_DA_IGREJA: &[&str] = &["AoIP Bridge ASIO", "ASIO4ALL v2", "Soundcraft USB Ui24r Asio"];

    #[test]
    fn finds_card_listed_after_other_asio_drivers() {
        let open = drivers(PC_DA_IGREJA);
        let input = find_by_name(&open, name, |_| true, "Soundcraft USB Ui24r Asio");
        assert_eq!(input.as_ref().map(|d| d.name.as_str()), Some("Soundcraft USB Ui24r Asio"));
        // Com a placa aberta para a entrada, abrir de novo para a saida devolve a mesma placa.
        let output = find_by_name(&open, name, |_| true, "Soundcraft USB Ui24r Asio");
        assert_eq!(output.as_ref().map(|d| d.name.as_str()), Some("Soundcraft USB Ui24r Asio"));
    }

    #[test]
    fn old_way_of_keeping_every_driver_fails() {
        // O jeito antigo (guardar a lista inteira) so via o primeiro driver: e o erro da igreja.
        let all: Vec<Fake> = drivers(PC_DA_IGREJA)().unwrap().collect();
        assert_eq!(all.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["AoIP Bridge ASIO"]);
    }

    #[test]
    fn partial_name_own_driver_and_unusable() {
        let open = drivers(PC_DA_IGREJA);
        assert_eq!(find_by_name(&open, name, |_| true, "ui24r").map(|d| d.name.clone()).as_deref(), Some("Soundcraft USB Ui24r Asio"));
        assert!(find_by_name(&open, name, |_| true, "AoIP Bridge ASIO").is_none(), "o driver virtual nao serve de placa");
        assert!(find_by_name(&open, name, |_| false, "Soundcraft USB Ui24r Asio").is_none(), "placa sem entrada nao serve");
        assert!(find_by_name(&open, name, |_| true, "Behringer").is_none());
    }
}
