//! Features da API no store (api.md): sessões de cliente (§2.7),
//! confiança por device (§4.8) e o marcador de leitura por conversa
//! (§4.4). São tabelas próprias, uma por feature, por migração
//! aditiva — a forma é deste ticket, o contrato é a spec da API.

use rusqlite::{OptionalExtension, params};

use super::Store;
use super::erro::{ErroStore, Resultado};
use super::tipos::*;

/// Pedido de criação de sessão de cliente; o `id` e o hash do token
/// são gerados por quem emite (a camada da API), o store só guarda —
/// e guarda só o hash (api.md §2.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NovaSessaoCliente {
    pub id: String,
    pub conta_id: i64,
    pub casca: Casca,
    pub origem: String,
    pub escopos: Vec<Escopo>,
    pub token_hash: String,
    pub agora: String,
    pub expira_em: String,
}

/// Escopos como JSON de array de códigos — o formato que a
/// migração 0006 guarda. Escrito e lido só por este módulo.
fn escopos_para_texto(escopos: &[Escopo]) -> String {
    let itens: Vec<String> = escopos
        .iter()
        .map(|e| format!("\"{}\"", e.codigo()))
        .collect();
    format!("[{}]", itens.join(","))
}

fn escopos_do_texto(texto: &str) -> Resultado<Vec<Escopo>> {
    let miolo = texto
        .strip_prefix('[')
        .and_then(|t| t.strip_suffix(']'))
        .ok_or_else(|| ErroStore::ValorInvalido {
            campo: "escopos",
            detalhe: format!("fora do formato de array: {texto}"),
        })?;
    if miolo.trim().is_empty() {
        return Ok(Vec::new());
    }
    miolo
        .split(',')
        .map(|item| {
            let codigo = item
                .trim()
                .strip_prefix('"')
                .and_then(|i| i.strip_suffix('"'))
                .ok_or_else(|| ErroStore::ValorInvalido {
                    campo: "escopos",
                    detalhe: format!("item fora do formato: {item}"),
                })?;
            Escopo::do_codigo(codigo)
        })
        .collect()
}

type LinhaSessaoCliente = (
    String,
    i64,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
);

fn montar_sessao_cliente(linha: LinhaSessaoCliente) -> Resultado<SessaoCliente> {
    let (id, conta_id, casca, origem, escopos, token_hash, criada, expira, ultimo_uso, revogada) =
        linha;
    Ok(SessaoCliente {
        id,
        conta_id,
        casca: Casca::do_codigo(&casca)?,
        origem,
        escopos: escopos_do_texto(&escopos)?,
        token_hash,
        criada_em: criada,
        expira_em: expira,
        ultimo_uso_em: ultimo_uso,
        revogada_em: revogada,
    })
}

const COLUNAS_SESSAO: &str = "id, conta_id, casca, origem, escopos, token_hash,
                              criada_em, expira_em, ultimo_uso_em, revogada_em";

fn ler_sessao(r: &rusqlite::Row<'_>) -> rusqlite::Result<LinhaSessaoCliente> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
        r.get(9)?,
    ))
}

