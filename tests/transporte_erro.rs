//! Erro, Display, Debug e a cadeia de causas do transporte
//! (transporte.md §7): o vocabulário de erros é contrato — quem
//! lê log depende da prosa de cada variante com o detalhe, quem
//! decide retry depende do `codigo()`, a causa do store fica
//! encadeada e a senha fica fora do Debug.

use std::error::Error as _;

use jid::BareJid;

use sereno::store::ErroStore;
use sereno::transporte::erro::ErroTransporte;
use sereno::transporte::negociacao::{ConfigNegociacao, PoliticaSm, PoliticaTls};
use sereno::transporte::servico::ConfigTransporte;
use sereno::transporte::sessao::EnderecoServidor;

#[test]
fn display_carrega_a_prosa_da_variante_e_o_detalhe() {
    // Cada variante tem a sua prosa (é o que o log mostra) e o
    // detalhe entra nela — Display vazio ou genérico perde os
    // dois.
    let casos: Vec<(ErroTransporte, &str, &str)> = vec![
        (
            ErroTransporte::ConexaoRecusada {
                detalhe: "recusou na porta".to_string(),
            },
            "a conexão foi recusada",
            "recusou na porta",
        ),
        (
            ErroTransporte::SaslRecusado {
                condicao: "not-authorized".to_string(),
            },
            "o SASL foi recusado pelo servidor",
            "not-authorized",
        ),
        (
            ErroTransporte::AckAlemDoEnviado {
                h: 9,
                enviadas: 4,
            },
            "ack de SM além do enviado",
            "h=9",
        ),
        (
            ErroTransporte::ContaInexistenteNoStore {
                jid: "fantasma@exemplo.org".to_string(),
            },
            "não existe no store",
            "fantasma@exemplo.org",
        ),
    ];
    for (erro, prosa, detalhe) in casos {
        let texto = format!("{erro}");
        assert!(
            texto.contains(prosa),
            "o Display tinha que trazer a prosa '{prosa}': {texto}"
        );
        assert!(
            texto.contains(detalhe),
            "o Display tinha que carregar o detalhe '{detalhe}': {texto}"
        );
    }
}

#[test]
fn source_preserva_o_erro_do_store_e_so_ele() {
    let do_store = ErroTransporte::Store(ErroStore::BundleDivergente);
    let causa = do_store
        .source()
        .expect("erro vindo do store tem a causa encadeada");
    assert_eq!(
        format!("{causa}"),
        format!("{}", ErroStore::BundleDivergente),
        "a causa é o próprio erro do store"
    );

    let direto = ErroTransporte::ConexaoEncerrada;
    assert!(
        direto.source().is_none(),
        "erro direto do transporte não inventa causa"
    );
}

#[test]
fn debug_da_config_da_negociacao_redige_a_senha() {
    let config = ConfigNegociacao {
        conta: BareJid::new("dona@exemplo.org").expect("jid"),
        senha: "senha-que-nao-vaza".to_string(),
        recurso: "sereno".to_string(),
        politica_tls: PoliticaTls::Exigir,
        politica_sm: PoliticaSm::Exigir,
    };
    let texto = format!("{config:?}");
    assert!(
        texto.contains("dona@exemplo.org"),
        "o Debug mostra a conta: {texto}"
    );
    assert!(
        !texto.contains("senha-que-nao-vaza"),
        "o Debug NÃO mostra a senha: {texto}"
    );
}

#[test]
fn debug_da_config_do_servico_redige_a_senha() {
    let config = ConfigTransporte {
        conta: "dona@exemplo.org".to_string(),
        senha: "senha-que-nao-vaza".to_string(),
        recurso: "sereno".to_string(),
        endereco: EnderecoServidor {
            host: "127.0.0.1".to_string(),
            porta: 5222,
            dominio: "exemplo.org".to_string(),
        },
        politica_tls: PoliticaTls::Exigir,
        politica_sm: PoliticaSm::Exigir,
        config_tls: None,
        backoff_inicial: std::time::Duration::from_millis(10),
        backoff_maximo: std::time::Duration::from_millis(40),
        prazo_negociacao: std::time::Duration::from_secs(5),
    };
    let texto = format!("{config:?}");
    assert!(
        texto.contains("dona@exemplo.org"),
        "o Debug mostra a conta: {texto}"
    );
    assert!(
        !texto.contains("senha-que-nao-vaza"),
        "o Debug NÃO mostra a senha: {texto}"
    );
}
