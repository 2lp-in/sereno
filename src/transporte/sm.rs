//! A máquina de contadores do XEP-0198 (stream management) —
//! núcleo puro, espelho do lado cliente da referência
//! (referencia-protocolo.md §3.4; desenho em transporte.md §4).
//!
//! O estado vive **em memória**: contadores, `previd` e a fila de
//! enviadas não-confirmadas. SM cobre a queda da conexão, não a do
//! processo — persistir este estado está recusado no desenho.

use std::collections::VecDeque;

use minidom::Element;

use super::erro::{ErroTransporte, Resultado};

/// Namespace do stream management (XEP-0198).
pub const NS_SM: &str = "urn:xmpp:sm:3";

/// Uma stanza enviada sob SM, com a entrega do store a que ela
/// corresponde (`None` = stanza de protocolo das camadas de cima,
/// sem linha na `entrega`).
#[derive(Debug, Clone)]
pub struct StanzaRastreada {
    pub entrega: Option<i64>,
    pub elemento: Element,
}

/// O desfecho da reconciliação de contadores num `<resumed/>`:
/// o prefixo que o servidor confirmou e o resto da fila, que a
/// sessão morta não confirma mais (transporte.md §4 — nada de
/// reenvio silencioso: quem decide é a camada de cima).
#[derive(Debug)]
pub struct Retomada {
    pub confirmadas: Vec<StanzaRastreada>,
    pub restantes: Vec<StanzaRastreada>,
}

pub struct MaquinaSm {
    ativa: bool,
    previd: Option<String>,
    max_retomada: Option<u32>,
    /// Stanzas recebidas e tratadas — o `h` dos nossos `<a/>` e do
    /// `<resume/>` (módulo 2³²).
    h_recebidas: u32,
    /// Total de stanzas enviadas sob esta sessão de SM (módulo 2³²
    /// na aritmética de ack; a fila guarda as não-confirmadas).
    total_enviadas: u32,
    fila: VecDeque<StanzaRastreada>,
}

impl Default for MaquinaSm {
    fn default() -> Self {
        Self::nova()
    }
}

impl MaquinaSm {
    pub fn nova() -> Self {
        MaquinaSm {
            ativa: false,
            previd: None,
            max_retomada: None,
            h_recebidas: 0,
            total_enviadas: 0,
            fila: VecDeque::new(),
        }
    }

    pub fn ativa(&self) -> bool {
        self.ativa
    }

    pub fn previd(&self) -> Option<&str> {
        self.previd.as_deref()
    }

    pub fn max_retomada(&self) -> Option<u32> {
        self.max_retomada
    }

    pub fn h_recebidas(&self) -> u32 {
        self.h_recebidas
    }

    pub fn nao_confirmadas(&self) -> usize {
        self.fila.len()
    }

    /// O servidor aceitou o `<enable/>`: a sessão de SM nasce com
    /// este `previd` e contadores zerados (XEP-0198 §3 — sessão
    /// nova, contagem nova). A fila tem de estar vazia aqui: quem
    /// chama encerra a sessão anterior antes (a casca garante;
    /// fila herdada seria estado de duas sessões misturado).
    pub fn ao_habilitar(&mut self, previd: String, max_retomada: Option<u32>) {
        debug_assert!(
            self.fila.is_empty(),
            "enable com fila da sessão anterior: a casca não encerrou a sessão morta"
        );
        self.ativa = true;
        self.previd = Some(previd);
        self.max_retomada = max_retomada;
        self.h_recebidas = 0;
        self.total_enviadas = 0;
        self.fila.clear();
    }

    /// Registra uma stanza que saiu pela corrente sob SM ativo.
    pub fn registrar_envio(&mut self, stanza: StanzaRastreada) {
        if self.ativa {
            self.total_enviadas = self.total_enviadas.wrapping_add(1);
            self.fila.push_back(stanza);
        }
    }

    /// Registra uma stanza recebida e tratada: o `h` avança com
    /// wrap módulo 2³².
    pub fn registrar_recebimento(&mut self) {
        if self.ativa {
            self.h_recebidas = self.h_recebidas.wrapping_add(1);
        }
    }

    /// O `<a/>` que responde a um `<r/>` do servidor.
    pub fn elemento_ack(&self) -> Resultado<Element> {
        Ok(Element::builder("a", NS_SM)
            .attr(
                rxml::xml_ncname!("h").to_owned(),
                self.h_recebidas.to_string(),
            )
            .build())
    }

    /// O `<r/>` que pede a contagem do servidor.
    pub fn elemento_pedir_ack() -> Element {
        Element::bare("r", NS_SM)
    }

