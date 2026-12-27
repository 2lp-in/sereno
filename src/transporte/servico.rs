//! O serviço de transporte: o device sempre-ligado
//! (transporte.md §1 e §6).
//!
//! É aqui que mora a cola com o store (transporte.md §5): o boot
//! falha as saídas pendentes herdadas, `entregue`/`confirmada`/
//! `falha` da fila são aplicados a partir dos eventos da sessão, e
//! a reconexão com backoff tenta resume antes de bind novo.
//! Segredo (a senha) nunca aparece em log nem em `Debug`.

use std::sync::Arc;
use std::time::Duration;

use jid::BareJid;
use minidom::Element;
use rustls::ClientConfig;
use tokio::sync::mpsc;

use crate::store::Store;

use super::erro::{ErroTransporte, Resultado};
use super::negociacao::{PoliticaSm, PoliticaTls};
use super::sessao::EnderecoServidor;

/// A configuração do serviço de transporte. Valores de deploy
/// (endereço, credencial, políticas) entram por aqui — nada é
/// presumido no código.
pub struct ConfigTransporte {
    /// A conta do device (bare JID, em texto).
    pub conta: String,
    /// A senha XMPP da conta — segredo de deploy (api.md §3: a
    /// API nunca a vê; ela mora na configuração do serviço).
    pub senha: String,
    /// O resource do device.
    pub recurso: String,
    pub endereco: EnderecoServidor,
    pub politica_tls: PoliticaTls,
    pub politica_sm: PoliticaSm,
    /// A configuração TLS do STARTTLS; `None` = a padrão
    /// (raízes públicas, `sessao::config_tls_padrao`).
    pub config_tls: Option<Arc<ClientConfig>>,
    /// A primeira espera entre tentativas; dobra a cada queda.
    pub backoff_inicial: Duration,
    /// O teto da espera entre tentativas.
    pub backoff_maximo: Duration,
    /// O prazo pra negociação fechar; negociação que não anda é
    /// conexão meio-aberta, não sessão.
    pub prazo_negociacao: Duration,
}

impl std::fmt::Debug for ConfigTransporte {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigTransporte")
            .field("conta", &self.conta)
            .field("senha", &"[segredo]")
            .field("recurso", &self.recurso)
            .field("endereco", &self.endereco)
            .field("politica_tls", &self.politica_tls)
            .field("politica_sm", &self.politica_sm)
            .field("config_tls", &self.config_tls.as_ref().map(|_| "[configurada]"))
            .field("backoff_inicial", &self.backoff_inicial)
            .field("backoff_maximo", &self.backoff_maximo)
            .field("prazo_negociacao", &self.prazo_negociacao)
            .finish()
    }
}

/// O que o boot fez com a fila herdada do processo anterior.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatorioBoot {
    /// As saídas que estavam `pendente` e viraram `falha`
    /// (store.md §3.4: nunca reenvio silencioso).
    pub saidas_falhadas: Vec<i64>,
}

/// O que o transporte reporta a quem o consome (a camada de
/// cima: hoje a suíte e o processo; amanhã a API).
#[derive(Debug)]
pub enum EventoTransporte {
    /// A sessão XMPP estabeleceu (`retomada` = SM resume aceito).
    Conectado { jid_completo: String, retomada: bool },
    /// A sessão caiu; o serviço vai tentar de novo com backoff.
    Desconectado,
    /// Uma stanza do par chegou e foi contada no SM.
    StanzaRecebida(Element),
    /// A entrega foi confirmada pelo ack de SM do servidor.
    EntregaConfirmada { id: i64 },
    /// A entrega morreu com a sessão de SM, sem confirmação.
    EntregaFalhou { id: i64 },
}

