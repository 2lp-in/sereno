//! As operações da fronteira do store, feature por feature:
//! identidade e prekeys, nascimento transacional de sessão,
//! dispositivos, entrega, eventos, sessões de cliente, confiança,
//! leitura e faxina.

#[path = "comum/mod.rs"]
mod comum;

use comum::*;
use sereno::store::tipos::*;
use sereno::store::{ErroStore, NovaEntrega, NovaSessaoCliente, NovoEventoDecifragem, Store};

const CONTATO: &str = "contato@exemplo.org";

fn nascimento(conta: i64, spk_id: i64, prekey_id: Option<i64>) -> NascimentoSessao {
    NascimentoSessao {
        conta_id: conta,
        jid_remoto: CONTATO.to_string(),
        device_remoto_id: 98765,
        perfil: Perfil::Legado,
        spk_id,
        prekey_id,
        estado: b"estado-inicial".to_vec(),
        formato_versao: 1,
        agora: T1.to_string(),
    }
}

// -- contas e identidade -------------------------------------------

#[test]
fn conta_duplicada_e_recusada() {
    let (mut store, _) = store_com_conta("conta-dup");
    let erro = store.criar_conta("dona@exemplo.org", None, T0).unwrap_err();
    assert!(
        matches!(erro, ErroStore::ContaDuplicada { .. }),
        "veio {erro:?}"
    );
}

#[test]
fn identidade_e_singleton() {
    let (mut store, conta) = store_com_conta("singleton");
    store
        .registrar_identidade(&identidade(conta, Perfil::Legado))
        .unwrap();
    let erro = store
        .registrar_identidade(&identidade(conta, Perfil::Omemo2))
        .unwrap_err();
    assert!(
        matches!(erro, ErroStore::IdentidadeJaExiste),
        "veio {erro:?}"
    );
    assert_eq!(erro.codigo(), "identidade-ja-existe");
    // E a primeira continua lá, intacta.
    let lida = store.identidade().unwrap().unwrap();
    assert_eq!(lida.perfil, Perfil::Legado);
    assert_eq!(lida.segredo, bytes(1, 32));
}

#[test]
fn spk_aposentada_coexiste_e_vigente_e_a_mais_recente() {
    let (mut store, conta) = store_populado("spk", Perfil::Legado);
    store
        .registrar_signed_prekey(&signed_prekey(conta, 8))
        .unwrap();
    store.aposentar_signed_prekey(7, T1).unwrap();
    let vigente = store.signed_prekey_vigente().unwrap().unwrap();
    assert_eq!(vigente.spk_id, 8);
    let aposentada = store.signed_prekey(7).unwrap().unwrap();
    assert_eq!(aposentada.aposentada_em.as_deref(), Some(T1));
}

/// O bundle só carrega material público (nenhum segredo de nenhuma
/// tabela aparece nele) — e a leitura fechada na implementação é
/// que ele reúne o material **completo** de prekeys (consumidas ou
/// não): é o que torna o bundle reconstruído função pura do material
/// de chaves, invariante a consumo e a restart, como a garantia da
/// §6.1 mede. Quem decide o que oferecer na publicação é o módulo
/// OMEMO; a disponibilidade é contada à parte, e é o que este teste
/// confere nos dois lados. (O nome é o identificador da prova de
/// vermelho da fase 4, mantido de propósito.)
#[test]
fn material_bundle_so_tem_publico_e_prekey_disponivel() {
    let (mut store, conta) = store_populado("material", Perfil::Legado);
    store.nascer_sessao(&nascimento(conta, 7, Some(2))).unwrap();
    let material = store.material_bundle().unwrap().unwrap();
    assert_eq!(material.device_id, 424242);
    assert_eq!(material.spk_id, 7);
    // O bundle reconstruído é função do material de chaves: a
    // marcação de consumo não o muda (é o que a §6.1 mede). Quem
    // decide o que oferecer na publicação é o módulo OMEMO, com a
    // contagem de disponíveis ao lado.
    let ids: Vec<i64> = material
        .prekeys_publicas
        .iter()
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(ids, vec![1, 2, 3, 4, 5]);
    assert_eq!(store.contar_prekeys_disponiveis(conta).unwrap(), 4);
}

