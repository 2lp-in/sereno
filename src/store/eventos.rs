//! Feature eventos de decifragem (store.md §3.5): o log permanente
//! de que recusa de decifragem é evento com estágio nomeado, nunca
//! crash. O vocabulário de estágios é fechado — estágio novo exige
//! alteração da spec, e este módulo recusa o que não conhece.

use rusqlite::{params, Connection};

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

/// Valida a forma do evento contra a spec: `ok` não tem estágio nem
/// stanza; recusa tem estágio, e do vocabulário fechado.
fn validar(evento: &NovoEventoDecifragem) -> Resultado<()> {
    match evento.resultado {
        ResultadoDecifragem::Ok => {
            if evento.estagio.is_some() {
                return Err(ErroStore::EstagioIncompativel {
                    detalhe: "evento de sucesso com estágio de recusa".to_string(),
                });
            }
            if evento.stanza_crua.is_some() {
                return Err(ErroStore::EstagioIncompativel {
                    detalhe: "stanza crua só se guarda em recusa (store.md §3.5)".to_string(),
                });
            }
        }
        ResultadoDecifragem::Recusa => match &evento.estagio {
            None => {
                return Err(ErroStore::EstagioIncompativel {
                    detalhe: "recusa sem estágio nomeado".to_string(),
                });
            }
            Some(estagio) if !ESTAGIOS.contains(&estagio.as_str()) => {
                return Err(ErroStore::EstagioDesconhecido {
                    estagio: estagio.clone(),
                });
            }
            Some(_) => {}
        },
    }
    Ok(())
}

/// Insere o evento numa conexão qualquer — é o passo que o
/// nascimento de sessão inclui na transação dele (store.md §5.1).
pub(crate) fn inserir_evento(conn: &Connection, evento: &NovoEventoDecifragem) -> Resultado<i64> {
    validar(evento)?;
    conn.execute(
        "INSERT INTO decifragem_eventos
            (conta_id, jid_remoto, device_remoto_id, perfil, direcao, resultado,
             estagio, stanza_crua, criada_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            evento.conta_id,
            evento.jid_remoto,
            evento.device_remoto_id,
            evento.perfil.codigo(),
            evento.direcao.codigo(),
            evento.resultado.codigo(),
            evento.estagio,
            evento.stanza_crua,
            evento.agora,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

impl Store {
    /// Registra um evento de decifragem e devolve o id. Evento que
    /// não se escreve é falha de operação, não da mensagem — e o
    /// caminho de decifragem nunca processa sem store
    /// (store.md §5.3).
    pub fn registrar_evento(&mut self, evento: &NovoEventoDecifragem) -> Resultado<i64> {
        self.exigir_conta(evento.conta_id)?;
        inserir_evento(&self.conn, evento)
    }

    /// Os eventos mais recentes de uma conta, do mais novo pro mais
    /// velho, até `limite`.
    pub fn eventos_recentes(&self, conta_id: i64, limite: u32) -> Resultado<Vec<EventoDecifragem>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, conta_id, jid_remoto, device_remoto_id, perfil, direcao,
                    resultado, estagio, stanza_crua, criada_em
             FROM decifragem_eventos WHERE conta_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let linhas = stmt.query_map(params![conta_id, limite], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, String>(9)?,
            ))
        })?;
        let mut eventos = Vec::new();
        for linha in linhas {
            let (id, conta_id, jid, device, perfil, direcao, resultado, estagio, stanza, criada) =
                linha?;
            eventos.push(EventoDecifragem {
                id,
                conta_id,
                jid_remoto: jid,
                device_remoto_id: device,
                perfil: Perfil::do_codigo(&perfil)?,
                direcao: Direcao::do_codigo(&direcao)?,
                resultado: if resultado == "ok" {
                    ResultadoDecifragem::Ok
                } else {
                    ResultadoDecifragem::Recusa
                },
                estagio,
                stanza_crua: stanza,
                criada_em: criada,
            });
        }
        Ok(eventos)
    }
}
