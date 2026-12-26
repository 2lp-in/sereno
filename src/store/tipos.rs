//! Tipos de domínio do store — dados puros, sem I/O.
//!
//! Carimbos são texto ISO-8601 UTC fornecidos pelo chamador (o store
//! não lê relógio). Segredos são bytes crus (store.md §7.2): nada de
//! hex, base64 ou serialização de struct dentro do store.

use super::erro::{ErroStore, Resultado};

/// Perfil OMEMO do device e das sessões (store.md §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Perfil {
    Legado,
    Omemo2,
}

impl Perfil {
    pub fn codigo(&self) -> &'static str {
        match self {
            Perfil::Legado => "legado",
            Perfil::Omemo2 => "omemo2",
        }
    }

    pub fn do_codigo(texto: &str) -> Resultado<Self> {
        match texto {
            "legado" => Ok(Perfil::Legado),
            "omemo2" => Ok(Perfil::Omemo2),
            _ => Err(ErroStore::ValorInvalido {
                campo: "perfil",
                detalhe: format!("código desconhecido: {texto}"),
            }),
        }
    }
}

/// Algoritmo da chave de identidade, na forma do perfil (store.md §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algoritmo {
    Ed25519,
    X25519,
}

impl Algoritmo {
    pub fn codigo(&self) -> &'static str {
        match self {
            Algoritmo::Ed25519 => "ed25519",
            Algoritmo::X25519 => "x25519",
        }
    }

    pub fn do_codigo(texto: &str) -> Resultado<Self> {
        match texto {
            "ed25519" => Ok(Algoritmo::Ed25519),
            "x25519" => Ok(Algoritmo::X25519),
            _ => Err(ErroStore::ValorInvalido {
                campo: "algoritmo",
                detalhe: format!("código desconhecido: {texto}"),
            }),
        }
    }
}

/// A conta servida. Referenciada em todo o store pelo `id` interno
/// estável — o JID é atributo, não chave (store.md §2, princípio 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conta {
    pub id: i64,
    pub jid: String,
    pub rotulo: Option<String>,
    pub criada_em: String,
}

/// Identidade do device — singleton por store (store.md §3.2).
/// `segredo` só sai do store pro módulo OMEMO, neste processo
/// (fronteira da §7.1): nunca pra log, API ou exportação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identidade {
    pub conta_id: i64,
    pub device_id: i64,
    pub perfil: Perfil,
    pub algoritmo: Algoritmo,
    pub segredo: Vec<u8>,
    pub publica: Vec<u8>,
    pub criada_em: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedPrekey {
    pub spk_id: i64,
    pub conta_id: i64,
    pub segredo: Vec<u8>,
    pub publica: Vec<u8>,
    pub assinatura: Vec<u8>,
    pub criada_em: String,
    /// `None` = vigente; aposentada coexiste com a vigente durante a
    /// janela de graça (store.md §3.2).
    pub aposentada_em: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneTimePrekey {
    pub conta_id: i64,
    pub prekey_id: i64,
    pub segredo: Vec<u8>,
    pub publica: Vec<u8>,
    pub criada_em: String,
    /// `None` = disponível; consumo é marcação, nunca delete imediato.
    pub consumida_em: Option<String>,
}

/// Material público que compõe o bundle, reunido pelo store pra
/// quem monta e publica o bundle (o módulo OMEMO). Só material
/// público — nenhum segredo entra aqui.
///
/// `prekeys_publicas` traz **todas** as prekeys, consumidas ou não:
/// é o que torna o bundle reconstruído uma função pura do material
/// de chaves do store — idêntico antes e depois do restart e
/// invariante à marcação de consumo, como a garantia da §6.1 mede.
/// Quais oferecer na publicação é decisão do módulo OMEMO, que lê o
/// consumo por `prekey`/`contar_prekeys_disponiveis`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialBundle {
    pub device_id: i64,
    pub perfil: Perfil,
    pub algoritmo: Algoritmo,
    pub identidade_publica: Vec<u8>,
    pub spk_id: i64,
    pub spk_publica: Vec<u8>,
    pub spk_assinatura: Vec<u8>,
    /// Todas as prekeys (id, pública), em ordem de id.
    pub prekeys_publicas: Vec<(i64, Vec<u8>)>,
}

