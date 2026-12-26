//! Feature entrega (store.md §3.4): a fila entre o bouncer e o
//! cliente. O bouncer decifra; o cliente pode estar fora do ar — o
//! que foi decifrado ou pedido pra cifrar não se perde porque o
//! cliente não buscou. Conteúdo nunca vai pra log: só id e estado.

use rusqlite::{params, OptionalExtension};

use super::erro::{ErroStore, Resultado};
use super::tipos::*;
use super::Store;

/// Pedido de nova linha na fila; nasce `pendente`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NovaEntrega {
    pub conta_id: i64,
    pub direcao: Direcao,
    pub jid_remoto: String,
    pub stanza_id: Option<String>,
    pub conteudo: String,
    pub agora: String,
}

type LinhaEntrega = (
    i64,
    i64,
    String,
    String,
    Option<String>,
    String,
    String,
    i64,
    String,
    Option<String>,
    Option<String>,
);

fn montar_entrega(linha: LinhaEntrega) -> Resultado<Entrega> {
    let (
        id,
        conta_id,
        direcao,
        jid_remoto,
        stanza_id,
        conteudo,
        estado,
        tentativas,
        criada_em,
        entregue_em,
        confirmada_em,
    ) = linha;
    Ok(Entrega {
        id,
        conta_id,
        direcao: Direcao::do_codigo(&direcao)?,
        jid_remoto,
        stanza_id,
        conteudo,
        estado: EstadoEntrega::do_codigo(&estado)?,
        tentativas,
        criada_em,
        entregue_em,
        confirmada_em,
    })
}

const COLUNAS: &str = "id, conta_id, direcao, jid_remoto, stanza_id, conteudo,
                       estado, tentativas, criada_em, entregue_em, confirmada_em";

fn ler_linha(r: &rusqlite::Row<'_>) -> rusqlite::Result<LinhaEntrega> {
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
        r.get(10)?,
    ))
}

impl Store {
    /// Enfileira e devolve o id. Na saída, é a intenção gravada
    /// **antes** de a stanza existir: o cliente só confirma o envio
    /// depois de a linha existir (store.md §3.4).
    pub fn enfileirar(&mut self, nova: &NovaEntrega) -> Resultado<i64> {
        self.exigir_conta(nova.conta_id)?;
        self.conn.execute(
            "INSERT INTO entrega
                (conta_id, direcao, jid_remoto, stanza_id, conteudo, estado, tentativas,
                 criada_em, entregue_em, confirmada_em)
             VALUES (?1, ?2, ?3, ?4, ?5, 'pendente', 0, ?6, NULL, NULL)",
            params![
                nova.conta_id,
                nova.direcao.codigo(),
                nova.jid_remoto,
                nova.stanza_id,
                nova.conteudo,
                nova.agora,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Uma entrega pelo id.
    pub fn entrega(&self, id: i64) -> Resultado<Option<Entrega>> {
        let bruta = self
            .conn
            .query_row(
                &format!("SELECT {COLUNAS} FROM entrega WHERE id = ?1"),
                [id],
                ler_linha,
            )
            .optional()?;
        match bruta {
            None => Ok(None),
            Some(linha) => Ok(Some(montar_entrega(linha)?)),
        }
    }

    /// As pendentes de uma conta (as duas direções), em ordem de id
    /// — a fila que o restart e o transporte varrem.
    pub fn pendentes(&self, conta_id: i64) -> Resultado<Vec<Entrega>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUNAS} FROM entrega
             WHERE conta_id = ?1 AND estado = 'pendente' ORDER BY id"
        ))?;
        let linhas = stmt.query_map([conta_id], ler_linha)?;
        let mut entregas = Vec::new();
        for linha in linhas {
            entregas.push(montar_entrega(linha?)?);
        }
        Ok(entregas)
    }

    /// O coração das transições: confere a máquina de estados e
    /// grava o carimbo da transição quando a coluna existe.
    fn transicao(&mut self, id: i64, para: EstadoEntrega, agora: Option<&str>) -> Resultado<()> {
        let atual = match self.entrega(id)? {
            None => return Err(ErroStore::EntregaInexistente { id }),
            Some(e) => e,
        };
        if !atual.estado.pode_ir_para(para) {
            return Err(ErroStore::TransicaoInvalida {
                de: atual.estado,
                para,
            });
        }
        match para {
            EstadoEntrega::Entregue => {
                self.conn.execute(
                    "UPDATE entrega SET estado = 'entregue', entregue_em = ?1 WHERE id = ?2",
                    params![agora, id],
                )?;
            }
            EstadoEntrega::Confirmada => {
                self.conn.execute(
                    "UPDATE entrega SET estado = 'confirmada', confirmada_em = ?1 WHERE id = ?2",
                    params![agora, id],
                )?;
            }
            EstadoEntrega::Falha => {
                self.conn.execute(
                    "UPDATE entrega SET estado = 'falha' WHERE id = ?1",
                    params![id],
                )?;
            }
            EstadoEntrega::Pendente => unreachable!("pendente nunca é destino de transição"),
        }
        Ok(())
    }

    /// pendente → entregue, com carimbo. Na entrada: alguma sessão
    /// de cliente buscou a mensagem; na saída: a stanza saiu pro
    /// servidor (api.md §9).
    pub fn marcar_entregue(&mut self, id: i64, agora: &str) -> Resultado<()> {
        self.transicao(id, EstadoEntrega::Entregue, Some(agora))
    }

    /// entregue → confirmada, com carimbo. Na entrada: a sessão
    /// confirmou pelo endpoint de confirmação; na saída: o ack de
    /// SM do servidor (api.md §9).
    pub fn marcar_confirmada(&mut self, id: i64, agora: &str) -> Resultado<()> {
        self.transicao(id, EstadoEntrega::Confirmada, Some(agora))
    }

    /// pendente/entregue → falha. É o destino da saída pendente
    /// encontrada no restart: não reenvia sozinha (store.md §3.4).
    pub fn marcar_falha(&mut self, id: i64) -> Resultado<()> {
        self.transicao(id, EstadoEntrega::Falha, None)
    }

    /// Soma uma tentativa de entrega na linha.
    pub fn registrar_tentativa(&mut self, id: i64) -> Resultado<()> {
        let n = self.conn.execute(
            "UPDATE entrega SET tentativas = tentativas + 1 WHERE id = ?1",
            [id],
        )?;
        if n == 0 {
            return Err(ErroStore::EntregaInexistente { id });
        }
        Ok(())
    }

    /// Marca `falha` em todas as saídas pendentes da conta e devolve
    /// os ids afetados — a operação que o boot do serviço chama ao
    /// encontrar a fila como o processo anterior a deixou
    /// (store.md §3.4). Entradas pendentes não são tocadas.
    pub fn falhar_saidas_pendentes(&mut self, conta_id: i64) -> Resultado<Vec<i64>> {
        let ids: Vec<i64> = self
            .pendentes(conta_id)?
            .into_iter()
            .filter(|e| e.direcao == Direcao::Saida)
            .map(|e| e.id)
            .collect();
        if !ids.is_empty() {
            self.conn.execute(
                "UPDATE entrega SET estado = 'falha'
                 WHERE conta_id = ?1 AND direcao = 'saida' AND estado = 'pendente'",
                [conta_id],
            )?;
        }
        Ok(ids)
    }
}
