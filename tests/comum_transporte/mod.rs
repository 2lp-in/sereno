//! Helpers compartilhados das suítes do transporte: configuração
//! de bancada, o provedor SCRAM do servidor roteirizado (a outra
//! ponta da troca é a própria crate `sasl`, lado servidor) e o
//! motorista que alimenta a negociação com XML de verdade pelo
//! leitor de quadros.

#![allow(dead_code)]

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use jid::BareJid;
use sasl::common::Identity;
use sasl::secret::Pbkdf2Sha1;
use sasl::server::mechanisms::Scram as ScramServidor;
use sasl::server::{Mechanism as _, Provider, ProviderError, Response};
use sasl::common::ChannelBinding;
use sasl::common::scram::Sha1;

use sereno::transporte::negociacao::{
    ConfigNegociacao, PoliticaSm, PoliticaTls,
};
use sereno::transporte::quadro::LeitorDeQuadros;

pub const CONTA: &str = "dona@exemplo.org";
pub const SENHA: &str = "senha-de-bancada";
pub const RECURSO: &str = "sereno";
pub const JID_COMPLETO: &str = "dona@exemplo.org/sereno";

pub fn config(politica_tls: PoliticaTls, politica_sm: PoliticaSm) -> ConfigNegociacao {
    ConfigNegociacao {
        conta: BareJid::new(CONTA).unwrap(),
        senha: SENHA.to_string(),
        recurso: RECURSO.to_string(),
        politica_tls,
        politica_sm,
    }
}

/// A abertura de stream que um servidor manda.
pub const ABERTURA: &str = "<stream:stream xmlns='jabber:client' \
    xmlns:stream='http://etherx.jabber.org/streams' \
    from='exemplo.org' to='dona@exemplo.org' id='stream-1' version='1.0'>";

/// Features pré-TLS: STARTTLS + mecanismos.
pub const FEATURES_TLS: &str = "<stream:features>\
    <starttls xmlns='urn:ietf:params:xml:ns:xmpp-tls'/>\
    <mechanisms xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>\
    <mechanism>SCRAM-SHA-1</mechanism></mechanisms></stream:features>";

/// Features pós-TLS: só mecanismos (SCRAM-SHA-1).
pub const FEATURES_SASL: &str = "<stream:features>\
    <mechanisms xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>\
    <mechanism>SCRAM-SHA-1</mechanism></mechanisms></stream:features>";

/// Features pós-SASL: bind + SM.
pub const FEATURES_BIND_SM: &str = "<stream:features>\
    <bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'/>\
    <sm xmlns='urn:xmpp:sm:3'/></stream:features>";

/// Features pós-SASL: só bind, sem SM.
pub const FEATURES_BIND: &str = "<stream:features>\
    <bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'/></stream:features>";

pub const PROCEED: &str = "<proceed xmlns='urn:ietf:params:xml:ns:xmpp-tls'/>";

pub fn resultado_bind(id: &str) -> String {
    format!(
        "<iq type='result' id='{id}' from='exemplo.org'>\
         <bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'>\
         <jid>{JID_COMPLETO}</jid></bind></iq>"
    )
}

pub fn enabled(id: &str) -> String {
    format!("<enabled xmlns='urn:xmpp:sm:3' id='{id}' resume='true' max='300'/>")
}

/// O provedor de segredo do servidor roteirizado: a senha da
/// conta de bancada, derivada com sal fixo.
pub struct ProvedorTeste;

impl Provider<Pbkdf2Sha1> for ProvedorTeste {
    fn provide(&self, _identity: &Identity) -> Result<Pbkdf2Sha1, ProviderError> {
        Pbkdf2Sha1::derive(SENHA, b"sal-de-bancada", 4096)
            .map_err(ProviderError::DeriveError)
    }
}

sasl::impl_validator_using_provider!(ProvedorTeste, sasl::secret::Pbkdf2Sha1);

/// O lado servidor de uma troca SCRAM-SHA-1, sobre a crate `sasl`.
pub struct ServidorScram {
    mecanismo: ScramServidor<Sha1, ProvedorTeste>,
}

impl ServidorScram {
    pub fn novo() -> Self {
        ServidorScram {
            mecanismo: ScramServidor::new(ProvedorTeste, ChannelBinding::Unsupported),
        }
    }

    /// Recebe o payload inicial do cliente (decodificado) e
    /// devolve o challenge (pra codificar na stanza).
    pub fn desafio(&mut self, inicial: &[u8]) -> Vec<u8> {
        match self.mecanismo.respond(inicial).expect("respond inicial") {
            Response::Proceed(dados) => dados,
            outra => panic!("esperava Proceed, veio {outra:?}"),
        }
    }

    /// Recebe a resposta do cliente e devolve o payload do
    /// `<success/>` (a assinatura do servidor).
    pub fn sucesso(&mut self, resposta: &[u8]) -> Vec<u8> {
        match self.mecanismo.respond(resposta).expect("respond resposta") {
            Response::Success(_, dados) => dados,
            outra => panic!("esperava Success, veio {outra:?}"),
        }
    }
}

pub fn b64(dados: &[u8]) -> String {
    BASE64.encode(dados)
}

pub fn desb64(texto: &str) -> Vec<u8> {
    BASE64.decode(texto.trim()).expect("base64 do teste")
}

/// Um leitor de quadros novo, o "ouvido" do lado do servidor nos
/// roteiros.
pub fn leitor() -> LeitorDeQuadros {
    LeitorDeQuadros::novo()
}