// -- nascimento de sessão: a transação da §5.1 ----------------------

#[test]
fn nascimento_feliz_consome_registra_e_loga() {
    let (mut store, conta) = store_populado("nascimento-ok", Perfil::Legado);
    store.nascer_sessao(&nascimento(conta, 7, Some(3))).unwrap();
    assert!(
        store
            .prekey(conta, 3)
            .unwrap()
            .unwrap()
            .consumida_em
            .is_some()
    );
    let sessao = store
        .sessao(conta, CONTATO, 98765, Perfil::Legado)
        .unwrap()
        .unwrap();
    assert_eq!(sessao.estado, b"estado-inicial".to_vec());
    let eventos = store.eventos_recentes(conta, 10).unwrap();
    assert_eq!(eventos.len(), 1);
    assert_eq!(eventos[0].resultado, ResultadoDecifragem::Ok);
    assert!(eventos[0].estagio.is_none());
}

#[test]
fn nascimento_com_spk_desconhecida_nao_consome_nada() {
    let (mut store, conta) = store_populado("nascimento-spk", Perfil::Legado);
    let erro = store
        .nascer_sessao(&nascimento(conta, 999, Some(3)))
        .unwrap_err();
    assert_eq!(erro.codigo(), "sessao-raiz-de-bundle-morto");
    // Atomicidade: nem prekey consumida, nem sessão, nem evento.
    assert!(
        store
            .prekey(conta, 3)
            .unwrap()
            .unwrap()
            .consumida_em
            .is_none()
    );
    assert!(
        store
            .sessao(conta, CONTATO, 98765, Perfil::Legado)
            .unwrap()
            .is_none()
    );
    assert!(store.eventos_recentes(conta, 10).unwrap().is_empty());
}

#[test]
fn nascimento_com_prekey_consumida_e_recusado_sem_criar_sessao() {
    let (mut store, conta) = store_populado("nascimento-replay", Perfil::Legado);
    store.nascer_sessao(&nascimento(conta, 7, Some(3))).unwrap();
    // Replay do mesmo kex, agora pra outro device: a prekey já era.
    let mut replay = nascimento(conta, 7, Some(3));
    replay.device_remoto_id = 11111;
    let erro = store.nascer_sessao(&replay).unwrap_err();
    assert_eq!(erro.codigo(), "kex-prekey-desconhecida");
    assert!(
        store
            .sessao(conta, CONTATO, 11111, Perfil::Legado)
            .unwrap()
            .is_none()
    );
}

#[test]
fn nascimento_duplicado_nao_consome_a_segunda_prekey() {
    let (mut store, conta) = store_populado("nascimento-dup", Perfil::Legado);
    store.nascer_sessao(&nascimento(conta, 7, Some(3))).unwrap();
    let erro = store
        .nascer_sessao(&nascimento(conta, 7, Some(4)))
        .unwrap_err();
    assert!(matches!(erro, ErroStore::SessaoJaExiste), "veio {erro:?}");
    assert!(
        store
            .prekey(conta, 4)
            .unwrap()
            .unwrap()
            .consumida_em
            .is_none()
    );
}

#[test]
fn spk_aposentada_dentro_da_graca_ainda_nasce() {
    let (mut store, conta) = store_populado("graca-dentro", Perfil::Legado);
    store.aposentar_signed_prekey(7, T0).unwrap();
    // T1 é um minuto depois da aposentadoria: dentro da graça.
    store.nascer_sessao(&nascimento(conta, 7, Some(1))).unwrap();
}

#[test]
fn spk_aposentada_alem_da_graca_e_divergente() {
    let (mut store, conta) = store_populado("graca-fora", Perfil::Legado);
    store
        .aposentar_signed_prekey(7, "2026-01-01T00:00:00Z")
        .unwrap();
    let mut pedido = nascimento(conta, 7, Some(1));
    pedido.agora = "2026-02-15T00:00:00Z".to_string(); // 45 dias depois
    let erro = store.nascer_sessao(&pedido).unwrap_err();
    assert_eq!(erro.codigo(), "kex-spk-id-divergente");
    assert!(
        store
            .prekey(conta, 1)
            .unwrap()
            .unwrap()
            .consumida_em
            .is_none()
    );
}

