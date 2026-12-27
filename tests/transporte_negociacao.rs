//! A máquina de negociação (transporte.md §3): roteiros de
//! elementos entram, ações saem — incluindo a troca SCRAM de
//! verdade contra o mecanismo servidor da crate `sasl`.

#[path = "comum_transporte/mod.rs"]
mod comum;

use comum::*;
use sereno::transporte::negociacao::{
    Acao, Negociacao, PoliticaSm, PoliticaTls,
};
use sereno::transporte::quadro::{EventoQuadro, LeitorDeQuadros};

struct Palco {
    neg: Negociacao,
    leitor: LeitorDeQuadros,
}

impl Palco {
    fn novo(politica_tls: PoliticaTls, politica_sm: PoliticaSm) -> Self {
        Palco::com_retomada(politica_tls, politica_sm, None)
    }

    fn com_retomada(
        politica_tls: PoliticaTls,
        politica_sm: PoliticaSm,
        retomada: Option<(String, u32)>,
    ) -> Self {
        let retomada =
            retomada.map(|(previd, h)| (previd, h, JID_COMPLETO.to_string()));
        Palco {
            neg: Negociacao::nova(config(politica_tls, politica_sm), retomada),
            leitor: LeitorDeQuadros::novo(),
        }
    }

    /// Alimenta o XML do "servidor" e devolve todas as ações.
    fn alimentar(&mut self, xml: &str) -> Vec<Acao> {
        let eventos = self.leitor.alimentar(xml.as_bytes()).expect("quadro");
        let mut acoes = Vec::new();
        for evento in eventos {
            acoes.extend(self.neg.ao_evento(&evento).expect("negociação"));
        }
        acoes
    }

    fn alimentar_erro(&mut self, xml: &str) -> sereno::transporte::ErroTransporte {
        let eventos = self.leitor.alimentar(xml.as_bytes()).expect("quadro");
        let mut ultimo = None;
        for evento in eventos {
            match self.neg.ao_evento(&evento) {
                Ok(_) => {}
                Err(e) => ultimo = Some(e),
            }
        }
        ultimo.expect("esperava erro da negociação")
    }

    /// O upgrade aconteceu: stream recomeça dos dois lados.
    fn tls_estabelecido(&mut self) -> Vec<Acao> {
        self.leitor.reiniciar();
        self.neg.ao_tls_estabelecido().expect("pós-TLS")
    }

    /// Depois de um stream restart nosso, o leitor também recomeça.
    fn reiniciar_leitor(&mut self) {
        self.leitor.reiniciar();
    }
}

fn unico_envio(acoes: Vec<Acao>) -> minidom::Element {
    let mut envios: Vec<minidom::Element> = acoes
        .into_iter()
        .filter_map(|a| match a {
            Acao::Enviar(el) => Some(el),
            _ => None,
        })
        .collect();
    assert_eq!(envios.len(), 1, "esperava exatamente um envio");
    envios.remove(0)
}

fn tem_abertura(acoes: &[Acao]) -> bool {
    acoes.iter().any(|a| matches!(a, Acao::EnviarAbertura))
}

fn pronta(acoes: Vec<Acao>) -> sereno::transporte::InfoSessao {
    acoes
        .into_iter()
        .find_map(|a| match a {
            Acao::Pronta(info) => Some(info),
            _ => None,
        })
        .expect("esperava SessaoPronta")
}

/// Roda a perna SASL inteira contra o servidor SCRAM de bancada,
/// a partir das features de mecanismos já alimentadas.
fn perna_sasl(palco: &mut Palco, acoes_features: Vec<Acao>) {
    let auth = unico_envio(acoes_features);
    assert!(auth.is("auth", "urn:ietf:params:xml:ns:xmpp-sasl"));
    assert_eq!(auth.attr("mechanism"), Some("SCRAM-SHA-1"));
    let mut servidor = ServidorScram::novo();
    let desafio = servidor.desafio(&desb64(&auth.text()));
    let acoes = palco.alimentar(&format!(
        "<challenge xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>{}</challenge>",
        b64(&desafio)
    ));
    let resposta = unico_envio(acoes);
    assert!(resposta.is("response", "urn:ietf:params:xml:ns:xmpp-sasl"));
    let sucesso = servidor.sucesso(&desb64(&resposta.text()));
    let acoes = palco.alimentar(&format!(
        "<success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>{}</success>",
        b64(&sucesso)
    ));
    assert!(tem_abertura(&acoes), "pós-SASL o stream recomeça: {acoes:?}");
    palco.reiniciar_leitor();
}

