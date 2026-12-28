//! A máquina de negociação c2s — núcleo puro (transporte.md §3).
//!
//! Elementos entram (via `EventoQuadro`), ações saem: enviar um
//! elemento, abrir o stream, iniciar o TLS, sessão pronta. A ordem
//! é a da referência: SASL → resume ou bind → enable de SM, com
//! stream restart pós-STARTTLS e pós-SASL (RFC 6120).
//!
//! SASL é só SCRAM (SHA-256 preferido, SHA-1 aceito), pela crate
//! `sasl`; PLAIN é recusado por desenho — a senha não viaja em
//! claro nem sobre TLS.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use jid::BareJid;
use minidom::Element;
use sasl::client::Mechanism;
use sasl::common::{ChannelBinding, Credentials};

use super::erro::{ErroTransporte, Resultado};
use super::quadro::EventoQuadro;
use super::sm::NS_SM;

pub const NS_SASL: &str = "urn:ietf:params:xml:ns:xmpp-sasl";
pub const NS_TLS: &str = "urn:ietf:params:xml:ns:xmpp-tls";
pub const NS_BIND: &str = "urn:ietf:params:xml:ns:xmpp-bind";

/// O que fazer quando o servidor não oferece STARTTLS
/// (transporte.md §3): exigir é o padrão do serviço; claro só
/// declarado, nunca presumido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoliticaTls {
    Exigir,
    PermitirClaro,
}

/// O que fazer quando o servidor não anuncia SM pós-bind
/// (transporte.md §3): sem ack de SM não existe `confirmada`
/// (api.md §9), então exigir é o padrão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoliticaSm {
    Exigir,
    PermitirAusencia,
}

/// A configuração da negociação. A senha mora aqui e **nunca**
/// aparece em log: o `Debug` é manual e a redige.
pub struct ConfigNegociacao {
    /// A conta do device (bare JID); o usuário SASL é o localpart.
    pub conta: BareJid,
    pub senha: String,
    /// O resource do device (o bind pede este nome).
    pub recurso: String,
    pub politica_tls: PoliticaTls,
    pub politica_sm: PoliticaSm,
}

impl std::fmt::Debug for ConfigNegociacao {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigNegociacao")
            .field("conta", &self.conta)
            .field("senha", &"[segredo]")
            .field("recurso", &self.recurso)
            .field("politica_tls", &self.politica_tls)
            .field("politica_sm", &self.politica_sm)
            .finish()
    }
}

/// Uma ação pra casca executar, na ordem devolvida.
#[derive(Debug)]
pub enum Acao {
    /// (Re)enviar o cabeçalho de abertura de stream.
    EnviarAbertura,
    /// Enviar este elemento serializado.
    Enviar(Element),
    /// Fazer o upgrade STARTTLS da corrente e depois chamar
    /// `ao_tls_estabelecido`.
    IniciarTls,
    /// A sessão estabeleceu; a negociação acabou.
    Pronta(InfoSessao),
}

