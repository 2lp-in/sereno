//! Feature entrega (store.md §3.4): a fila entre o bouncer e o
//! cliente. O bouncer decifra; o cliente pode estar fora do ar — o
//! que foi decifrado ou pedido pra cifrar não se perde porque o
//! cliente não buscou. Conteúdo nunca vai pra log: só id e estado.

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

impl Store {
    /// Enfileira e devolve o id. Na saída, é a intenção gravada
    /// **antes** de a stanza existir: o cliente só confirma o envio
    /// depois de a linha existir (store.md §3.4).
    pub fn enfileirar(&mut self, _nova: &NovaEntrega) -> Resultado<i64> {
        Err(ErroStore::NaoImplementado {
            operacao: "enfileirar",
        })
    }

    /// Uma entrega pelo id.
    pub fn entrega(&self, _id: i64) -> Resultado<Option<Entrega>> {
        Err(ErroStore::NaoImplementado {
            operacao: "entrega",
        })
    }

    /// As pendentes de uma conta (as duas direções), em ordem de id
    /// — a fila que o restart e o transporte varrem.
    pub fn pendentes(&self, _conta_id: i64) -> Resultado<Vec<Entrega>> {
        Err(ErroStore::NaoImplementado {
            operacao: "pendentes",
        })
    }

    /// pendente → entregue, com carimbo. Na entrada: alguma sessão
    /// de cliente buscou a mensagem; na saída: a stanza saiu pro
    /// servidor (api.md §9).
    pub fn marcar_entregue(&mut self, _id: i64, _agora: &str) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "marcar_entregue",
        })
    }

    /// entregue → confirmada, com carimbo. Na entrada: a sessão
    /// confirmou pelo endpoint de confirmação; na saída: o ack de
    /// SM do servidor (api.md §9).
    pub fn marcar_confirmada(&mut self, _id: i64, _agora: &str) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "marcar_confirmada",
        })
    }

    /// pendente/entregue → falha. É o destino da saída pendente
    /// encontrada no restart: não reenvia sozinha (store.md §3.4).
    pub fn marcar_falha(&mut self, _id: i64) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "marcar_falha",
        })
    }

    /// Soma uma tentativa de entrega na linha.
    pub fn registrar_tentativa(&mut self, _id: i64) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "registrar_tentativa",
        })
    }

    /// Marca `falha` em todas as saídas pendentes da conta e devolve
    /// os ids afetados — a operação que o boot do serviço chama ao
    /// encontrar a fila como o processo anterior a deixou
    /// (store.md §3.4). Entradas pendentes não são tocadas.
    pub fn falhar_saidas_pendentes(&mut self, _conta_id: i64) -> Resultado<Vec<i64>> {
        Err(ErroStore::NaoImplementado {
            operacao: "falhar_saidas_pendentes",
        })
    }
}