// -- sessões e dispositivos ------------------------------------------

#[test]
fn sessoes_do_contato_e_a_iteracao_do_fanout() {
    let (mut store, conta) = store_populado("fanout", Perfil::Legado);
    store.nascer_sessao(&nascimento(conta, 7, Some(1))).unwrap();
    let mut outro = nascimento(conta, 7, Some(2));
    outro.device_remoto_id = 98766;
    store.nascer_sessao(&outro).unwrap();
    let sessoes = store.sessoes_do_contato(conta, CONTATO).unwrap();
    assert_eq!(sessoes.len(), 2);
}

#[test]
fn sincronizar_dispositivos_reflete_a_devicelist_vigente() {
    let (mut store, conta) = store_com_conta("dispositivos");
    store
        .sincronizar_dispositivos(conta, CONTATO, &[10, 20], T0)
        .unwrap();
    store
        .sincronizar_dispositivos(conta, CONTATO, &[20, 30], T1)
        .unwrap();
    let dispositivos = store.dispositivos_do_contato(conta, CONTATO).unwrap();
    let ativo = |id: i64| {
        dispositivos
            .iter()
            .find(|d| d.device_remoto_id == id)
            .unwrap()
            .ativo
    };
    assert!(!ativo(10), "quem saiu da lista desativa");
    assert!(ativo(20));
    assert!(ativo(30));
    let d20 = dispositivos
        .iter()
        .find(|d| d.device_remoto_id == 20)
        .unwrap();
    assert_eq!(d20.visto_em, T1);
}

// -- entrega ----------------------------------------------------------

fn nova_entrega(conta: i64, direcao: Direcao, conteudo: &str) -> NovaEntrega {
    NovaEntrega {
        conta_id: conta,
        direcao,
        jid_remoto: CONTATO.to_string(),
        stanza_id: None,
        conteudo: conteudo.to_string(),
        agora: T0.to_string(),
    }
}

#[test]
fn entrega_respeita_a_maquina_de_estados() {
    let (mut store, conta) = store_com_conta("entrega-estados");
    let id = store
        .enfileirar(&nova_entrega(conta, Direcao::Entrada, "oi"))
        .unwrap();
    // pendente → confirmada direto é inválida.
    let erro = store.marcar_confirmada(id, T1).unwrap_err();
    assert!(
        matches!(erro, ErroStore::TransicaoInvalida { .. }),
        "veio {erro:?}"
    );
    store.marcar_entregue(id, T1).unwrap();
    store.marcar_confirmada(id, T2).unwrap();
    let entrega = store.entrega(id).unwrap().unwrap();
    assert_eq!(entrega.estado, EstadoEntrega::Confirmada);
    assert_eq!(entrega.entregue_em.as_deref(), Some(T1));
    assert_eq!(entrega.confirmada_em.as_deref(), Some(T2));
    // Estado final não sai do lugar.
    assert!(store.marcar_falha(id).is_err());
    // Id que não existe é erro nomeado.
    let erro = store.marcar_entregue(9999, T1).unwrap_err();
    assert!(
        matches!(erro, ErroStore::EntregaInexistente { .. }),
        "veio {erro:?}"
    );
}

#[test]
fn falhar_saidas_pendentes_so_toca_saida_pendente() {
    let (mut store, conta) = store_com_conta("falhar-pendentes");
    let saida = store
        .enfileirar(&nova_entrega(conta, Direcao::Saida, "a enviar"))
        .unwrap();
    let entrada = store
        .enfileirar(&nova_entrega(conta, Direcao::Entrada, "recebida"))
        .unwrap();
    let saida_entregue = store
        .enfileirar(&nova_entrega(conta, Direcao::Saida, "já saiu"))
        .unwrap();
    store.marcar_entregue(saida_entregue, T1).unwrap();
    let afetadas = store.falhar_saidas_pendentes(conta).unwrap();
    assert_eq!(afetadas, vec![saida]);
    assert_eq!(
        store.entrega(saida).unwrap().unwrap().estado,
        EstadoEntrega::Falha
    );
    assert_eq!(
        store.entrega(entrada).unwrap().unwrap().estado,
        EstadoEntrega::Pendente
    );
    let restantes = store.pendentes(conta).unwrap();
    assert_eq!(restantes.len(), 1);
    assert_eq!(restantes[0].id, entrada);
}