/// Sessão OMEMO com um device remoto. `estado` é opaco: quem
/// serializa é o módulo do perfil; `formato_versao` é a versão
/// daquele formato (store.md §3.3.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessaoOmemo {
    pub conta_id: i64,
    pub jid_remoto: String,
    pub device_remoto_id: i64,
    pub perfil: Perfil,
    pub estado: Vec<u8>,
    pub formato_versao: i64,
    pub criada_em: String,
    pub atualizada_em: String,
    pub ultima_mensagem_em: Option<String>,
}

/// Cache reconstruível da devicelist de um contato (store.md §3.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispositivoRemoto {
    pub conta_id: i64,
    pub jid_remoto: String,
    pub device_remoto_id: i64,
    pub visto_em: String,
    pub ativo: bool,
}

/// Pedido de nascimento de sessão (store.md §5.1): consumo da
/// prekey + criação da sessão + evento `ok`, tudo ou nada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NascimentoSessao {
    pub conta_id: i64,
    pub jid_remoto: String,
    pub device_remoto_id: i64,
    pub perfil: Perfil,
    pub spk_id: i64,
    /// Prekey de uso único referenciada pelo kex, quando houver.
    pub prekey_id: Option<i64>,
    pub estado: Vec<u8>,
    pub formato_versao: i64,
    pub agora: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direcao {
    Entrada,
    Saida,
}

impl Direcao {
    pub fn codigo(&self) -> &'static str {
        match self {
            Direcao::Entrada => "entrada",
            Direcao::Saida => "saida",
        }
    }

    pub fn do_codigo(texto: &str) -> Resultado<Self> {
        match texto {
            "entrada" => Ok(Direcao::Entrada),
            "saida" => Ok(Direcao::Saida),
            _ => Err(ErroStore::ValorInvalido {
                campo: "direcao",
                detalhe: format!("código desconhecido: {texto}"),
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoEntrega {
    Pendente,
    Entregue,
    Confirmada,
    Falha,
}

impl EstadoEntrega {
    pub fn codigo(&self) -> &'static str {
        match self {
            EstadoEntrega::Pendente => "pendente",
            EstadoEntrega::Entregue => "entregue",
            EstadoEntrega::Confirmada => "confirmada",
            EstadoEntrega::Falha => "falha",
        }
    }

    pub fn do_codigo(texto: &str) -> Resultado<Self> {
        match texto {
            "pendente" => Ok(EstadoEntrega::Pendente),
            "entregue" => Ok(EstadoEntrega::Entregue),
            "confirmada" => Ok(EstadoEntrega::Confirmada),
            "falha" => Ok(EstadoEntrega::Falha),
            _ => Err(ErroStore::ValorInvalido {
                campo: "estado_entrega",
                detalhe: format!("código desconhecido: {texto}"),
            }),
        }
    }

    /// Máquina de estados da entrega (store.md §3.4, api.md §9):
    /// pendente → entregue → confirmada; falha a partir de pendente
    /// ou de entregue; estado final não sai do lugar.
    pub fn pode_ir_para(&self, para: EstadoEntrega) -> bool {
        use EstadoEntrega::*;
        matches!(
            (self, para),
            (Pendente, Entregue) | (Pendente, Falha) | (Entregue, Confirmada) | (Entregue, Falha)
        )
    }
}

/// Linha da fila de entrega entre o bouncer e o cliente (store.md §3.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entrega {
    pub id: i64,
    pub conta_id: i64,
    pub direcao: Direcao,
    pub jid_remoto: String,
    pub stanza_id: Option<String>,
    pub conteudo: String,
    pub estado: EstadoEntrega,
    pub tentativas: i64,
    pub criada_em: String,
    pub entregue_em: Option<String>,
    pub confirmada_em: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoDecifragem {
    Ok,
    Recusa,
}

impl ResultadoDecifragem {
    pub fn codigo(&self) -> &'static str {
        match self {
            ResultadoDecifragem::Ok => "ok",
            ResultadoDecifragem::Recusa => "recusa",
        }
    }
}

/// Evento do log permanente de decifragem (store.md §3.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventoDecifragem {
    pub id: i64,
    pub conta_id: i64,
    pub jid_remoto: String,
    pub device_remoto_id: Option<i64>,
    pub perfil: Perfil,
    pub direcao: Direcao,
    pub resultado: ResultadoDecifragem,
    /// Estágio nomeado da recusa; `None` sse `resultado = Ok`.
    pub estagio: Option<String>,
    /// O `<encrypted>` como chegou — só em recusa.
    pub stanza_crua: Option<String>,
    pub criada_em: String,
}

/// Casca do Cochicho que abriu a sessão de cliente (api.md §2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Casca {
    Lauda,
    Autonomo,
    Embutido,
}