/// O que a sessão pronta carrega.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoSessao {
    /// O JID completo que o **servidor** devolveu no bind (ou o da
    /// sessão retomada) — nunca o que pedimos.
    pub jid_completo: String,
    /// A sessão de SM estabelecida, se houve enable aceito ou
    /// retomada.
    pub sm: Option<InfoSm>,
    /// Numa retomada aceita, o `h` do `<resumed/>`: quantas das
    /// nossas stanzas o servidor tratou. `None` = sessão nova.
    pub retomada_h: Option<u32>,
    /// Se a corrente final é TLS (pra log e diagnóstico).
    pub tls: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoSm {
    pub previd: String,
    pub max_retomada: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fase {
    Inicio,
    AguardandoFeatures,
    AguardandoProceed,
    AguardandoSasl,
    AguardandoBind,
    AguardandoEnable,
    AguardandoResume,
    Pronta,
}

pub struct Negociacao {
    config: ConfigNegociacao,
    fase: Fase,
    tls_feito: bool,
    sasl_feito: bool,
    mecanismo: Option<Box<dyn Mechanism + Send>>,
    /// Retomada pedida pelo serviço: (previd, h de recebidas,
    /// jid completo da sessão anterior — o `<resumed/>` não o
    /// carrega; quem o conhece é quem segurou a sessão).
    retomada: Option<(String, u32, String)>,
    /// O que a última features pós-SASL anunciou (guardado porque
    /// um `<failed/>` de resume cai pro bind da mesma features).
    bind_oferecido: bool,
    sm_oferecido: bool,
    jid_completo: Option<String>,
    id_bind: String,
}

impl Negociacao {
    pub fn nova(config: ConfigNegociacao, retomada: Option<(String, u32, String)>) -> Self {
        Negociacao {
            config,
            fase: Fase::Inicio,
            tls_feito: false,
            sasl_feito: false,
            mecanismo: None,
            retomada,
            bind_oferecido: false,
            sm_oferecido: false,
            jid_completo: None,
            id_bind: "sereno-bind-1".to_string(),
        }
    }

    /// A primeira ação: abrir o stream.
    pub fn iniciar(&mut self) -> Resultado<Vec<Acao>> {
        if self.fase != Fase::Inicio {
            return Err(ErroTransporte::StanzaInvalida {
                detalhe: "a negociação já começou".to_string(),
            });
        }
        self.fase = Fase::AguardandoFeatures;
        Ok(vec![Acao::EnviarAbertura])
    }

    /// Consome um evento de quadro e devolve as ações.
    pub fn ao_evento(&mut self, evento: &EventoQuadro) -> Resultado<Vec<Acao>> {
        match evento {
            EventoQuadro::AberturaStream { .. } => {
                if self.fase == Fase::AguardandoFeatures {
                    Ok(Vec::new())
                } else {
                    Err(ErroTransporte::StanzaInvalida {
                        detalhe: format!("abertura de stream fora de hora (fase {:?})", self.fase),
                    })
                }
            }
            EventoQuadro::FechoStream => Err(ErroTransporte::ConexaoEncerrada),
            EventoQuadro::Elemento(elemento) => self.ao_elemento(elemento),
        }
    }

    /// A casca fez o upgrade TLS: o stream recomeça.
    pub fn ao_tls_estabelecido(&mut self) -> Resultado<Vec<Acao>> {
        self.tls_feito = true;
        self.fase = Fase::AguardandoFeatures;
        Ok(vec![Acao::EnviarAbertura])
    }

    fn ao_elemento(&mut self, elemento: &Element) -> Resultado<Vec<Acao>> {
        match self.fase {
            Fase::AguardandoFeatures => {
                if elemento.name() == "features" {
                    self.ao_features(elemento)
                } else {
                    Err(ErroTransporte::StanzaInvalida {
                        detalhe: format!("esperava <stream:features>, veio <{}>", elemento.name()),
                    })
                }
            }
            Fase::AguardandoProceed => {
                if elemento.is("proceed", NS_TLS) {
                    Ok(vec![Acao::IniciarTls])
                } else if elemento.is("failure", NS_TLS) {
                    Err(ErroTransporte::TlsRecusado {
                        detalhe: "o servidor recusou o STARTTLS".to_string(),
                    })
                } else {
                    Err(ErroTransporte::StanzaInvalida {
                        detalhe: format!("esperava <proceed/> de TLS, veio <{}>", elemento.name()),
                    })
                }
            }
            Fase::AguardandoSasl => self.ao_sasl(elemento),
            Fase::AguardandoBind => self.ao_bind(elemento),
            Fase::AguardandoEnable => {
                if elemento.is("enabled", NS_SM) {
                    let previd = elemento
                        .attr("id")
                        .ok_or_else(|| ErroTransporte::StanzaInvalida {
                            detalhe: "<enabled/> sem id de sessão".to_string(),
                        })?
                        .to_string();
                    let max = elemento.attr("max").and_then(|m| m.parse::<u32>().ok());
                    self.fase = Fase::Pronta;
                    Ok(vec![Acao::Pronta(InfoSessao {
                        jid_completo: self.jid_completo.clone().unwrap_or_default(),
                        sm: Some(InfoSm {
                            previd,
                            max_retomada: max,
                        }),
                        retomada_h: None,
                        tls: self.tls_feito,
                    })])
                } else if elemento.is("failed", NS_SM) {
                    Err(ErroTransporte::SmRecusado)
                } else {
                    Err(ErroTransporte::StanzaInvalida {
                        detalhe: format!("esperava <enabled/> de SM, veio <{}>", elemento.name()),
                    })
                }
            }
            Fase::AguardandoResume => {
                if elemento.is("resumed", NS_SM) {
                    let h = elemento
                        .attr("h")
                        .and_then(|h| h.parse::<u32>().ok())
                        .ok_or_else(|| ErroTransporte::StanzaInvalida {
                            detalhe: "<resumed/> sem h válido".to_string(),
                        })?;
                    let (previd, _h, jid) = self
                        .retomada
                        .take()
                        .expect("a fase de resume guarda a retomada");
                    self.fase = Fase::Pronta;
                    Ok(vec![Acao::Pronta(InfoSessao {
                        jid_completo: jid,
                        sm: Some(InfoSm {
                            previd,
                            max_retomada: None,
                        }),
                        retomada_h: Some(h),
                        tls: self.tls_feito,
                    })])
                } else if elemento.is("failed", NS_SM) {
                    // A sessão antiga acabou: a perda é declarada
                    // (a casca reconcilia a fila) e a negociação
                    // segue pro bind **desta** features.
                    self.retomada = None;
                    if self.bind_oferecido {
                        self.enviar_bind()
                    } else {
                        Err(ErroTransporte::StanzaInvalida {
                            detalhe: "resume recusado e a features não oferecia bind".to_string(),
                        })
                    }
                } else {
                    Err(ErroTransporte::StanzaInvalida {
                        detalhe: format!(
                            "esperava <resumed/> ou <failed/>, veio <{}>",
                            elemento.name()
                        ),
                    })
                }
            }
            Fase::Inicio | Fase::Pronta => Err(ErroTransporte::StanzaInvalida {
                detalhe: format!(
                    "elemento <{}> fora da negociação (fase {:?})",
                    elemento.name(),
                    self.fase
                ),
            }),
        }
    }

    /// Uma features chegou: decide o próximo passo na ordem
    /// TLS → SASL → resume/bind (transporte.md §3).
    fn ao_features(&mut self, features: &Element) -> Resultado<Vec<Acao>> {
        let starttls = features.get_child("starttls", NS_TLS).is_some();
        let bind = features.get_child("bind", NS_BIND).is_some();
        let sm = features.get_child("sm", NS_SM).is_some();

        if !self.tls_feito {
            if starttls && self.config.politica_tls == PoliticaTls::Exigir {
                self.fase = Fase::AguardandoProceed;
                return Ok(vec![Acao::Enviar(Element::bare("starttls", NS_TLS))]);
            }
            if !starttls && self.config.politica_tls == PoliticaTls::Exigir {
                return Err(ErroTransporte::TlsNaoOferecido);
            }
            // PermitirClaro: o claro é o declarado — com ou sem
            // oferta, nenhum starttls sai daqui.
        }

        if !self.sasl_feito {
            let mecanismos = features.get_child("mechanisms", NS_SASL).ok_or_else(|| {
                ErroTransporte::SaslSemMecanismoAceitavel {
                    oferecidos: Vec::new(),
                }
            })?;
            let oferecidos: Vec<String> = mecanismos
                .children()
                .filter(|c| c.is("mechanism", NS_SASL))
                .map(|c| c.text())
                .collect();
            let (nome, mut mecanismo) = escolher_scram(&oferecidos, &self.config)?;
            let inicial = mecanismo.initial();
            self.mecanismo = Some(mecanismo);
            self.fase = Fase::AguardandoSasl;
            let mut auth = Element::builder("auth", NS_SASL)
                .attr(rxml::xml_ncname!("mechanism").to_owned(), nome)
                .build();
            if !inicial.is_empty() {
                auth.append_text(codificar(&inicial));
            }
            return Ok(vec![Acao::Enviar(auth)]);
        }

        // Pós-SASL: guarda o que esta features oferece (um
        // <failed/> de resume cai pro bind dela) e decide.
        self.bind_oferecido = bind;
        self.sm_oferecido = sm;
        if let Some((previd, h, _jid)) = self.retomada.clone() {
            let resume = Element::builder("resume", NS_SM)
                .attr(rxml::xml_ncname!("h").to_owned(), h.to_string())
                .attr(rxml::xml_ncname!("previd").to_owned(), previd)
                .build();
            self.fase = Fase::AguardandoResume;
            return Ok(vec![Acao::Enviar(resume)]);
        }
        if bind {
            return self.enviar_bind();
        }
        Err(ErroTransporte::StanzaInvalida {
            detalhe: "features pós-SASL sem bind e sem retomada".to_string(),
        })
    }

    /// Um elemento SASL chegou (challenge, success ou failure).
    fn ao_sasl(&mut self, elemento: &Element) -> Resultado<Vec<Acao>> {
        if elemento.is("challenge", NS_SASL) {
            let mecanismo = self
                .mecanismo
                .as_mut()
                .expect("a fase de SASL guarda o mecanismo");
            let desafio = decodificar(&elemento.text())?;
            let resposta = mecanismo
                .response(&desafio)
                .map_err(|_| ErroTransporte::SaslDivergente)?;
            let mut el = Element::bare("response", NS_SASL);
            if !resposta.is_empty() {
                el.append_text(codificar(&resposta));
            }
            Ok(vec![Acao::Enviar(el)])
        } else if elemento.is("success", NS_SASL) {
            let mecanismo = self
                .mecanismo
                .as_mut()
                .expect("a fase de SASL guarda o mecanismo");
            let dados = decodificar(&elemento.text())?;
            // A crate confere a assinatura do servidor: success
            // com prova errada é divergência, não sessão.
            mecanismo
                .success(&dados)
                .map_err(|_| ErroTransporte::SaslDivergente)?;
            self.sasl_feito = true;
            self.mecanismo = None;
            self.fase = Fase::AguardandoFeatures;
            Ok(vec![Acao::EnviarAbertura])
        } else if elemento.is("failure", NS_SASL) {
            let condicao = elemento
                .children()
                .next()
                .map(|c| c.name().to_string())
                .unwrap_or_else(|| "failure".to_string());
            Err(ErroTransporte::SaslRecusado { condicao })
        } else {
            Err(ErroTransporte::StanzaInvalida {
                detalhe: format!("esperava elemento SASL, veio <{}>", elemento.name()),
            })
        }
    }

    /// O IQ de bind que pede o resource do device.
    fn enviar_bind(&mut self) -> Resultado<Vec<Acao>> {
        let bind = Element::builder("bind", NS_BIND)
            .append(
                Element::builder("resource", NS_BIND)
                    .append(self.config.recurso.clone())
                    .build(),
            )
            .build();
        let iq = Element::builder("iq", "jabber:client")
            .attr(rxml::xml_ncname!("type").to_owned(), "set")
            .attr(rxml::xml_ncname!("id").to_owned(), self.id_bind.clone())
            .append(bind)
            .build();
        self.fase = Fase::AguardandoBind;
        Ok(vec![Acao::Enviar(iq)])
    }

    /// A resposta do bind chegou.
    fn ao_bind(&mut self, elemento: &Element) -> Resultado<Vec<Acao>> {
        if !elemento.is("iq", "jabber:client") {
            return Err(ErroTransporte::StanzaInvalida {
                detalhe: format!("esperava o IQ de bind, veio <{}>", elemento.name()),
            });
        }
        if elemento.attr("id") != Some(self.id_bind.as_str()) {
            return Err(ErroTransporte::StanzaInvalida {
                detalhe: "IQ com id que não é o do bind".to_string(),
            });
        }
        match elemento.attr("type") {
            Some("result") => {
                let jid = elemento
                    .get_child("bind", NS_BIND)
                    .and_then(|b| b.get_child("jid", NS_BIND))
                    .map(|j| j.text())
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| ErroTransporte::StanzaInvalida {
                        detalhe: "o resultado do bind não trouxe <jid>".to_string(),
                    })?;
                self.jid_completo = Some(jid);
                if self.sm_oferecido {
                    self.fase = Fase::AguardandoEnable;
                    Ok(vec![Acao::Enviar(elemento_enable())])
                } else {
                    match self.config.politica_sm {
                        PoliticaSm::Exigir => Err(ErroTransporte::SmNaoOferecido),
                        PoliticaSm::PermitirAusencia => {
                            self.fase = Fase::Pronta;
                            Ok(vec![Acao::Pronta(InfoSessao {
                                jid_completo: self.jid_completo.clone().unwrap_or_default(),
                                sm: None,
                                retomada_h: None,
                                tls: self.tls_feito,
                            })])
                        }
                    }
                }
            }
            Some("error") => {
                let condicao = elemento
                    .get_child("error", "jabber:client")
                    .and_then(|e| {
                        e.children()
                            .find(|c| c.ns() == "urn:ietf:params:xml:ns:xmpp-stanzas")
                    })
                    .map(|c| c.name().to_string())
                    .unwrap_or_else(|| "desconhecida".to_string());
                Err(ErroTransporte::BindRecusado { condicao })
            }
            outro => Err(ErroTransporte::StanzaInvalida {
                detalhe: format!("IQ de bind com type inesperado: {outro:?}"),
            }),
        }
    }
}

