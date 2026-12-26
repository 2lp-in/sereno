//! Casos nomeados da fase 7 (mutação): cada teste aqui existe
//! porque um mutante escapou da suíte principal — o nome diz o
//! comportamento que ele protege.

#[path = "comum/mod.rs"]
mod comum;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use comum::*;
use sereno::store::tipos::*;
use sereno::store::{ErroStore, NovaEntrega, NovaSessaoCliente, Store};

const CONTATO: &str = "contato@exemplo.org";

fn nascimento(conta: i64, spk_id: i64, prekey_id: Option<i64>, agora: &str) -> NascimentoSessao {
    NascimentoSessao {
        conta_id: conta,
        jid_remoto: CONTATO.to_string(),
        device_remoto_id: 98765,
        perfil: Perfil::Legado,
        spk_id,
        prekey_id,
        estado: b"estado-inicial".to_vec(),
        formato_versao: 1,
        agora: agora.to_string(),
    }
}

// -- boot: Debug, permissões, sonda, contas -------------------------

/// O Debug do store mostra o caminho — e só ele (mutante: o `fmt`
/// virando corpo vazio).
#[test]
fn debug_do_store_mostra_o_caminho() {
    let (store, _) = store_com_conta("debug");
    let texto = format!("{store:?}");
    assert!(texto.contains("Store"), "debug vazio ou estranho: {texto}");
    assert!(texto.contains("store.sqlite"), "sem o caminho: {texto}");
}

/// Permissão errada num lado só já recusa: arquivo 0700 (dono lê,
/// escreve e **executa**) não é 0600 (mutante: o `||` da
/// conferência virando `&&`).
#[test]
fn arquivo_0700_e_recusado() {
    let caminho = caminho_store("perm-arquivo");
    let (store, _) = abrir_com_conta(&caminho);
    drop(store);
    fs::set_permissions(&caminho, fs::Permissions::from_mode(0o700)).unwrap();
    let erro = Store::abrir(&caminho).unwrap_err();
    assert_eq!(erro.codigo(), "store-permissoes-expostas");
}

/// O espelho no diretório: 0600 num diretório que tem de ser 0700
/// também recusa sozinho (mesmo mutante, outro ramo).
#[test]
fn diretorio_0600_e_recusado() {
    let caminho = caminho_store("perm-dir");
    let (store, _) = abrir_com_conta(&caminho);
    drop(store);
    let dir = caminho.parent().unwrap();
    fs::set_permissions(dir, fs::Permissions::from_mode(0o600)).unwrap();
    let erro = Store::abrir(&caminho).unwrap_err();
    assert_eq!(erro.codigo(), "store-permissoes-expostas");
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
}

/// A sonda distingue ocupação de outro erro: quem segura o
/// `BEGIN EXCLUSIVE` é `store-em-uso` (mutante: a guarda da sonda
/// virando `false`).
#[test]
fn sonda_com_outro_escritor_e_em_uso() {
    let caminho = caminho_store("sonda-uso");
    let (store, _) = abrir_com_conta(&caminho);
    drop(store);
    let outro = rusqlite::Connection::open(&caminho).unwrap();
    outro.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let erro = Store::abrir(&caminho).unwrap_err();
    assert_eq!(erro.codigo(), "store-em-uso");
    outro.execute_batch("ROLLBACK").unwrap();
}

/// E erro da sonda que **não** é ocupação não vira `store-em-uso`:
/// com o `-shm` bloqueado por um diretório, o WAL não monta e a
/// falha é de banco (mutante: a guarda da sonda virando `true`).
#[test]
fn sonda_com_shm_bloqueado_e_banco_nao_em_uso() {
    let caminho = caminho_store("sonda-shm");
    let (store, _) = abrir_com_conta(&caminho);
    drop(store);
    let shm = caminho.with_file_name("store.sqlite-shm");
    fs::create_dir(&shm).unwrap();
    let erro = Store::abrir(&caminho).unwrap_err();
    assert_eq!(erro.codigo(), "banco", "veio {erro:?} ({erro})");
}