#[test]
fn tentativas_somam() {
    let (mut store, conta) = store_com_conta("tentativas");
    let id = store
        .enfileirar(&nova_entrega(conta, Direcao::Saida, "x"))
        .unwrap();
    store.registrar_tentativa(id).unwrap();
    store.registrar_tentativa(id).unwrap();
    assert_eq!(store.entrega(id).unwrap().unwrap().tentativas, 2);
}

// -- eventos de decifragem ---------------------------------------------

fn evento(
    conta: i64,
    resultado: ResultadoDecifragem,
    estagio: Option<&str>,
    stanza: Option<&str>,
) -> NovoEventoDecifragem {
    NovoEventoDecifragem {
        conta_id: conta,
        jid_remoto: CONTATO.to_string(),
        device_remoto_id: Some(98765),
        perfil: Perfil::Legado,
        direcao: Direcao::Entrada,
        resultado,
        estagio: estagio.map(str::to_string),
        stanza_crua: stanza.map(str::to_string),
        agora: T1.to_string(),
    }
}

#[test]
fn evento_valida_forma_e_vocabulario() {
    let (mut store, conta) = store_com_conta("eventos");
    // Recusa completa: estágio do vocabulário + stanza crua.
    store
        .registrar_evento(&evento(
            conta,
            ResultadoDecifragem::Recusa,
            Some("kex-prekey-desconhecida"),
            Some("<encrypted/>"),
        ))
        .unwrap();
    // Recusa sem estágio: incompatível.
    let erro = store
        .registrar_evento(&evento(conta, ResultadoDecifragem::Recusa, None, None))
        .unwrap_err();
    assert!(
        matches!(erro, ErroStore::EstagioIncompativel { .. }),
        "veio {erro:?}"
    );
    // Ok com estágio: incompatível.
    let erro = store
        .registrar_evento(&evento(
            conta,
            ResultadoDecifragem::Ok,
            Some("sem-payload"),
            None,
        ))
        .unwrap_err();
    assert!(
        matches!(erro, ErroStore::EstagioIncompativel { .. }),
        "veio {erro:?}"
    );
    // Ok com stanza: incompatível (stanza é só de recusa).
    let erro = store
        .registrar_evento(&evento(
            conta,
            ResultadoDecifragem::Ok,
            None,
            Some("<encrypted/>"),
        ))
        .unwrap_err();
    assert!(
        matches!(erro, ErroStore::EstagioIncompativel { .. }),
        "veio {erro:?}"
    );
    // Estágio fora do vocabulário fechado: desconhecido.
    let erro = store
        .registrar_evento(&evento(
            conta,
            ResultadoDecifragem::Recusa,
            Some("estagio-inventado"),
            None,
        ))
        .unwrap_err();
    assert!(
        matches!(erro, ErroStore::EstagioDesconhecido { .. }),
        "veio {erro:?}"
    );
    assert_eq!(erro.codigo(), "estagio-desconhecido");
    // Só o primeiro evento entrou.
    assert_eq!(store.eventos_recentes(conta, 10).unwrap().len(), 1);
}

// -- sessões de cliente, confiança, leitura ------------------------------

fn nova_sessao_cliente(conta: i64, id: &str, casca: Casca) -> NovaSessaoCliente {
    NovaSessaoCliente {
        id: id.to_string(),
        conta_id: conta,
        casca,
        origem: "https://lauda.exemplo".to_string(),
        escopos: vec![Escopo::Leitura, Escopo::Envio],
        token_hash: format!("hash-{id}"),
        agora: T0.to_string(),
        expira_em: "2027-01-01T00:00:00Z".to_string(),
    }
}

