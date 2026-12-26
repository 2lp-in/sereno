//! Erros do store, nomeados por estágio.
//!
//! Fail-fast sem fallback silencioso: cada falha que a spec nomeia
//! tem a sua variante e o seu `codigo()` estável — é o nome que vai
//! pro log e que o diagnóstico usa. Erro de SQL que não é nenhum
//! estágio nomeado cai em `Banco`, com o detalhe do SQLite.

use std::fmt;

use super::tipos::EstadoEntrega;

#[derive(Debug)]
pub enum ErroStore {
    /// Migração falhou ao ser aplicada no boot; o processo não sobe
    /// (store.md §4.3).
    MigracaoFalhou {
        versao: u32,
        nome: String,
        detalhe: String,
    },
    /// Uma migração registrada no banco diverge da embarcada com o
    /// mesmo número (nome diferente): migração publicada foi editada,
    /// o que a spec proíbe (store.md §4.2 e §10.7).
    MigracaoDivergente {
        versao: u32,
    },
    /// Arquivo do store ou diretório de dados com permissão além de
    /// 0600/0700 (store.md §7.2).
    PermissoesExpostas {
        caminho: String,
    },
    /// Outro processo já segura o arquivo (store.md §5.4).
    EmUso {
        caminho: String,
    },
    /// O bundle reconstruído após o restart diverge do hash gravado
    /// na última publicação (store.md §6.2).
    BundleDivergente,
    ContaInexistente {
        id: i64,
    },
    ContaDuplicada {
        jid: String,
    },
    /// Segunda identidade no store singleton (store.md §3.2).
    IdentidadeJaExiste,
    IdentidadeInexistente,
    /// O `spk_id` do kex não consta no store — nem vigente, nem
    /// aposentado: a raiz da sessão é um bundle que este store nunca
    /// publicou (store.md §3.5).
    SessaoRaizDeBundleMorto {
        spk_id: i64,
    },
    /// O `spk_id` do kex é de spk aposentada além da janela de graça
    /// de 30 dias (store.md §3.2, §3.5).
    KexSpkIdDivergente {
        spk_id: i64,
    },
    /// Prekey do kex desconhecida ou já consumida (store.md §3.2,
    /// §3.5): replay e erro do par caem no mesmo estágio nomeado.
    KexPrekeyDesconhecida {
        prekey_id: i64,
    },
    /// Nascimento de sessão pra (conta, device, perfil) que já tem
    /// sessão: a transação inteira desfaz, a prekey não é consumida.
    SessaoJaExiste,
    SessaoInexistente,
    EntregaInexistente {
        id: i64,
    },
    /// Sessão de cliente inexistente — ou já revogada, nas operações
    /// que só valem pra sessão vigente (renovar, tocar).
    SessaoClienteInexistente {
        id: String,
    },
    /// Transição fora da máquina de estados da entrega
    /// (pendente → entregue → confirmada; falha a partir de pendente
    /// ou entregue).
    TransicaoInvalida {
        de: EstadoEntrega,
        para: EstadoEntrega,
    },
    /// Estágio de recusa fora do vocabulário fechado da spec
    /// (store.md §3.5): estágio novo exige alteração da spec.
    EstagioDesconhecido {
        estagio: String,
    },
    /// Combinação inválida em evento de decifragem: `ok` com
    /// estágio, recusa sem estágio, ou stanza crua em sucesso.
    EstagioIncompativel {
        detalhe: String,
    },
    /// Carimbo fora do ISO-8601 UTC canônico onde a operação compara
    /// janelas de tempo.
    CarimboInvalido {
        valor: String,
    },
    ValorInvalido {
        campo: &'static str,
        detalhe: String,
    },
    /// Erro do SQLite sem estágio nomeado próprio.
    Banco {
        detalhe: String,
    },
}

