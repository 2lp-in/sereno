//! Helpers compartilhados das suítes do transporte: configuração
//! de bancada, o servidor SCRAM do roteiro (encenado à mão — ver
//! `NucleoScram`) e o motorista que alimenta a negociação com
//! XML de verdade pelo leitor de quadros.

#![allow(dead_code)]

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use jid::BareJid;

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

/// O hash de uma troca SCRAM do roteiro.
#[derive(Clone, Copy)]
enum AlgScram {
    Sha1,
    Sha256,
}

fn hmac_scram(alg: AlgScram, chave: &[u8], dados: &[u8]) -> Vec<u8> {
    use hmac::{Hmac, Mac};
    match alg {
        AlgScram::Sha1 => {
            let mut mac = <Hmac<sha1::Sha1>>::new_from_slice(chave).expect("hmac aceita a chave");
            mac.update(dados);
            mac.finalize().into_bytes().to_vec()
        }
        AlgScram::Sha256 => {
            let mut mac = <Hmac<sha2::Sha256>>::new_from_slice(chave).expect("hmac aceita a chave");
            mac.update(dados);
            mac.finalize().into_bytes().to_vec()
        }
    }
}

fn resumo_scram(alg: AlgScram, dados: &[u8]) -> Vec<u8> {
    use sha2::Digest as _;
    match alg {
        AlgScram::Sha1 => sha1::Sha1::digest(dados).to_vec(),
        AlgScram::Sha256 => sha2::Sha256::digest(dados).to_vec(),
    }
}

fn pbkdf2_scram(alg: AlgScram, senha: &[u8], sal: &[u8], iteracoes: u32) -> Vec<u8> {
    // PBKDF2 de um bloco só (a saída tem o tamanho do hash, que
    // é o dkLen do SCRAM nos dois algoritmos).
    let mut bloco = sal.to_vec();
    bloco.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_scram(alg, senha, &bloco);
    let mut t = u.clone();
    for _ in 1..iteracoes {
        u = hmac_scram(alg, senha, &u);
        for (a, b) in t.iter_mut().zip(u.iter()) {
            *a ^= b;
        }
    }
    t
}

/// O núcleo do servidor SCRAM do roteiro, encenado à mão
/// (RFC 5802 inteiro: server-first com sal fixo, prova do
/// cliente conferida via StoredKey, assinatura do servidor).
///
/// Encenado à mão porque o mecanismo servidor da crate `sasl`
/// não aceita o gs2 `n,,` em configuração nenhuma — ele exige
/// `y` de cliente sem binding, que era justamente o defeito do
/// sereno#19: o roteiro antigo era cúmplice dele e a suíte
/// inteira era cega à diferença. Aqui o client-first **tem** que
/// abrir com `n,,` — o cliente declara `ChannelBinding::None` —
/// e, no cenário -PLUS, essa é também a regra que o Prosody
/// aplica (RFC 5802 §6).
struct NucleoScram {
    alg: AlgScram,
    anuncia_plus: bool,
    estado: Option<EstadoScram>,
}

struct EstadoScram {
    cliente_first_bare: String,
    servidor_first: String,
    salgada: Vec<u8>,
}

impl NucleoScram {
    fn novo(alg: AlgScram, anuncia_plus: bool) -> Self {
        NucleoScram {
            alg,
            anuncia_plus,
            estado: None,
        }
    }

