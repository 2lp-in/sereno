//! A garantia de restart da spec (store.md §6.1) como teste
//! mecânico permanente: bundle byte a byte idêntico após restart,
//! sessão continua na próxima mensagem do ratchet, prekey consumida
//! segue consumida — pros dois perfis.

#[path = "comum/mod.rs"]
mod comum;

use comum::*;
use sereno::store::Store;
use sereno::store::tipos::*;

fn garantia(perfil: Perfil) {
    let caminho = caminho_store(match perfil {
        Perfil::Legado => "garantia-legado",
        Perfil::Omemo2 => "garantia-omemo2",
    });

    // Passo 1: identidade, spk e prekeys; bundle montado e anotado.
    let (mut store, conta) = abrir_com_conta(&caminho);
    store
        .registrar_identidade(&identidade(conta, perfil))
        .unwrap();
    store
        .registrar_signed_prekey(&signed_prekey(conta, 7))
        .unwrap();
    let prekeys: Vec<OneTimePrekey> = (1..=5).map(|id| prekey(conta, id)).collect();
    store.registrar_prekeys(&prekeys).unwrap();
    let material = store
        .material_bundle()
        .unwrap()
        .expect("material do bundle");
    let bundle_antes = montar_bundle(&material);
    let hash_antes = hex(&bundle_antes);
    store.registrar_bundle_hash(&hash_antes).unwrap();

    // Passo 2: nasce uma sessão consumindo a prekey 3 e processa a
    // primeira mensagem (o estado gravado é o pós-mensagem).
    let estado_1 = b"ratchet-apos-a-primeira-mensagem".to_vec();
    store
        .nascer_sessao(&NascimentoSessao {
            conta_id: conta,
            jid_remoto: "contato@exemplo.org".to_string(),
            device_remoto_id: 98765,
            perfil,
            spk_id: 7,
            prekey_id: Some(3),
            estado: estado_1.clone(),
            formato_versao: 1,
            agora: T1.to_string(),
        })
        .unwrap();
    let disponiveis_antes = store.contar_prekeys_disponiveis(conta).unwrap();
    drop(store);

    // Passo 3: fecha tudo e reabre o mesmo arquivo.
    let mut store = Store::abrir(&caminho).unwrap();

    // Passo 4a: o bundle remontado é byte a byte idêntico, e a
    // checagem de boot confere.
    let material = store
        .material_bundle()
        .unwrap()
        .expect("material após restart");
    assert_eq!(
        montar_bundle(&material),
        bundle_antes,
        "bundle divergiu após restart"
    );
    store.conferir_bundle(&hash_antes).unwrap();

    // Passo 4b: a sessão reaberta tem o estado gravado, e processa a
    // PRÓXIMA mensagem do ratchet (não uma repetição da primeira).
    let sessao = store
        .sessao(conta, "contato@exemplo.org", 98765, perfil)
        .unwrap()
        .expect("sessão sobrevive ao restart");
    assert_eq!(sessao.estado, estado_1);
    let estado_2 = b"ratchet-apos-a-segunda-mensagem".to_vec();
    store
        .gravar_sessao(&SessaoOmemo {
            atualizada_em: T2.to_string(),
            ultima_mensagem_em: Some(T2.to_string()),
            estado: estado_2.clone(),
            ..sessao
        })
        .unwrap();
    drop(store);
    let store = Store::abrir(&caminho).unwrap();
    let sessao = store
        .sessao(conta, "contato@exemplo.org", 98765, perfil)
        .unwrap()
        .expect("sessão após segundo restart");
    assert_eq!(
        sessao.estado, estado_2,
        "o ratchet não continuou de onde parou"
    );

    // Passo 4c: prekey consumida continua consumida.
    let pk3 = store.prekey(conta, 3).unwrap().expect("prekey 3 existe");
    assert!(
        pk3.consumida_em.is_some(),
        "prekey consumida ressuscitou no restart"
    );
    assert_eq!(
        store.contar_prekeys_disponiveis(conta).unwrap(),
        disponiveis_antes
    );
}

#[test]
fn garantia_de_restart_perfil_legado() {
    garantia(Perfil::Legado);
}

#[test]
fn garantia_de_restart_perfil_omemo2() {
    garantia(Perfil::Omemo2);
}

#[test]
fn bundle_divergente_e_recusado_com_estagio_nomeado() {
    let (mut store, conta) = store_populado("bundle-divergente", Perfil::Legado);
    let _ = conta;
    // Sem hash registrado, qualquer hash confere (nada publicado).
    store.conferir_bundle(&hex(&[1, 2, 3])).unwrap();
    store.registrar_bundle_hash(&hex(&[9, 9, 9])).unwrap();
    store.conferir_bundle(&hex(&[9, 9, 9])).unwrap();
    let erro = store.conferir_bundle(&hex(&[1, 2, 3])).unwrap_err();
    assert_eq!(erro.codigo(), "bundle-divergente-apos-restart");
}
