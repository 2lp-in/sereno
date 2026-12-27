//! A casca assíncrona: o laço que liga o núcleo puro a uma
//! corrente qualquer (transporte.md §1).
//!
//! A corrente é uma porta: produção é TCP com upgrade STARTTLS
//! (`tokio-rustls`); a suíte usa correntes em memória e loopback.
//! Este módulo não conhece o store — quem aplica as transições da
//! entrega é o serviço, a partir dos eventos daqui.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use minidom::Element;
use rustls::ClientConfig;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_rustls::client::TlsStream;

use std::collections::VecDeque;

use super::erro::{ErroTransporte, Resultado};
use super::negociacao::{Acao, ConfigNegociacao, InfoSessao, Negociacao};
use super::quadro::{
    EventoQuadro, LeitorDeQuadros, NS_STREAM, abertura_stream, fecho_stream, serializar,
};
use super::sm::{MaquinaSm, NS_SM, StanzaRastreada};

/// A corrente da sessão: clara (só onde a política declara) ou
/// já promovida a TLS pelo STARTTLS. A perna TLS vai encaixotada:
/// o `TlsStream` é grande e a corrente clara não paga por ele.
pub enum Corrente<S> {
    Clara(S),
    Tls(Box<TlsStream<S>>),
}

impl<S: AsyncRead + AsyncWrite + Unpin> AsyncRead for Corrente<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Corrente::Clara(s) => Pin::new(s).poll_read(cx, buf),
            Corrente::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> AsyncWrite for Corrente<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        dados: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Corrente::Clara(s) => Pin::new(s).poll_write(cx, dados),
            Corrente::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, dados),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Corrente::Clara(s) => Pin::new(s).poll_flush(cx),
            Corrente::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Corrente::Clara(s) => Pin::new(s).poll_shutdown(cx),
            Corrente::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

/// Um pedido de envio que a camada de cima entrega à sessão.
#[derive(Debug)]
pub struct StanzaDeSaida {
    /// A linha da `entrega` que esta stanza realiza (`None` =
    /// stanza de protocolo, sem entrega).
    pub entrega: Option<i64>,
    pub elemento: Element,
}

/// Comandos que o serviço manda pra sessão viva.
#[derive(Debug)]
pub enum ComandoSessao {
    Enviar(StanzaDeSaida),
    Encerrar,
}

/// O que a sessão reporta ao serviço.
#[derive(Debug)]
pub enum EventoSessao {
    /// A negociação fechou; a sessão está pronta.
    Pronta(InfoSessao),
    /// Uma stanza do par, já contada no SM.
    Stanza(Element),
    /// Uma stanza com entrega saiu pela corrente (o serviço marca
    /// `entregue`).
    Enviada { entrega: i64 },
    /// O ack de SM cobriu estas stanzas (o serviço marca
    /// `confirmada` nas que têm entrega).
    Confirmadas(Vec<StanzaRastreada>),
    /// A sessão de SM morreu ou a retomada reconciliou: estas
    /// stanzas não serão confirmadas (o serviço marca `falha`
    /// nas que têm entrega).
    Falharam(Vec<StanzaRastreada>),
}

/// O endereço do servidor XMPP: onde conectar e que nome o
/// certificado TLS precisa carregar (o domínio da conta).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnderecoServidor {
    pub host: String,
    pub porta: u16,
    pub dominio: String,
}

/// Conecta o TCP da sessão. Erro de SO vira `conexao-recusada`
/// com o detalhe.
pub async fn conectar_tcp(endereco: &EnderecoServidor) -> Resultado<TcpStream> {
    TcpStream::connect((endereco.host.as_str(), endereco.porta))
        .await
        .map_err(|e| ErroTransporte::ConexaoRecusada {
            detalhe: e.to_string(),
        })
}

/// A configuração TLS padrão do serviço: raízes públicas
/// (webpki-roots), provedor aws-lc-rs (o padrão atual do rustls;
/// o ring foi descontinuado por não ter grupos pós-quânticos),
/// sem certificado de cliente.
pub fn config_tls_padrao() -> Resultado<Arc<ClientConfig>> {
    let mut raizes = rustls::RootCertStore::empty();
    raizes.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| ErroTransporte::TlsRecusado {
        detalhe: e.to_string(),
    })?
    .with_root_certificates(raizes)
    .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Conduz uma conexão do primeiro byte ao fim: negociação
