//! Sereno — o bouncer XMPP do Xampu.
//!
//! Esqueleto do Dia Zero (ticket #1): o binário existe e se apresenta.
//! A sessão XMPP, o OMEMO e a API entram nos tickets de implementação.

fn main() {
    println!(
        "sereno {} — o vigia noturno que segura a sessão",
        env!("CARGO_PKG_VERSION")
    );
}