/// Sobe até o SASL concluído (sem TLS: política claro declarado),
/// pronto pras features de bind.
fn ate_pos_sasl() -> Palco {
    let mut palco = Palco::novo(PoliticaTls::PermitirClaro, PoliticaSm::Exigir);
    let acoes = palco.neg.iniciar().expect("iniciar");
    assert!(tem_abertura(&acoes));
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(FEATURES_SASL);
    perna_sasl(&mut palco, acoes);
    let _ = palco.alimentar(ABERTURA);
    palco
}

#[test]
fn fluxo_completo_com_tls() {
    let mut palco = Palco::novo(PoliticaTls::Exigir, PoliticaSm::Exigir);
    let acoes = palco.neg.iniciar().expect("iniciar");
    assert!(tem_abertura(&acoes));
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(FEATURES_TLS);
    let starttls = unico_envio(acoes);
    assert!(starttls.is("starttls", "urn:ietf:params:xml:ns:xmpp-tls"));
    let acoes = palco.alimentar(PROCEED);
    assert!(
        acoes.iter().any(|a| matches!(a, Acao::IniciarTls)),
        "proceed pede o upgrade: {acoes:?}"
    );
    let acoes = palco.tls_estabelecido();
    assert!(tem_abertura(&acoes));
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(FEATURES_SASL);
    perna_sasl(&mut palco, acoes);
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(FEATURES_BIND_SM);
    let iq = unico_envio(acoes);
    assert!(iq.is("iq", "jabber:client"));
    assert_eq!(iq.attr("type"), Some("set"));
    let bind = iq
        .get_child("bind", "urn:ietf:params:xml:ns:xmpp-bind")
        .expect("bind");
    assert_eq!(
        bind.get_child("resource", "urn:ietf:params:xml:ns:xmpp-bind")
            .expect("resource")
            .text(),
        RECURSO
    );
    let id = iq.attr("id").expect("id do bind").to_string();
    let acoes = palco.alimentar(&resultado_bind(&id));
    let enable = unico_envio(acoes);
    assert!(enable.is("enable", "urn:xmpp:sm:3"));
    assert_eq!(enable.attr("resume"), Some("true"));
    let acoes = palco.alimentar(&enabled("sm-1"));
    let info = pronta(acoes);
    assert_eq!(info.jid_completo, JID_COMPLETO);
    assert!(info.tls);
    assert_eq!(info.retomada_h, None);
    let sm = info.sm.expect("sm ativo");
    assert_eq!(sm.previd, "sm-1");
    assert_eq!(sm.max_retomada, Some(300));
}

#[test]
fn tls_nao_oferecido_com_politica_exigir_e_erro() {
    let mut palco = Palco::novo(PoliticaTls::Exigir, PoliticaSm::Exigir);
    let _ = palco.neg.iniciar().expect("iniciar");
    let _ = palco.alimentar(ABERTURA);
    let erro = palco.alimentar_erro(FEATURES_SASL);
    assert_eq!(erro.codigo(), "tls-nao-oferecido", "veio {erro:?}");
}

#[test]
fn claro_declarado_vai_direto_pro_sasl() {
    let mut palco = Palco::novo(PoliticaTls::PermitirClaro, PoliticaSm::Exigir);
    let _ = palco.neg.iniciar().expect("iniciar");
    let _ = palco.alimentar(ABERTURA);
    // Mesmo com STARTTLS oferecido, a política declarada é claro:
    // nenhum starttls sai.
    let acoes = palco.alimentar(FEATURES_TLS);
    let auth = unico_envio(acoes);
    assert!(auth.is("auth", "urn:ietf:params:xml:ns:xmpp-sasl"));
}

