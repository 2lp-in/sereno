//! O serviço de transporte: o device sempre-ligado
//! (transporte.md §1 e §6).
//!
//! É aqui que mora a cola com o store (transporte.md §5): o boot
//! falha as saídas pendentes herdadas, `entregue`/`confirmada`/
//! `falha` da fila são aplicados a partir dos eventos da sessão, e
//! a reconexão com backoff tenta resume antes de bind novo.
//! Segredo (a senha) nunca aparece em log nem em `Debug`.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jid::BareJid;
use minidom::Element;
use rustls::ClientConfig;
use tokio::sync::mpsc;

use crate::store::NovaEntrega;
use crate::store::Store;
use crate::store::tipos::Direcao;

use super::erro::{ErroTransporte, Resultado};
use super::negociacao::{ConfigNegociacao, PoliticaSm, PoliticaTls};
use super::sessao::{
    ComandoSessao, EnderecoServidor, EventoSessao, StanzaDeSaida, conduzir, conectar_tcp,
    config_tls_padrao,
};
use super::sm::MaquinaSm;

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
            .field(
                "config_tls",
                &self.config_tls.as_ref().map(|_| "[configurada]"),
            )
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
    Conectado {
        jid_completo: String,
        retomada: bool,
    },
    /// Uma tentativa caiu — na conexão, no TLS, na negociação ou
    /// na sessão — e o erro que a derrubou vai nomeado aqui,
    /// **antes** da espera do backoff: falha de negociação nunca
    /// vira só prazo esgotado na mão do chamador (sereno#19).
    /// Havendo sessão estabelecida, o `Desconectado` vem depois
    /// deste evento.
    TentativaFalhou { erro: ErroTransporte },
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
        espera.await.map_err(|_| ErroTransporte::ConexaoEncerrada)?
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
/// boot volta na mão. Chamar dentro de um runtime tokio.
pub fn iniciar(
    config: ConfigTransporte,
    mut store: Store,
    eventos: mpsc::Sender<EventoTransporte>,
) -> Resultado<(Transporte, RelatorioBoot)> {
    // O boot é síncrono e fail-fast: configuração errada e fila
    // herdada se resolvem antes de qualquer conexão.
    let _conta_bare = conta_validada(&config)?;
    let conta = store.conta_por_jid(&config.conta)?.ok_or_else(|| {
        ErroTransporte::ContaInexistenteNoStore {
            jid: config.conta.clone(),
        }
    })?;
    let saidas_falhadas = store.falhar_saidas_pendentes(conta.id)?;

    let (tx_comandos, rx_comandos) = mpsc::channel::<ComandoServico>(128);
    tokio::spawn(tarefa(config, store, conta.id, rx_comandos, eventos));
    Ok((
        Transporte {
            comandos: tx_comandos,
        },
        RelatorioBoot { saidas_falhadas },
    ))
}

/// O desfecho de uma tentativa de sessão.
enum Desfecho {
    /// O serviço foi encerrado (comando ou consumidor sumiu).
    Encerrada,
    /// A tentativa caiu carregando o erro nomeado que a derrubou
    /// (sereno#19: descartar a causa foi o que custou três sondas
    /// de diagnose); `houve_sessao` diz se ela chegou a ficar
    /// pronta (é o que decide o evento `Desconectado`).
    Caiu {
        houve_sessao: bool,
        erro: ErroTransporte,
    },
}

/// O laço do device sempre-ligado: tentar, cair, esperar com
/// backoff, tentar de novo — até o encerramento.
async fn tarefa(
    config: ConfigTransporte,
    mut store: Store,
    conta_id: i64,
    mut rx_comandos: mpsc::Receiver<ComandoServico>,
    eventos: mpsc::Sender<EventoTransporte>,
) {
    let mut sm = MaquinaSm::nova();
    let mut ultimo_jid: Option<String> = None;
    let mut espera = config.backoff_inicial;
    loop {
        match tentar(
            &config,
            &mut store,
            conta_id,
            &mut rx_comandos,
            &eventos,
            &mut sm,
            &mut ultimo_jid,
            &mut espera,
        )
        .await
        {
            Desfecho::Encerrada => return,
            Desfecho::Caiu { houve_sessao, erro } => {
                // A causa sai nomeada antes de qualquer espera:
                // quem consome o serviço diagnostica pela causa,
                // não pelo silêncio entre tentativas.
                let _ = eventos
                    .send(EventoTransporte::TentativaFalhou { erro })
                    .await;
                if houve_sessao {
                    let _ = eventos.send(EventoTransporte::Desconectado).await;
                }
                tokio::time::sleep(espera).await;
                espera = espera.saturating_mul(2).min(config.backoff_maximo);
            }
        }
    }
}