/// Erro de INSERT que não é violação de constraint não vira
/// `conta-duplicada`: sem a tabela, a falha é de banco (mutante:
/// a guarda de `criar_conta` virando `true`).
#[test]
fn criar_conta_sem_tabela_e_banco_nao_duplicada() {
    let caminho = caminho_store("conta-tabela");
    let (mut store, _) = abrir_com_conta(&caminho);
    let outro = rusqlite::Connection::open(&caminho).unwrap();
    outro.execute_batch("DROP TABLE contas").unwrap();
    drop(outro);
    let erro = store
        .criar_conta("outra@exemplo.org", None, T1)
        .unwrap_err();
    assert_eq!(erro.codigo(), "banco", "veio {erro:?} ({erro})");
}

// -- erros: Display e códigos ---------------------------------------

/// O Display dos erros carrega a mensagem — e a transição inválida
/// nomeia os estados pelos códigos (mutantes: `fmt` vazio e
/// `EstadoEntrega::codigo` constante).
#[test]
fn display_dos_erros_carrega_a_mensagem() {
    let transicao = ErroStore::TransicaoInvalida {
        de: EstadoEntrega::Pendente,
        para: EstadoEntrega::Confirmada,
    };
    assert_eq!(
        format!("{transicao}"),
        "transição de entrega inválida: pendente → confirmada"
    );
    let em_uso = ErroStore::EmUso {
        caminho: "/dados/store.sqlite".to_string(),
    };
    assert!(format!("{em_uso}").contains("já está aberto por outro processo"));
    let banco = ErroStore::Banco {
        detalhe: "detalhe qualquer".to_string(),
    };
    assert!(format!("{banco}").contains("detalhe qualquer"));
}

/// Os códigos de todos os enums fechados, exatos, nos dois
/// sentidos — é o vocabulário que o banco e a API compartilham
/// (mutantes: ramos de `do_codigo` apagados e `codigo` constante).
#[test]
fn codigos_dos_enums_sao_exatos_e_redondos() {
    assert_eq!(Perfil::Legado.codigo(), "legado");
    assert_eq!(Perfil::Omemo2.codigo(), "omemo2");
    assert_eq!(Perfil::do_codigo("legado").unwrap(), Perfil::Legado);
    assert_eq!(Perfil::do_codigo("omemo2").unwrap(), Perfil::Omemo2);
    assert!(Perfil::do_codigo("xyzzy").is_err());

    assert_eq!(Algoritmo::X25519.codigo(), "x25519");
    assert_eq!(Algoritmo::Ed25519.codigo(), "ed25519");
    assert_eq!(Algoritmo::do_codigo("x25519").unwrap(), Algoritmo::X25519);
    assert_eq!(Algoritmo::do_codigo("ed25519").unwrap(), Algoritmo::Ed25519);

    assert_eq!(Direcao::Entrada.codigo(), "entrada");
    assert_eq!(Direcao::Saida.codigo(), "saida");
    assert_eq!(Direcao::do_codigo("saida").unwrap(), Direcao::Saida);

    for (estado, codigo) in [
        (EstadoEntrega::Pendente, "pendente"),
        (EstadoEntrega::Entregue, "entregue"),
        (EstadoEntrega::Confirmada, "confirmada"),
        (EstadoEntrega::Falha, "falha"),
    ] {
        assert_eq!(estado.codigo(), codigo);
        assert_eq!(EstadoEntrega::do_codigo(codigo).unwrap(), estado);
    }

    assert_eq!(ResultadoDecifragem::Ok.codigo(), "ok");
    assert_eq!(ResultadoDecifragem::Recusa.codigo(), "recusa");

    for (casca, codigo) in [
        (Casca::Lauda, "lauda"),
        (Casca::Autonomo, "autonomo"),
        (Casca::Embutido, "embutido"),
    ] {
        assert_eq!(casca.codigo(), codigo);
        assert_eq!(Casca::do_codigo(codigo).unwrap(), casca);
    }

    for (escopo, codigo) in [
        (Escopo::Leitura, "leitura"),
        (Escopo::Envio, "envio"),
        (Escopo::Confianca, "confianca"),
        (Escopo::Sessoes, "sessoes"),
    ] {
        assert_eq!(escopo.codigo(), codigo);
        assert_eq!(Escopo::do_codigo(codigo).unwrap(), escopo);
    }

    for (confianca, codigo) in [
        (Confianca::Desconhecida, "desconhecida"),
        (Confianca::Verificada, "verificada"),
        (Confianca::Revogada, "revogada"),
    ] {
        assert_eq!(confianca.codigo(), codigo);
        assert_eq!(Confianca::do_codigo(codigo).unwrap(), confianca);
    }
}