#[test]
fn sasl_recusado_nomeia_a_condicao() {
    let mut palco = Palco::novo(PoliticaTls::PermitirClaro, PoliticaSm::Exigir);
    let _ = palco.neg.iniciar().expect("iniciar");
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(FEATURES_SASL);
    let _auth = unico_envio(acoes);
    let erro = palco.alimentar_erro(
        "<failure xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>\
         <not-authorized/></failure>",
    );
    assert_eq!(erro.codigo(), "sasl-recusado", "veio {erro:?}");
    match erro {
        sereno::transporte::ErroTransporte::SaslRecusado { condicao } => {
            assert_eq!(condicao, "not-authorized");
        }
        outro => panic!("variante errada: {outro:?}"),
    }
}

#[test]
fn so_plain_e_sem_mecanismo_aceitavel() {
    let mut palco = Palco::novo(PoliticaTls::PermitirClaro, PoliticaSm::Exigir);
    let _ = palco.neg.iniciar().expect("iniciar");
    let _ = palco.alimentar(ABERTURA);
    let erro = palco.alimentar_erro(
        "<stream:features><mechanisms \
         xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>\
         <mechanism>PLAIN</mechanism></mechanisms></stream:features>",
    );
    assert_eq!(erro.codigo(), "sasl-sem-mecanismo-aceitavel", "veio {erro:?}");
}

#[test]
fn scram_sha_256_e_o_preferido() {
    let mut palco = Palco::novo(PoliticaTls::PermitirClaro, PoliticaSm::Exigir);
    let _ = palco.neg.iniciar().expect("iniciar");
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(
        "<stream:features><mechanisms \
         xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>\
         <mechanism>SCRAM-SHA-1</mechanism>\
         <mechanism>SCRAM-SHA-256</mechanism></mechanisms></stream:features>",
    );
    let auth = unico_envio(acoes);
    assert_eq!(auth.attr("mechanism"), Some("SCRAM-SHA-256"));
}

#[test]
fn sucesso_com_assinatura_errada_e_divergente() {
    let mut palco = Palco::novo(PoliticaTls::PermitirClaro, PoliticaSm::Exigir);
    let _ = palco.neg.iniciar().expect("iniciar");
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(FEATURES_SASL);
    let auth = unico_envio(acoes);
    let mut servidor = ServidorScram::novo();
    let desafio = servidor.desafio(&desb64(&auth.text()));
    let acoes = palco.alimentar(&format!(
        "<challenge xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>{}</challenge>",
        b64(&desafio)
    ));
    let _resposta = unico_envio(acoes);
    let erro = palco.alimentar_erro(
        "<success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>\
         dj1BQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=</success>",
    );
    assert_eq!(erro.codigo(), "sasl-divergente", "veio {erro:?}");
}

#[test]
fn bind_recusado_nomeia_a_condicao() {
    let mut palco = ate_pos_sasl();
    let acoes = palco.alimentar(FEATURES_BIND_SM);
    let iq = unico_envio(acoes);
    let id = iq.attr("id").expect("id").to_string();
    let erro = palco.alimentar_erro(&format!(
        "<iq type='error' id='{id}'>\
         <error type='cancel'>\
         <conflict xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/>\
         </error></iq>"
    ));
    assert_eq!(erro.codigo(), "bind-recusado", "veio {erro:?}");
    match erro {
        sereno::transporte::ErroTransporte::BindRecusado { condicao } => {
            assert_eq!(condicao, "conflict");
        }
        outro => panic!("variante errada: {outro:?}"),
    }
}

#[test]
fn sm_nao_oferecido_com_politica_exigir_e_erro() {
    let mut palco = ate_pos_sasl();
    let acoes = palco.alimentar(FEATURES_BIND);
    let iq = unico_envio(acoes);
    let id = iq.attr("id").expect("id").to_string();
    let erro = palco.alimentar_erro(&resultado_bind(&id));
    assert_eq!(erro.codigo(), "sm-nao-oferecido", "veio {erro:?}");
}

