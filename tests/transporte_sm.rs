//! A máquina de stream management (transporte.md §4,
//! referencia-protocolo.md §3): contadores, ack, retomada e o
//! destino nomeado das não-confirmadas.

use minidom::Element;
use sereno::transporte::sm::{MaquinaSm, NS_SM, StanzaRastreada};

fn mensagem(id: &str) -> Element {
    Element::builder("message", "jabber:client")
        .attr(rxml::xml_ncname!("id").to_owned(), id)
        .build()
}

fn rastreada(entrega: Option<i64>, id: &str) -> StanzaRastreada {
    StanzaRastreada {
        entrega,
        elemento: mensagem(id),
    }
}

fn maquina_ativa() -> MaquinaSm {
    let mut sm = MaquinaSm::nova();
    sm.ao_habilitar("previd-1".to_string(), Some(300));
    sm
}

#[test]
fn habilitar_ativa_e_guarda_o_previd() {
    let sm = maquina_ativa();
    assert!(sm.ativa());
    assert_eq!(sm.previd(), Some("previd-1"));
    assert_eq!(sm.max_retomada(), Some(300));
    assert_eq!(sm.h_recebidas(), 0);
    assert_eq!(sm.nao_confirmadas(), 0);
}

#[test]
fn ack_move_o_prefixo_da_fila() {
    let mut sm = maquina_ativa();
    sm.registrar_envio(rastreada(Some(1), "a"));
    sm.registrar_envio(rastreada(Some(2), "b"));
    sm.registrar_envio(rastreada(None, "c"));
    let confirmadas = sm.processar_ack(2).expect("ack 2");
    let ids: Vec<Option<i64>> = confirmadas.iter().map(|s| s.entrega).collect();
    assert_eq!(ids, vec![Some(1), Some(2)]);
    assert_eq!(sm.nao_confirmadas(), 1);
    let resto = sm.processar_ack(3).expect("ack 3");
    assert_eq!(resto.len(), 1);
    assert_eq!(sm.nao_confirmadas(), 0);
}

#[test]
fn ack_repetido_nao_confirma_de_novo() {
    let mut sm = maquina_ativa();
    sm.registrar_envio(rastreada(Some(1), "a"));
    let _ = sm.processar_ack(1).expect("ack 1");
    let de_novo = sm.processar_ack(1).expect("ack 1 repetido");
    assert!(de_novo.is_empty());
}

#[test]
fn ack_alem_do_enviado_e_erro_nomeado() {
    let mut sm = maquina_ativa();
    sm.registrar_envio(rastreada(Some(1), "a"));
    let erro = sm.processar_ack(2).unwrap_err();
    assert_eq!(erro.codigo(), "ack-alem-do-enviado", "veio {erro:?}");
    assert_eq!(sm.nao_confirmadas(), 1, "a fila não se moveu");
}

#[test]
fn h_recebidas_devolve_a_contagem() {
    // É o `h` que a casca põe no <resume/>: devolver a contagem
    // de verdade, não uma constante.
    let mut sm = maquina_ativa();
    assert_eq!(sm.h_recebidas(), 0);
    sm.registrar_recebimento();
    sm.registrar_recebimento();
    sm.registrar_recebimento();
    assert_eq!(sm.h_recebidas(), 3);
}

#[test]
fn ack_sem_sessao_ativa_e_erro_nomeado() {
    let mut sm = MaquinaSm::nova();
    let erro = sm.processar_ack(1).unwrap_err();
    assert_eq!(erro.codigo(), "stanza-invalida", "veio {erro:?}");
}

#[test]
fn recebidas_avancam_o_h_do_ack() {
    let mut sm = maquina_ativa();
    sm.registrar_recebimento();
    sm.registrar_recebimento();
    sm.registrar_recebimento();
    let ack = sm.elemento_ack().expect("ack");
    assert!(ack.is("a", NS_SM));
    assert_eq!(ack.attr("h"), Some("3"));
}

#[test]
fn resume_carrega_previd_e_h() {
    let mut sm = maquina_ativa();
    sm.registrar_recebimento();
    sm.registrar_recebimento();
    let resume = sm
        .elemento_resume()
        .expect("resume")
        .expect("há previd");
    assert!(resume.is("resume", NS_SM));
    assert_eq!(resume.attr("previd"), Some("previd-1"));
    assert_eq!(resume.attr("h"), Some("2"));
}

#[test]
fn sem_previd_nao_ha_resume() {
    let sm = MaquinaSm::nova();
    assert!(sm.elemento_resume().expect("consulta").is_none());
}

#[test]
fn retomada_confirma_prefixo_e_devolve_restantes() {
    let mut sm = maquina_ativa();
    sm.registrar_envio(rastreada(Some(1), "a"));
    sm.registrar_envio(rastreada(Some(2), "b"));
    sm.registrar_envio(rastreada(Some(3), "c"));
    let retomada = sm.ao_retomar(2).expect("retomar");
    let confirmadas: Vec<Option<i64>> =
        retomada.confirmadas.iter().map(|s| s.entrega).collect();
    let restantes: Vec<Option<i64>> =
        retomada.restantes.iter().map(|s| s.entrega).collect();
    assert_eq!(confirmadas, vec![Some(1), Some(2)]);
    assert_eq!(restantes, vec![Some(3)]);
    assert_eq!(sm.nao_confirmadas(), 0);
    assert!(sm.ativa(), "a sessão continua depois da retomada");
    assert_eq!(sm.previd(), Some("previd-1"));
}

#[test]
fn encerrar_sessao_devolve_restantes_e_apaga_previd() {
    let mut sm = maquina_ativa();
    sm.registrar_envio(rastreada(Some(9), "a"));
    let restantes = sm.encerrar_sessao().expect("encerrar");
    assert_eq!(restantes.len(), 1);
    assert_eq!(restantes[0].entrega, Some(9));
    assert!(!sm.ativa());
    assert_eq!(sm.previd(), None);
    assert!(sm.elemento_resume().expect("consulta").is_none());
}