/// Sessão de cliente com a casca `autonomo` e os quatro escopos
/// volta da leitura intacta (mutantes: os ramos `autonomo`,
/// `confianca` e `sessoes` de `do_codigo` apagados).
#[test]
fn sessao_cliente_autonoma_com_todos_os_escopos_volta_intacta() {
    let (mut store, conta) = store_com_conta("cliente-autonomo");
    store
        .criar_sessao_cliente(&NovaSessaoCliente {
            id: "sessao-1".to_string(),
            conta_id: conta,
            casca: Casca::Autonomo,
            origem: "app".to_string(),
            escopos: vec![
                Escopo::Leitura,
                Escopo::Envio,
                Escopo::Confianca,
                Escopo::Sessoes,
            ],
            token_hash: "hash-do-token".to_string(),
            agora: T0.to_string(),
            expira_em: T3.to_string(),
        })
        .unwrap();
    let lida = store.sessao_cliente("sessao-1").unwrap().unwrap();
    assert_eq!(lida.casca, Casca::Autonomo);
    assert_eq!(
        lida.escopos,
        vec![
            Escopo::Leitura,
            Escopo::Envio,
            Escopo::Confianca,
            Escopo::Sessoes
        ]
    );
}

// -- identidade e graça ----------------------------------------------

/// Aposentar uma spk já aposentada é erro nomeado — e não mexe no
/// carimbo da primeira aposentadoria (mutante: a guarda de
/// `aposentada_em.is_some()` virando `false`).
#[test]
fn aposentar_duas_vezes_e_erro_e_nao_mexe_no_carimbo() {
    let (mut store, _) = store_populado("aposentar2", Perfil::Legado);
    store.aposentar_signed_prekey(7, T1).unwrap();
    let erro = store.aposentar_signed_prekey(7, T2).unwrap_err();
    assert!(
        matches!(erro, ErroStore::ValorInvalido { .. }),
        "veio {erro:?}"
    );
    assert_eq!(erro.codigo(), "valor-invalido");
    let spk = store.signed_prekey(7).unwrap().unwrap();
    assert_eq!(spk.aposentada_em.as_deref(), Some(T1));
}

/// Graça de 30 dias de verdade: aos 29 dias o kex ainda nasce
/// (mutante: a constante da graça virando `30 + 86_400` ≈ 1 dia).
#[test]
fn graca_aos_29_dias_ainda_nasce() {
    let (mut store, conta) = store_populado("graca-29", Perfil::Legado);
    store
        .aposentar_signed_prekey(7, "2026-01-01T00:00:00Z")
        .unwrap();
    store
        .nascer_sessao(&nascimento(conta, 7, Some(1), "2026-01-30T00:00:00Z"))
        .unwrap();
}

/// Na fronteira exata (aposentadoria + 30 dias) ainda nasce: a
/// divergência é **depois** da janela (mutante: o `>` da graça
/// virando `>=`).
#[test]
fn graca_na_fronteira_exata_ainda_nasce() {
    let (mut store, conta) = store_populado("graca-30", Perfil::Legado);
    store
        .aposentar_signed_prekey(7, "2026-01-01T00:00:00Z")
        .unwrap();
    store
        .nascer_sessao(&nascimento(conta, 7, Some(1), "2026-01-31T00:00:00Z"))
        .unwrap();
}

