//! Feature identidade (store.md §3.2): a identidade do device, as
//! signed prekeys e as prekeys de uso único.
//!
//! Fronteira de segredo (§7.1): os métodos que devolvem segredo
//! servem só ao módulo OMEMO, neste processo. Nada daqui vai pra
//! log, pra API ou pra exportação.

use rusqlite::{OptionalExtension, params};

use super::Store;
use super::erro::{ErroStore, Resultado};
use super::tipos::*;

impl Store {
    /// Registra a identidade do device. É singleton: a segunda
    /// tentativa falha com `identidade-ja-existe` — trocar de
    /// identidade é destruir o store, não atualizar a linha.
    pub fn registrar_identidade(&mut self, identidade: &Identidade) -> Resultado<()> {
        self.exigir_conta(identidade.conta_id)?;
        if self.identidade()?.is_some() {
            return Err(ErroStore::IdentidadeJaExiste);
        }
        self.conn.execute(
            "INSERT INTO device_identidade
                (id, conta_id, device_id, perfil, algoritmo, segredo, publica, criada_em)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                identidade.conta_id,
                identidade.device_id,
                identidade.perfil.codigo(),
                identidade.algoritmo.codigo(),
                identidade.segredo,
                identidade.publica,
                identidade.criada_em,
            ],
        )?;
        Ok(())
    }

    /// A identidade do device, se já registrada.
    pub fn identidade(&self) -> Resultado<Option<Identidade>> {
        let bruta = self
            .conn
            .query_row(
                "SELECT conta_id, device_id, perfil, algoritmo, segredo, publica, criada_em
                 FROM device_identidade WHERE id = 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Vec<u8>>(4)?,
                        r.get::<_, Vec<u8>>(5)?,
                        r.get::<_, String>(6)?,
                    ))
                },
            )
            .optional()?;
        match bruta {
            None => Ok(None),
            Some((conta_id, device_id, perfil, algoritmo, segredo, publica, criada_em)) => {
                Ok(Some(Identidade {
                    conta_id,
                    device_id,
                    perfil: Perfil::do_codigo(&perfil)?,
                    algoritmo: Algoritmo::do_codigo(&algoritmo)?,
                    segredo,
                    publica,
                    criada_em,
                }))
            }
        }
    }

    /// Registra uma signed prekey (vigente ou já aposentada).
    pub fn registrar_signed_prekey(&mut self, spk: &SignedPrekey) -> Resultado<()> {
        self.exigir_conta(spk.conta_id)?;
        self.conn.execute(
            "INSERT INTO signed_prekeys
                (spk_id, conta_id, segredo, publica, assinatura, criada_em, aposentada_em)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                spk.spk_id,
                spk.conta_id,
                spk.segredo,
                spk.publica,
                spk.assinatura,
                spk.criada_em,
                spk.aposentada_em,
            ],
        )?;
        Ok(())
    }

    /// Aposenta a signed prekey (marcação, nunca delete: a janela de
    /// graça de 30 dias precisa da linha — store.md §3.2).
    pub fn aposentar_signed_prekey(&mut self, spk_id: i64, agora: &str) -> Resultado<()> {
        let spk = self.signed_prekey(spk_id)?;
        match spk {
            None => Err(ErroStore::ValorInvalido {
                campo: "spk_id",
                detalhe: format!("signed prekey {spk_id} inexistente"),
            }),
            Some(s) if s.aposentada_em.is_some() => Err(ErroStore::ValorInvalido {
                campo: "spk_id",
                detalhe: format!("signed prekey {spk_id} já aposentada"),
            }),
            Some(_) => {
                self.conn.execute(
                    "UPDATE signed_prekeys SET aposentada_em = ?1 WHERE spk_id = ?2",
                    params![agora, spk_id],
                )?;
                Ok(())
            }
        }
    }

    /// Uma signed prekey pelo id, vigente ou aposentada.
    pub fn signed_prekey(&self, spk_id: i64) -> Resultado<Option<SignedPrekey>> {
        let bruta = self
            .conn
            .query_row(
                "SELECT spk_id, conta_id, segredo, publica, assinatura, criada_em, aposentada_em
                 FROM signed_prekeys WHERE spk_id = ?1",
                [spk_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Vec<u8>>(2)?,
                        r.get::<_, Vec<u8>>(3)?,
                        r.get::<_, Vec<u8>>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, Option<String>>(6)?,
                    ))
                },
            )
            .optional()?;
        Ok(bruta.map(
            |(spk_id, conta_id, segredo, publica, assinatura, criada_em, aposentada_em)| {
                SignedPrekey {
                    spk_id,
                    conta_id,
                    segredo,
                    publica,
                    assinatura,
                    criada_em,
                    aposentada_em,
                }
            },
        ))
    }

    /// A signed prekey vigente (não aposentada) mais recente.
    pub fn signed_prekey_vigente(&self) -> Resultado<Option<SignedPrekey>> {
        let id: Option<i64> = self
            .conn
            .query_row(
                "SELECT spk_id FROM signed_prekeys
                 WHERE aposentada_em IS NULL ORDER BY spk_id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        match id {
            None => Ok(None),
            Some(spk_id) => self.signed_prekey(spk_id),
        }
    }

    /// Registra um lote de prekeys de uso único, numa transação.
    pub fn registrar_prekeys(&mut self, prekeys: &[OneTimePrekey]) -> Resultado<()> {
        let tx = self.conn.transaction()?;
        for prekey in prekeys {
            let existe: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM contas WHERE id = ?1)",
                [prekey.conta_id],
                |r| r.get(0),
            )?;
            if !existe {
                return Err(ErroStore::ContaInexistente {
                    id: prekey.conta_id,
                });
            }
            tx.execute(
                "INSERT INTO one_time_prekeys
                    (prekey_id, conta_id, segredo, publica, criada_em, consumida_em)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    prekey.prekey_id,
                    prekey.conta_id,
                    prekey.segredo,
                    prekey.publica,
                    prekey.criada_em,
                    prekey.consumida_em,
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Uma prekey de uso único, disponível ou consumida.
    pub fn prekey(&self, conta_id: i64, prekey_id: i64) -> Resultado<Option<OneTimePrekey>> {
        let bruta = self
            .conn
            .query_row(
                "SELECT conta_id, prekey_id, segredo, publica, criada_em, consumida_em
                 FROM one_time_prekeys WHERE conta_id = ?1 AND prekey_id = ?2",
                params![conta_id, prekey_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Vec<u8>>(2)?,
                        r.get::<_, Vec<u8>>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, Option<String>>(5)?,
                    ))
                },
            )
            .optional()?;
        Ok(bruta.map(
            |(conta_id, prekey_id, segredo, publica, criada_em, consumida_em)| OneTimePrekey {
                conta_id,
                prekey_id,
                segredo,
                publica,
                criada_em,
                consumida_em,
            },
        ))
    }

    /// Quantas prekeys disponíveis a conta tem — é a contagem que a
    /// política de reposição do módulo OMEMO consome (store.md §8).
    pub fn contar_prekeys_disponiveis(&self, conta_id: i64) -> Resultado<u32> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM one_time_prekeys
             WHERE conta_id = ?1 AND consumida_em IS NULL",
            [conta_id],
            |r| r.get(0),
        )?;
        Ok(n as u32)
    }

    /// O material público do bundle vigente, reunido pra quem monta
    /// e publica o bundle. `None` enquanto não há identidade; uma
    /// identidade sem signed prekey vigente é estado quebrado e o
    /// erro é em voz alta, não um bundle pela metade.
    pub fn material_bundle(&self) -> Resultado<Option<MaterialBundle>> {
        let identidade = match self.identidade()? {
            None => return Ok(None),
            Some(i) => i,
        };
        let spk = match self.signed_prekey_vigente()? {
            None => {
                return Err(ErroStore::Banco {
                    detalhe: "identidade registrada sem signed prekey vigente".to_string(),
                });
            }
            Some(s) => s,
        };
        let mut stmt = self.conn.prepare(
            "SELECT prekey_id, publica FROM one_time_prekeys
             WHERE conta_id = ?1 ORDER BY prekey_id",
        )?;
        let prekeys = stmt
            .query_map([identidade.conta_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(MaterialBundle {
            device_id: identidade.device_id,
            perfil: identidade.perfil,
            algoritmo: identidade.algoritmo,
            identidade_publica: identidade.publica,
            spk_id: spk.spk_id,
            spk_publica: spk.publica,
            spk_assinatura: spk.assinatura,
            prekeys_publicas: prekeys,
        }))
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