impl Casca {
    pub fn codigo(&self) -> &'static str {
        match self {
            Casca::Lauda => "lauda",
            Casca::Autonomo => "autonomo",
            Casca::Embutido => "embutido",
        }
    }

    pub fn do_codigo(texto: &str) -> Resultado<Self> {
        match texto {
            "lauda" => Ok(Casca::Lauda),
            "autonomo" => Ok(Casca::Autonomo),
            "embutido" => Ok(Casca::Embutido),
            _ => Err(ErroStore::ValorInvalido {
                campo: "casca",
                detalhe: format!("código desconhecido: {texto}"),
            }),
        }
    }
}

/// Escopo de sessão de cliente — vocabulário fechado (api.md §2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Escopo {
    Leitura,
    Envio,
    Confianca,
    Sessoes,
}

impl Escopo {
    pub fn codigo(&self) -> &'static str {
        match self {
            Escopo::Leitura => "leitura",
            Escopo::Envio => "envio",
            Escopo::Confianca => "confianca",
            Escopo::Sessoes => "sessoes",
        }
    }

    pub fn do_codigo(texto: &str) -> Resultado<Self> {
        match texto {
            "leitura" => Ok(Escopo::Leitura),
            "envio" => Ok(Escopo::Envio),
            "confianca" => Ok(Escopo::Confianca),
            "sessoes" => Ok(Escopo::Sessoes),
            _ => Err(ErroStore::ValorInvalido {
                campo: "escopo",
                detalhe: format!("código desconhecido: {texto}"),
            }),
        }
    }
}

/// Sessão de cliente: o vínculo entre uma casca do Cochicho e a API
/// (api.md §2.2, §2.7). Guarda o hash do token — nunca o token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessaoCliente {
    pub id: String,
    pub conta_id: i64,
    pub casca: Casca,
    pub origem: String,
    pub escopos: Vec<Escopo>,
    pub token_hash: String,
    pub criada_em: String,
    pub expira_em: String,
    pub ultimo_uso_em: String,
    pub revogada_em: Option<String>,
}

/// Confiança num device de contato (api.md §4.8). Ausência de linha
/// no store = `Desconhecida`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confianca {
    Desconhecida,
    Verificada,
    Revogada,
}

impl Confianca {
    pub fn codigo(&self) -> &'static str {
        match self {
            Confianca::Desconhecida => "desconhecida",
            Confianca::Verificada => "verificada",
            Confianca::Revogada => "revogada",
        }
    }

    pub fn do_codigo(texto: &str) -> Resultado<Self> {
        match texto {
            "desconhecida" => Ok(Confianca::Desconhecida),
            "verificada" => Ok(Confianca::Verificada),
            "revogada" => Ok(Confianca::Revogada),
            _ => Err(ErroStore::ValorInvalido {
                campo: "confianca",
                detalhe: format!("código desconhecido: {texto}"),
            }),
        }
    }
}

/// Resumo de uma passada de faxina (store.md §8).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FaxinaResumo {
    pub prekeys_removidas: u64,
    pub signed_prekeys_removidas: u64,
    pub eventos_removidos: u64,
    pub entregas_removidas: u64,
}