#[test]
fn sm_ausente_permitido_fecha_sem_sm() {
    let mut palco = Palco::novo(PoliticaTls::PermitirClaro, PoliticaSm::PermitirAusencia);
    let acoes = palco.neg.iniciar().expect("iniciar");
    assert!(tem_abertura(&acoes));
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(FEATURES_SASL);
    perna_sasl(&mut palco, acoes);
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(FEATURES_BIND);
    let iq = unico_envio(acoes);
    let id = iq.attr("id").expect("id").to_string();
    let acoes = palco.alimentar(&resultado_bind(&id));
    let info = pronta(acoes);
    assert_eq!(info.jid_completo, JID_COMPLETO);
    assert!(info.sm.is_none());
}

#[test]
fn enable_recusado_e_erro_nomeado() {
    let mut palco = ate_pos_sasl();
    let acoes = palco.alimentar(FEATURES_BIND_SM);
    let iq = unico_envio(acoes);
    let id = iq.attr("id").expect("id").to_string();
    let acoes = palco.alimentar(&resultado_bind(&id));
    let _enable = unico_envio(acoes);
    let erro = palco.alimentar_erro("<failed xmlns='urn:xmpp:sm:3'/>");
    assert_eq!(erro.codigo(), "sm-recusado", "veio {erro:?}");
}

#[test]
fn retomada_aceita_pula_o_bind() {
    let mut palco = Palco::com_retomada(
        PoliticaTls::PermitirClaro,
        PoliticaSm::Exigir,
        Some(("previd-1".to_string(), 5)),
    );
    let _ = palco.neg.iniciar().expect("iniciar");
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(FEATURES_SASL);
    perna_sasl(&mut palco, acoes);
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(FEATURES_BIND_SM);
    let resume = unico_envio(acoes);
    assert!(resume.is("resume", "urn:xmpp:sm:3"), "veio {resume:?}");
    assert_eq!(resume.attr("previd"), Some("previd-1"));
    assert_eq!(resume.attr("h"), Some("5"));
    let acoes = palco.alimentar(
        "<resumed xmlns='urn:xmpp:sm:3' previd='previd-1' h='2'/>",
    );
    let info = pronta(acoes);
    assert_eq!(info.retomada_h, Some(2));
    assert_eq!(info.sm.expect("sm").previd, "previd-1");
    assert_eq!(info.jid_completo, JID_COMPLETO);
}

#[test]
fn retomada_recusada_cai_pro_bind_na_mesma_conexao() {
    let mut palco = Palco::com_retomada(
        PoliticaTls::PermitirClaro,
        PoliticaSm::Exigir,
        Some(("previd-1".to_string(), 5)),
    );
    let _ = palco.neg.iniciar().expect("iniciar");
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(FEATURES_SASL);
    perna_sasl(&mut palco, acoes);
    let _ = palco.alimentar(ABERTURA);
    let acoes = palco.alimentar(FEATURES_BIND_SM);
    let _resume = unico_envio(acoes);
    let acoes = palco.alimentar(
        "<failed xmlns='urn:xmpp:sm:3'>\
         <item-not-found xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/></failed>",
    );
    let iq = unico_envio(acoes);
    assert!(iq.is("iq", "jabber:client"), "caiu pro bind: {iq:?}");
    let id = iq.attr("id").expect("id").to_string();
    let acoes = palco.alimentar(&resultado_bind(&id));
    let _enable = unico_envio(acoes);
    let acoes = palco.alimentar(&enabled("sm-2"));
    let info = pronta(acoes);
    assert_eq!(info.retomada_h, None);
    assert_eq!(info.sm.expect("sm").previd, "sm-2");
}

#[test]
fn evento_fora_de_hora_e_stanza_invalida() {
    let mut palco = Palco::novo(PoliticaTls::Exigir, PoliticaSm::Exigir);
    let _ = palco.neg.iniciar().expect("iniciar");
    // Uma stanza dentro do stream, antes das features, não faz
    // sentido nesta fase.
    let _ = palco.alimentar(
        "<stream:stream xmlns='jabber:client' xmlns:stream='http://etherx.jabber.org/streams' from='exemplo.org' id='s0' version='1.0'>",
    );
    let eventos = palco
        .leitor
        .alimentar(b"<presence/>")
        .expect("quadro");
    assert!(matches!(eventos[0], EventoQuadro::Elemento(_)));
    let erro = palco.neg.ao_evento(&eventos[0]).unwrap_err();
    assert_eq!(erro.codigo(), "stanza-invalida", "veio {erro:?}");
}
