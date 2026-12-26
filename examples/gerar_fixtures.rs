//! Gera os fixtures de banco do teste de upgrade (store.md §4.1):
//! `tests/fixtures/store-v<N>.sqlite` pra cada versão de esquema
//! `N`, aplicando as migrações até `N` e populando linhas
//! representativas de **todas** as features que existem naquela
//! versão — identidade, prekey consumida, sessão com estado.
//!
//! Os bytes de segredo são determinísticos (derivados de semente),
//! pra fixture ser reproduzível: rodar de novo gera os mesmos
//! bancos. Uso: `cargo run --example gerar_fixtures`.

use std::path::PathBuf;

use rusqlite::Connection;
use sereno::store::migracoes;

/// Bytes determinísticos derivados de uma semente.
fn bytes(semente: u8, n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| semente.wrapping_mul(31).wrapping_add(i as u8))
        .collect()
}

fn main() {
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::create_dir_all(&raiz).expect("criar tests/fixtures");
    for versao in 1..=migracoes::VERSAO_ATUAL {
        let caminho = raiz.join(format!("store-v{versao}.sqlite"));
        for sufixo in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", caminho.display(), sufixo));
        }
        let mut conn = Connection::open(&caminho).expect("abrir fixture");
        migracoes::aplicar(&mut conn, versao).expect("aplicar migrações do fixture");
        popular(&conn, versao);
        // Fixture é arquivo único: nada de WAL ao fechar.
        conn.execute_batch("PRAGMA journal_mode=DELETE;")
            .expect("voltar pra journal delete");
        drop(conn);
        println!("fixture v{versao}: {}", caminho.display());
    }
}

/// Popula as features que existem até a versão dada, com carimbos
/// fixos de janeiro de 2026.
fn popular(conn: &Connection, versao: u32) {
    let t0 = "2026-01-01T00:00:00Z";
    conn.execute(
        "INSERT OR IGNORE INTO meta (chave, valor) VALUES ('criado_por_versao', '0.1.0-dev.0')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO contas (id, jid, rotulo, criada_em) VALUES (1, 'dona@exemplo.org', 'Dona', ?1)",
        [t0],
    )
    .unwrap();
    if versao < 2 {
        return;
    }
    conn.execute(
        "INSERT INTO device_identidade
            (id, conta_id, device_id, perfil, algoritmo, segredo, publica, criada_em)
         VALUES (1, 1, 424242, 'legado', 'x25519', ?1, ?2, ?3)",
        rusqlite::params![bytes(1, 32), bytes(2, 32), t0],
    )
    .unwrap();
    // spk 7 vigente; spk 6 aposentada (janela de graça).
    conn.execute(
        "INSERT INTO signed_prekeys
            (spk_id, conta_id, segredo, publica, assinatura, criada_em, aposentada_em)
         VALUES (7, 1, ?1, ?2, ?3, ?4, NULL)",
        rusqlite::params![bytes(3, 32), bytes(4, 32), bytes(5, 64), t0],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO signed_prekeys
            (spk_id, conta_id, segredo, publica, assinatura, criada_em, aposentada_em)
         VALUES (6, 1, ?1, ?2, ?3, '2025-12-01T00:00:00Z', '2026-01-02T00:00:00Z')",
        rusqlite::params![bytes(6, 32), bytes(7, 32), bytes(8, 64)],
    )
    .unwrap();
    // Prekeys 1..=5; a 1 já consumida.
    for id in 1..=5i64 {
        conn.execute(
            "INSERT INTO one_time_prekeys
                (prekey_id, conta_id, segredo, publica, criada_em, consumida_em)
             VALUES (?1, 1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                id,
                bytes(10 + id as u8, 32),
                bytes(20 + id as u8, 32),
                t0,
                if id == 1 {
                    Some("2026-01-03T00:00:00Z")
                } else {
                    None
                },
            ],
        )
        .unwrap();
    }
    if versao < 3 {
        return;
    }
    conn.execute(
        "INSERT INTO sessoes
            (conta_id, jid_remoto, device_remoto_id, perfil, estado, formato_versao,
             criada_em, atualizada_em, ultima_mensagem_em)
         VALUES (1, 'contato@exemplo.org', 98765, 'legado', ?1, 1, ?2, ?2, ?2)",
        rusqlite::params![bytes(9, 96), t0],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO dispositivos_remotos
            (conta_id, jid_remoto, device_remoto_id, visto_em, ativo)
         VALUES (1, 'contato@exemplo.org', 98765, ?1, 1), (1, 'contato@exemplo.org', 98766, ?1, 0)",
        [t0],
    )
    .unwrap();
    if versao < 4 {
        return;
    }
    conn.execute(
        "INSERT INTO entrega
            (conta_id, direcao, jid_remoto, stanza_id, conteudo, estado, tentativas,
             criada_em, entregue_em, confirmada_em)
         VALUES (1, 'entrada', 'contato@exemplo.org', 'stanza-fixture-1',
                 'mensagem de fixture', 'entregue', 1, ?1, ?1, NULL)",
        [t0],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO entrega
            (conta_id, direcao, jid_remoto, stanza_id, conteudo, estado, tentativas,
             criada_em, entregue_em, confirmada_em)
         VALUES (1, 'saida', 'contato@exemplo.org', NULL,
                 'resposta de fixture', 'pendente', 0, ?1, NULL, NULL)",
        [t0],
    )
    .unwrap();
    if versao < 5 {
        return;
    }
    conn.execute(
        "INSERT INTO decifragem_eventos
            (conta_id, jid_remoto, device_remoto_id, perfil, direcao, resultado,
             estagio, stanza_crua, criada_em)
         VALUES (1, 'contato@exemplo.org', 98765, 'legado', 'entrada', 'ok',
                 NULL, NULL, ?1)",
        [t0],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO decifragem_eventos
            (conta_id, jid_remoto, device_remoto_id, perfil, direcao, resultado,
             estagio, stanza_crua, criada_em)
         VALUES (1, 'contato@exemplo.org', 98765, 'legado', 'entrada', 'recusa',
                 'kex-prekey-desconhecida', '<encrypted>fixture</encrypted>', ?1)",
        [t0],
    )
    .unwrap();
    if versao < 6 {
        return;
    }
    conn.execute(
        "INSERT INTO sessoes_cliente
            (id, conta_id, casca, origem, escopos, token_hash,
             criada_em, expira_em, ultimo_uso_em, revogada_em)
         VALUES ('sessao-fixture-1', 1, 'lauda', 'https://lauda.exemplo',
                 '[\"leitura\",\"envio\"]', ?1, ?2, '2027-01-01T00:00:00Z', ?2, NULL)",
        rusqlite::params!["ab".repeat(32), t0],
    )
    .unwrap();
    if versao < 7 {
        return;
    }
    conn.execute(
        "INSERT INTO confianca (conta_id, jid_remoto, device_remoto_id, estado, atualizada_em)
         VALUES (1, 'contato@exemplo.org', 98765, 'verificada', ?1)",
        [t0],
    )
    .unwrap();
    if versao < 8 {
        return;
    }
    conn.execute(
        "INSERT INTO leitura (conta_id, jid_remoto, lida_ate, atualizada_em)
         VALUES (1, 'contato@exemplo.org', '1', ?1)",
        [t0],
    )
    .unwrap();
}