/// Escolhe o mecanismo: SCRAM-SHA-256 primeiro, SCRAM-SHA-1
/// depois; nenhum dos dois = recusa nomeada com o que foi
/// oferecido. PLAIN nunca é escolhido (transporte.md §3).
fn escolher_scram(
    oferecidos: &[String],
    config: &ConfigNegociacao,
) -> Resultado<(String, Box<dyn Mechanism + Send>)> {
    let credenciais = credenciais(config);
    if oferecidos.iter().any(|m| m == "SCRAM-SHA-256") {
        let mecanismo =
            sasl::client::mechanisms::Scram::<sasl::common::scram::Sha256>::from_credentials(
                credenciais,
            )
            .map_err(|_| ErroTransporte::SaslDivergente)?;
        Ok(("SCRAM-SHA-256".to_string(), Box::new(mecanismo)))
    } else if oferecidos.iter().any(|m| m == "SCRAM-SHA-1") {
        let mecanismo =
            sasl::client::mechanisms::Scram::<sasl::common::scram::Sha1>::from_credentials(
                credenciais,
            )
            .map_err(|_| ErroTransporte::SaslDivergente)?;
        Ok(("SCRAM-SHA-1".to_string(), Box::new(mecanismo)))
    } else {
        Err(ErroTransporte::SaslSemMecanismoAceitavel {
            oferecidos: oferecidos.to_vec(),
        })
    }
}

