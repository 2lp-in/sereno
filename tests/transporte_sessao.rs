//! A sessão de verdade contra um servidor roteirizado em
//! processo (transporte.md §8): nada de servidor real, nada de
//! conta real — o roteiro é um Prosody de mentira que fala o
//! protocolo inteiro, com SCRAM de verdade (crate `sasl`, lado
//! servidor) e, na perna do serviço, STARTTLS de verdade com os
//! certificados de fixture.

#[path = "comum/mod.rs"]
mod comum;
#[path = "comum_transporte/mod.rs"]
mod comumt;

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use comumt::*;
use minidom::Element;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream};
use tokio::sync::mpsc;

use sereno::store::NovaEntrega;
use sereno::store::tipos::Direcao;
use sereno::transporte::negociacao::{PoliticaSm, PoliticaTls};
use sereno::transporte::quadro::{EventoQuadro, LeitorDeQuadros};
use sereno::transporte::sessao::{
    ComandoSessao, EnderecoServidor, EventoSessao, StanzaDeSaida, conduzir,
};
use sereno::transporte::sm::{MaquinaSm, NS_SM};
use sereno::transporte::{
    ConfigTransporte, ErroTransporte, EventoTransporte, iniciar,
};

const PRAZO: Duration = Duration::from_secs(20);