/// Os comandos que o cabo do serviço aceita. Quem traduz pra
/// sessão e pro store é a tarefa do serviço — o store é dela
/// (escritor único, store.md §5.4).
pub(crate) enum ComandoServico {
    /// Enviar a stanza de uma entrega que já existe.
    Enviar(super::sessao::StanzaDeSaida),
    /// Enfileirar a intenção na `entrega` e enviar a stanza que
    /// a realiza; o id criado volta pelo canal de resposta.
    EnfileirarEnviar {
        jid_remoto: String,
        conteudo: String,
        stanza: Element,
        resposta: tokio::sync::oneshot::Sender<Resultado<i64>>,
    },
    Encerrar,
}

/// O cabo do serviço: comandos pra dentro, e o fim da tarefa
/// quando o serviço encerra de vez.
pub struct Transporte {
    comandos: mpsc::Sender<ComandoServico>,
}

impl std::fmt::Debug for Transporte {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transporte").finish_non_exhaustive()
    }
}

impl Transporte {
    /// Pede o envio da stanza que realiza a entrega dada. A linha
    /// da `entrega` já existe (quem pede gravou a intenção antes —
    /// store.md §3.4); o transporte escreve, marca `entregue` e,
    /// no ack de SM, `confirmada`. Desconectado não é erro: o
    /// pedido espera a sessão voltar.
    pub async fn enviar(&self, entrega_id: i64, stanza: Element) -> Resultado<()> {
        self.comandos
            .send(ComandoServico::Enviar(super::sessao::StanzaDeSaida {
                entrega: Some(entrega_id),
                elemento: stanza,
            }))
            .await
            .map_err(|_| ErroTransporte::ConexaoEncerrada)
    }

    /// O caminho completo de uma mensagem nova: o serviço
    /// enfileira a intenção na `entrega` (a linha existe **antes**
    /// de a stanza sair, store.md §3.4), devolve o id criado e
    /// pede o envio da stanza que a camada de cima montou.
    pub async fn enviar_mensagem(
        &self,
        jid_remoto: &str,
        conteudo: &str,
        stanza: Element,
    ) -> Resultado<i64> {
        let (resposta, espera) = tokio::sync::oneshot::channel();
        self.comandos
            .send(ComandoServico::EnfileirarEnviar {
                jid_remoto: jid_remoto.to_string(),
                conteudo: conteudo.to_string(),
                stanza,
                resposta,
            })
            .await
            .map_err(|_| ErroTransporte::ConexaoEncerrada)?;
        espera
            .await
            .map_err(|_| ErroTransporte::ConexaoEncerrada)?
    }

    /// Envia uma stanza de protocolo, sem linha na `entrega`
    /// (PEP, disco, presença das camadas de cima).
    pub async fn enviar_stanza(&self, stanza: Element) -> Resultado<()> {
        self.comandos
            .send(ComandoServico::Enviar(super::sessao::StanzaDeSaida {
                entrega: None,
                elemento: stanza,
            }))
            .await
            .map_err(|_| ErroTransporte::ConexaoEncerrada)
    }

    /// Encerra o serviço: a sessão fecha o stream e o laço de
    /// reconexão para.
    pub async fn encerrar(&self) -> Resultado<()> {
        self.comandos
            .send(ComandoServico::Encerrar)
            .await
            .map_err(|_| ErroTransporte::ConexaoEncerrada)
    }
}

/// Sobe o serviço: boot síncrono (conta conferida,
/// `falhar_saidas_pendentes` aplicado) e o laço de sessões numa
/// tarefa tokio. Os eventos saem pelo canal dado; o relatório do
/// boot volta na mão.
pub fn iniciar(
    _config: ConfigTransporte,
    _store: Store,
    _eventos: mpsc::Sender<EventoTransporte>,
) -> Resultado<(Transporte, RelatorioBoot)> {
    Err(ErroTransporte::NaoImplementado {
        operacao: "servico.iniciar",
    })
}

/// Valida a conta da configuração como bare JID (o boot recusa
/// configuração errada em voz alta, não no primeiro uso).
pub(crate) fn conta_validada(config: &ConfigTransporte) -> Resultado<BareJid> {
    BareJid::new(&config.conta).map_err(|e| ErroTransporte::JidInvalido {
        detalhe: e.to_string(),
    })
}
