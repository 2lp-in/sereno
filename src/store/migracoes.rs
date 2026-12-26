//! Migrações aditivas versionadas (store.md §4).
//!
//! Arquivos SQL numerados em sequência sem buracos, embarcados no
//! binário, aplicados no boot numa conexão dedicada, cada um na sua
//! transação, com a versão registrada em tabela de controle própria
//! (`_migracoes`). Migração publicada nunca é editada: correção é
//! migração nova. Falha em qualquer migração = o processo não sobe,
//! com o erro nomeando a migração.

use rusqlite::Connection;

use super::erro::{ErroStore, Resultado};

/// Uma migração embarcada.
pub struct Migracao {
    pub versao: u32,
    pub nome: &'static str,
    pub sql: &'static str,
}

/// A sequência completa, em ordem. Migração nova = item novo no fim,
/// com o próximo número — nunca editar os itens existentes.
pub const MIGRACOES: &[Migracao] = &[
    Migracao {
        versao: 1,
        nome: "meta_contas",
        sql: include_str!("../../migrations/0001_meta_contas.sql"),
    },
    Migracao {
        versao: 2,
        nome: "identidade",
        sql: include_str!("../../migrations/0002_identidade.sql"),
    },
    Migracao {
        versao: 3,
        nome: "sessoes",
        sql: include_str!("../../migrations/0003_sessoes.sql"),
    },
    Migracao {
        versao: 4,
        nome: "entrega",
        sql: include_str!("../../migrations/0004_entrega.sql"),
    },
    Migracao {
        versao: 5,
        nome: "decifragem_eventos",
        sql: include_str!("../../migrations/0005_decifragem_eventos.sql"),
    },
    Migracao {
        versao: 6,
        nome: "sessoes_cliente",
        sql: include_str!("../../migrations/0006_sessoes_cliente.sql"),
    },
    Migracao {
        versao: 7,
        nome: "confianca",
        sql: include_str!("../../migrations/0007_confianca.sql"),
    },
    Migracao {
        versao: 8,
        nome: "leitura",
        sql: include_str!("../../migrations/0008_leitura.sql"),
    },
];

/// Versão de esquema mais recente que este binário conhece.
pub const VERSAO_ATUAL: u32 = 8;

/// Garante a tabela de controle do migrador.
pub fn assegurar_controle(conn: &Connection) -> Resultado<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS _migracoes (
            versao INTEGER PRIMARY KEY NOT NULL,
            nome TEXT NOT NULL,
            aplicada_em TEXT NOT NULL
        ) STRICT;",
    )?;
    Ok(())
}

/// Versão de esquema aplicada neste banco (0 = nenhuma).
pub fn versao_aplicada(conn: &Connection) -> Resultado<u32> {
    assegurar_controle(conn)?;
    let v: Option<i64> = conn
        .query_row("SELECT MAX(versao) FROM _migracoes", [], |r| r.get(0))
        .ok()
        .flatten();
    Ok(v.unwrap_or(0) as u32)
}

/// Confere que toda migração registrada no banco corresponde, em
/// número e nome, a uma embarcada: divergência é migração publicada
/// editada/renumerada, e o boot recusa (fail-fast).
pub fn conferir_registradas(conn: &Connection) -> Resultado<()> {
    assegurar_controle(conn)?;
    let mut stmt = conn.prepare("SELECT versao, nome FROM _migracoes ORDER BY versao")?;
    let registradas = stmt.query_map([], |row| {
        Ok((row.get::<_, i64>(0)? as u32, row.get::<_, String>(1)?))
    })?;
    for linha in registradas {
        let (versao, nome) = linha?;
        let embarcada = MIGRACOES.iter().find(|m| m.versao == versao);
        match embarcada {
            Some(m) if m.nome == nome => {}
            _ => return Err(ErroStore::MigracaoDivergente { versao }),
        }
    }
    Ok(())
}

/// Aplica as migrações pendentes até `ate` (inclusive), cada uma na
/// sua transação. Em falha, desfaz a migração corrente, não aplica
/// nenhuma seguinte e devolve o erro nomeando a migração.
pub fn aplicar(conn: &mut Connection, ate: u32) -> Resultado<()> {
    assegurar_controle(conn)?;
    conferir_registradas(conn)?;
    let aplicada = versao_aplicada(conn)?;
    for migracao in MIGRACOES
        .iter()
        .filter(|m| m.versao > aplicada && m.versao <= ate)
    {
        let tx = conn.transaction()?;
        tx.execute_batch(migracao.sql)
            .map_err(|e| ErroStore::MigracaoFalhou {
                versao: migracao.versao,
                nome: migracao.nome.to_string(),
                detalhe: e.to_string(),
            })?;
        tx.execute(
            "INSERT INTO _migracoes (versao, nome, aplicada_em)
             VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))",
            rusqlite::params![migracao.versao, migracao.nome],
        )
        .map_err(|e| ErroStore::MigracaoFalhou {
            versao: migracao.versao,
            nome: migracao.nome.to_string(),
            detalhe: e.to_string(),
        })?;
        tx.commit().map_err(|e| ErroStore::MigracaoFalhou {
            versao: migracao.versao,
            nome: migracao.nome.to_string(),
            detalhe: e.to_string(),
        })?;
    }
    Ok(())
}
