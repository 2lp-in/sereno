//! Sereno — o bouncer XMPP do Cochicho.
//!
//! Por ora o binário exercita o boot do store (sereno#8): abre o
//! arquivo, confere permissões, aplica migrações pendentes e
//! reporta o estado. O serviço (transporte XMPP, OMEMO, API) entra
//! nos tickets seguintes e consome o mesmo boot.
//!
//! Uso: `sereno [--store <caminho>]` — o caminho também pode vir de
//! `SERENO_STORE`; o padrão é `sereno.sqlite` no diretório corrente
//! (em deploy, o diretório de dados do serviço — store.md §7.2).

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use sereno::store::tempo;
use sereno::store::Store;

fn main() {
    let caminho = caminho_do_store();
    match Store::abrir(&caminho) {
        Ok(store) => {
            let versao = store.versao_esquema().unwrap_or(0);
            let bundle = match store.bundle_hash_registrado() {
                Ok(Some(_)) => "publicado e registrado",
                _ => "ainda não publicado",
            };
            println!(
                "sereno {} — store pronto: {} (esquema v{versao}, bundle {bundle}) [{}]",
                env!("CARGO_PKG_VERSION"),
                caminho.display(),
                tempo::unix_para_iso(
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0)
                ),
            );
        }
        Err(e) => {
            eprintln!("sereno: o store não abriu [{}]: {e}", e.codigo());
            std::process::exit(1);
        }
    }
}

fn caminho_do_store() -> PathBuf {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--store" {
            if let Some(valor) = args.next() {
                return PathBuf::from(valor);
            }
        }
    }
    if let Ok(valor) = std::env::var("SERENO_STORE") {
        if !valor.is_empty() {
            return PathBuf::from(valor);
        }
    }
    PathBuf::from("sereno.sqlite")
}
