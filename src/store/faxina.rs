//! Faxina — a retenção é regra do store, não cron externo
//! (store.md §8).

use super::erro::{ErroStore, Resultado};
use super::tempo;
use super::tipos::FaxinaResumo;
use super::Store;

const DIA: i64 = 86_400;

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
    ///
    /// As comparações são sobre o texto ISO-8601 UTC canônico, cuja
    /// ordem lexicográfica é a cronológica.
    pub fn faxina(&mut self, agora: &str) -> Resultado<FaxinaResumo> {
        let agora_unix = tempo::iso_para_unix(agora).ok_or_else(|| ErroStore::CarimboInvalido {
            valor: agora.to_string(),
        })?;
        let corte_30 = tempo::unix_para_iso(agora_unix - 30 * DIA);
        let corte_90 = tempo::unix_para_iso(agora_unix - 90 * DIA);

        let tx = self.conn.transaction()?;
        let prekeys = tx.execute(
            "DELETE FROM one_time_prekeys
             WHERE consumida_em IS NOT NULL AND consumida_em < ?1",
            [&corte_30],
        )?;
        let spks = tx.execute(
            "DELETE FROM signed_prekeys
             WHERE aposentada_em IS NOT NULL AND aposentada_em < ?1",
            [&corte_30],
        )?;
        let eventos = tx.execute(
            "DELETE FROM decifragem_eventos
             WHERE criada_em < ?1
               AND id NOT IN (SELECT id FROM decifragem_eventos ORDER BY id DESC LIMIT 10000)",
            [&corte_90],
        )?;
        let entregas = tx.execute(
            "DELETE FROM entrega
             WHERE estado IN ('entregue', 'confirmada', 'falha')
               AND COALESCE(confirmada_em, entregue_em, criada_em) < ?1",
            [&corte_30],
        )?;
        tx.commit()?;
        Ok(FaxinaResumo {
            prekeys_removidas: prekeys as u64,
            signed_prekeys_removidas: spks as u64,
            eventos_removidos: eventos as u64,
            entregas_removidas: entregas as u64,
        })
    }
}
