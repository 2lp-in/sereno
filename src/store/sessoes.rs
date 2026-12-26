//! Feature sessões OMEMO (store.md §3.3) e o cache de dispositivos
//! remotos. A regra dura da §3.3.1 mora aqui: processou mensagem, o
//! estado novo está gravado antes de qualquer efeito externo —
//! `gravar_sessao` é a escrita que o chamador faz antes de entregar
//! ou de pôr a stanza no fio.

use super::erro::{ErroStore, Resultado};
use super::tipos::*;
use super::Store;

impl Store {
    /// Nascimento de sessão, a transação da §5.1: valida a spk do kex
    /// (desconhecida → `sessao-raiz-de-bundle-morto`; aposentada além
    /// da graça → `kex-spk-id-divergente`), marca a prekey consumida
    /// (desconhecida ou já consumida → `kex-prekey-desconhecida`),
    /// insere a sessão e grava o evento `ok` — ou tudo, ou nada:
    /// qualquer recusa desfaz a transação inteira e a prekey segue
    /// disponível.
    pub fn nascer_sessao(&mut self, _nascimento: &NascimentoSessao) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "nascer_sessao",
        })
    }

    /// Grava (insere ou substitui) o estado de uma sessão existente
    /// — o avanço de ratchet da §5.2. `atualizada_em` e
    /// `ultima_mensagem_em` da linha são os carimbos do chamador.
    pub fn gravar_sessao(&mut self, _sessao: &SessaoOmemo) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "gravar_sessao",
        })
    }

    /// A sessão com um device, num perfil.
    pub fn sessao(
        &self,
        _conta_id: i64,
        _jid_remoto: &str,
        _device_remoto_id: i64,
        _perfil: Perfil,
    ) -> Resultado<Option<SessaoOmemo>> {
        Err(ErroStore::NaoImplementado {
            operacao: "sessao",
        })
    }

    /// Todas as sessões com um contato — a iteração do fan-out
    /// multi-device (store.md §3.3).
    pub fn sessoes_do_contato(
        &self,
        _conta_id: i64,
        _jid_remoto: &str,
    ) -> Resultado<Vec<SessaoOmemo>> {
        Err(ErroStore::NaoImplementado {
            operacao: "sessoes_do_contato",
        })
    }

    /// Sincroniza o cache com a devicelist vigente do contato: os
    /// devices listados ficam `ativo = 1` com `visto_em = agora`; os
    /// conhecidos que sumiram da lista ficam `ativo = 0`.
    pub fn sincronizar_dispositivos(
        &mut self,
        _conta_id: i64,
        _jid_remoto: &str,
        _device_ids: &[i64],
        _agora: &str,
    ) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "sincronizar_dispositivos",
        })
    }

    /// Os devices conhecidos de um contato, ativos e inativos.
    pub fn dispositivos_do_contato(
        &self,
        _conta_id: i64,
        _jid_remoto: &str,
    ) -> Resultado<Vec<DispositivoRemoto>> {
        Err(ErroStore::NaoImplementado {
            operacao: "dispositivos_do_contato",
        })
    }
}