/// Uma tentativa: conecta, promove a TLS se a negociação pedir,
/// conduz a sessão e bombeia comandos e eventos enquanto ela
/// vive — os eventos da sessão viram transições do store aqui.
#[allow(clippy::too_many_arguments)]
async fn tentar(
    config: &ConfigTransporte,
    store: &mut Store,
    conta_id: i64,
    rx_comandos: &mut mpsc::Receiver<ComandoServico>,
    eventos: &mpsc::Sender<EventoTransporte>,
    sm: &mut MaquinaSm,
    ultimo_jid: &mut Option<String>,
    espera: &mut Duration,
) -> Desfecho {
    let mut houve_sessao = false;
    let tcp = match conectar_tcp(&config.endereco).await {
        Ok(tcp) => tcp,
        Err(erro) => {
            return Desfecho::Caiu {
                houve_sessao,
                erro,
            };
        }
    };
    let config_tls = match &config.config_tls {
        Some(c) => c.clone(),
        None => match config_tls_padrao() {
            Ok(c) => c,
            Err(erro) => {
                return Desfecho::Caiu {
                    houve_sessao,
                    erro,
                };
            }
        },
    };
    let dominio = config.endereco.dominio.clone();
    let upgrade = move |s: tokio::net::TcpStream| async move {
        let nome = rustls::pki_types::ServerName::try_from(dominio).map_err(|_| {
            ErroTransporte::TlsRecusado {
                detalhe: "o domínio não é um nome de servidor válido".to_string(),
            }
        })?;
        tokio_rustls::TlsConnector::from(config_tls)
            .connect(nome, s)
            .await
            .map_err(|e| ErroTransporte::TlsRecusado {
                detalhe: e.to_string(),
            })
    };
    let conta_bare = match conta_validada(config) {
        Ok(conta) => conta,
        Err(erro) => {
            return Desfecho::Caiu {
                houve_sessao,
                erro,
            };
        }
    };
    let cfg_negociacao = ConfigNegociacao {
        conta: conta_bare,
        senha: config.senha.clone(),
        recurso: config.recurso.clone(),
        politica_tls: config.politica_tls,
        politica_sm: config.politica_sm,
    };
    let (tx_sessao, mut rx_sessao) = mpsc::channel::<ComandoSessao>(128);
    let (tx_ev_sessao, mut rx_ev_sessao) = mpsc::channel::<EventoSessao>(128);
    let conduzir_fut = conduzir(
        tcp,
        upgrade,
        cfg_negociacao,
        config.prazo_negociacao,
        ultimo_jid.clone(),
        sm,
        &mut rx_sessao,
        &tx_ev_sessao,
    );
    tokio::pin!(conduzir_fut);
    loop {
        tokio::select! {
            resultado = &mut conduzir_fut => {
                // Drena os eventos que a sessão deixou na fila
                // antes de resolver o desfecho: evento já gerado
                // não se perde com a queda da conexão (o ack que
                // chegou junto do FIN vale tanto quanto o FIN).
                // try_recv basta: quem escrevia no canal era o
                // conduzir, que acabou — nada novo pode chegar.
                while let Ok(evento) = rx_ev_sessao.try_recv() {
                    match aplicar_evento(
                        evento, store, eventos, ultimo_jid, espera,
                        config.backoff_inicial, &mut houve_sessao,
                    ).await {
                        Ok(()) => {}
                        Err(()) => return Desfecho::Encerrada,
                    }
                }
                return match resultado {
                    Ok(()) => Desfecho::Encerrada,
                    Err(erro) => Desfecho::Caiu {
                        houve_sessao,
                        erro,
                    },
                };
            }
            evento = rx_ev_sessao.recv() => {
                match evento {
                    Some(evento) => {
                        match aplicar_evento(
                            evento, store, eventos, ultimo_jid, espera,
                            config.backoff_inicial, &mut houve_sessao,
                        ).await {
                            Ok(()) => {}
                            Err(()) => return Desfecho::Encerrada,
                        }
                    }
                    None => {
                        // O canal fecha com o fim do conduzir; o
                        // ramo dele resolve o desfecho.
                    }
                }
            }
            comando = rx_comandos.recv() => {
                match comando {
                    Some(ComandoServico::Enviar(saida)) => {
                        let _ = tx_sessao.send(ComandoSessao::Enviar(saida)).await;
                    }
                    Some(ComandoServico::EnfileirarEnviar {
                        jid_remoto, conteudo, stanza, resposta,
                    }) => {
                        let resultado = enfileirar_e_enviar(
                            store, conta_id, &jid_remoto, &conteudo, stanza,
                            &tx_sessao,
                        ).await;
                        let _ = resposta.send(resultado);
                    }
                    Some(ComandoServico::Encerrar) => {
                        let _ = tx_sessao.send(ComandoSessao::Encerrar).await;
                    }
                    None => {
                        let _ = tx_sessao.send(ComandoSessao::Encerrar).await;
                    }
                }
            }
        }
    }
}