    /// Recebe o client-first (decodificado), confere o gs2 e
    /// devolve o server-first (pra codificar na stanza).
    fn desafio(&mut self, inicial: &[u8]) -> Vec<u8> {
        let texto = String::from_utf8(inicial.to_vec()).expect("client-first em utf-8");
        if self.anuncia_plus {
            assert!(
                texto.starts_with("n,,"),
                "servidor que anuncia -PLUS recusa gs2 que não abre com \
                 `n,,` (RFC 5802 §6, malformed-request): veio `{}`",
                &texto[..texto.len().min(3)]
            );
        } else {
            assert!(
                texto.starts_with("n,,"),
                "o cliente declara ChannelBinding::None: o gs2 abre com \
                 `n,,`, veio `{}`",
                &texto[..texto.len().min(3)]
            );
        }
        let bare = texto[3..].to_string();
        let nonce_cliente = bare
            .split(',')
            .find_map(|parte| parte.strip_prefix("r="))
            .expect("o client-first traz r=");
        let servidor_first = format!(
            "r={nonce_cliente}nonce-servidor-bancada,s={},i=4096",
            b64(b"sal-de-bancada")
        );
        let salgada = pbkdf2_scram(self.alg, SENHA.as_bytes(), b"sal-de-bancada", 4096);
        self.estado = Some(EstadoScram {
            cliente_first_bare: bare,
            servidor_first: servidor_first.clone(),
            salgada,
        });
        servidor_first.into_bytes()
    }

    /// Recebe o client-final, confere a prova e devolve o
    /// payload do `<success/>` (a assinatura do servidor).
    fn sucesso(&mut self, resposta: &[u8]) -> Vec<u8> {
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
        let client_key = hmac_scram(self.alg, &estado.salgada, b"Client Key");
        let stored_key = resumo_scram(self.alg, &client_key);
        let assinatura = hmac_scram(self.alg, &stored_key, auth.as_bytes());
        let recuperada: Vec<u8> = prova
            .iter()
            .zip(assinatura.iter())
            .map(|(p, a)| p ^ a)
            .collect();
        assert_eq!(
            resumo_scram(self.alg, &recuperada),
            stored_key,
            "a prova do cliente confere (StoredKey)"
        );
        let server_key = hmac_scram(self.alg, &estado.salgada, b"Server Key");
        format!(
            "v={}",
            b64(&hmac_scram(self.alg, &server_key, auth.as_bytes()))
        )
        .into_bytes()
    }
}

/// O lado servidor de uma troca SCRAM-SHA-1 (servidor sem -PLUS).
pub struct ServidorScram {
    nucleo: NucleoScram,
}

impl ServidorScram {
    pub fn novo() -> Self {
        ServidorScram {
            nucleo: NucleoScram::novo(AlgScram::Sha1, false),
        }
    }

    /// Recebe o payload inicial do cliente (decodificado) e
    /// devolve o challenge (pra codificar na stanza).
    pub fn desafio(&mut self, inicial: &[u8]) -> Vec<u8> {
        self.nucleo.desafio(inicial)
    }

    /// Recebe a resposta do cliente e devolve o payload do
    /// `<success/>` (a assinatura do servidor).
    pub fn sucesso(&mut self, resposta: &[u8]) -> Vec<u8> {
        self.nucleo.sucesso(resposta)
    }
}

/// O lado servidor de uma troca SCRAM-SHA-256 num servidor que
/// anuncia -PLUS: aqui vale a regra do Prosody (RFC 5802 §6) —
/// cliente no mecanismo sem PLUS tem que abrir o client-first
/// com gs2 `n,,`; qualquer outra abertura é recusa.
pub struct ServidorScram256 {
    nucleo: NucleoScram,
}

impl ServidorScram256 {
    pub fn novo() -> Self {
        ServidorScram256 {
            nucleo: NucleoScram::novo(AlgScram::Sha256, true),
        }
    }

    /// Recebe o client-first (decodificado), aplica a regra do
    /// gs2 e devolve o server-first (pra codificar na stanza).
    pub fn desafio(&mut self, inicial: &[u8]) -> Vec<u8> {
        self.nucleo.desafio(inicial)
    }

    /// Recebe o client-final, confere a prova e devolve o
    /// payload do `<success/>` (a assinatura do servidor).
    pub fn sucesso(&mut self, resposta: &[u8]) -> Vec<u8> {
        self.nucleo.sucesso(resposta)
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