/// (com upgrade STARTTLS quando a máquina pede), presença inicial
/// e o laço de stanzas com SM, até o par fechar, um comando
/// `Encerrar` chegar ou um erro nomeado derrubar a sessão.
///
/// A `MaquinaSm` é do serviço e sobrevive à conexão: é ela que
/// carrega `previd` e fila entre uma tentativa e outra, e é aqui
/// que a retomada a reconcilia (transporte.md §4). O
/// `jid_anterior` é o JID completo da sessão passada: numa
/// retomada aceita ele volta na `InfoSessao`, porque o
/// `<resumed/>` não o carrega.
#[allow(clippy::too_many_arguments)]
pub async fn conduzir<S, F, Fut>(
    corrente: S,
    upgrade_tls: F,
    config: ConfigNegociacao,
    prazo_negociacao: Duration,
    jid_anterior: Option<String>,
    sm: &mut MaquinaSm,
    comandos: &mut mpsc::Receiver<ComandoSessao>,
    eventos: &mpsc::Sender<EventoSessao>,
) -> Resultado<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnOnce(S) -> Fut,
    Fut: Future<Output = Resultado<TlsStream<S>>>,
{
    let dominio = config.conta.domain().as_str().to_string();
    let retomada = sm.previd().map(|previd| {
        (
            previd.to_string(),
            sm.h_recebidas(),
            jid_anterior.clone().unwrap_or_default(),
        )
    });
    let mut negociacao = Negociacao::nova(config, retomada);
    let mut corrente = Corrente::Clara(corrente);
    let mut upgrade = Some(upgrade_tls);
    let mut leitor = LeitorDeQuadros::novo();
    let mut fila_envio: VecDeque<StanzaDeSaida> = VecDeque::new();
    let mut buf = [0u8; 8192];

    // -- Fase 1: negociação, com prazo total. -------------------
    let limite = tokio::time::Instant::now() + prazo_negociacao;
    let mut pendentes: VecDeque<Acao> = negociacao.iniciar()?.into_iter().collect();
    let info = loop {
        let mut pronta: Option<InfoSessao> = None;
        while let Some(acao) = pendentes.pop_front() {
            match acao {
                Acao::EnviarAbertura => {
                    escrever(&mut corrente, abertura_stream(&dominio).as_bytes()).await?;
                    leitor.reiniciar();
                }
                Acao::Enviar(elemento) => {
                    escrever(&mut corrente, &serializar(&elemento)?).await?;
                }
                Acao::IniciarTls => {
                    let fazer_upgrade =
                        upgrade.take().ok_or_else(|| ErroTransporte::TlsRecusado {
                            detalhe: "o upgrade foi pedido duas vezes".to_string(),
                        })?;
                    let clara = match corrente {
                        Corrente::Clara(s) => s,
                        Corrente::Tls(_) => {
                            return Err(ErroTransporte::TlsRecusado {
                                detalhe: "STARTTLS sobre uma corrente já TLS".to_string(),
                            });
                        }
                    };
                    let tls = fazer_upgrade(clara).await?;
                    corrente = Corrente::Tls(Box::new(tls));
                    leitor.reiniciar();
                    pendentes.extend(negociacao.ao_tls_estabelecido()?);
                }
                Acao::Pronta(info) => pronta = Some(info),
            }
        }
        if let Some(info) = pronta {
            break info;
        }
        let restante = limite.saturating_duration_since(tokio::time::Instant::now());
        if restante.is_zero() {
            return Err(ErroTransporte::ConexaoRecusada {
                detalhe: "o prazo de negociação esgotou".to_string(),
            });
        }
        tokio::select! {
            leitura = tokio::time::timeout(restante, ler_pedaco(&mut corrente, &mut buf)) => {
                let n = leitura.map_err(|_| ErroTransporte::ConexaoRecusada {
                    detalhe: "o prazo de negociação esgotou".to_string(),
                })??;
                for evento in leitor.alimentar(&buf[..n])? {
                    pendentes.extend(negociacao.ao_evento(&evento)?);
                }
            }
            comando = comandos.recv() => {
                match comando {
                    Some(ComandoSessao::Enviar(saida)) => fila_envio.push_back(saida),
                    Some(ComandoSessao::Encerrar) => {
                        let _ = escrever(&mut corrente, fecho_stream().as_bytes()).await;
                        return Ok(());
                    }
                    None => return Err(ErroTransporte::ConexaoEncerrada),
                }
            }
        }
    };

    // -- A sessão pronta reconcilia a máquina de SM. ------------
    if let Some(h) = info.retomada_h {
        let retomada = sm.ao_retomar(h)?;
        if !retomada.confirmadas.is_empty() {
            let _ = eventos
                .send(EventoSessao::Confirmadas(retomada.confirmadas))
                .await;
        }
        if !retomada.restantes.is_empty() {
            let _ = eventos
                .send(EventoSessao::Falharam(retomada.restantes))
                .await;
        }
    } else {
        if sm.previd().is_some() {
            // Havia sessão anterior e esta é nova (o resume foi
            // recusado lá dentro): as não-confirmadas dela são
            // devolvidas como falha, nunca reenviadas em silêncio.
            let restantes = sm.encerrar_sessao()?;
            if !restantes.is_empty() {
                let _ = eventos.send(EventoSessao::Falharam(restantes)).await;
            }
        }
        if let Some(info_sm) = &info.sm {
            sm.ao_habilitar(info_sm.previd.clone(), info_sm.max_retomada);
        }
    }
    let _ = eventos.send(EventoSessao::Pronta(info)).await;

    // Presença inicial (o que faz o servidor rotear pro device) e
    // a fila acumulada na negociação, pelo caminho normal de envio.
    enviar_stanza(
        &mut corrente,
        sm,
        eventos,
        StanzaDeSaida {
            entrega: None,
            elemento: Element::bare("presence", "jabber:client"),
        },
    )
    .await?;
    while let Some(saida) = fila_envio.pop_front() {
        enviar_stanza(&mut corrente, sm, eventos, saida).await?;
    }

    // -- Fase 2: o laço de stanzas. ------------------------------
    loop {
        tokio::select! {
            leitura = ler_pedaco(&mut corrente, &mut buf) => {
                let n = leitura?;
                for evento in leitor.alimentar(&buf[..n])? {
                    match evento {
                        EventoQuadro::Elemento(elemento) => {
                            tratar_elemento(&mut corrente, sm, eventos, elemento).await?;
                        }
                        EventoQuadro::FechoStream => {
                            return Err(ErroTransporte::ConexaoEncerrada);
                        }
                        EventoQuadro::AberturaStream { .. } => {
                            return Err(ErroTransporte::StanzaInvalida {
                                detalhe: "abertura de stream no meio da sessão"
                                    .to_string(),
                            });
                        }
                    }
                }
            }
            comando = comandos.recv() => {
                match comando {
                    Some(ComandoSessao::Enviar(saida)) => {
                        enviar_stanza(&mut corrente, sm, eventos, saida).await?;
                    }
                    Some(ComandoSessao::Encerrar) => {
                        let _ = escrever(&mut corrente, fecho_stream().as_bytes()).await;
                        return Ok(());
                    }
                    None => return Err(ErroTransporte::ConexaoEncerrada),
                }
            }
        }
    }
}