#[test]
fn sessao_cliente_ciclo_de_vida() {
    let (mut store, conta) = store_com_conta("sessao-cliente");
    store
        .criar_sessao_cliente(&nova_sessao_cliente(conta, "s1", Casca::Lauda))
        .unwrap();
    store
        .criar_sessao_cliente(&nova_sessao_cliente(conta, "s2", Casca::Embutido))
        .unwrap();

    // Autenticação busca pelo hash — nunca pelo token.
    let achada = store
        .sessao_cliente_por_token_hash("hash-s1")
        .unwrap()
        .unwrap();
    assert_eq!(achada.id, "s1");
    assert_eq!(achada.casca, Casca::Lauda);
    assert_eq!(achada.escopos, vec![Escopo::Leitura, Escopo::Envio]);
    assert!(achada.revogada_em.is_none());

    // Uso toca; renovação estende a mesma sessão.
    store.tocar_sessao_cliente("s1", T1).unwrap();
    store
        .renovar_sessao_cliente("s1", "2027-02-01T00:00:00Z")
        .unwrap();
    let s1 = store.sessao_cliente("s1").unwrap().unwrap();
    assert_eq!(s1.ultimo_uso_em, T1);
    assert_eq!(s1.expira_em, "2027-02-01T00:00:00Z");

    // Revogar por casca só pega a casca; revogada não renova.
    assert_eq!(
        store
            .revogar_sessoes_da_casca(conta, Casca::Embutido, T2)
            .unwrap(),
        1
    );
    assert_eq!(store.listar_sessoes_cliente(conta).unwrap().len(), 2);
    let erro = store
        .renovar_sessao_cliente("s2", "2027-03-01T00:00:00Z")
        .unwrap_err();
    assert!(
        matches!(erro, ErroStore::SessaoClienteInexistente { .. }),
        "veio {erro:?}"
    );
    // Revogar de novo: nada vigente com esse id.
    assert!(!store.revogar_sessao_cliente("s2", T3).unwrap());
    assert!(store.revogar_sessao_cliente("s1", T3).unwrap());
}

#[test]
fn confianca_padrao_marcacao_e_listagem() {
    let (mut store, conta) = store_com_conta("confianca");
    assert_eq!(
        store.confianca_de(conta, CONTATO, 98765).unwrap(),
        Confianca::Desconhecida
    );
    store
        .marcar_confianca(conta, CONTATO, 98765, Confianca::Verificada, T0)
        .unwrap();
    store
        .marcar_confianca(conta, CONTATO, 98766, Confianca::Revogada, T0)
        .unwrap();
    assert_eq!(
        store.confianca_de(conta, CONTATO, 98765).unwrap(),
        Confianca::Verificada
    );
    // Remarcar muda o estado (a usuária pode desfazer uma verificação).
    store
        .marcar_confianca(conta, CONTATO, 98765, Confianca::Desconhecida, T1)
        .unwrap();
    assert_eq!(
        store.confianca_de(conta, CONTATO, 98765).unwrap(),
        Confianca::Desconhecida
    );
    let lista = store.confiancas_do_contato(conta, CONTATO).unwrap();
    assert_eq!(lista.len(), 2);
}

#[test]
fn leitura_e_marcador_da_conta() {
    let (mut store, conta) = store_com_conta("leitura");
    assert!(store.lida_ate(conta, CONTATO).unwrap().is_none());
    store.marcar_leitura(conta, CONTATO, "msg-42", T0).unwrap();
    assert_eq!(
        store.lida_ate(conta, CONTATO).unwrap().as_deref(),
        Some("msg-42")
    );
    store.marcar_leitura(conta, CONTATO, "msg-43", T1).unwrap();
    assert_eq!(
        store.lida_ate(conta, CONTATO).unwrap().as_deref(),
        Some("msg-43")
    );
}

// -- faxina -----------------------------------------------------------------

