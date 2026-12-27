//! Erros do transporte, nomeados por estágio.
//!
//! Fail-fast sem fallback silencioso: cada falha que o desenho
//! (`docs/dev/transporte.md` §7) nomeia tem a sua variante e o seu
//! `codigo()` estável — é o nome que vai pro log e que o diagnóstico
//! usa. Erro do store que atravessa a cola preserva o código dele.

use std::fmt;

use crate::store::ErroStore;

#[derive(Debug)]
pub enum ErroTransporte {
    /// Stub de fase DD-TDD: a operação existe como assinatura, a
    /// implementação entra na fase seguinte. Some ao fim do ciclo.
    NaoImplementado { operacao: &'static str },
    /// A corrente TCP não estabeleceu (recusa, timeout, DNS).
    ConexaoRecusada { detalhe: String },
    /// O par fechou a corrente ou o stream no meio da sessão.
    ConexaoEncerrada,
    /// O parser recusou os bytes do par (XML malformado ou fora da
    /// gramática de stream).
    XmlInvalido { detalhe: String },
    /// Política `exigir` e o servidor não anunciou STARTTLS
    /// (transporte.md §3 — nunca há downgrade silencioso).
    TlsNaoOferecido,
    /// O servidor recusou o STARTTLS (`<failure/>`) ou o handshake
    /// TLS falhou.
    TlsRecusado { detalhe: String },
    /// Nenhum mecanismo SCRAM entre os anunciados pelo servidor.
    SaslSemMecanismoAceitavel { oferecidos: Vec<String> },
    /// `<failure/>` de SASL; `condicao` é o nome do elemento filho
    /// (ex.: `not-authorized`).
    SaslRecusado { condicao: String },
    /// A prova do servidor no `<success/>` do SCRAM não conferiu.
    SaslDivergente,
    /// O IQ de bind voltou erro; `condicao` é o nome da condição do
    /// erro de stanza (ex.: `conflict`, `bad-request`).
    BindRecusado { condicao: String },
    /// Política exige SM e a feature não foi anunciada pós-bind.
    SmNaoOferecido,
    /// `<failed/>` ao `<enable/>` de SM.
    SmRecusado,
    /// `<a h>` além do total de stanzas enviadas: ack não é palpite
    /// (referencia-protocolo.md §3.2).
    AckAlemDoEnviado { h: u32, enviadas: u32 },
    /// Elemento que não é stanza nem nonza conhecida no contexto
    /// em que chegou.
    StanzaInvalida { detalhe: String },
    /// O JID da conta na configuração não é um bare JID válido.
    JidInvalido { detalhe: String },
    /// O boot não achou a conta do device no store.
    ContaInexistenteNoStore { jid: String },
    /// Um erro do store atravessou a cola da entrega.
    Store(ErroStore),
}

impl ErroTransporte {
    /// O nome estável do estágio — o que vai pro log.
    pub fn codigo(&self) -> &'static str {
        match self {
            ErroTransporte::NaoImplementado { .. } => "nao-implementado",
            ErroTransporte::ConexaoRecusada { .. } => "conexao-recusada",
            ErroTransporte::ConexaoEncerrada => "conexao-encerrada",
            ErroTransporte::XmlInvalido { .. } => "xml-invalido",
            ErroTransporte::TlsNaoOferecido => "tls-nao-oferecido",
            ErroTransporte::TlsRecusado { .. } => "tls-recusado",
            ErroTransporte::SaslSemMecanismoAceitavel { .. } => {
                "sasl-sem-mecanismo-aceitavel"
            }
            ErroTransporte::SaslRecusado { .. } => "sasl-recusado",
            ErroTransporte::SaslDivergente => "sasl-divergente",
            ErroTransporte::BindRecusado { .. } => "bind-recusado",
            ErroTransporte::SmNaoOferecido => "sm-nao-oferecido",
            ErroTransporte::SmRecusado => "sm-recusado",
            ErroTransporte::AckAlemDoEnviado { .. } => "ack-alem-do-enviado",
            ErroTransporte::StanzaInvalida { .. } => "stanza-invalida",
            ErroTransporte::JidInvalido { .. } => "jid-invalido",
            ErroTransporte::ContaInexistenteNoStore { .. } => {
                "conta-inexistente-no-store"
            }
            ErroTransporte::Store(e) => e.codigo(),
        }
    }
}

impl fmt::Display for ErroTransporte {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErroTransporte::NaoImplementado { operacao } => {
                write!(f, "operação não implementada nesta fase: {operacao}")
            }
            ErroTransporte::ConexaoRecusada { detalhe } => {
                write!(f, "a conexão foi recusada: {detalhe}")
            }
            ErroTransporte::ConexaoEncerrada => {
                write!(f, "o par encerrou a conexão no meio da sessão")
            }
            ErroTransporte::XmlInvalido { detalhe } => {
                write!(f, "XML inválido do par: {detalhe}")
            }
            ErroTransporte::TlsNaoOferecido => {
                write!(f, "a política exige TLS e o servidor não ofereceu STARTTLS")
            }
            ErroTransporte::TlsRecusado { detalhe } => {
                write!(f, "o STARTTLS foi recusado: {detalhe}")
            }
            ErroTransporte::SaslSemMecanismoAceitavel { oferecidos } => {
                write!(
                    f,
                    "o servidor não anunciou SCRAM (oferecidos: {})",
                    oferecidos.join(", ")
                )
            }
            ErroTransporte::SaslRecusado { condicao } => {
                write!(f, "o SASL foi recusado pelo servidor: {condicao}")
            }
            ErroTransporte::SaslDivergente => {
                write!(f, "a prova do servidor no SCRAM não conferiu")
            }
            ErroTransporte::BindRecusado { condicao } => {
                write!(f, "o bind foi recusado: {condicao}")
            }
            ErroTransporte::SmNaoOferecido => {
                write!(f, "a política exige stream management e ele não foi anunciado")
            }
            ErroTransporte::SmRecusado => {
                write!(f, "o servidor recusou o <enable/> de stream management")
            }
            ErroTransporte::AckAlemDoEnviado { h, enviadas } => {
                write!(
                    f,
                    "ack de SM além do enviado: h={h}, enviadas={enviadas}"
                )
            }
            ErroTransporte::StanzaInvalida { detalhe } => {
                write!(f, "stanza inválida no contexto: {detalhe}")
            }
            ErroTransporte::JidInvalido { detalhe } => {
                write!(f, "JID da conta inválido: {detalhe}")
            }
            ErroTransporte::ContaInexistenteNoStore { jid } => {
                write!(f, "a conta {jid} não existe no store")
            }
            ErroTransporte::Store(e) => write!(f, "erro do store: {e}"),
        }
    }
}

impl std::error::Error for ErroTransporte {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ErroTransporte::Store(e) => Some(e),
            _ => None,
        }
    }
}

impl From<ErroStore> for ErroTransporte {
    fn from(e: ErroStore) -> Self {
        ErroTransporte::Store(e)
    }
}

pub type Resultado<T> = Result<T, ErroTransporte>;