/// Lê um pedaço da corrente; fim ou erro de leitura é a conexão
/// encerrada (a sessão não sobrevive a meia-corrente).
async fn ler_pedaco<S: AsyncRead + AsyncWrite + Unpin>(
    corrente: &mut Corrente<S>,
    buf: &mut [u8],
) -> Resultado<usize> {
    use tokio::io::AsyncReadExt as _;
    match corrente.read(buf).await {
        Ok(0) => Err(ErroTransporte::ConexaoEncerrada),
        Ok(n) => Ok(n),
        Err(_) => Err(ErroTransporte::ConexaoEncerrada),
    }
}

/// Escreve tudo e empurra (flush): stanza pela metade não existe.
async fn escrever<S: AsyncRead + AsyncWrite + Unpin>(
    corrente: &mut Corrente<S>,
    bytes: &[u8],
) -> Resultado<()> {
    use tokio::io::AsyncWriteExt as _;
    corrente
        .write_all(bytes)
        .await
        .map_err(|_| ErroTransporte::ConexaoEncerrada)?;
    corrente
        .flush()
        .await
        .map_err(|_| ErroTransporte::ConexaoEncerrada)?;
    Ok(())
}

/// Envia uma stanza pelo caminho rastreado: escreve, avisa o
/// serviço (`Enviada`), registra no SM e pede o ack.
async fn enviar_stanza<S: AsyncRead + AsyncWrite + Unpin>(
    corrente: &mut Corrente<S>,
    sm: &mut MaquinaSm,
    eventos: &mpsc::Sender<EventoSessao>,
    saida: StanzaDeSaida,
) -> Resultado<()> {
    escrever(corrente, &serializar(&saida.elemento)?).await?;
    if let Some(entrega) = saida.entrega {
        let _ = eventos.send(EventoSessao::Enviada { entrega }).await;
    }
    if sm.ativa() {
        sm.registrar_envio(StanzaRastreada {
            entrega: saida.entrega,
            elemento: saida.elemento,
        });
        escrever(corrente, &serializar(&MaquinaSm::elemento_pedir_ack())?).await?;
    }
    Ok(())
}

