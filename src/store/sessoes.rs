//! Feature sessões OMEMO (store.md §3.3) e o cache de dispositivos
//! remotos. A regra dura da §3.3.1 mora aqui: processou mensagem, o
//! estado novo está gravado antes de qualquer efeito externo —
//! `gravar_sessao` é a escrita que o chamador faz antes de entregar
//! ou de pôr a stanza no fio.

use rusqlite::{OptionalExtension, params};

use super::Store;
use super::erro::{ErroStore, Resultado};
use super::eventos::{NovoEventoDecifragem, inserir_evento};
use super::tempo;
use super::tipos::*;

/// Janela de graça da signed prekey aposentada (store.md §3.2).
const GRACA_SPK_SEGUNDOS: i64 = 30 * 86_400;

impl Store {
    /// Nascimento de sessão, a transação da §5.1: valida a spk do kex
    /// (desconhecida → `sessao-raiz-de-bundle-morto`; aposentada além
    /// da graça → `kex-spk-id-divergente`), marca a prekey consumida
    /// (desconhecida ou já consumida → `kex-prekey-desconhecida`),
    /// insere a sessão e grava o evento `ok` — ou tudo, ou nada:
    /// qualquer recusa desfaz a transação inteira e a prekey segue
    /// disponível.
    pub fn nascer_sessao(&mut self, nascimento: &NascimentoSessao) -> Resultado<()> {
        let tx = self.conn.transaction()?;
        let conta_existe: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM contas WHERE id = ?1)",
            [nascimento.conta_id],
            |r| r.get(0),
        )?;
        if !conta_existe {
            return Err(ErroStore::ContaInexistente {
                id: nascimento.conta_id,
            });
        }

        // A spk do kex tem de ser uma que este store publicou.
        let aposentada_em: Option<Option<String>> = tx
            .query_row(
                "SELECT aposentada_em FROM signed_prekeys
                 WHERE spk_id = ?1 AND conta_id = ?2",
                params![nascimento.spk_id, nascimento.conta_id],
                |r| r.get(0),
            )
            .optional()?;
        match aposentada_em {
            None => {
                return Err(ErroStore::SessaoRaizDeBundleMorto {
                    spk_id: nascimento.spk_id,
                });
            }
            Some(Some(aposentada)) => {
                let aposentada_unix = tempo::iso_para_unix(&aposentada).ok_or_else(|| {
                    ErroStore::CarimboInvalido {
                        valor: aposentada.clone(),
                    }
                })?;
                let agora_unix = tempo::iso_para_unix(&nascimento.agora).ok_or_else(|| {
                    ErroStore::CarimboInvalido {
                        valor: nascimento.agora.clone(),
                    }
                })?;
                if agora_unix > aposentada_unix + GRACA_SPK_SEGUNDOS {
                    return Err(ErroStore::KexSpkIdDivergente {
                        spk_id: nascimento.spk_id,
                    });
                }
            }
            Some(None) => {}
        }

        // A prekey referenciada tem de existir e estar disponível;
        // o consumo é marcação, na mesma transação.
        if let Some(prekey_id) = nascimento.prekey_id {
            let consumida_em: Option<Option<String>> = tx
                .query_row(
                    "SELECT consumida_em FROM one_time_prekeys
                     WHERE conta_id = ?1 AND prekey_id = ?2",
                    params![nascimento.conta_id, prekey_id],
                    |r| r.get(0),
                )
                .optional()?;
            match consumida_em {
                Some(None) => {
                    tx.execute(
                        "UPDATE one_time_prekeys SET consumida_em = ?1
                         WHERE conta_id = ?2 AND prekey_id = ?3",
                        params![nascimento.agora, nascimento.conta_id, prekey_id],
                    )?;
                }
                _ => {
                    return Err(ErroStore::KexPrekeyDesconhecida { prekey_id });
                }
            }
        }

        // Sessão pra esta chave já existe? Nascer de novo é erro do
        // chamador — e desfaz tudo, inclusive o consumo acima.
        let ja_existe: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessoes
             WHERE conta_id = ?1 AND jid_remoto = ?2 AND device_remoto_id = ?3 AND perfil = ?4)",
            params![
                nascimento.conta_id,
                nascimento.jid_remoto,
                nascimento.device_remoto_id,
                nascimento.perfil.codigo(),
            ],
            |r| r.get(0),
        )?;
        if ja_existe {
            return Err(ErroStore::SessaoJaExiste);
        }
        tx.execute(
            "INSERT INTO sessoes
                (conta_id, jid_remoto, device_remoto_id, perfil, estado, formato_versao,
                 criada_em, atualizada_em, ultima_mensagem_em)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?7)",
            params![
                nascimento.conta_id,
                nascimento.jid_remoto,
                nascimento.device_remoto_id,
                nascimento.perfil.codigo(),
                nascimento.estado,
                nascimento.formato_versao,
                nascimento.agora,
            ],
        )?;

        // O evento `ok` fecha a transação (§5.1): nasceu, consumiu e
        // logou — ou nada disso aconteceu.
        inserir_evento(
            &tx,
            &NovoEventoDecifragem {
                conta_id: nascimento.conta_id,
                jid_remoto: nascimento.jid_remoto.clone(),
                device_remoto_id: Some(nascimento.device_remoto_id),
                perfil: nascimento.perfil,
                direcao: Direcao::Entrada,
                resultado: ResultadoDecifragem::Ok,
                estagio: None,
                stanza_crua: None,
                agora: nascimento.agora.clone(),
            },
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Grava (insere ou substitui) o estado de uma sessão — o avanço
    /// de ratchet da §5.2, que o chamador faz **antes** do efeito
    /// externo.
    pub fn gravar_sessao(&mut self, sessao: &SessaoOmemo) -> Resultado<()> {
        self.exigir_conta(sessao.conta_id)?;
        self.conn.execute(
            "INSERT INTO sessoes
                (conta_id, jid_remoto, device_remoto_id, perfil, estado, formato_versao,
                 criada_em, atualizada_em, ultima_mensagem_em)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (conta_id, jid_remoto, device_remoto_id, perfil) DO UPDATE SET
                estado = excluded.estado,
                formato_versao = excluded.formato_versao,
                atualizada_em = excluded.atualizada_em,
                ultima_mensagem_em = excluded.ultima_mensagem_em",
            params![
                sessao.conta_id,
                sessao.jid_remoto,
                sessao.device_remoto_id,
                sessao.perfil.codigo(),
                sessao.estado,
                sessao.formato_versao,
                sessao.criada_em,
                sessao.atualizada_em,
                sessao.ultima_mensagem_em,
            ],
        )?;
        Ok(())
    }

    /// A sessão com um device, num perfil.
    pub fn sessao(
        &self,
        conta_id: i64,
        jid_remoto: &str,
        device_remoto_id: i64,
        perfil: Perfil,
    ) -> Resultado<Option<SessaoOmemo>> {
        let bruta = self
            .conn
            .query_row(
                "SELECT conta_id, jid_remoto, device_remoto_id, perfil, estado,
                        formato_versao, criada_em, atualizada_em, ultima_mensagem_em
                 FROM sessoes
                 WHERE conta_id = ?1 AND jid_remoto = ?2 AND device_remoto_id = ?3 AND perfil = ?4",
                params![conta_id, jid_remoto, device_remoto_id, perfil.codigo()],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Vec<u8>>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, Option<String>>(8)?,
                    ))
                },
            )
            .optional()?;
        match bruta {
            None => Ok(None),
            Some((conta_id, jid, device, perfil, estado, formato, criada, atualizada, ultima)) => {
                Ok(Some(SessaoOmemo {
                    conta_id,
                    jid_remoto: jid,
                    device_remoto_id: device,
                    perfil: Perfil::do_codigo(&perfil)?,
                    estado,
                    formato_versao: formato,
                    criada_em: criada,
                    atualizada_em: atualizada,
                    ultima_mensagem_em: ultima,
                }))
            }
        }
    }

    /// Todas as sessões com um contato — a iteração do fan-out
    /// multi-device (store.md §3.3).
    pub fn sessoes_do_contato(
        &self,
        conta_id: i64,
        jid_remoto: &str,
    ) -> Resultado<Vec<SessaoOmemo>> {
        let mut stmt = self.conn.prepare(
            "SELECT device_remoto_id, perfil FROM sessoes
             WHERE conta_id = ?1 AND jid_remoto = ?2 ORDER BY device_remoto_id, perfil",
        )?;
        let chaves = stmt
            .query_map(params![conta_id, jid_remoto], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut sessoes = Vec::with_capacity(chaves.len());
        for (device, perfil) in chaves {
            let perfil = Perfil::do_codigo(&perfil)?;
            if let Some(s) = self.sessao(conta_id, jid_remoto, device, perfil)? {
                sessoes.push(s);
            }
        }
        Ok(sessoes)
    }

    /// Sincroniza o cache com a devicelist vigente do contato: os
    /// devices listados ficam `ativo = 1` com `visto_em = agora`; os
    /// conhecidos que sumiram da lista ficam `ativo = 0`.
    pub fn sincronizar_dispositivos(
        &mut self,
        conta_id: i64,
        jid_remoto: &str,
        device_ids: &[i64],
        agora: &str,
    ) -> Resultado<()> {
        self.exigir_conta(conta_id)?;
        let tx = self.conn.transaction()?;
        for device in device_ids {
            tx.execute(
                "INSERT INTO dispositivos_remotos
                    (conta_id, jid_remoto, device_remoto_id, visto_em, ativo)
                 VALUES (?1, ?2, ?3, ?4, 1)
                 ON CONFLICT (conta_id, jid_remoto, device_remoto_id) DO UPDATE SET
                    visto_em = excluded.visto_em, ativo = 1",
                params![conta_id, jid_remoto, device, agora],
            )?;
        }
        if device_ids.is_empty() {
            tx.execute(
                "UPDATE dispositivos_remotos SET ativo = 0
                 WHERE conta_id = ?1 AND jid_remoto = ?2",
                params![conta_id, jid_remoto],
            )?;
        } else {
            let marcadores = vec!["?"; device_ids.len()].join(", ");
            let sql = format!(
                "UPDATE dispositivos_remotos SET ativo = 0
                 WHERE conta_id = ? AND jid_remoto = ? AND device_remoto_id NOT IN ({marcadores})"
            );
            let mut valores: Vec<&dyn rusqlite::types::ToSql> = vec![&conta_id, &jid_remoto];
            for device in device_ids {
                valores.push(device);
            }
            tx.execute(&sql, valores.as_slice())?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Os devices conhecidos de um contato, ativos e inativos.
    pub fn dispositivos_do_contato(
        &self,
        conta_id: i64,
        jid_remoto: &str,
    ) -> Resultado<Vec<DispositivoRemoto>> {
        let mut stmt = self.conn.prepare(
            "SELECT conta_id, jid_remoto, device_remoto_id, visto_em, ativo
             FROM dispositivos_remotos
             WHERE conta_id = ?1 AND jid_remoto = ?2 ORDER BY device_remoto_id",
        )?;
        let linhas = stmt.query_map(params![conta_id, jid_remoto], |r| {
            Ok(DispositivoRemoto {
                conta_id: r.get(0)?,
                jid_remoto: r.get(1)?,
                device_remoto_id: r.get(2)?,
                visto_em: r.get(3)?,
                ativo: r.get::<_, i64>(4)? != 0,
            })
        })?;
        Ok(linhas.collect::<Result<Vec<_>, _>>()?)
    }
}