/// O ouvido do servidor roteirizado: lê da corrente pelo leitor
/// de quadros e escreve XML cru (as formas do servidor são
/// escritas à mão no roteiro, não pelo nosso serializador).
struct Ouvido<S> {
    corrente: S,
    leitor: LeitorDeQuadros,
    fila: VecDeque<EventoQuadro>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Ouvido<S> {
    fn novo(corrente: S) -> Self {
        Ouvido {
            corrente,
            leitor: LeitorDeQuadros::novo(),
            fila: VecDeque::new(),
        }
    }

    async fn proximo(&mut self) -> Result<EventoQuadro, String> {
        loop {
            if let Some(ev) = self.fila.pop_front() {
                return Ok(ev);
            }
            let mut buf = [0u8; 4096];
            let n = self
                .corrente
                .read(&mut buf)
                .await
                .map_err(|e| format!("leitura do servidor: {e}"))?;
            if n == 0 {
                return Err("o cliente fechou a corrente".to_string());
            }
            let eventos = self
                .leitor
                .alimentar(&buf[..n])
                .map_err(|e| format!("quadro do servidor: {e}"))?;
            self.fila.extend(eventos);
        }
    }

    async fn abertura(&mut self) -> Result<(), String> {
        match self.proximo().await? {
            EventoQuadro::AberturaStream { .. } => Ok(()),
            outro => Err(format!("esperava abertura, veio {outro:?}")),
        }
    }

    async fn elemento(&mut self) -> Result<Element, String> {
        match self.proximo().await? {
            EventoQuadro::Elemento(el) => Ok(el),
            outro => Err(format!("esperava elemento, veio {outro:?}")),
        }
    }

    async fn escrever(&mut self, xml: &str) -> Result<(), String> {
        self.corrente
            .write_all(xml.as_bytes())
            .await
            .map_err(|e| format!("escrita do servidor: {e}"))?;
        self.corrente
            .flush()
            .await
            .map_err(|e| format!("flush do servidor: {e}"))?;
        Ok(())
    }

    fn reiniciar(&mut self) {
        self.leitor.reiniciar();
    }
}

/// A perna SASL do roteiro: auth → challenge → response → success.
async fn perna_sasl_servidor<S: AsyncRead + AsyncWrite + Unpin>(
    ouvido: &mut Ouvido<S>,
) -> Result<(), String> {
    let auth = ouvido.elemento().await?;
    if !auth.is("auth", "urn:ietf:params:xml:ns:xmpp-sasl") {
        return Err(format!("esperava auth, veio {auth:?}"));
    }
    let mut scram = ServidorScram::novo();
    let desafio = scram.desafio(&desb64(&auth.text()));
    ouvido
        .escrever(&format!(
            "<challenge xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>{}</challenge>",
            b64(&desafio)
        ))
        .await?;
    let resposta = ouvido.elemento().await?;
    let sucesso = scram.sucesso(&desb64(&resposta.text()));
    ouvido
        .escrever(&format!(
            "<success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>{}</success>",
            b64(&sucesso)
        ))
        .await?;
    Ok(())
}

fn mensagem(id: &str, para: &str, corpo: &str) -> Element {
    Element::builder("message", "jabber:client")
        .attr(rxml::xml_ncname!("id").to_owned(), id)
        .attr(rxml::xml_ncname!("to").to_owned(), para)
        .attr(rxml::xml_ncname!("type").to_owned(), "chat")
        .append(
            Element::builder("body", "jabber:client")
                .append(corpo)
                .build(),
        )
        .build()
}

// ----------------------------------------------------------------
// Perna 1: conduzir sobre corrente em memória, claro declarado.
// ----------------------------------------------------------------

async fn roteiro_duplex(corrente: DuplexStream) -> Result<(), String> {
    let mut ouvido = Ouvido::novo(corrente);
    ouvido.abertura().await?;
    ouvido
        .escrever(&format!("{ABERTURA}{FEATURES_SASL}"))
        .await?;
    perna_sasl_servidor(&mut ouvido).await?;
    ouvido.reiniciar();
    ouvido.abertura().await?;
    ouvido
        .escrever(&format!("{ABERTURA}{FEATURES_BIND_SM}"))
        .await?;
    let iq = ouvido.elemento().await?;
    let id = iq.attr("id").ok_or("bind sem id")?.to_string();
    ouvido.escrever(&resultado_bind(&id)).await?;
    let enable = ouvido.elemento().await?;
    if !enable.is("enable", NS_SM) {
        return Err(format!("esperava enable, veio {enable:?}"));
    }
    ouvido.escrever(&enabled("prev-1")).await?;
    let presenca = ouvido.elemento().await?;
    if !presenca.is("presence", "jabber:client") {
        return Err(format!("esperava presença inicial, veio {presenca:?}"));
    }
    let r1 = ouvido.elemento().await?;
    if !r1.is("r", NS_SM) {
        return Err(format!("esperava <r/> pós-presença, veio {r1:?}"));
    }
    ouvido
        .escrever("<a xmlns='urn:xmpp:sm:3' h='0'/>")
        .await?;
    let msg = ouvido.elemento().await?;
    if !msg.is("message", "jabber:client") || msg.attr("id") != Some("m1") {
        return Err(format!("esperava a mensagem m1, veio {msg:?}"));
    }
    let r2 = ouvido.elemento().await?;
    if !r2.is("r", NS_SM) {
        return Err(format!("esperava <r/> pós-mensagem, veio {r2:?}"));
    }
    ouvido
        .escrever("<a xmlns='urn:xmpp:sm:3' h='2'/>")
        .await?;
    ouvido
        .escrever(
            "<message from='ana@outro.example/phone' \
             to='dona@exemplo.org' type='chat' id='dela-1'>\
             <body>resposta</body></message>",
        )
        .await?;
    ouvido.escrever("<r xmlns='urn:xmpp:sm:3'/>").await?;
    let ack = ouvido.elemento().await?;
    if !ack.is("a", NS_SM) || ack.attr("h") != Some("1") {
        return Err(format!("esperava <a h='1'/>, veio {ack:?}"));
    }
    Ok(())
}

#[tokio::test]
async fn sessao_completa_sobre_duplex() {
    tokio::time::timeout(PRAZO, async {
        let (cliente, servidor) = tokio::io::duplex(65536);
        let tarefa_servidor = tokio::spawn(roteiro_duplex(servidor));
        let (tx_cmd, mut rx_cmd) = mpsc::channel::<ComandoSessao>(16);
        let (tx_ev, mut rx_ev) = mpsc::channel::<EventoSessao>(64);
        let cfg = config(PoliticaTls::PermitirClaro, PoliticaSm::Exigir);
        let upgrade = |_s: DuplexStream| async move {
            Err::<tokio_rustls::client::TlsStream<DuplexStream>, ErroTransporte>(
                ErroTransporte::TlsRecusado {
                    detalhe: "upgrade inesperado em bancada clara".to_string(),
                },
            )
        };
        let tarefa = tokio::spawn(async move {
            let mut sm = MaquinaSm::nova();
            let resultado = conduzir(
                cliente,
                upgrade,
                cfg,
                Duration::from_secs(10),
                None,
                &mut sm,
                &mut rx_cmd,
                &tx_ev,
            )
            .await;
            (resultado, sm)
        });

        // A sessão fica pronta, com SM.
        let mut pronta = None;
        while let Some(ev) = rx_ev.recv().await {
            if let EventoSessao::Pronta(info) = ev {
                pronta = Some(info);
                break;
            }
        }
        let info = pronta.expect("a sessão ficou pronta");
        assert_eq!(info.jid_completo, JID_COMPLETO);
        assert!(!info.tls);
        assert_eq!(info.sm.expect("sm").previd, "prev-1");

        // Envia uma mensagem rastreada: sai, é registrada, e o
        // ack do servidor a confirma.
        tx_cmd
            .send(ComandoSessao::Enviar(StanzaDeSaida {
                entrega: Some(7),
                elemento: mensagem("m1", "ana@outro.example", "oi"),
            }))
            .await
            .expect("comando");
        let mut confirmou = false;
        let mut stanza_dela = None;
        while let Some(ev) = rx_ev.recv().await {
            match ev {
                EventoSessao::Enviada { entrega } => {
                    assert_eq!(entrega, 7);
                }
                EventoSessao::Confirmadas(lista) => {
                    if lista.iter().any(|s| s.entrega == Some(7)) {
                        confirmou = true;
                    }
                }
                EventoSessao::Stanza(el) => {
                    stanza_dela = Some(el);
                    break;
                }
                outro => panic!("evento inesperado: {outro:?}"),
            }
        }
        assert!(confirmou, "o ack confirmou a entrega 7");
        let stanza = stanza_dela.expect("a stanza dela chegou");
        assert_eq!(
            stanza
                .get_child("body", "jabber:client")
                .expect("body")
                .text(),
            "resposta"
        );

        // O servidor termina o roteiro e some: a sessão cai com
        // erro nomeado.
        tarefa_servidor
            .await
            .expect("tarefa do servidor")
            .expect("roteiro do servidor");
        let (resultado, _sm) = tarefa.await.expect("tarefa da sessão");
        let erro = resultado.expect_err("a queda é erro");
        assert_eq!(erro.codigo(), "conexao-encerrada", "veio {erro:?}");
    })
    .await
    .expect("a sessão não andou no prazo");
}

// ----------------------------------------------------------------
// Perna 2: o serviço inteiro — TCP, STARTTLS com fixture, store
// real, boot, entrega confirmada por ack, queda, retomada,
// retomada recusada e encerramento.
// ----------------------------------------------------------------

fn fixture(nome: &str) -> Vec<u8> {
    let caminho = format!(
        "{}/tests/fixtures/{nome}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&caminho).unwrap_or_else(|e| panic!("fixture {caminho}: {e}"))
}

fn config_tls_cliente() -> Arc<rustls::ClientConfig> {
    let ca = fixture("tls-ca.pem");
    let mut raizes = rustls::RootCertStore::empty();
    for cert in rustls_pemfile::certs(&mut &ca[..]) {
        raizes.add(cert.expect("cert da fixture")).expect("raiz");
    }
    rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("versões")
    .with_root_certificates(raizes)
    .with_no_client_auth()
    .into()
}

fn aceitador_tls() -> tokio_rustls::TlsAcceptor {
    let certs: Vec<rustls::pki_types::CertificateDer<'static>> =
        rustls_pemfile::certs(&mut &fixture("tls-servidor.pem")[..])
            .collect::<Result<_, _>>()
            .expect("certs do servidor");
    let chave = rustls_pemfile::private_key(&mut &fixture("tls-servidor-chave.pem")[..])
        .expect("chave da fixture")
        .expect("há chave");
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("versões")
    .with_no_client_auth()
    .with_single_cert(certs, chave)
    .expect("config do servidor");
    tokio_rustls::TlsAcceptor::from(Arc::new(config))
}

#[derive(Clone, Copy, PartialEq)]
enum ModoConexao {
    Nova,
    Retoma,
    RetomaRecusada,
}

async fn conexao_servico(
    tcp: tokio::net::TcpStream,
    aceitador: tokio_rustls::TlsAcceptor,
    modo: ModoConexao,
) -> Result<(), String> {
    let mut ouvido = Ouvido::novo(tcp);
    ouvido.abertura().await?;
    ouvido
        .escrever(&format!("{ABERTURA}{FEATURES_TLS}"))
        .await?;
    let starttls = ouvido.elemento().await?;
    if !starttls.is("starttls", "urn:ietf:params:xml:ns:xmpp-tls") {
        return Err(format!("esperava starttls, veio {starttls:?}"));
    }
    ouvido.escrever(PROCEED).await?;
    let Ouvido {
        corrente: tcp,
        leitor: _,
        fila: _,
    } = ouvido;
    let tls = aceitador
        .accept(tcp)
        .await
        .map_err(|e| format!("accept TLS: {e}"))?;
    let mut ouvido = Ouvido::novo(tls);
    ouvido.abertura().await?;
    ouvido
        .escrever(&format!("{ABERTURA}{FEATURES_SASL}"))
        .await?;
    perna_sasl_servidor(&mut ouvido).await?;
    ouvido.reiniciar();
    ouvido.abertura().await?;
    ouvido
        .escrever(&format!("{ABERTURA}{FEATURES_BIND_SM}"))
        .await?;
    match modo {
        ModoConexao::Nova => {
            let iq = ouvido.elemento().await?;
            let id = iq.attr("id").ok_or("bind sem id")?.to_string();
            ouvido.escrever(&resultado_bind(&id)).await?;
            let enable = ouvido.elemento().await?;
            if !enable.is("enable", NS_SM) {
                return Err(format!("esperava enable, veio {enable:?}"));
            }
            ouvido.escrever(&enabled("prev-9")).await?;
            let _presenca = ouvido.elemento().await?;
            let _r1 = ouvido.elemento().await?;
            ouvido
                .escrever("<a xmlns='urn:xmpp:sm:3' h='1'/>")
                .await?;
            let msg = ouvido.elemento().await?;
            if !msg.is("message", "jabber:client") {
                return Err(format!("esperava a mensagem, veio {msg:?}"));
            }
            let _r2 = ouvido.elemento().await?;
            ouvido
                .escrever("<a xmlns='urn:xmpp:sm:3' h='2'/>")
                .await?;
        }
        ModoConexao::Retoma => {
            let resume = ouvido.elemento().await?;
            if !resume.is("resume", NS_SM) || resume.attr("previd") != Some("prev-9") {
                return Err(format!("esperava resume da prev-9, veio {resume:?}"));
            }
            ouvido
                .escrever("<resumed xmlns='urn:xmpp:sm:3' previd='prev-9' h='2'/>")
                .await?;
        }
        ModoConexao::RetomaRecusada => {
            let resume = ouvido.elemento().await?;
            if !resume.is("resume", NS_SM) {
                return Err(format!("esperava resume, veio {resume:?}"));
            }
            ouvido
                .escrever(
                    "<failed xmlns='urn:xmpp:sm:3'>\
                     <item-not-found \
                     xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/></failed>",
                )
                .await?;
            let iq = ouvido.elemento().await?;
            let id = iq.attr("id").ok_or("bind sem id")?.to_string();
            ouvido.escrever(&resultado_bind(&id)).await?;
            let enable = ouvido.elemento().await?;
            if !enable.is("enable", NS_SM) {
                return Err(format!("esperava enable, veio {enable:?}"));
            }
            ouvido.escrever(&enabled("prev-10")).await?;
            // O cliente encerra: fecho de stream ou fim da corrente
            // encerram o roteiro sem erro.
            let _ = ouvido.proximo().await;
        }
    }
    Ok(())
}

async fn esperar_conectado(
    rx: &mut mpsc::Receiver<EventoTransporte>,
    retomada: bool,
) {
    loop {
        match rx.recv().await.expect("canal de eventos aberto") {
            EventoTransporte::Conectado {
                jid_completo,
                retomada: r,
            } => {
                assert_eq!(jid_completo, JID_COMPLETO);
                assert_eq!(r, retomada, "retomada esperada: {retomada}");
                return;
            }
            outro => panic!("esperava Conectado, veio {outro:?}"),
        }
    }
}

async fn esperar_desconectado(rx: &mut mpsc::Receiver<EventoTransporte>) {
    loop {
        match rx.recv().await.expect("canal de eventos aberto") {
            EventoTransporte::Desconectado => return,
            outro => panic!("esperava Desconectado, veio {outro:?}"),
        }
    }
}

#[tokio::test]
async fn servico_sobe_envia_confirma_retoma_e_encerra() {
    tokio::time::timeout(PRAZO, async {
        // O servidor roteirizado, em TCP de loopback.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let porta = listener.local_addr().expect("addr").port();
        let aceitador = aceitador_tls();
        let tarefa_servidor = tokio::spawn(async move {
            for modo in [
                ModoConexao::Nova,
                ModoConexao::Retoma,
                ModoConexao::RetomaRecusada,
            ] {
                let (tcp, _) = listener.accept().await.map_err(|e| e.to_string())?;
                conexao_servico(tcp, aceitador.clone(), modo).await?;
            }
            Ok::<(), String>(())
        });

        // O store com uma saída pendente herdada: o boot a falha.
        let (mut store, conta) = comum::store_com_conta("transporte-servico");
        let id_velha = store
            .enfileirar(&NovaEntrega {
                conta_id: conta,
                direcao: Direcao::Saida,
                jid_remoto: "ana@outro.example".to_string(),
                stanza_id: None,
                conteudo: "intenção do processo anterior".to_string(),
                agora: comum::T0.to_string(),
            })
            .expect("enfileirar");

        let config = ConfigTransporte {
            conta: CONTA.to_string(),
            senha: SENHA.to_string(),
            recurso: RECURSO.to_string(),
            endereco: EnderecoServidor {
                host: "127.0.0.1".to_string(),
                porta,
                dominio: "sereno.teste".to_string(),
            },
            politica_tls: PoliticaTls::Exigir,
            politica_sm: PoliticaSm::Exigir,
            config_tls: Some(config_tls_cliente()),
            backoff_inicial: Duration::from_millis(10),
            backoff_maximo: Duration::from_millis(40),
            prazo_negociacao: Duration::from_secs(10),
        };
        let (tx_ev, mut rx_ev) = mpsc::channel::<EventoTransporte>(64);
        let (transporte, relatorio) =
            iniciar(config, store, tx_ev).expect("iniciar o serviço");
        assert_eq!(relatorio.saidas_falhadas, vec![id_velha]);

        // Sessão nova, envio enfileirado pelo serviço, ack confirma.
        esperar_conectado(&mut rx_ev, false).await;
        let id = transporte
            .enviar_mensagem(
                "ana@outro.example",
                "oi",
                mensagem("m-b", "ana@outro.example", "oi"),
            )
            .await
            .expect("enviar_mensagem");
        loop {
            match rx_ev.recv().await.expect("canal aberto") {
                EventoTransporte::EntregaConfirmada { id: confirmado } => {
                    assert_eq!(confirmado, id);
                    break;
                }
                outro => panic!("esperava EntregaConfirmada, veio {outro:?}"),
            }
        }

        // A conexão cai (o roteiro da primeira conexão acabou):
        // desconecta, reconecta e **retoma**.
        esperar_desconectado(&mut rx_ev).await;
        esperar_conectado(&mut rx_ev, true).await;

        // Cai de novo; desta vez o servidor recusa a retomada e
        // a sessão nasce outra, declarada.
        esperar_desconectado(&mut rx_ev).await;
        esperar_conectado(&mut rx_ev, false).await;

        // Encerrar fecha o serviço: o canal de eventos fecha
        // (drenar o que restar — um Desconectado final é legítimo
        // se vier; o que importa é o canal fechar).
        transporte.encerrar().await.expect("encerrar");
        while rx_ev.recv().await.is_some() {}
        tarefa_servidor
            .await
            .expect("tarefa do servidor")
            .expect("roteiro do servidor");
    })
    .await
    .expect("o serviço não andou no prazo");
}

#[tokio::test]
async fn boot_recusa_conta_que_nao_esta_no_store() {
    let caminho = comum::caminho_store("transporte-sem-conta");
    let store = sereno::store::Store::abrir(&caminho).expect("abrir store vazio");
    let config = ConfigTransporte {
        conta: CONTA.to_string(),
        senha: SENHA.to_string(),
        recurso: RECURSO.to_string(),
        endereco: EnderecoServidor {
            host: "127.0.0.1".to_string(),
            porta: 5222,
            dominio: "sereno.teste".to_string(),
        },
        politica_tls: PoliticaTls::Exigir,
        politica_sm: PoliticaSm::Exigir,
        config_tls: None,
        backoff_inicial: Duration::from_millis(10),
        backoff_maximo: Duration::from_millis(40),
        prazo_negociacao: Duration::from_secs(5),
    };
    let (tx_ev, _rx_ev) = mpsc::channel::<EventoTransporte>(8);
    let erro = iniciar(config, store, tx_ev).unwrap_err();
    assert_eq!(erro.codigo(), "conta-inexistente-no-store", "veio {erro:?}");
}

#[tokio::test]
async fn boot_recusa_jid_invalido() {
    let (store, _conta) = comum::store_com_conta("transporte-jid");
    let config = ConfigTransporte {
        conta: "isto não é um jid".to_string(),
        senha: SENHA.to_string(),
        recurso: RECURSO.to_string(),
        endereco: EnderecoServidor {
            host: "127.0.0.1".to_string(),
            porta: 5222,
            dominio: "sereno.teste".to_string(),
        },
        politica_tls: PoliticaTls::Exigir,
        politica_sm: PoliticaSm::Exigir,
        config_tls: None,
        backoff_inicial: Duration::from_millis(10),
        backoff_maximo: Duration::from_millis(40),
        prazo_negociacao: Duration::from_secs(5),
    };
    let (tx_ev, _rx_ev) = mpsc::channel::<EventoTransporte>(8);
    let erro = iniciar(config, store, tx_ev).unwrap_err();
    assert_eq!(erro.codigo(), "jid-invalido", "veio {erro:?}");
}