/// Monta as credenciais SASL da conta (usuário = localpart do JID,
/// sem authzid: o device fala por si).
pub(crate) fn credenciais(config: &ConfigNegociacao) -> Credentials {
    Credentials::default()
        .with_username(
            config
                .conta
                .node()
                .map(|n| n.as_str())
                .unwrap_or("")
                .to_string(),
        )
        .with_password(config.senha.clone())
        // Channel binding declarado como None de propósito: a
        // costura de canal não expõe o vínculo TLS, então este
        // cliente NÃO suporta channel binding e o gs2 do
        // client-first tem que dizer "n". O default da crate
        // (`Unsupported`) gera o gs2 "y" ("suporto, mas acho que o
        // servidor não") — e servidor que anuncia -PLUS é obrigado
        // a recusar o "y" com malformed-request (RFC 5802 §6,
        // proteção contra downgrade; é a recusa que a primeira
        // prova viva do transporte tomou do Prosody real,
        // sereno#19 — o Cochicho já tinha pago o mesmo preço na
        // prova do lauda#314).
        .with_channel_binding(ChannelBinding::None)
}

/// Codifica o payload SASL (base64 padrão, RFC 6120 §6.1).
pub(crate) fn codificar(payload: &[u8]) -> String {
    BASE64.encode(payload)
}

/// Decodifica o payload SASL do servidor; payload que não é
/// base64 é divergência do par, nomeada.
pub(crate) fn decodificar(texto: &str) -> Resultado<Vec<u8>> {
    BASE64
        .decode(texto.trim())
        .map_err(|_| ErroTransporte::StanzaInvalida {
            detalhe: "payload SASL do servidor não é base64".to_string(),
        })
}

/// O `<enable/>` de SM, sempre pedindo retomada.
pub(crate) fn elemento_enable() -> Element {
    Element::builder("enable", NS_SM)
        .attr(rxml::xml_ncname!("resume").to_owned(), "true")
        .build()
}
