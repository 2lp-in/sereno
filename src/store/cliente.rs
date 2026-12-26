//! Features da API no store (api.md): sessões de cliente (§2.7),
//! confiança por device (§4.8) e o marcador de leitura por conversa
//! (§4.4). São tabelas próprias, uma por feature, por migração
//! aditiva — a forma é deste ticket, o contrato é a spec da API.

use super::erro::{ErroStore, Resultado};
use super::tipos::*;
use super::Store;

/// Pedido de criação de sessão de cliente; o `id` e o hash do token
/// são gerados por quem emite (a camada da API), o store só guarda —
/// e guarda só o hash (api.md §2.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NovaSessaoCliente {
    pub id: String,
    pub conta_id: i64,
    pub casca: Casca,
    pub origem: String,
    pub escopos: Vec<Escopo>,
    pub token_hash: String,
    pub agora: String,
    pub expira_em: String,
}

impl Store {
    /// Cria o registro de sessão de cliente. Escopos nascem
    /// imutáveis: não existe operação de trocá-los (api.md §2.3).
    pub fn criar_sessao_cliente(&mut self, _nova: &NovaSessaoCliente) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "criar_sessao_cliente",
        })
    }

    /// A sessão pelo hash do token apresentado — a busca da
    /// autenticação de cada chamada. O token em claro nunca é
    /// parâmetro nem retorno: quem chama passa o hash.
    pub fn sessao_cliente_por_token_hash(
        &self,
        _token_hash: &str,
    ) -> Resultado<Option<SessaoCliente>> {
        Err(ErroStore::NaoImplementado {
            operacao: "sessao_cliente_por_token_hash",
        })
    }

    /// Uma sessão de cliente pelo id opaco.
    pub fn sessao_cliente(&self, _id: &str) -> Resultado<Option<SessaoCliente>> {
        Err(ErroStore::NaoImplementado {
            operacao: "sessao_cliente",
        })
    }

    /// Todas as sessões da conta, vigentes e revogadas — a tela de
    /// "quem está com a minha conta aberta" (api.md §2.5).
    pub fn listar_sessoes_cliente(&self, _conta_id: i64) -> Resultado<Vec<SessaoCliente>> {
        Err(ErroStore::NaoImplementado {
            operacao: "listar_sessoes_cliente",
        })
    }

    /// Renovação (api.md §2.5): estende `expira_em` da mesma sessão,
    /// com o mesmo token. Sessão revogada não renova.
    pub fn renovar_sessao_cliente(&mut self, _id: &str, _novo_expira_em: &str) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "renovar_sessao_cliente",
        })
    }

    /// Revoga uma sessão (marca `revogada_em`); devolve se havia
    /// sessão vigente com esse id. Revogada responde
    /// `sessao-invalida` na chamada seguinte (api.md §2.5).
    pub fn revogar_sessao_cliente(&mut self, _id: &str, _agora: &str) -> Resultado<bool> {
        Err(ErroStore::NaoImplementado {
            operacao: "revogar_sessao_cliente",
        })
    }

    /// Revoga todas as sessões vigentes de uma casca e devolve
    /// quantas eram — a resposta a "o token do embutido vazou"
    /// (api.md §2.5).
    pub fn revogar_sessoes_da_casca(
        &mut self,
        _conta_id: i64,
        _casca: Casca,
        _agora: &str,
    ) -> Resultado<u32> {
        Err(ErroStore::NaoImplementado {
            operacao: "revogar_sessoes_da_casca",
        })
    }

    /// Atualiza `ultimo_uso_em` — toda chamada autenticada toca a
    /// sua sessão (api.md §2.2).
    pub fn tocar_sessao_cliente(&mut self, _id: &str, _agora: &str) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "tocar_sessao_cliente",
        })
    }

    // -- confiança --------------------------------------------------

    /// Marca a confiança num device de contato (upsert). Revogar
    /// tem efeito de protocolo no fan-out, não é só etiqueta
    /// (api.md §4.8) — quem cifra lê daqui.
    pub fn marcar_confianca(
        &mut self,
        _conta_id: i64,
        _jid_remoto: &str,
        _device_remoto_id: i64,
        _estado: Confianca,
        _agora: &str,
    ) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "marcar_confianca",
        })
    }

    /// A confiança num device; sem linha, é `Desconhecida`.
    pub fn confianca_de(
        &self,
        _conta_id: i64,
        _jid_remoto: &str,
        _device_remoto_id: i64,
    ) -> Resultado<Confianca> {
        Err(ErroStore::NaoImplementado {
            operacao: "confianca_de",
        })
    }

    /// As confianças marcadas de um contato, por device.
    pub fn confiancas_do_contato(
        &self,
        _conta_id: i64,
        _jid_remoto: &str,
    ) -> Resultado<Vec<(i64, Confianca)>> {
        Err(ErroStore::NaoImplementado {
            operacao: "confiancas_do_contato",
        })
    }

    // -- leitura ----------------------------------------------------

    /// Marca a conversa lida até a mensagem de id opaco `ate_id`
    /// (api.md §4.4). O marcador é da conta, não da sessão.
    pub fn marcar_leitura(
        &mut self,
        _conta_id: i64,
        _jid_remoto: &str,
        _ate_id: &str,
        _agora: &str,
    ) -> Resultado<()> {
        Err(ErroStore::NaoImplementado {
            operacao: "marcar_leitura",
        })
    }

    /// O marcador `lida_ate` da conversa, se algum.
    pub fn lida_ate(&self, _conta_id: i64, _jid_remoto: &str) -> Resultado<Option<String>> {
        Err(ErroStore::NaoImplementado {
            operacao: "lida_ate",
        })
    }
}