/// Aplica um evento da sessão: transições da `entrega` no store
/// e eventos públicos pra fora. `Err(())` = o consumidor dos
/// eventos sumiu ou o store falhou — o serviço não processa
/// mensagem sem store (store.md §3.5), então a tentativa acaba.
#[allow(clippy::too_many_arguments)]
async fn aplicar_evento(
    evento: EventoSessao,
    store: &mut Store,
    eventos: &mpsc::Sender<EventoTransporte>,
    ultimo_jid: &mut Option<String>,
    espera: &mut Duration,
    backoff_inicial: Duration,
    houve_sessao: &mut bool,
) -> Result<(), ()> {
    match evento {
        EventoSessao::Pronta(info) => {
            *ultimo_jid = Some(info.jid_completo.clone());
            *espera = backoff_inicial;
            *houve_sessao = true;
            eventos
                .send(EventoTransporte::Conectado {
                    jid_completo: info.jid_completo,
                    retomada: info.retomada_h.is_some(),
                })
                .await
                .map_err(|_| ())?;
        }
        EventoSessao::Stanza(elemento) => {
            eventos
                .send(EventoTransporte::StanzaRecebida(elemento))
                .await
                .map_err(|_| ())?;
        }
        EventoSessao::Enviada { entrega } => {
            store
                .marcar_entregue(entrega, &agora_iso())
                .map_err(|_| ())?;
        }
        EventoSessao::Confirmadas(lista) => {
            for stanza in lista {
                if let Some(id) = stanza.entrega {
                    store.marcar_confirmada(id, &agora_iso()).map_err(|_| ())?;
                    eventos
                        .send(EventoTransporte::EntregaConfirmada { id })
                        .await
                        .map_err(|_| ())?;
                }
            }
        }
        EventoSessao::Falharam(lista) => {
            for stanza in lista {
                if let Some(id) = stanza.entrega {
                    store.marcar_falha(id).map_err(|_| ())?;
                    eventos
                        .send(EventoTransporte::EntregaFalhou { id })
                        .await
                        .map_err(|_| ())?;
                }
            }
        }
    }
    Ok(())
}

/// Enfileira a intenção na `entrega` e entrega a stanza à
/// sessão (que a escreve quando houver sessão — desconectado,
/// ela espera na fila de comandos).
async fn enfileirar_e_enviar(
    store: &mut Store,
    conta_id: i64,
    jid_remoto: &str,
    conteudo: &str,
    stanza: Element,
    tx_sessao: &mpsc::Sender<ComandoSessao>,
) -> Resultado<i64> {
    let id = store.enfileirar(&NovaEntrega {
        conta_id,
        direcao: Direcao::Saida,
        jid_remoto: jid_remoto.to_string(),
        stanza_id: stanza.attr("id").map(|s| s.to_string()),
        conteudo: conteudo.to_string(),
        agora: agora_iso(),
    })?;
    tx_sessao
        .send(ComandoSessao::Enviar(StanzaDeSaida {
            entrega: Some(id),
            elemento: stanza,
        }))
        .await
        .map_err(|_| ErroTransporte::ConexaoEncerrada)?;
    Ok(id)
}

/// O carimbo de agora, na convenção do store (ISO-8601 UTC em
/// texto — quem lê relógio é a borda, nunca o store).
fn agora_iso() -> String {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    crate::store::tempo::unix_para_iso(unix)
}

/// Valida a conta da configuração como bare JID (o boot recusa
/// configuração errada em voz alta, não no primeiro uso).
pub(crate) fn conta_validada(config: &ConfigTransporte) -> Resultado<BareJid> {
    BareJid::new(&config.conta).map_err(|e| ErroTransporte::JidInvalido {
        detalhe: e.to_string(),
    })
}
