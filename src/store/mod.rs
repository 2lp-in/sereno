//! O store persistente do Sereno — a porta de persistência do
//! serviço (GOST-27: o domínio consome esta fachada tipada; o
//! mecanismo SQLite fica atrás dela).
//!
//! Um único arquivo SQLite, migrações aditivas versionadas, tabelas
//! por feature, escrita transacional por mensagem e fronteira de
//! segredo — conforme `docs/dev/store.md` (sereno#3) e as features
//! que `docs/dev/api.md` (sereno#14) criou: sessões de cliente,
//! confiança e `lida_ate`.
//!
//! O boot é fail-fast: permissão exposta, store em uso por outro
//! processo ou migração falhando significam que o processo não sobe
//! — store pela metade não é estado válido.

pub mod erro;
pub mod migracoes;
pub mod tempo;
pub mod tipos;

mod cliente;
mod entrega;
mod eventos;
mod faxina;
mod identidade;
mod sessoes;

use std::fs;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, ErrorCode};

pub use cliente::NovaSessaoCliente;
pub use entrega::NovaEntrega;
pub use erro::{ErroStore, Resultado};
pub use eventos::{ESTAGIOS, NovoEventoDecifragem};
pub use tipos::*;

use erro::ErroStore as E;

/// O store aberto: uma conexão, um processo, um arquivo.
pub struct Store {
    conn: Connection,
    caminho: PathBuf,
}

/// Debug mostra só o caminho — nunca conteúdo (fronteira de
/// segredo da store.md §7.1, também em depuração).
impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("caminho", &self.caminho)
            .finish_non_exhaustive()
    }
}

impl Store {
    /// Abre (criando se preciso) o store no caminho dado e roda o
    /// boot completo: diretório 0700 e arquivo 0600 conferidos,
    /// sonda de escritor único, WAL, migrações pendentes aplicadas
    /// em transação. Qualquer falha é erro nomeado e nada fica
    /// aberto pela metade.
    pub fn abrir(caminho: &Path) -> Resultado<Store> {
        if let Some(dir) = caminho.parent() {
            if !dir.as_os_str().is_empty() {
                assegurar_diretorio(dir)?;
            }
        }
        let criado = !caminho.exists();
        if criado {
            criar_arquivo_0600(caminho)?;
        } else {
            conferir_permissoes(caminho, 0o600)?;
        }

        let mut conn = Connection::open(caminho)?;
        conn.busy_timeout(Duration::ZERO)?;
        sonda_escritor_unico(&conn, caminho)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // WAL antes de servir (store.md §4): leitura de diagnóstico
        // não trava o serviço, que é escritor único.
        let _: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        if criado {
            // O SQLite pode ter recriado o arquivo ao abrir; a
            // promessa é 0600 conferido, não presumido.
            fs::set_permissions(caminho, fs::Permissions::from_mode(0o600))?;
        }

        migracoes::aplicar(&mut conn, migracoes::VERSAO_ATUAL)?;
        conn.execute(
            "INSERT OR IGNORE INTO meta (chave, valor) VALUES ('criado_por_versao', ?1)",
            [env!("CARGO_PKG_VERSION")],
        )?;
        Ok(Store {
            conn,
            caminho: caminho.to_path_buf(),
        })
    }

    /// Caminho do arquivo do store.
    pub fn caminho(&self) -> &Path {
        &self.caminho
    }

    /// Versão de esquema aplicada neste banco.
    pub fn versao_esquema(&self) -> Resultado<u32> {
        migracoes::versao_aplicada(&self.conn)
    }

    // -- meta -----------------------------------------------------

    /// Lê uma chave livre da tabela `meta`.
    pub fn meta_obter(&self, chave: &str) -> Resultado<Option<String>> {
        let v = self
            .conn
            .query_row("SELECT valor FROM meta WHERE chave = ?1", [chave], |r| {
                r.get::<_, String>(0)
            })
            .ok();
        Ok(v)
    }

    /// Grava uma chave livre da tabela `meta`.
    pub fn meta_definir(&mut self, chave: &str, valor: &str) -> Resultado<()> {
        self.conn.execute(
            "INSERT INTO meta (chave, valor) VALUES (?1, ?2)
             ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
            rusqlite::params![chave, valor],
        )?;
        Ok(())
    }