/// Um elemento da sessão pronta: nonza de SM é tratada aqui;
/// stanza sobe contada; o resto é divergência nomeada.
async fn tratar_elemento<S: AsyncRead + AsyncWrite + Unpin>(
    corrente: &mut Corrente<S>,
    sm: &mut MaquinaSm,
    eventos: &mpsc::Sender<EventoSessao>,
    elemento: Element,
) -> Resultado<()> {
    if elemento.is("a", NS_SM) {
        let h = elemento
            .attr("h")
            .and_then(|h| h.parse::<u32>().ok())
            .ok_or_else(|| ErroTransporte::StanzaInvalida {
                detalhe: "<a/> de SM sem h válido".to_string(),
            })?;
        let confirmadas = sm.processar_ack(h)?;
        if !confirmadas.is_empty() {
            let _ = eventos.send(EventoSessao::Confirmadas(confirmadas)).await;
        }
        Ok(())
    } else if elemento.is("r", NS_SM) {
        escrever(corrente, &serializar(&sm.elemento_ack()?)?).await
    } else if elemento.is("message", "jabber:client")
        || elemento.is("presence", "jabber:client")
        || elemento.is("iq", "jabber:client")
    {
        sm.registrar_recebimento();
        let _ = eventos.send(EventoSessao::Stanza(elemento)).await;
        Ok(())
    } else if elemento.is("error", NS_STREAM) {
        Err(ErroTransporte::StanzaInvalida {
            detalhe: "o servidor encerrou com <stream:error>".to_string(),
        })
    } else {
        Err(ErroTransporte::StanzaInvalida {
            detalhe: format!(
                "elemento inesperado na sessão: <{}> em '{}'",
                elemento.name(),
                elemento.ns()
            ),
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    use std::io;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll};

    use tokio::io::ReadBuf;

    /// Uma corrente de bancada que conta flush e shutdown: é o
    /// que distingue delegar de verdade de fingir que delegou.
    struct Contadora {
        flushes: Arc<AtomicUsize>,
        shutdowns: Arc<AtomicUsize>,
    }

    impl AsyncRead for Contadora {
        fn poll_read(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            _buf: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    impl AsyncWrite for Contadora {
        fn poll_write(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            dados: &[u8],
        ) -> Poll<io::Result<usize>> {
            Poll::Ready(Ok(dados.len()))
        }

        fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            self.flushes.fetch_add(1, Ordering::SeqCst);
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            self.shutdowns.fetch_add(1, Ordering::SeqCst);
            Poll::Ready(Ok(()))
        }
    }

    #[tokio::test]
    async fn corrente_repassa_flush_e_shutdown_pra_corrente_de_dentro() {
        use tokio::io::AsyncWriteExt as _;

        let flushes = Arc::new(AtomicUsize::new(0));
        let shutdowns = Arc::new(AtomicUsize::new(0));
        let mut corrente = Corrente::Clara(Contadora {
            flushes: flushes.clone(),
            shutdowns: shutdowns.clone(),
        });
        corrente.write_all(b"x").await.expect("escrever");
        corrente.flush().await.expect("flush");
        assert_eq!(
            flushes.load(Ordering::SeqCst),
            1,
            "o flush chegou na corrente de dentro"
        );
        corrente.shutdown().await.expect("shutdown");
        assert_eq!(
            shutdowns.load(Ordering::SeqCst),
            1,
            "o shutdown chegou na corrente de dentro"
        );
    }
}
