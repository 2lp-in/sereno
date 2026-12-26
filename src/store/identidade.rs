//! Feature identidade (store.md §3.2): a identidade do device, as
//! signed prekeys e as prekeys de uso único.
//!
//! Fronteira de segredo (§7.1): os métodos que devolvem segredo
//! servem só ao módulo OMEMO, neste processo. Nada daqui vai pra
//! log, pra API ou pra exportação.

use super::erro::{ErroStore, Resultado};
use super::tipos::*;
use super::Store;

impl Store {
    /// Registra a identidade do device. É singleton: a segunda
    /// tentativa falha com `identidade-ja-existe` — trocar de
    /// identidade é destruir o store, não atualizar a linha.
    pub fn registrar_identidade(&mut self, _identidade: &Identidade) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "registrar_identidade",
        })
    }

    /// A identidade do device, se já registrada.
    pub fn identidade(&self) -> Resultado<Option<Identidade>> {
        Err(ErroStore::NaoImplementado {
            operacao: "identidade",
        })
    }

    /// Registra uma signed prekey (vigente ou já aposentada).
    pub fn registrar_signed_prekey(&mut self, _spk: &SignedPrekey) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "registrar_signed_prekey",
        })
    }

    /// Aposenta a signed prekey (marcação, nunca delete: a janela de
    /// graça de 30 dias precisa da linha — store.md §3.2).
    pub fn aposentar_signed_prekey(&mut self, _spk_id: i64, _agora: &str) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "aposentar_signed_prekey",
        })
    }

    /// Uma signed prekey pelo id, vigente ou aposentada.
    pub fn signed_prekey(&self, _spk_id: i64) -> Resultado<Option<SignedPrekey>> {
        Err(ErroStore::NaoImplementado {
            operacao: "signed_prekey",
        })
    }

    /// A signed prekey vigente (não aposentada) mais recente.
    pub fn signed_prekey_vigente(&self) -> Resultado<Option<SignedPrekey>> {
        Err(ErroStore::NaoImplementado {
            operacao: "signed_prekey_vigente",
        })
    }

    /// Registra um lote de prekeys de uso único, numa transação.
    pub fn registrar_prekeys(&mut self, _prekeys: &[OneTimePrekey]) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "registrar_prekeys",
        })
    }

    /// Uma prekey de uso único, disponível ou consumida.
    pub fn prekey(&self, _conta_id: i64, _prekey_id: i64) -> Resultado<Option<OneTimePrekey>> {
        Err(ErroStore::NaoImplementado {
            operacao: "prekey",
        })
    }

    /// Quantas prekeys disponíveis a conta tem — é a contagem que a
    /// política de reposição do módulo OMEMO consome (store.md §8).
    pub fn contar_prekeys_disponiveis(&self, _conta_id: i64) -> Resultado<u32> {
        Err(ErroStore::NaoImplementado {
            operacao: "contar_prekeys_disponiveis",
        })
    }

    /// O material público do bundle vigente, reunido pra quem monta
    /// e publica o bundle. `None` enquanto não há identidade.
    pub fn material_bundle(&self) -> Resultado<Option<MaterialBundle>> {
        Err(ErroStore::NaoImplementado {
            operacao: "material_bundle",
        })
    }

    /// O hash do bundle gravado na última publicação (meta
    /// `bundle_hash`), se algum bundle já foi publicado.
    pub fn bundle_hash_registrado(&self) -> Resultado<Option<String>> {
        self.meta_obter("bundle_hash")
    }

    /// Grava o hash do bundle recém-publicado (store.md §6.2).
    pub fn registrar_bundle_hash(&mut self, hash_hex: &str) -> Resultado<()> {
        self.meta_definir("bundle_hash", hash_hex)
    }

    /// A checagem de boot da §6.2, pelo lado do store: quem reconstrói
    /// o bundle (o módulo OMEMO) passa o hash calculado; divergência
    /// do registrado é `bundle-divergente-apos-restart`. Sem hash
    /// registrado (nada publicado ainda), não há o que divergir.
    pub fn conferir_bundle(&self, hash_calculado_hex: &str) -> Resultado<()> {
        match self.bundle_hash_registrado()? {
            Some(registrado) if registrado != hash_calculado_hex => {
                Err(ErroStore::BundleDivergente)
            }
            _ => Ok(()),
        }
    }
}
