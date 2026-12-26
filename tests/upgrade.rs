//! Teste de upgrade permanente (store.md §4.1): cada fixture de
//! versão de esquema abre com o migrador atual, roda até a versão
//! corrente, e prova — (a) o esquema final é o esperado; (b) todas
//! as linhas sobrevivem, conteúdo de segredo byte a byte; (c) o
//! bundle reconstruído do fixture migrado é idêntico ao de antes da
//! migração.

#[path = "comum/mod.rs"]
mod comum;

use std::collections::BTreeMap;

use comum::*;
use rusqlite::Connection;
use rusqlite::types::Value;
use sereno::store::Store;
use sereno::store::migracoes;

/// Fotografia de um banco: por tabela, as colunas e as linhas como
/// valores, numa forma comparável.
type Fotografia = BTreeMap<String, (Vec<String>, Vec<Vec<Value>>)>;

fn fotografar(conn: &Connection) -> Fotografia {
    let mut tabelas: Vec<String> = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master
                 WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
                 ORDER BY name",
            )
            .unwrap();
        let linhas = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
        for nome in linhas {
            tabelas.push(nome.unwrap());
        }
    }
    let mut foto = Fotografia::new();
    for tabela in tabelas {
        let colunas: Vec<String> = conn
            .prepare(&format!("PRAGMA table_info({tabela})"))
            .unwrap()
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .map(|c| c.unwrap())
            .collect();
        let lista = colunas.join(", ");
        let mut stmt = conn
            .prepare(&format!("SELECT {lista} FROM {tabela}"))
            .unwrap();
        let n = colunas.len();
        let linhas = stmt
            .query_map([], |row| {
                let mut valores = Vec::with_capacity(n);
                for i in 0..n {
                    valores.push(row.get::<_, Value>(i)?);
                }
                Ok(valores)
            })
            .unwrap()
            .map(|l| l.unwrap())
            .collect();
        foto.insert(tabela, (colunas, linhas));
    }
    foto
}

/// Toda linha da fotografia `antes` (projetada nas colunas que ela
/// tinha) tem de existir na fotografia `depois`.
fn afirmar_linhas_sobrevivem(antes: &Fotografia, depois: &Fotografia) {
    for (tabela, (colunas, linhas)) in antes {
        if tabela == "_migracoes" {
            continue; // o migrador acrescenta linhas por desenho
        }
        let (colunas_depois, linhas_depois) = depois
            .get(tabela)
            .unwrap_or_else(|| panic!("tabela {tabela} sumiu no upgrade"));
        let indices: Vec<usize> = colunas
            .iter()
            .map(|c| {
                colunas_depois
                    .iter()
                    .position(|d| d == c)
                    .unwrap_or_else(|| panic!("coluna {tabela}.{c} sumiu no upgrade"))
            })
            .collect();
        let projetadas: Vec<Vec<Value>> = linhas_depois
            .iter()
            .map(|linha| indices.iter().map(|&i| linha[i].clone()).collect())
            .collect();
        for linha in linhas {
            assert!(
                projetadas.contains(linha),
                "linha de {tabela} não sobreviveu ao upgrade: {linha:?}"
            );
        }
    }
}

/// Os bytes canônicos do bundle lidos por SQL cru (antes da
/// migração, quando o `Store` ainda não abriu o banco).
fn bundle_cru(conn: &Connection) -> Vec<u8> {
    let (device_id, publica): (i64, Vec<u8>) = conn
        .query_row(
            "SELECT device_id, publica FROM device_identidade WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let (spk_id, spk_publica, assinatura): (i64, Vec<u8>, Vec<u8>) = conn
        .query_row(
            "SELECT spk_id, publica, assinatura FROM signed_prekeys
             WHERE aposentada_em IS NULL ORDER BY spk_id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    // Todas as prekeys, consumidas ou não: é o material completo
    // que `material_bundle` reúne (a marcação de consumo não muda o
    // bundle reconstruído — garantia da §6.1).
    let mut stmt = conn
        .prepare("SELECT prekey_id, publica FROM one_time_prekeys ORDER BY prekey_id")
        .unwrap();
    let prekeys: Vec<(i64, Vec<u8>)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(|l| l.unwrap())
        .collect();
    let material = sereno::store::MaterialBundle {
        device_id,
        perfil: sereno::store::Perfil::Legado,
        algoritmo: sereno::store::Algoritmo::X25519,
        identidade_publica: publica,
        spk_id,
        spk_publica,
        spk_assinatura: assinatura,
        prekeys_publicas: prekeys,
    };
    montar_bundle(&material)
}

#[test]
fn upgrade_de_cada_versao_de_esquema() {
    for versao in 1..=migracoes::VERSAO_ATUAL {
        let caminho = copia_do_fixture(versao);
        let crua = Connection::open(&caminho).unwrap();
        let antes = fotografar(&crua);
        let bundle_antes = if versao >= 2 {
            Some(bundle_cru(&crua))
        } else {
            None
        };
        drop(crua);

        // Abre com o produto: migra até a versão corrente.
        let store = Store::abrir(&caminho).unwrap();
        assert_eq!(
            store.versao_esquema().unwrap(),
            migracoes::VERSAO_ATUAL,
            "fixture v{versao} não chegou à versão corrente"
        );

        let crua = Connection::open(&caminho).unwrap();
        let depois = fotografar(&crua);
        afirmar_linhas_sobrevivem(&antes, &depois);

        if let Some(bundle) = bundle_antes {
            let material = store
                .material_bundle()
                .unwrap()
                .expect("material do bundle após upgrade");
            assert_eq!(
                montar_bundle(&material),
                bundle,
                "bundle do fixture v{versao} divergiu na migração"
            );
        }
        drop(store);
    }
}