/// Um segundo depois da fronteira, é divergente — e a prekey não
/// é consumida pela tentativa.
#[test]
fn graca_um_segundo_depois_e_divergente() {
    let (mut store, conta) = store_populado("graca-30e1", Perfil::Legado);
    store
        .aposentar_signed_prekey(7, "2026-01-01T00:00:00Z")
        .unwrap();
    let erro = store
        .nascer_sessao(&nascimento(conta, 7, Some(1), "2026-01-31T00:00:01Z"))
        .unwrap_err();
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

// -- faxina nas fronteiras --------------------------------------------

/// O corte de 30 dias é 30 dias: consumida/aposentada/entregue
/// **ontem** fica tudo (mutante: o `30 * DIA` do corte virando
/// `30 / DIA` = 0, que cortaria em "agora").
#[test]
fn faxina_nao_toca_o_que_tem_um_dia() {
    let (mut store, conta) = store_populado("faxina-1dia", Perfil::Legado);
    // Prekey 1 consumida ontem.
    store
        .nascer_sessao(&nascimento(conta, 7, Some(1), "2026-12-25T12:00:00Z"))
        .unwrap();
    // Spk 7 aposentada ontem.
    store
        .aposentar_signed_prekey(7, "2026-12-25T12:00:00Z")
        .unwrap();
    // Entrega entregue ontem.
    let entrega = store
        .enfileirar(&NovaEntrega {
            conta_id: conta,
            direcao: Direcao::Entrada,
            jid_remoto: CONTATO.to_string(),
            stanza_id: None,
            conteudo: "{}".to_string(),
            agora: T0.to_string(),
        })
        .unwrap();
    store
        .marcar_entregue(entrega, "2026-12-25T12:00:00Z")
        .unwrap();

    let resumo = store.faxina(T3).unwrap();
    assert_eq!(resumo.prekeys_removidas, 0);
    assert_eq!(resumo.signed_prekeys_removidas, 0);
    assert_eq!(resumo.entregas_removidas, 0);
    assert!(store.prekey(conta, 1).unwrap().is_some());
    assert!(store.signed_prekey(7).unwrap().is_some());
    assert!(store.entrega(entrega).unwrap().is_some());
}

/// E aos 31 dias, sai: o outro lado da fronteira de 30.
#[test]
fn faxina_remove_o_que_tem_31_dias() {
    let (mut store, conta) = store_populado("faxina-31dias", Perfil::Legado);
    store
        .nascer_sessao(&nascimento(conta, 7, Some(1), "2026-11-25T12:00:00Z"))
        .unwrap();
    let resumo = store.faxina(T3).unwrap();
    assert_eq!(resumo.prekeys_removidas, 1);
    assert!(store.prekey(conta, 1).unwrap().is_none());
}

/// Evento dentro dos 90 dias sobrevive mesmo fora dos últimos
/// 10.000: a janela de tempo segura sozinha (mutantes: o corte de
/// 90 dias virando "agora", "+90 dias" ou "agora − ~1 dia" — todos
/// apagariam estes).
#[test]
fn faxina_de_eventos_dentro_dos_90_dias_fora_da_contagem_sobrevive() {
    let caminho = caminho_store("faxina-eventos-90");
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
        // 5 eventos de 10 dias atrás, com os ids mais baixos:
        // ficam fora dos últimos 10.000 quando os recentes entram.
        for _ in 0..5 {
            stmt.execute(rusqlite::params![conta, CONTATO, "2026-12-16T12:00:00Z"])
                .unwrap();
        }
        for _ in 0..10_001 {
            stmt.execute(rusqlite::params![conta, CONTATO, T3]).unwrap();
        }
    }
    tx.commit().unwrap();
    drop(conn);

    let mut store = Store::abrir(&caminho).unwrap();
    let resumo = store.faxina(T3).unwrap();
    assert_eq!(resumo.eventos_removidos, 0);
    assert_eq!(store.eventos_recentes(conta, 20_000).unwrap().len(), 10_006);
}