impl Store {
    /// Cria o registro de sessão de cliente. Escopos nascem
    /// imutáveis: não existe operação de trocá-los (api.md §2.3).
    pub fn criar_sessao_cliente(&mut self, nova: &NovaSessaoCliente) -> Resultado<()> {
        self.exigir_conta(nova.conta_id)?;
        self.conn.execute(
            "INSERT INTO sessoes_cliente
                (id, conta_id, casca, origem, escopos, token_hash,
                 criada_em, expira_em, ultimo_uso_em, revogada_em)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?7, NULL)",
            params![
                nova.id,
                nova.conta_id,
                nova.casca.codigo(),
                nova.origem,
                escopos_para_texto(&nova.escopos),
                nova.token_hash,
                nova.agora,
                nova.expira_em,
            ],
        )?;
        Ok(())
    }

    /// A sessão pelo hash do token apresentado — a busca da
    /// autenticação de cada chamada. O token em claro nunca é
    /// parâmetro nem retorno: quem chama passa o hash.
    pub fn sessao_cliente_por_token_hash(
        &self,
        token_hash: &str,
    ) -> Resultado<Option<SessaoCliente>> {
        let bruta = self
            .conn
            .query_row(
                &format!("SELECT {COLUNAS_SESSAO} FROM sessoes_cliente WHERE token_hash = ?1"),
                [token_hash],
                ler_sessao,
            )
            .optional()?;
        match bruta {
            None => Ok(None),
            Some(linha) => Ok(Some(montar_sessao_cliente(linha)?)),
        }
    }

    /// Uma sessão de cliente pelo id opaco.
    pub fn sessao_cliente(&self, id: &str) -> Resultado<Option<SessaoCliente>> {
        let bruta = self
            .conn
            .query_row(
                &format!("SELECT {COLUNAS_SESSAO} FROM sessoes_cliente WHERE id = ?1"),
                [id],
                ler_sessao,
            )
            .optional()?;
        match bruta {
            None => Ok(None),
            Some(linha) => Ok(Some(montar_sessao_cliente(linha)?)),
        }
    }

    /// Todas as sessões da conta, vigentes e revogadas — a tela de
    /// "quem está com a minha conta aberta" (api.md §2.5).
    pub fn listar_sessoes_cliente(&self, conta_id: i64) -> Resultado<Vec<SessaoCliente>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUNAS_SESSAO} FROM sessoes_cliente
             WHERE conta_id = ?1 ORDER BY criada_em, id"
        ))?;
        let linhas = stmt.query_map([conta_id], ler_sessao)?;
        let mut sessoes = Vec::new();
        for linha in linhas {
            sessoes.push(montar_sessao_cliente(linha?)?);
        }
        Ok(sessoes)
    }

    /// Renovação (api.md §2.5): estende `expira_em` da mesma sessão,
    /// com o mesmo token. Sessão revogada (ou inexistente) não
    /// renova — o erro é nomeado.
    pub fn renovar_sessao_cliente(&mut self, id: &str, novo_expira_em: &str) -> Resultado<()> {
        let n = self.conn.execute(
            "UPDATE sessoes_cliente SET expira_em = ?1
             WHERE id = ?2 AND revogada_em IS NULL",
            params![novo_expira_em, id],
        )?;
        if n == 0 {
            return Err(ErroStore::SessaoClienteInexistente { id: id.to_string() });
        }
        Ok(())
    }

    /// Revoga uma sessão (marca `revogada_em`); devolve se havia
    /// sessão vigente com esse id. Revogada responde
    /// `sessao-invalida` na chamada seguinte (api.md §2.5).
    pub fn revogar_sessao_cliente(&mut self, id: &str, agora: &str) -> Resultado<bool> {
        let n = self.conn.execute(
            "UPDATE sessoes_cliente SET revogada_em = ?1
             WHERE id = ?2 AND revogada_em IS NULL",
            params![agora, id],
        )?;
        Ok(n == 1)
    }

    /// Revoga todas as sessões vigentes de uma casca e devolve
    /// quantas eram — a resposta a "o token do embutido vazou"
    /// (api.md §2.5).
    pub fn revogar_sessoes_da_casca(
        &mut self,
        conta_id: i64,
        casca: Casca,
        agora: &str,
    ) -> Resultado<u32> {
        let n = self.conn.execute(
            "UPDATE sessoes_cliente SET revogada_em = ?1
             WHERE conta_id = ?2 AND casca = ?3 AND revogada_em IS NULL",
            params![agora, conta_id, casca.codigo()],
        )?;
        Ok(n as u32)
    }

    /// Atualiza `ultimo_uso_em` — toda chamada autenticada toca a
    /// sua sessão (api.md §2.2).
    pub fn tocar_sessao_cliente(&mut self, id: &str, agora: &str) -> Resultado<()> {
        let n = self.conn.execute(
            "UPDATE sessoes_cliente SET ultimo_uso_em = ?1
             WHERE id = ?2 AND revogada_em IS NULL",
            params![agora, id],
        )?;
        if n == 0 {
            return Err(ErroStore::SessaoClienteInexistente { id: id.to_string() });
        }
        Ok(())
    }

    // -- confiança --------------------------------------------------

    /// Marca a confiança num device de contato (upsert). Revogar
    /// tem efeito de protocolo no fan-out, não é só etiqueta
    /// (api.md §4.8) — quem cifra lê daqui.
    pub fn marcar_confianca(
        &mut self,
        conta_id: i64,
        jid_remoto: &str,
        device_remoto_id: i64,
        estado: Confianca,
        agora: &str,
    ) -> Resultado<()> {
        self.exigir_conta(conta_id)?;
        self.conn.execute(
            "INSERT INTO confianca (conta_id, jid_remoto, device_remoto_id, estado, atualizada_em)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (conta_id, jid_remoto, device_remoto_id) DO UPDATE SET
                estado = excluded.estado, atualizada_em = excluded.atualizada_em",
            params![
                conta_id,
                jid_remoto,
                device_remoto_id,
                estado.codigo(),
                agora
            ],
        )?;
        Ok(())
    }

    /// A confiança num device; sem linha, é `Desconhecida`.
    pub fn confianca_de(
        &self,
        conta_id: i64,
        jid_remoto: &str,
        device_remoto_id: i64,
    ) -> Resultado<Confianca> {
        let estado: Option<String> = self
            .conn
            .query_row(
                "SELECT estado FROM confianca
                 WHERE conta_id = ?1 AND jid_remoto = ?2 AND device_remoto_id = ?3",
                params![conta_id, jid_remoto, device_remoto_id],
                |r| r.get(0),
            )
            .optional()?;
        match estado {
            None => Ok(Confianca::Desconhecida),
            Some(codigo) => Confianca::do_codigo(&codigo),
        }
    }

    /// As confianças marcadas de um contato, por device.
    pub fn confiancas_do_contato(
        &self,
        conta_id: i64,
        jid_remoto: &str,
    ) -> Resultado<Vec<(i64, Confianca)>> {
        let mut stmt = self.conn.prepare(
            "SELECT device_remoto_id, estado FROM confianca
             WHERE conta_id = ?1 AND jid_remoto = ?2 ORDER BY device_remoto_id",
        )?;
        let linhas = stmt.query_map(params![conta_id, jid_remoto], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut resultado = Vec::new();
        for linha in linhas {
            let (device, codigo) = linha?;
            resultado.push((device, Confianca::do_codigo(&codigo)?));
        }
        Ok(resultado)
    }

    // -- leitura ----------------------------------------------------

    /// Marca a conversa lida até a mensagem de id opaco `ate_id`
    /// (api.md §4.4). O marcador é da conta, não da sessão.
    pub fn marcar_leitura(
        &mut self,
        conta_id: i64,
        jid_remoto: &str,
        ate_id: &str,
        agora: &str,
    ) -> Resultado<()> {
        self.exigir_conta(conta_id)?;
        self.conn.execute(
            "INSERT INTO leitura (conta_id, jid_remoto, lida_ate, atualizada_em)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (conta_id, jid_remoto) DO UPDATE SET
                lida_ate = excluded.lida_ate, atualizada_em = excluded.atualizada_em",
            params![conta_id, jid_remoto, ate_id, agora],
        )?;
        Ok(())
    }

    /// O marcador `lida_ate` da conversa, se algum.
    pub fn lida_ate(&self, conta_id: i64, jid_remoto: &str) -> Resultado<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT lida_ate FROM leitura WHERE conta_id = ?1 AND jid_remoto = ?2",
                params![conta_id, jid_remoto],
                |r| r.get(0),
            )
            .optional()?)
    }
}
