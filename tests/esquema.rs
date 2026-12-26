//! O esquema final conferido contra `docs/dev/store.md`, e as
//! recusas de boot: permissão exposta e migração adulterada.

#[path = "comum/mod.rs"]
mod comum;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use comum::*;
use rusqlite::Connection;
use sereno::store::{ErroStore, Store};

const TABELAS_ESPERADAS: &[&str] = &[
    "_migracoes",
    "confianca",
    "contas",
    "decifragem_eventos",
    "device_identidade",
    "dispositivos_remotos",
    "entrega",
    "leitura",
    "meta",
    "one_time_prekeys",
    "sessoes",
    "sessoes_cliente",
    "signed_prekeys",
];

#[test]
fn esquema_final_e_o_da_spec() {
    let caminho = caminho_store("esquema");
    let store = Store::abrir(&caminho).unwrap();
    assert_eq!(store.versao_esquema().unwrap(), 8);
    drop(store);

    let conn = Connection::open(&caminho).unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT name FROM sqlite_master
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .unwrap();
    let tabelas: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|t| t.unwrap())
        .collect();
    assert_eq!(tabelas, TABELAS_ESPERADAS);

    // Índices nomeados pela spec.
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'index'")
        .unwrap();
    let indices: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|t| t.unwrap())
        .collect();
    for esperado in ["entrega_pendentes", "decifragem_eventos_recentes"] {
        assert!(
            indices.iter().any(|i| i == esperado),
            "índice {esperado} ausente"
        );
    }

    // WAL ligado e o DDL com as restrições que são a spec.
    let journal: String = conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(journal, "wal");
    let ddl: String = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE name = 'device_identidade'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        ddl.contains("CHECK (id = 1)"),
        "singleton da identidade fora do DDL: {ddl}"
    );
    let ddl: String = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE name = 'entrega'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    for estado in ["pendente", "entregue", "confirmada", "falha"] {
        assert!(
            ddl.contains(estado),
            "estado {estado} fora do DDL da entrega"
        );
    }
    // meta nasce com o formato e com quem criou o banco.
    let formato: String = conn
        .query_row(
            "SELECT valor FROM meta WHERE chave = 'store_formato'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(formato, "1");
    let criador: String = conn
        .query_row(
            "SELECT valor FROM meta WHERE chave = 'criado_por_versao'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(criador, env!("CARGO_PKG_VERSION"));
}

#[test]
fn boot_recusa_diretorio_exposto() {
    // Diretório criado pela mão do teste, 0755: o boot não aceita.
    let caminho = caminho_store("dir-exposto");
    let dir = caminho.parent().unwrap();
    fs::create_dir_all(dir).unwrap();
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
    let erro = Store::abrir(&caminho).unwrap_err();
    assert!(
        matches!(erro, ErroStore::PermissoesExpostas { .. }),
        "esperava PermissoesExpostas, veio {erro:?}"
    );
    assert_eq!(erro.codigo(), "store-permissoes-expostas");
}

#[test]
fn boot_recusa_arquivo_exposto() {
    let caminho = caminho_store("arquivo-exposto");
    let store = Store::abrir(&caminho).unwrap();
    drop(store);
    fs::set_permissions(&caminho, fs::Permissions::from_mode(0o644)).unwrap();
    let erro = Store::abrir(&caminho).unwrap_err();
    assert!(
        matches!(erro, ErroStore::PermissoesExpostas { .. }),
        "veio {erro:?}"
    );
}

#[test]
fn boot_cria_arquivo_0600_e_diretorio_0700() {
    let caminho = caminho_store("permissoes-nascimento");
    let store = Store::abrir(&caminho).unwrap();
    drop(store);
    let modo_arquivo = fs::metadata(&caminho).unwrap().permissions().mode() & 0o777;
    let modo_dir = fs::metadata(caminho.parent().unwrap())
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(modo_arquivo, 0o600);
    assert_eq!(modo_dir, 0o700);
}

#[test]
fn boot_recusa_migracao_adulterada() {
    // Editar migração publicada é proibido (store.md §10.7): o
    // registro no banco deixa de casar com a embarcada e o boot
    // nomeia a divergência.
    let caminho = copia_do_fixture(3);
    let conn = Connection::open(&caminho).unwrap();
    conn.execute(
        "UPDATE _migracoes SET nome = 'adulterado' WHERE versao = 2",
        [],
    )
    .unwrap();
    drop(conn);
    let erro = Store::abrir(&caminho).unwrap_err();
    assert!(
        matches!(erro, ErroStore::MigracaoDivergente { versao: 2 }),
        "veio {erro:?}"
    );
}
