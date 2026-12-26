//! Helpers compartilhados das suítes do store: diretórios
//! temporários com as permissões que o boot exige, carimbos fixos e
//! material determinístico.

#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use sereno::store::Store;
use sereno::store::tipos::*;

pub const T0: &str = "2026-12-01T10:00:00Z";
pub const T1: &str = "2026-12-01T10:01:00Z";
pub const T2: &str = "2026-12-01T10:02:00Z";
pub const T3: &str = "2026-12-26T12:00:00Z";

static CONTADOR: AtomicU32 = AtomicU32::new(0);

/// Caminho de um store temporário novo, num diretório que ainda não
/// existe (o `Store::abrir` cria o diretório de dados com 0700).
pub fn caminho_store(rotulo: &str) -> PathBuf {
    let n = CONTADOR.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir()
        .join(format!("sereno-teste-{}-{n}-{rotulo}", std::process::id()))
        .join("dados")
        .join("store.sqlite")
}

/// Abre um store temporário já com uma conta criada; devolve o
/// store e o `conta_id`.
pub fn store_com_conta(rotulo: &str) -> (Store, i64) {
    abrir_com_conta(&caminho_store(rotulo))
}

/// Como `store_com_conta`, num caminho dado pelo teste (pra
/// reabrir o mesmo arquivo depois).
pub fn abrir_com_conta(caminho: &std::path::Path) -> (Store, i64) {
    let mut store = Store::abrir(caminho).expect("abrir store de teste");
    let conta = store
        .criar_conta("dona@exemplo.org", None, T0)
        .expect("criar conta");
    (store, conta)
}

/// Bytes determinísticos derivados de uma semente (material falso
/// de teste, no formato dos bytes reais).
pub fn bytes(semente: u8, n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| semente.wrapping_mul(31).wrapping_add(i as u8))
        .collect()
}

/// Identidade determinística de um perfil.
pub fn identidade(conta_id: i64, perfil: Perfil) -> Identidade {
    let algoritmo = match perfil {
        Perfil::Legado => Algoritmo::X25519,
        Perfil::Omemo2 => Algoritmo::Ed25519,
    };
    Identidade {
        conta_id,
        device_id: 424242,
        perfil,
        algoritmo,
        segredo: bytes(1, 32),
        publica: bytes(2, 32),
        criada_em: T0.to_string(),
    }
}

/// Signed prekey determinística.
pub fn signed_prekey(conta_id: i64, spk_id: i64) -> SignedPrekey {
    SignedPrekey {
        spk_id,
        conta_id,
        segredo: bytes(3, 32),
        publica: bytes(4, 32),
        assinatura: bytes(5, 64),
        criada_em: T0.to_string(),
        aposentada_em: None,
    }
}

/// Prekey de uso único determinística.
pub fn prekey(conta_id: i64, prekey_id: i64) -> OneTimePrekey {
    OneTimePrekey {
        conta_id,
        prekey_id,
        segredo: bytes(10 + prekey_id as u8, 32),
        publica: bytes(20 + prekey_id as u8, 32),
        criada_em: T0.to_string(),
        consumida_em: None,
    }
}

/// Store populado com identidade, spk 7 vigente e prekeys 1..=5 —
/// a base dos testes de sessão e de garantia.
pub fn store_populado(rotulo: &str, perfil: Perfil) -> (Store, i64) {
    let (mut store, conta) = store_com_conta(rotulo);
    store
        .registrar_identidade(&identidade(conta, perfil))
        .expect("registrar identidade");
    store
        .registrar_signed_prekey(&signed_prekey(conta, 7))
        .expect("registrar spk");
    let prekeys: Vec<OneTimePrekey> = (1..=5).map(|id| prekey(conta, id)).collect();
    store
        .registrar_prekeys(&prekeys)
        .expect("registrar prekeys");
    (store, conta)
}

/// Os bytes canônicos de um bundle a partir do material público —
/// a "montagem" que os testes usam no lugar do módulo OMEMO:
/// ordem fixa, campos com comprimento prefixado.
pub fn montar_bundle(material: &MaterialBundle) -> Vec<u8> {
    let mut b = Vec::new();
    let mut campo = |bytes: &[u8]| {
        b.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
        b.extend_from_slice(bytes);
    };
    campo(&material.device_id.to_be_bytes());
    campo(material.perfil.codigo().as_bytes());
    campo(&material.identidade_publica);
    campo(&material.spk_id.to_be_bytes());
    campo(&material.spk_publica);
    campo(&material.spk_assinatura);
    for (id, publica) in &material.prekeys_publicas {
        campo(&id.to_be_bytes());
        campo(publica);
    }
    b
}

/// Um "hash" hex determinístico pros testes de bundle (o store só
/// compara igualdade; o SHA-256 de verdade é do módulo OMEMO).
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Prepara uma cópia gravável de um fixture versionado, com as
/// permissões que o boot exige (dir 0700, arquivo 0600).
pub fn copia_do_fixture(versao: u32) -> PathBuf {
    let origem = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("store-v{versao}.sqlite"));
    assert!(
        origem.exists(),
        "fixture v{versao} não gerado: {}",
        origem.display()
    );
    let destino = caminho_store(&format!("fixture-v{versao}"));
    let dir = destino.parent().unwrap();
    fs::create_dir_all(dir).unwrap();
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
    fs::copy(&origem, &destino).unwrap();
    fs::set_permissions(&destino, fs::Permissions::from_mode(0o600)).unwrap();
    destino
}
