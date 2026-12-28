//! Helpers compartilhados das suítes do transporte: configuração
//! de bancada, o provedor SCRAM do servidor roteirizado (a outra
//! ponta da troca é a própria crate `sasl`, lado servidor) e o
//! motorista que alimenta a negociação com XML de verdade pelo
//! leitor de quadros.

#![allow(dead_code)]

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use jid::BareJid;
use sasl::common::ChannelBinding;
use sasl::common::Identity;
use sasl::common::scram::Sha1;
use sasl::secret::Pbkdf2Sha1;
use sasl::server::mechanisms::Scram as ScramServidor;
use sasl::server::{Mechanism as _, Provider, ProviderError, Response};

use sereno::transporte::negociacao::{ConfigNegociacao, PoliticaSm, PoliticaTls};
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

/// Features SASL de um servidor que anuncia channel binding
/// (tls-exporter), como o Prosody real: os mecanismos -PLUS ao
/// lado dos sem PLUS (sereno#19).
pub const FEATURES_SASL_PLUS: &str = "<stream:features>\
    <mechanisms xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>\
    <mechanism>SCRAM-SHA-256-PLUS</mechanism>\
    <mechanism>SCRAM-SHA-256</mechanism>\
    <mechanism>SCRAM-SHA-1-PLUS</mechanism>\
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
        Pbkdf2Sha1::derive(SENHA, b"sal-de-bancada", 4096).map_err(ProviderError::DeriveError)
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

/// O lado servidor de uma troca SCRAM-SHA-256 num servidor que
/// anuncia -PLUS — encenado à mão porque o mecanismo servidor da
/// crate `sasl` só modela o mundo sem -PLUS (ele exige gs2 `y`
/// de cliente sem binding, que é justamente o que um servidor
/// -PLUS recusa). Aqui vale a regra do Prosody (RFC 5802 §6):
/// cliente no mecanismo sem PLUS tem que abrir o client-first
/// com gs2 `n,,`; qualquer outra abertura é recusa. A troca
/// segue o RFC 5802 inteiro: server-first com sal, prova do
/// cliente conferida (StoredKey) e assinatura do servidor.
pub struct ServidorScram256 {
    estado: Option<EstadoScram256>,
}

struct EstadoScram256 {
    cliente_first_bare: String,
    servidor_first: String,
    salgada: Vec<u8>,
}

fn hmac_sha256(chave: &[u8], dados: &[u8]) -> Vec<u8> {
    use hmac::{Hmac, Mac};
    let mut mac = <Hmac<sha2::Sha256>>::new_from_slice(chave).expect("hmac aceita a chave");
    mac.update(dados);
    mac.finalize().into_bytes().to_vec()
}

fn pbkdf2_sha256(senha: &[u8], sal: &[u8], iteracoes: u32) -> Vec<u8> {
    // PBKDF2 de um bloco só (a saída tem o tamanho do SHA-256).
    let mut bloco = sal.to_vec();
    bloco.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha256(senha, &bloco);
    let mut t = u.clone();
    for _ in 1..iteracoes {
        u = hmac_sha256(senha, &u);
        for (a, b) in t.iter_mut().zip(u.iter()) {
            *a ^= b;
        }
    }
    t
}

impl ServidorScram256 {
    pub fn novo() -> Self {
        ServidorScram256 { estado: None }
    }

    /// Recebe o client-first (decodificado), aplica a regra do
    /// gs2 e devolve o server-first (pra codificar na stanza).
    pub fn desafio(&mut self, inicial: &[u8]) -> Vec<u8> {
        let texto = String::from_utf8(inicial.to_vec()).expect("client-first em utf-8");
        assert!(
            texto.starts_with("n,,"),
            "servidor que anuncia -PLUS recusa gs2 que não abre com \
             `n,,` (RFC 5802 §6, malformed-request): veio `{}`",
            &texto[..texto.len().min(3)]
        );
        let bare = texto[3..].to_string();
        let nonce_cliente = bare
            .split(',')
            .find_map(|parte| parte.strip_prefix("r="))
            .expect("o client-first traz r=");
        let servidor_first = format!(
            "r={nonce_cliente}nonce-servidor-bancada,s={},i=4096",
            b64(b"sal-de-bancada")
        );
        let salgada = pbkdf2_sha256(SENHA.as_bytes(), b"sal-de-bancada", 4096);
        self.estado = Some(EstadoScram256 {
            cliente_first_bare: bare,
            servidor_first: servidor_first.clone(),
            salgada,
        });
        servidor_first.into_bytes()
    }

    /// Recebe o client-final, confere a prova e devolve o
    /// payload do `<success/>` (a assinatura do servidor).
    pub fn sucesso(&mut self, resposta: &[u8]) -> Vec<u8> {
        use sha2::Digest as _;
        let texto = String::from_utf8(resposta.to_vec()).expect("client-final em utf-8");
        assert!(
            texto.starts_with("c=biws,"),
            "o client-final declara o gs2 `n,,` (c=biws): veio `{texto}`"
        );
        let (sem_prova, prova_b64) = texto
            .rsplit_once(",p=")
            .expect("o client-final traz p= (a prova)");
        let prova = desb64(prova_b64);
        let estado = self.estado.take().expect("o desafio veio antes");
        let auth = format!(
            "{},{},{}",
            estado.cliente_first_bare, estado.servidor_first, sem_prova
        );
        let client_key = hmac_sha256(&estado.salgada, b"Client Key");
        let stored_key = sha2::Sha256::digest(&client_key);
        let assinatura = hmac_sha256(&stored_key, auth.as_bytes());
        let recuperada: Vec<u8> = prova
            .iter()
            .zip(assinatura.iter())
            .map(|(p, a)| p ^ a)
            .collect();
        assert_eq!(
            sha2::Sha256::digest(&recuperada).as_slice(),
            stored_key.as_slice(),
            "a prova do cliente confere (StoredKey)"
        );
        let server_key = hmac_sha256(&estado.salgada, b"Server Key");
        format!("v={}", b64(&hmac_sha256(&server_key, auth.as_bytes()))).into_bytes()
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