#[test]
fn faxina_respeita_as_janelas_da_spec() {
    let (mut store, conta) = store_populado("faxina", Perfil::Legado);
    // Prekey 1 consumida há 40 dias; prekey 2 consumida agora.
    store
        .nascer_sessao(&NascimentoSessao {
            agora: "2026-11-16T10:00:00Z".to_string(),
            ..nascimento(conta, 7, Some(1))
        })
        .unwrap();
    let mut outro = nascimento(conta, 7, Some(2));
    outro.device_remoto_id = 98766;
    outro.agora = T3.to_string();
    store.nascer_sessao(&outro).unwrap();
    // Spk 7 aposentada há 40 dias (a sessão nova usa a 7 mesmo
    // aposentada? não — aposenta depois dos nascimentos).
    store
        .aposentar_signed_prekey(7, "2026-11-16T10:00:00Z")
        .unwrap();

    let resumo = store.faxina(T3).unwrap();
    assert_eq!(resumo.prekeys_removidas, 1, "só a consumida há 40 dias");
    assert!(store.prekey(conta, 1).unwrap().is_none());
    assert!(store.prekey(conta, 2).unwrap().is_some());
    assert_eq!(resumo.signed_prekeys_removidas, 1);
    assert!(store.signed_prekey(7).unwrap().is_none());
}

#[test]
fn faxina_de_entrega_nunca_toca_pendente() {
    let (mut store, conta) = store_com_conta("faxina-entrega");
    // Pendente antiga: nunca sai.
    let pendente = store
        .enfileirar(&NovaEntrega {
            agora: "2026-01-01T00:00:00Z".to_string(),
            ..nova_entrega(conta, Direcao::Entrada, "antiga pendente")
        })
        .unwrap();
    // Entregue há 40 dias: sai.
    let entregue = store
        .enfileirar(&NovaEntrega {
            agora: "2026-11-16T00:00:00Z".to_string(),
            ..nova_entrega(conta, Direcao::Entrada, "antiga entregue")
        })
        .unwrap();
    store
        .marcar_entregue(entregue, "2026-11-16T00:01:00Z")
        .unwrap();
    // Entregue recente: fica.
    let recente = store
        .enfileirar(&nova_entrega(conta, Direcao::Entrada, "recente"))
        .unwrap();
    store.marcar_entregue(recente, T3).unwrap();

    let resumo = store.faxina(T3).unwrap();
    assert_eq!(resumo.entregas_removidas, 1);
    assert!(store.entrega(pendente).unwrap().is_some());
    assert!(store.entrega(entregue).unwrap().is_none());
    assert!(store.entrega(recente).unwrap().is_some());
}

#[test]
fn faxina_de_eventos_mantem_a_maior_das_duas_janelas() {
    // 10.005 eventos antigos + 3 recentes, por SQL cru (volume).
    let caminho = caminho_store("faxina-eventos");
    let (store, conta) = abrir_com_conta(&caminho);
    drop(store);
    let mut conn = rusqlite::Connection::open(&caminho).unwrap();
    let tx = conn.transaction().unwrap();
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO decifragem_eventos
                    (conta_id, jid_remoto, device_remoto_id, perfil, direcao, resultado,
                     estagio, stanza_crua, criada_em)
                 VALUES (?1, ?2, NULL, 'legado', 'entrada', 'ok', NULL, NULL, ?3)",
            )
            .unwrap();
        for _ in 0..10_005 {
            stmt.execute(rusqlite::params![conta, CONTATO, "2026-01-01T00:00:00Z"])
                .unwrap();
        }
        for _ in 0..3 {
            stmt.execute(rusqlite::params![conta, CONTATO, T3]).unwrap();
        }
    }
    tx.commit().unwrap();
    drop(conn);

    let mut store = Store::abrir(&caminho).unwrap();
    // Regra: manter os últimos 10.000 OU 90 dias, o maior. Os 3
    // recentes estão dentro dos 90 dias; dos antigos, 9.997 estão
    // dentro dos últimos 10.000 — só 8 saem.
    let resumo = store.faxina(T3).unwrap();
    assert_eq!(resumo.eventos_removidos, 8);
    assert_eq!(store.eventos_recentes(conta, 20_000).unwrap().len(), 10_000);
}