impl ErroStore {
    /// Nome estável do estágio/erro — o que o log carrega.
    pub fn codigo(&self) -> &'static str {
        match self {
            ErroStore::MigracaoFalhou { .. } => "migracao-falhou",
            ErroStore::MigracaoDivergente { .. } => "migracao-divergente",
            ErroStore::PermissoesExpostas { .. } => "store-permissoes-expostas",
            ErroStore::EmUso { .. } => "store-em-uso",
            ErroStore::BundleDivergente => "bundle-divergente-apos-restart",
            ErroStore::ContaInexistente { .. } => "conta-inexistente",
            ErroStore::ContaDuplicada { .. } => "conta-duplicada",
            ErroStore::IdentidadeJaExiste => "identidade-ja-existe",
            ErroStore::IdentidadeInexistente => "identidade-inexistente",
            ErroStore::SessaoRaizDeBundleMorto { .. } => "sessao-raiz-de-bundle-morto",
            ErroStore::KexSpkIdDivergente { .. } => "kex-spk-id-divergente",
            ErroStore::KexPrekeyDesconhecida { .. } => "kex-prekey-desconhecida",
            ErroStore::SessaoJaExiste => "sessao-ja-existe",
            ErroStore::SessaoInexistente => "sessao-inexistente",
            ErroStore::EntregaInexistente { .. } => "entrega-inexistente",
            ErroStore::SessaoClienteInexistente { .. } => "sessao-cliente-inexistente",
            ErroStore::TransicaoInvalida { .. } => "transicao-invalida",
            ErroStore::EstagioDesconhecido { .. } => "estagio-desconhecido",
            ErroStore::EstagioIncompativel { .. } => "estagio-incompativel",
            ErroStore::CarimboInvalido { .. } => "carimbo-invalido",
            ErroStore::ValorInvalido { .. } => "valor-invalido",
            ErroStore::Banco { .. } => "banco",
        }
    }
}

impl fmt::Display for ErroStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErroStore::MigracaoFalhou {
                versao,
                nome,
                detalhe,
            } => write!(f, "migração {versao} ({nome}) falhou: {detalhe}"),
            ErroStore::MigracaoDivergente { versao } => {
                write!(f, "migração {versao} registrada diverge da embarcada")
            }
            ErroStore::PermissoesExpostas { caminho } => {
                write!(f, "permissões expostas em {caminho} (esperado 0600/0700)")
            }
            ErroStore::EmUso { caminho } => {
                write!(f, "store {caminho} já está aberto por outro processo")
            }
            ErroStore::BundleDivergente => {
                write!(
                    f,
                    "bundle reconstruído diverge do hash da última publicação"
                )
            }
            ErroStore::ContaInexistente { id } => write!(f, "conta {id} inexistente"),
            ErroStore::ContaDuplicada { jid } => write!(f, "já existe conta pro JID {jid}"),
            ErroStore::IdentidadeJaExiste => {
                write!(
                    f,
                    "o store já tem identidade (singleton); trocar é destruir o store"
                )
            }
            ErroStore::IdentidadeInexistente => write!(f, "o store não tem identidade"),
            ErroStore::SessaoRaizDeBundleMorto { spk_id } => {
                write!(
                    f,
                    "kex referencia spk_id {spk_id} que este store nunca publicou"
                )
            }
            ErroStore::KexSpkIdDivergente { spk_id } => {
                write!(
                    f,
                    "kex referencia spk_id {spk_id} aposentado além da janela de graça"
                )
            }
            ErroStore::KexPrekeyDesconhecida { prekey_id } => {
                write!(f, "prekey {prekey_id} desconhecida ou já consumida")
            }
            ErroStore::SessaoJaExiste => write!(f, "já existe sessão pra este device e perfil"),
            ErroStore::SessaoInexistente => {
                write!(f, "sessão inexistente pra este device e perfil")
            }
            ErroStore::EntregaInexistente { id } => write!(f, "entrega {id} inexistente"),
            ErroStore::SessaoClienteInexistente { id } => {
                write!(f, "sessão de cliente {id} inexistente ou revogada")
            }
            ErroStore::TransicaoInvalida { de, para } => {
                write!(
                    f,
                    "transição de entrega inválida: {} → {}",
                    de.codigo(),
                    para.codigo()
                )
            }
            ErroStore::EstagioDesconhecido { estagio } => {
                write!(
                    f,
                    "estágio de decifragem fora do vocabulário da spec: {estagio}"
                )
            }
            ErroStore::EstagioIncompativel { detalhe } => write!(f, "{detalhe}"),
            ErroStore::CarimboInvalido { valor } => {
                write!(f, "carimbo fora do ISO-8601 UTC canônico: {valor}")
            }
            ErroStore::ValorInvalido { campo, detalhe } => {
                write!(f, "valor inválido em {campo}: {detalhe}")
            }
            ErroStore::Banco { detalhe } => write!(f, "erro do SQLite: {detalhe}"),
        }
    }
}

impl std::error::Error for ErroStore {}

impl From<rusqlite::Error> for ErroStore {
    fn from(e: rusqlite::Error) -> Self {
        ErroStore::Banco {
            detalhe: e.to_string(),
        }
    }
}

impl From<std::io::Error> for ErroStore {
    fn from(e: std::io::Error) -> Self {
        ErroStore::Banco {
            detalhe: e.to_string(),
        }
    }
}

pub type Resultado<T> = Result<T, ErroStore>;