    // -- contas ---------------------------------------------------

    /// Cria a conta servida e devolve o `conta_id` interno estável.
    pub fn criar_conta(&mut self, jid: &str, rotulo: Option<&str>, agora: &str) -> Resultado<i64> {
        let tx = self.conn.transaction()?;
        let resultado = tx.execute(
            "INSERT INTO contas (jid, rotulo, criada_em) VALUES (?1, ?2, ?3)",
            rusqlite::params![jid, rotulo, agora],
        );
        match resultado {
            Ok(_) => {
                let id = tx.last_insert_rowid();
                tx.commit()?;
                Ok(id)
            }
            Err(rusqlite::Error::SqliteFailure(f, _))
                if f.code == ErrorCode::ConstraintViolation =>
            {
                Err(E::ContaDuplicada {
                    jid: jid.to_string(),
                })
            }
            Err(e) => Err(e.into()),
        }
    }

    /// A conta pelo `conta_id` interno.
    pub fn conta(&self, id: i64) -> Resultado<Option<Conta>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, jid, rotulo, criada_em FROM contas WHERE id = ?1",
                [id],
                |r| {
                    Ok(Conta {
                        id: r.get(0)?,
                        jid: r.get(1)?,
                        rotulo: r.get(2)?,
                        criada_em: r.get(3)?,
                    })
                },
            )
            .ok())
    }

    /// A conta pelo JID atual (atributo; a identidade estável é o id).
    pub fn conta_por_jid(&self, jid: &str) -> Resultado<Option<Conta>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, jid, rotulo, criada_em FROM contas WHERE jid = ?1",
                [jid],
                |r| {
                    Ok(Conta {
                        id: r.get(0)?,
                        jid: r.get(1)?,
                        rotulo: r.get(2)?,
                        criada_em: r.get(3)?,
                    })
                },
            )
            .ok())
    }

    /// Atalho de fronteira: a conta tem de existir pras operações
    /// que a referenciam — a falha é nomeada, não um SQL cru.
    pub(crate) fn exigir_conta(&self, id: i64) -> Resultado<()> {
        match self.conta(id)? {
            Some(_) => Ok(()),
            None => Err(E::ContaInexistente { id }),
        }
    }
}

/// Diretório de dados: criado com 0700 se não existe; se existe com
/// permissão mais aberta, o boot recusa (store.md §7.2).
fn assegurar_diretorio(dir: &Path) -> Resultado<()> {
    if dir.exists() {
        conferir_permissoes(dir, 0o700)
    } else {
        fs::create_dir_all(dir).map_err(|e| E::Banco {
            detalhe: format!("criar diretório {}: {e}", dir.display()),
        })?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        Ok(())
    }
}

/// Confere que o modo não expõe nada além do dono (0600/0700).
fn conferir_permissoes(caminho: &Path, esperado: u32) -> Resultado<()> {
    let modo = fs::metadata(caminho)
        .map_err(|e| E::Banco {
            detalhe: format!("ler metadados de {}: {e}", caminho.display()),
        })?
        .permissions()
        .mode();
    if modo & 0o077 != 0 || modo & 0o777 != esperado {
        return Err(E::PermissoesExpostas {
            caminho: caminho.display().to_string(),
        });
    }
    Ok(())
}

/// Cria o arquivo já com 0600, antes de o SQLite o tocar.
fn criar_arquivo_0600(caminho: &Path) -> Resultado<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(caminho)
        .map_err(|e| E::Banco {
            detalhe: format!("criar {}: {e}", caminho.display()),
        })?;
    Ok(())
}

/// Sonda de escritor único (store.md §5.4): um `BEGIN EXCLUSIVE`
/// imediato com timeout zero. Se outro processo segura o arquivo, o
/// boot nomeia `store-em-uso` em vez de dividir o store.
fn sonda_escritor_unico(conn: &Connection, caminho: &Path) -> Resultado<()> {
    match conn.execute_batch("BEGIN EXCLUSIVE") {
        Ok(()) => {
            conn.execute_batch("ROLLBACK")?;
            Ok(())
        }
        Err(rusqlite::Error::SqliteFailure(f, _))
            if matches!(f.code, ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) =>
        {
            Err(E::EmUso {
                caminho: caminho.display().to_string(),
            })
        }
        Err(e) => Err(e.into()),
    }
}
