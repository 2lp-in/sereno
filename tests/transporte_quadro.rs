//! O framing de stream (transporte.md §2): bytes em pedaços
//! arbitrários viram abertura, elementos completos e fecho.

#[path = "comum_transporte/mod.rs"]
mod comum;

use comum::*;
use sereno::transporte::quadro::{
    EventoQuadro, LeitorDeQuadros, fecho_stream, serializar,
};

fn alimentar_tudo(leitor: &mut LeitorDeQuadros, xml: &str) -> Vec<EventoQuadro> {
    leitor.alimentar(xml.as_bytes()).expect("alimentar")
}

#[test]
fn abertura_e_elemento_no_mesmo_pedaco() {
    let mut leitor = LeitorDeQuadros::novo();
    let eventos = alimentar_tudo(
        &mut leitor,
        &format!("{ABERTURA}<presence/>"),
    );
    assert_eq!(eventos.len(), 2);
    match &eventos[0] {
        EventoQuadro::AberturaStream { de, id, .. } => {
            assert_eq!(de.as_deref(), Some("exemplo.org"));
            assert_eq!(id.as_deref(), Some("stream-1"));
        }
        outro => panic!("esperava abertura, veio {outro:?}"),
    }
    match &eventos[1] {
        EventoQuadro::Elemento(el) => {
            assert!(el.is("presence", "jabber:client"), "veio {el:?}");
        }
        outro => panic!("esperava elemento, veio {outro:?}"),
    }
}

#[test]
fn elemento_cortado_em_pedacos() {
    let mut leitor = LeitorDeQuadros::novo();
    let xml = format!(
        "{ABERTURA}<message to='ana@outro.example' type='chat'>\
         <body>oi, tudo bem?</body></message>"
    );
    let mut eventos = Vec::new();
    for pedaco in xml.as_bytes().chunks(7) {
        eventos.extend(leitor.alimentar(pedaco).expect("alimentar pedaço"));
    }
    assert_eq!(eventos.len(), 2);
    match &eventos[1] {
        EventoQuadro::Elemento(el) => {
            assert!(el.is("message", "jabber:client"));
            assert_eq!(el.attr("to"), Some("ana@outro.example"));
            let corpo = el.get_child("body", "jabber:client").expect("body");
            assert_eq!(corpo.text(), "oi, tudo bem?");
        }
        outro => panic!("esperava elemento, veio {outro:?}"),
    }
}

#[test]
fn dois_elementos_num_pedaco() {
    let mut leitor = LeitorDeQuadros::novo();
    let eventos = alimentar_tudo(
        &mut leitor,
        &format!("{ABERTURA}<presence/><message type='chat'><body>x</body></message>"),
    );
    assert_eq!(eventos.len(), 3);
    assert!(matches!(&eventos[1], EventoQuadro::Elemento(el) if el.is("presence", "jabber:client")));
    assert!(matches!(&eventos[2], EventoQuadro::Elemento(el) if el.is("message", "jabber:client")));
}

#[test]
fn texto_entre_stanzas_e_ignorado() {
    let mut leitor = LeitorDeQuadros::novo();
    let eventos = alimentar_tudo(
        &mut leitor,
        &format!("{ABERTURA}\n  <presence/>\n "),
    );
    assert_eq!(eventos.len(), 2, "whitespace não é evento: {eventos:?}");
}

#[test]
fn fecho_de_stream() {
    let mut leitor = LeitorDeQuadros::novo();
    let eventos = alimentar_tudo(
        &mut leitor,
        &format!("{ABERTURA}<presence/></stream:stream>"),
    );
    assert_eq!(eventos.len(), 3);
    assert!(matches!(eventos[2], EventoQuadro::FechoStream));
    assert_eq!(fecho_stream(), "</stream:stream>");
}

#[test]
fn nonza_de_sm_vira_elemento() {
    let mut leitor = LeitorDeQuadros::novo();
    let eventos = alimentar_tudo(
        &mut leitor,
        &format!("{ABERTURA}<a xmlns='urn:xmpp:sm:3' h='7'/>"),
    );
    match &eventos[1] {
        EventoQuadro::Elemento(el) => {
            assert!(el.is("a", "urn:xmpp:sm:3"));
            assert_eq!(el.attr("h"), Some("7"));
        }
        outro => panic!("esperava elemento, veio {outro:?}"),
    }
}

#[test]
fn raiz_chamada_stream_em_namespace_errado_e_recusada() {
    // Nome E namespace fazem a raiz: um <stream> qualquer (aqui,
    // no namespace de cliente) não abre stream XMPP.
    let mut leitor = LeitorDeQuadros::novo();
    let erro = leitor
        .alimentar(b"<stream xmlns='jabber:client' from='exemplo.org'>")
        .unwrap_err();
    assert_eq!(erro.codigo(), "stanza-invalida", "veio {erro:?}");

    // E um elemento de outro nome no namespace de streams,
    // idem.
    let mut leitor = LeitorDeQuadros::novo();
    let erro = leitor
        .alimentar(
            b"<features xmlns='http://etherx.jabber.org/streams'>",
        )
        .unwrap_err();
    assert_eq!(erro.codigo(), "stanza-invalida", "veio {erro:?}");
}

#[test]
fn xml_malformado_e_erro_nomeado() {
    let mut leitor = LeitorDeQuadros::novo();
    let erro = leitor
        .alimentar(b"<stream:stream xmlns:stream='http://etherx.jabber.org/streams'><descombinado></stream:stream>")
        .unwrap_err();
    assert_eq!(erro.codigo(), "xml-invalido", "veio {erro:?}");
}

#[test]
fn reiniciar_permite_segunda_abertura() {
    let mut leitor = LeitorDeQuadros::novo();
    let _ = alimentar_tudo(&mut leitor, &format!("{ABERTURA}<presence/>"));
    leitor.reiniciar();
    let eventos = alimentar_tudo(&mut leitor, &format!("{ABERTURA}<presence/>"));
    assert_eq!(eventos.len(), 2);
    assert!(matches!(eventos[0], EventoQuadro::AberturaStream { .. }));
}

#[test]
fn serializar_e_relido_igual() {
    let mut leitor = LeitorDeQuadros::novo();
    let _ = alimentar_tudo(&mut leitor, ABERTURA);
    let eventos = alimentar_tudo(
        &mut leitor,
        "<message to='ana@outro.example' type='chat'><body>olá</body></message>",
    );
    let original = match &eventos[0] {
        EventoQuadro::Elemento(el) => el.clone(),
        outro => panic!("esperava elemento, veio {outro:?}"),
    };
    let bytes = serializar(&original).expect("serializar");
    let texto = String::from_utf8(bytes).expect("utf8");
    assert!(texto.contains("olá"), "serialização perdeu o texto: {texto}");
    let mut leitor2 = LeitorDeQuadros::novo();
    let _ = alimentar_tudo(&mut leitor2, ABERTURA);
    let relidos = alimentar_tudo(&mut leitor2, &texto);
    match &relidos[0] {
        EventoQuadro::Elemento(el) => assert_eq!(*el, original),
        outro => panic!("esperava elemento, veio {outro:?}"),
    }
}
