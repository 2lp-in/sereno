//! Faxina — a retenção é regra do store, não cron externo
//! (store.md §8).

use super::erro::{ErroStore, Resultado};
use super::tipos::FaxinaResumo;
use super::Store;

impl Store {
    /// Uma passada de faxina, com o relógio do chamador:
    ///
    /// - prekeys consumidas há mais de 30 dias: removidas;
    /// - signed prekeys aposentadas há mais de 30 dias: removidas
    ///   (fim da janela de graça);
    /// - eventos de decifragem: mantém os últimos 10.000 **ou** 90
    ///   dias, o que for maior — uma linha só sai se estiver fora
    ///   das duas janelas;
    /// - entregas em estado final (`entregue`, `confirmada`,
    ///   `falha`) há mais de 30 dias: removidas. O carimbo de
    ///   referência é o último que a linha tem (`confirmada_em`,
    ///   senão `entregue_em`, senão `criada_em` — o DDL da spec não
    ///   tem carimbo próprio pra `falha`);
    /// - entregas `pendente`, sessões e identidade: **nunca**.
    pub fn faxina(&mut self, _agora: &str) -> Resultado<FaxinaResumo> {
        Err(ErroStore::NaoImplementado {
            operacao: "faxina",
        })
    }
}