    /// O `<resume/>` da retomada, se há `previd` vivo.
    pub fn elemento_resume(&self) -> Resultado<Option<Element>> {
        let Some(previd) = &self.previd else {
            return Ok(None);
        };
        Ok(Some(
            Element::builder("resume", NS_SM)
                .attr(
                    rxml::xml_ncname!("h").to_owned(),
                    self.h_recebidas.to_string(),
                )
                .attr(
                    rxml::xml_ncname!("previd").to_owned(),
                    previd.clone(),
                )
                .build(),
        ))
    }

    /// Processa o `h` de um `<a/>` (ou de um `<resumed/>`):
    /// devolve o prefixo da fila que o servidor confirmou, na
    /// ordem de envio. `h` além do total enviado é erro de stream
    /// (`ack-alem-do-enviado`).
    pub fn processar_ack(&mut self, h: u32) -> Resultado<Vec<StanzaRastreada>> {
        if !self.ativa {
            return Err(ErroTransporte::StanzaInvalida {
                detalhe: "ack de SM sem sessão ativa".to_string(),
            });
        }
        let ja_confirmadas = self
            .total_enviadas
            .wrapping_sub(self.fila.len() as u32);
        let delta = h.wrapping_sub(ja_confirmadas);
        if delta as usize > self.fila.len() {
            return Err(ErroTransporte::AckAlemDoEnviado {
                h,
                enviadas: self.total_enviadas,
            });
        }
        let mut confirmadas = Vec::with_capacity(delta as usize);
        for _ in 0..delta {
            if let Some(stanza) = self.fila.pop_front() {
                confirmadas.push(stanza);
            }
        }
        Ok(confirmadas)
    }

    /// Reconcilia a fila com o `h` do `<resumed/>`: o prefixo
    /// confirmado sai como `confirmadas`; o resto sai como
    /// `restantes` e a fila esvazia (a sessão continua, mas
    /// aquelas stanzas o servidor não confirmou — transporte.md §4).
    pub fn ao_retomar(&mut self, h_servidor: u32) -> Resultado<Retomada> {
        let confirmadas = self.processar_ack(h_servidor)?;
        let restantes: Vec<StanzaRastreada> = self.fila.drain(..).collect();
        Ok(Retomada {
            confirmadas,
            restantes,
        })
    }

    /// A sessão de SM morreu (resume recusado, processo novo):
    /// devolve as não-confirmadas e apaga `previd` e contadores.
    pub fn encerrar_sessao(&mut self) -> Resultado<Vec<StanzaRastreada>> {
        let restantes: Vec<StanzaRastreada> = self.fila.drain(..).collect();
        self.ativa = false;
        self.previd = None;
        self.max_retomada = None;
        self.h_recebidas = 0;
        self.total_enviadas = 0;
        Ok(restantes)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn rastreada(entrega: i64) -> StanzaRastreada {
        StanzaRastreada {
            entrega: Some(entrega),
            elemento: Element::bare("message", "jabber:client"),
        }
    }

    /// A aritmética de ack no wrap de 2³²: contadores colados no
    /// teto continuam confirmando prefixo, e `h` que "voltou" além
    /// do enviado é erro, não confirmação fantasma.
    #[test]
    fn ack_no_wrap_de_2_32() {
        let mut sm = MaquinaSm::nova();
        sm.ao_habilitar("p".to_string(), None);
        // Semeia os contadores no fim do ciclo (a fila é o estado;
        // o total é o que a aritmética lê).
        sm.total_enviadas = u32::MAX - 1;
        sm.registrar_envio(rastreada(1));
        sm.registrar_envio(rastreada(2));
        sm.registrar_envio(rastreada(3));
        // total agora é 1 (MAX-1 + 3 com wrap); h=0 confirma 2.
        let confirmadas = sm.processar_ack(0).expect("ack no wrap");
        assert_eq!(confirmadas.len(), 2);
        let confirmadas = sm.processar_ack(1).expect("ack final");
        assert_eq!(confirmadas.len(), 1);
        let erro = sm.processar_ack(2).unwrap_err();
        assert_eq!(erro.codigo(), "ack-alem-do-enviado");
    }

    /// O `h` de recebidas também envolve: MAX tratadas + 1 = 0.
    #[test]
    fn h_recebidas_no_wrap() {
        let mut sm = MaquinaSm::nova();
        sm.ao_habilitar("p".to_string(), None);
        sm.h_recebidas = u32::MAX;
        sm.registrar_recebimento();
        assert_eq!(sm.h_recebidas(), 0);
        let ack = sm.elemento_ack().expect("ack");
        assert_eq!(ack.attr("h"), Some("0"));
    }
}
