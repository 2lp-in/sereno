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

use super::erro::{ErroTransporte, Resultado};
use super::negociacao::{ConfigNegociacao, InfoSessao};
use super::sm::{MaquinaSm, StanzaRastreada};

/// A corrente da sessão: clara (só onde a política declara) ou
/// já promovida a TLS pelo STARTTLS.
pub enum Corrente<S> {
    Clara(S),
    Tls(TlsStream<S>),
}

impl<S: AsyncRead + AsyncWrite + Unpin> AsyncRead for Corrente<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Corrente::Clara(s) => Pin::new(s).poll_read(cx, buf),
            Corrente::Tls(s) => Pin::new(s).poll_read(cx, buf),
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
            Corrente::Tls(s) => Pin::new(s).poll_write(cx, dados),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Corrente::Clara(s) => Pin::new(s).poll_flush(cx),
            Corrente::Tls(s) => Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Corrente::Clara(s) => Pin::new(s).poll_shutdown(cx),
            Corrente::Tls(s) => Pin::new(s).poll_shutdown(cx),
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
pub async fn conectar_tcp(_endereco: &EnderecoServidor) -> Resultado<TcpStream> {
    Err(ErroTransporte::NaoImplementado {
        operacao: "sessao.conectar_tcp",
    })
}

/// A configuração TLS padrão do serviço: raízes públicas
/// (webpki-roots), provedor ring, sem certificado de cliente.
pub fn config_tls_padrao() -> Resultado<Arc<ClientConfig>> {
    Err(ErroTransporte::NaoImplementado {
        operacao: "sessao.config_tls_padrao",
    })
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
    _corrente: S,
    _upgrade_tls: F,
    _config: ConfigNegociacao,
    _prazo_negociacao: Duration,
    _jid_anterior: Option<String>,
    _sm: &mut MaquinaSm,
    _comandos: &mut mpsc::Receiver<ComandoSessao>,
    _eventos: &mpsc::Sender<EventoSessao>,
) -> Resultado<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnOnce(S) -> Fut,
    Fut: Future<Output = Resultado<TlsStream<S>>>,
{
    Err(ErroTransporte::NaoImplementado {
        operacao: "sessao.conduzir",
    })
}
