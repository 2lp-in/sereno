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
use sasl::common::Credentials;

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
    mecanismo: Option<Box<dyn Mechanism>>,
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
    pub fn nova(
        config: ConfigNegociacao,
        retomada: Option<(String, u32, String)>,
    ) -> Self {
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
        Err(ErroTransporte::NaoImplementado {
            operacao: "negociacao.iniciar",
        })
    }

    /// Consome um evento de quadro e devolve as ações.
    pub fn ao_evento(&mut self, _evento: &EventoQuadro) -> Resultado<Vec<Acao>> {
        Err(ErroTransporte::NaoImplementado {
            operacao: "negociacao.ao_evento",
        })
    }

    /// A casca fez o upgrade TLS: o stream recomeça.
    pub fn ao_tls_estabelecido(&mut self) -> Resultado<Vec<Acao>> {
        Err(ErroTransporte::NaoImplementado {
            operacao: "negociacao.ao_tls_estabelecido",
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
