//! Feature eventos de decifragem (store.md §3.5): o log permanente
//! de que recusa de decifragem é evento com estágio nomeado, nunca
//! crash. O vocabulário de estágios é fechado — estágio novo exige
//! alteração da spec, e este módulo recusa o que não conhece.

use super::erro::{ErroStore, Resultado};
use super::tipos::*;
use super::Store;

/// O vocabulário fechado de estágios de recusa (store.md §3.5),
/// fixado pela bancada do lauda#231.
pub const ESTAGIOS: &[&str] = &[
    "sem-jid-proprio",
    "sem-grupo-de-chaves-pro-nosso-jid",
    "sem-slot-pro-nosso-device",
    "kex-decode",
    "kex-sessao-sumiu",
    "kex-spk-id-divergente",
    "kex-prekey-desconhecida",
    "nascimento-da-sessao-x3dh-ou-mac",
    "kex-repetido-mensagem-autenticada",
    "sem-sessao-pro-remetente",
    "mensagem-autenticada-mac-ou-aes",
    "sem-payload",
    "payload-hmac-ou-aes",
    "sce-utf8",
    "sce-xml",
    "sce-estrutura",
    "estado-formato-desconhecido",
    "sessao-raiz-de-bundle-morto",
];

/// Pedido de registro de evento; o `id` é do banco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NovoEventoDecifragem {
    pub conta_id: i64,
    pub jid_remoto: String,
    pub device_remoto_id: Option<i64>,
    pub perfil: Perfil,
    pub direcao: Direcao,
    pub resultado: ResultadoDecifragem,
    pub estagio: Option<String>,
    pub stanza_crua: Option<String>,
    pub agora: String,
}

impl Store {
    /// Registra um evento de decifragem e devolve o id. Valida a
    /// forma da spec: `ok` não tem estágio nem stanza; recusa tem
    /// estágio do vocabulário fechado. Evento que não se escreve é
    /// falha de operação, não da mensagem — e o caminho de
    /// decifragem nunca processa sem store (store.md §5.3).
    pub fn registrar_evento(&mut self, _evento: &NovoEventoDecifragem) -> Resultado<i64> {
        Err(ErroStore::NaoImplementado {
            operacao: "registrar_evento",
        })
    }

    /// Os eventos mais recentes de uma conta, do mais novo pro mais
    /// velho, até `limite`.
    pub fn eventos_recentes(
        &self,
        _conta_id: i64,
        _limite: u32,
    ) -> Resultado<Vec<EventoDecifragem>> {
        Err(ErroStore::NaoImplementado {
            operacao: "eventos_recentes",
        })
    }
}
