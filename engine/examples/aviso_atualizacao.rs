//! Mostra o aviso de versao nova na tela (para conferir o texto e os botoes).
fn main() {
    let sim = aoip_engine::update::ask_to_update("9.9.9", aoip_core::VERSION);
    println!("escolheu atualizar: {sim}");
}
