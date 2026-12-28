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
use sereno::transporte::{ConfigTransporte, ErroTransporte, EventoTransporte, iniciar};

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
    ouvido.escrever("<a xmlns='urn:xmpp:sm:3' h='0'/>").await?;
    let msg = ouvido.elemento().await?;
    if !msg.is("message", "jabber:client") || msg.attr("id") != Some("m1") {
        return Err(format!("esperava a mensagem m1, veio {msg:?}"));
    }
    let r2 = ouvido.elemento().await?;
    if !r2.is("r", NS_SM) {
        return Err(format!("esperava <r/> pós-mensagem, veio {r2:?}"));
    }
    ouvido.escrever("<a xmlns='urn:xmpp:sm:3' h='2'/>").await?;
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
// Perna 1c: o cenário -PLUS (sereno#19) — o servidor anuncia
// SCRAM-…-PLUS como o Prosody real, aplica a regra do gs2 da
// RFC 5802 §6 e completa o SCRAM-SHA-256 até a sessão pronta.
// Sem este cenário a suíte é cega à diferença que o Prosody
// enxerga: o gs2 `y,,` que o default da crate `sasl` gera.
// ----------------------------------------------------------------

/// A perna SASL do roteiro -PLUS: auth (SCRAM-SHA-256, nunca o
/// -PLUS — a costura não expõe o vínculo TLS) → challenge →
/// response → success, com o gs2 conferido pelo servidor.
async fn perna_sasl_plus_servidor<S: AsyncRead + AsyncWrite + Unpin>(
    ouvido: &mut Ouvido<S>,
) -> Result<(), String> {
    let auth = ouvido.elemento().await?;
    if !auth.is("auth", "urn:ietf:params:xml:ns:xmpp-sasl") {
        return Err(format!("esperava auth, veio {auth:?}"));
    }
    if auth.attr("mechanism") != Some("SCRAM-SHA-256") {
        return Err(format!(
            "esperava auth SCRAM-SHA-256, veio {:?}",
            auth.attr("mechanism")
        ));
    }
    let mut scram = ServidorScram256::novo();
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

async fn roteiro_duplex_plus(corrente: DuplexStream) -> Result<(), String> {
    let mut ouvido = Ouvido::novo(corrente);
    ouvido.abertura().await?;
    ouvido
        .escrever(&format!("{ABERTURA}{FEATURES_SASL_PLUS}"))
        .await?;
    perna_sasl_plus_servidor(&mut ouvido).await?;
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
    ouvido.escrever(&enabled("prev-plus")).await?;
    let presenca = ouvido.elemento().await?;
    if !presenca.is("presence", "jabber:client") {
        return Err(format!("esperava presença inicial, veio {presenca:?}"));
    }
    let r1 = ouvido.elemento().await?;
    if !r1.is("r", NS_SM) {
        return Err(format!("esperava <r/> pós-presença, veio {r1:?}"));
    }
    ouvido.escrever("<a xmlns='urn:xmpp:sm:3' h='1'/>").await?;
    // O cliente encerra: fecho ou fim da corrente fecham o roteiro.
    let _ = ouvido.proximo().await;
    Ok(())
}

#[tokio::test]
async fn sessao_completa_com_mecanismos_plus_anunciados() {
    tokio::time::timeout(PRAZO, async {
        let (cliente, servidor) = tokio::io::duplex(65536);
        let tarefa_servidor = tokio::spawn(roteiro_duplex_plus(servidor));
        let (tx_cmd, mut rx_cmd) = mpsc::channel::<ComandoSessao>(16);
        let (tx_ev, mut rx_ev) = mpsc::channel::<EventoSessao>(64);
        let cfg = config(PoliticaTls::PermitirClaro, PoliticaSm::Exigir);
        let tarefa = tokio::spawn(async move {
            let mut sm = MaquinaSm::nova();
            conduzir(
                cliente,
                upgrade_vedado(),
                cfg,
                Duration::from_secs(10),
                None,
                &mut sm,
                &mut rx_cmd,
                &tx_ev,
            )
            .await
        });

        // A sessão fica pronta: o SCRAM completou contra o
        // servidor que anuncia -PLUS (o gs2 `n,,` passou na regra
        // da RFC 5802 §6 e a prova conferiu).
        let mut pronta = None;
        while let Some(ev) = rx_ev.recv().await {
            if let EventoSessao::Pronta(info) = ev {
                pronta = Some(info);
                break;
            }
        }
        let info = pronta.expect("a sessão ficou pronta com -PLUS anunciado");
        assert_eq!(info.jid_completo, JID_COMPLETO);
        assert_eq!(info.sm.expect("sm").previd, "prev-plus");

        tx_cmd
            .send(ComandoSessao::Encerrar)
            .await
            .expect("encerrar");
        tarefa
            .await
            .expect("tarefa da sessão")
            .expect("a sessão encerra limpa");
        tarefa_servidor
            .await
            .expect("tarefa do servidor")
            .expect("roteiro do servidor");
    })
    .await
    .expect("a sessão -PLUS não andou no prazo");
}

// ----------------------------------------------------------------
// Perna 1b: a reconciliação da retomada no conduzir — o que a
// sessão anterior deixou pendente volta como Confirmadas ou
// Falharam, nunca some em silêncio (transporte.md §4).
// ----------------------------------------------------------------

/// O upgrade que nunca pode ser chamado nestas pernas claras.
fn upgrade_vedado() -> impl FnOnce(
    DuplexStream,
) -> std::future::Ready<
    Result<tokio_rustls::client::TlsStream<DuplexStream>, ErroTransporte>,
> {
    |_s: DuplexStream| {
        std::future::ready(Err(ErroTransporte::TlsRecusado {
            detalhe: "upgrade inesperado em bancada clara".to_string(),
        }))
    }
}

/// Fase 1 do roteiro: sessão nova com SM (previd `prev-r`),
/// presença e duas mensagens rastreadas (11 e 12); o ack `h='2'`
/// confirma presença + 11 e deixa a 12 pendente. Aí o servidor
/// espera o sinal de que o cliente processou o ack e some.
async fn roteiro_fase1(
    corrente: DuplexStream,
    mut sinal: tokio::sync::oneshot::Receiver<()>,
) -> Result<(), String> {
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
    ouvido.escrever(&enabled("prev-r")).await?;
    for esperado in ["presence", "r", "message", "r", "message", "r"] {
        let el = ouvido.elemento().await?;
        if el.name() != esperado {
            return Err(format!("esperava <{esperado}>, veio {el:?}"));
        }
    }
    ouvido.escrever("<a xmlns='urn:xmpp:sm:3' h='2'/>").await?;
    let _ = (&mut sinal).await;
    Ok(())
}

/// Roda a fase 1 no cliente e devolve a máquina de SM com a
/// entrega 12 pendente.
async fn fase1_cliente() -> MaquinaSm {
    let (cliente, servidor) = tokio::io::duplex(65536);
    let (tx_sinal, rx_sinal) = tokio::sync::oneshot::channel::<()>();
    let tarefa_servidor = tokio::spawn(roteiro_fase1(servidor, rx_sinal));
    let (tx_cmd, mut rx_cmd) = mpsc::channel::<ComandoSessao>(16);
    let (tx_ev, mut rx_ev) = mpsc::channel::<EventoSessao>(64);
    let tarefa = tokio::spawn(async move {
        let mut sm = MaquinaSm::nova();
        let resultado = conduzir(
            cliente,
            upgrade_vedado(),
            config(PoliticaTls::PermitirClaro, PoliticaSm::Exigir),
            Duration::from_secs(10),
            None,
            &mut sm,
            &mut rx_cmd,
            &tx_ev,
        )
        .await;
        (resultado, sm)
    });
    while let Some(ev) = rx_ev.recv().await {
        if matches!(ev, EventoSessao::Pronta(_)) {
            break;
        }
    }
    for (entrega, id) in [(11_i64, "m11"), (12_i64, "m12")] {
        tx_cmd
            .send(ComandoSessao::Enviar(StanzaDeSaida {
                entrega: Some(entrega),
                elemento: mensagem(id, "ana@outro.example", "oi"),
            }))
            .await
            .expect("comando");
    }
    // Espera o ack da 11 pousar antes de derrubar a conexão: é o
    // que deixa a 12 sozinha na fila.
    while let Some(ev) = rx_ev.recv().await {
        if let EventoSessao::Confirmadas(lista) = ev
            && lista.iter().any(|s| s.entrega == Some(11))
        {
            break;
        }
    }
    let _ = tx_sinal.send(());
    tarefa_servidor
        .await
        .expect("tarefa do servidor")
        .expect("roteiro da fase 1");
    let (resultado, sm) = tarefa.await.expect("tarefa da sessão");
    assert_eq!(
        resultado.expect_err("a queda é erro").codigo(),
        "conexao-encerrada"
    );
    sm
}

#[derive(Clone, Copy, PartialEq)]
enum ModoFase2 {
    /// `<resumed h='3'/>`: a 12 também foi recebida lá.
    ConfirmaTudo,
    /// `<resumed h='2'/>`: a 12 ficou pelo caminho.
    NaoConfirma,
    /// `<failed/>` no resume: bind novo, enable novo.
    Recusa,
}

async fn roteiro_fase2(corrente: DuplexStream, modo: ModoFase2) -> Result<(), String> {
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
    let resume = ouvido.elemento().await?;
    if !resume.is("resume", NS_SM) || resume.attr("previd") != Some("prev-r") {
        return Err(format!("esperava resume da prev-r, veio {resume:?}"));
    }
    match modo {
        ModoFase2::ConfirmaTudo => {
            ouvido
                .escrever("<resumed xmlns='urn:xmpp:sm:3' previd='prev-r' h='3'/>")
                .await?;
        }
        ModoFase2::NaoConfirma => {
            ouvido
                .escrever("<resumed xmlns='urn:xmpp:sm:3' previd='prev-r' h='2'/>")
                .await?;
        }
        ModoFase2::Recusa => {
            ouvido.escrever("<failed xmlns='urn:xmpp:sm:3'/>").await?;
            let iq = ouvido.elemento().await?;
            let id = iq.attr("id").ok_or("bind sem id")?.to_string();
            ouvido.escrever(&resultado_bind(&id)).await?;
            let enable = ouvido.elemento().await?;
            if !enable.is("enable", NS_SM) {
                return Err(format!("esperava enable, veio {enable:?}"));
            }
            ouvido.escrever(&enabled("prev-r2")).await?;
        }
    }
    // A presença inicial da sessão (nova ou retomada) e o <r/>.
    for esperado in ["presence", "r"] {
        let el = ouvido.elemento().await?;
        if el.name() != esperado {
            return Err(format!("esperava <{esperado}>, veio {el:?}"));
        }
    }
    if modo == ModoFase2::ConfirmaTudo {
        // E uma stanza da ana chega: presença dela também é
        // stanza que sobe pro serviço.
        ouvido
            .escrever(
                "<presence from='ana@outro.example/phone'>\
                 <show>away</show></presence>",
            )
            .await?;
    }
    // O cliente encerra: fecho ou fim da corrente fecham o roteiro.
    let _ = ouvido.proximo().await;
    Ok(())
}

/// Roda a fase 2 e devolve os eventos na ordem em que saíram,
/// até a Pronta (e a stanza da ana, no modo ConfirmaTudo).
async fn fase2_cliente(sm: MaquinaSm, modo: ModoFase2) -> Vec<EventoSessao> {
    let (cliente, servidor) = tokio::io::duplex(65536);
    let tarefa_servidor = tokio::spawn(roteiro_fase2(servidor, modo));
    let (tx_cmd, mut rx_cmd) = mpsc::channel::<ComandoSessao>(16);
    let (tx_ev, mut rx_ev) = mpsc::channel::<EventoSessao>(64);
    let tarefa = tokio::spawn(async move {
        let mut sm = sm;
        conduzir(
            cliente,
            upgrade_vedado(),
            config(PoliticaTls::PermitirClaro, PoliticaSm::Exigir),
            Duration::from_secs(10),
            Some(JID_COMPLETO.to_string()),
            &mut sm,
            &mut rx_cmd,
            &tx_ev,
        )
        .await
    });
    let mut eventos = Vec::new();
    while let Some(ev) = rx_ev.recv().await {
        let encerra = matches!(ev, EventoSessao::Pronta(_));
        eventos.push(ev);
        if encerra {
            break;
        }
    }
    if modo == ModoFase2::ConfirmaTudo {
        match rx_ev.recv().await {
            Some(EventoSessao::Stanza(el)) => {
                assert!(
                    el.is("presence", "jabber:client"),
                    "a stanza da ana é a presença dela: {el:?}"
                );
                eventos.push(EventoSessao::Stanza(el));
            }
            outro => panic!("esperava a stanza da ana, veio {outro:?}"),
        }
    }
    tx_cmd
        .send(ComandoSessao::Encerrar)
        .await
        .expect("encerrar");
    tarefa
        .await
        .expect("tarefa da sessão")
        .expect("a sessão encerra limpa");
    tarefa_servidor
        .await
        .expect("tarefa do servidor")
        .expect("roteiro da fase 2");
    eventos
}

#[tokio::test]
async fn retomada_que_confirma_o_resto_emite_confirmadas() {
    tokio::time::timeout(PRAZO, async {
        let sm = fase1_cliente().await;
        let eventos = fase2_cliente(sm, ModoFase2::ConfirmaTudo).await;
        match &eventos[0] {
            EventoSessao::Confirmadas(lista) => {
                assert!(
                    lista.iter().any(|s| s.entrega == Some(12)),
                    "a 12 foi confirmada na retomada: {lista:?}"
                );
            }
            outro => panic!("esperava Confirmadas primeiro, veio {outro:?}"),
        }
        assert!(
            matches!(eventos[1], EventoSessao::Pronta(_)),
            "a Pronta vem depois da reconciliação: {eventos:?}"
        );
    })
    .await
    .expect("a retomada não andou no prazo");
}

#[tokio::test]
async fn retomada_sem_confirmar_emite_falharam() {
    tokio::time::timeout(PRAZO, async {
        let sm = fase1_cliente().await;
        let eventos = fase2_cliente(sm, ModoFase2::NaoConfirma).await;
        match &eventos[0] {
            EventoSessao::Falharam(lista) => {
                assert!(
                    lista.iter().any(|s| s.entrega == Some(12)),
                    "a 12 foi declarada falha na retomada: {lista:?}"
                );
            }
            outro => panic!("esperava Falharam primeiro, veio {outro:?}"),
        }
        assert!(matches!(eventos[1], EventoSessao::Pronta(_)));
    })
    .await
    .expect("a retomada não andou no prazo");
}

#[tokio::test]
async fn retomada_recusada_emite_falharam_na_sessao_nova() {
    tokio::time::timeout(PRAZO, async {
        let sm = fase1_cliente().await;
        let eventos = fase2_cliente(sm, ModoFase2::Recusa).await;
        match &eventos[0] {
            EventoSessao::Falharam(lista) => {
                assert!(
                    lista.iter().any(|s| s.entrega == Some(12)),
                    "a 12 foi declarada falha na sessão nova: {lista:?}"
                );
            }
            outro => panic!("esperava Falharam primeiro, veio {outro:?}"),
        }
        match &eventos[1] {
            EventoSessao::Pronta(info) => {
                assert_eq!(
                    info.sm.as_ref().expect("sm").previd,
                    "prev-r2",
                    "a sessão nova tem previd novo"
                );
            }
            outro => panic!("esperava Pronta depois, veio {outro:?}"),
        }
    })
    .await
    .expect("a retomada recusada não andou no prazo");
}

// ----------------------------------------------------------------
// Perna 2: o serviço inteiro — TCP, STARTTLS com fixture, store
// real, boot, entrega confirmada por ack, queda, retomada,
// retomada recusada e encerramento.
// ----------------------------------------------------------------

fn fixture(nome: &str) -> Vec<u8> {
    let caminho = format!("{}/tests/fixtures/{nome}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&caminho).unwrap_or_else(|e| panic!("fixture {caminho}: {e}"))
}

fn config_tls_cliente() -> Arc<rustls::ClientConfig> {
    let ca = fixture("tls-ca.pem");
    let mut raizes = rustls::RootCertStore::empty();
    for cert in rustls_pemfile::certs(&mut &ca[..]) {
        raizes.add(cert.expect("cert da fixture")).expect("raiz");
    }
    rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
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
        rustls::crypto::aws_lc_rs::default_provider(),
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
            ouvido.escrever("<a xmlns='urn:xmpp:sm:3' h='1'/>").await?;
            let msg = ouvido.elemento().await?;
            if !msg.is("message", "jabber:client") {
                return Err(format!("esperava a mensagem, veio {msg:?}"));
            }
            let _r2 = ouvido.elemento().await?;
            ouvido.escrever("<a xmlns='urn:xmpp:sm:3' h='2'/>").await?;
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

async fn esperar_conectado(rx: &mut mpsc::Receiver<EventoTransporte>, retomada: bool) {
    match rx.recv().await.expect("canal de eventos aberto") {
        EventoTransporte::Conectado {
            jid_completo,
            retomada: r,
        } => {
            assert_eq!(jid_completo, JID_COMPLETO);
            assert_eq!(r, retomada, "retomada esperada: {retomada}");
        }
        outro => panic!("esperava Conectado, veio {outro:?}"),
    }
}

async fn esperar_desconectado(rx: &mut mpsc::Receiver<EventoTransporte>) {
    // Desde o sereno#19 a queda chega primeiro como
    // TentativaFalhou, com a causa nomeada (aqui: o servidor
    // some no fim do roteiro, então `conexao-encerrada`), e só
    // depois como Desconectado.
    match rx.recv().await.expect("canal de eventos aberto") {
        EventoTransporte::TentativaFalhou { erro } => {
            assert_eq!(erro.codigo(), "conexao-encerrada", "veio {erro:?}");
        }
        outro => panic!("esperava TentativaFalhou, veio {outro:?}"),
    }
    match rx.recv().await.expect("canal de eventos aberto") {
        EventoTransporte::Desconectado => {}
        outro => panic!("esperava Desconectado, veio {outro:?}"),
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
        let caminho = comum::caminho_store("transporte-servico");
        let (mut store, conta) = comum::abrir_com_conta(&caminho);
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
        let (transporte, relatorio) = iniciar(config, store, tx_ev).expect("iniciar o serviço");
        assert_eq!(relatorio.saidas_falhadas, vec![id_velha]);
        assert!(
            format!("{transporte:?}").contains("Transporte"),
            "o Debug do cabo se identifica sem expor o canal"
        );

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
        match rx_ev.recv().await.expect("canal aberto") {
            EventoTransporte::EntregaConfirmada { id: confirmado } => {
                assert_eq!(confirmado, id);
            }
            outro => panic!("esperava EntregaConfirmada, veio {outro:?}"),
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

        // O rastro no store: a mensagem viveu o ciclo inteiro
        // (enfileirada → entregue → confirmada) com carimbos de
        // verdade, no formato ISO-8601 UTC do store — e a saída
        // herdada segue marcada como falha do boot.
        let store2 = sereno::store::Store::abrir(&caminho)
            .expect("reabrir o store depois do serviço encerrar");
        let entrega = store2
            .entrega(id)
            .expect("ler a entrega")
            .expect("a entrega existe");
        assert_eq!(
            entrega.estado,
            sereno::store::tipos::EstadoEntrega::Confirmada
        );
        for carimbo in [
            entrega.entregue_em.as_deref(),
            entrega.confirmada_em.as_deref(),
        ] {
            let carimbo = carimbo.expect("o marco tem carimbo");
            assert_eq!(
                carimbo.len(),
                20,
                "carimbo ISO-8601 UTC de 20 caracteres: {carimbo}"
            );
            assert!(
                carimbo.ends_with('Z') && carimbo.as_bytes()[10] == b'T',
                "carimbo ISO-8601 UTC: {carimbo}"
            );
        }
        let velha = store2
            .entrega(id_velha)
            .expect("ler a entrega velha")
            .expect("a entrega velha existe");
        assert_eq!(velha.estado, sereno::store::tipos::EstadoEntrega::Falha);
    })
    .await
    .expect("o serviço não andou no prazo");
}

/// A configuração TLS de um cliente que não valida o
/// certificado da fixture: nenhuma raiz — o handshake é abortado
/// por ele, como o de um servidor com cadeia desconhecida.
fn config_tls_sem_raizes() -> Arc<rustls::ClientConfig> {
    rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("versões")
    .with_root_certificates(rustls::RootCertStore::empty())
    .with_no_client_auth()
    .into()
}

/// O roteiro do certificado não validável: abertura, features
/// com STARTTLS, proceed — e o handshake que o cliente aborta.
/// Aceita quantas tentativas o laço do serviço fizer.
async fn roteiro_certificado_recusado(
    listener: tokio::net::TcpListener,
    aceitador: tokio_rustls::TlsAcceptor,
) {
    loop {
        let Ok((tcp, _)) = listener.accept().await else {
            return;
        };
        let aceitador = aceitador.clone();
        tokio::spawn(async move {
            let mut ouvido = Ouvido::novo(tcp);
            if ouvido.abertura().await.is_err() {
                return;
            }
            if ouvido
                .escrever(&format!("{ABERTURA}{FEATURES_TLS}"))
                .await
                .is_err()
            {
                return;
            }
            let _ = ouvido.elemento().await; // o <starttls/>
            if ouvido.escrever(PROCEED).await.is_err() {
                return;
            }
            let Ouvido {
                corrente: tcp,
                leitor: _,
                fila: _,
            } = ouvido;
            // O cliente aborta o handshake: o accept morre aqui,
            // e é o cliente quem tem que dizer isso — nomeado.
            let _ = aceitador.accept(tcp).await;
        });
    }
}

#[tokio::test]
async fn falha_de_negociacao_emerge_nomeada_no_servico() {
    tokio::time::timeout(PRAZO, async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let porta = listener.local_addr().expect("addr").port();
        let tarefa_servidor = tokio::spawn(roteiro_certificado_recusado(listener, aceitador_tls()));

        let (store, _conta) = comum::store_com_conta("transporte-falha-nomeada");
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
            config_tls: Some(config_tls_sem_raizes()),
            backoff_inicial: Duration::from_millis(10),
            backoff_maximo: Duration::from_millis(40),
            prazo_negociacao: Duration::from_secs(10),
        };
        let (tx_ev, mut rx_ev) = mpsc::channel::<EventoTransporte>(64);
        let inicio = std::time::Instant::now();
        let (_transporte, _relatorio) = iniciar(config, store, tx_ev).expect("iniciar o serviço");

        // O desfecho da tentativa chega como evento, com o erro
        // nomeado — na hora, não quando um prazo de prontidão
        // esgotar na mão do chamador (sereno#19).
        match rx_ev.recv().await.expect("canal de eventos aberto") {
            EventoTransporte::TentativaFalhou { erro } => {
                assert_eq!(erro.codigo(), "tls-recusado", "veio {erro:?}");
                assert!(
                    inicio.elapsed() < Duration::from_secs(5),
                    "o erro emergiu na hora ({:?}), não no prazo de negociação",
                    inicio.elapsed()
                );
            }
            outro => panic!("esperava TentativaFalhou, veio {outro:?}"),
        }
        tarefa_servidor.abort();
    })
    .await
    .expect("a falha nomeada não emergiu no prazo");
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
