//! O binário de boot pelos olhos de fora: sobe o store, reporta o
//! estado e resolve o caminho na ordem `--store` → `SERENO_STORE`
//! → padrão (casos da fase 7: `main` e `caminho_do_store` não
//! tinham cobertura).

#[path = "comum/mod.rs"]
mod comum;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

use comum::*;
use sereno::store::Store;

static CONTADOR: AtomicU32 = AtomicU32::new(0);

fn rodar() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_sereno"));
    cmd.env_remove("SERENO_STORE");
    cmd
}

fn saida_texto(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn erro_texto(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

/// Diretório temporário vazio e exclusivo pra servir de cwd.
fn diretorio_de_trabalho(rotulo: &str) -> PathBuf {
    let n = CONTADOR.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "sereno-bin-{}-{n}-{rotulo}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn binario_sobe_pelo_arg_e_reporta_o_estado() {
    let caminho = caminho_store("bin-arg");
    let output = rodar().arg("--store").arg(&caminho).output().unwrap();
    assert!(output.status.success(), "stderr: {}", erro_texto(&output));
    let texto = saida_texto(&output);
    assert!(texto.contains("store pronto"), "saída: {texto}");
    assert!(texto.contains("esquema v8"), "saída: {texto}");
    assert!(texto.contains("ainda não publicado"), "saída: {texto}");
    assert!(
        texto.contains(&caminho.display().to_string()),
        "sem o caminho pedido: {texto}"
    );
    assert!(caminho.exists());
}

#[test]
fn binario_usa_a_env_quando_nao_tem_arg() {
    let caminho = caminho_store("bin-env");
    let cwd = diretorio_de_trabalho("env");
    let output = rodar()
        .env("SERENO_STORE", &caminho)
        .current_dir(&cwd)
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", erro_texto(&output));
    assert!(caminho.exists());
    // E não criou o padrão no cwd.
    assert!(!cwd.join("sereno.sqlite").exists());
}

/// Env vazia é como env ausente: cai pro padrão `sereno.sqlite`
/// no diretório corrente (mutante: o `!` de `!valor.is_empty()`
/// apagado — vazio viraria o caminho).
#[test]
fn binario_com_env_vazia_usa_o_padrao_do_cwd() {
    let cwd = diretorio_de_trabalho("padrao");
    let output = rodar()
        .env("SERENO_STORE", "")
        .current_dir(&cwd)
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", erro_texto(&output));
    assert!(cwd.join("sereno.sqlite").exists());
}

/// Com hash de bundle registrado, o relatório muda: é o ramo
/// `Ok(Some(_))` do boot (mutante: o ramo apagado).
#[test]
fn binario_reporta_bundle_registrado() {
    let caminho = caminho_store("bin-bundle");
    let (mut store, _) = abrir_com_conta(&caminho);
    store.registrar_bundle_hash("cafe0123").unwrap();
    drop(store);
    let output = rodar().arg("--store").arg(&caminho).output().unwrap();
    assert!(output.status.success(), "stderr: {}", erro_texto(&output));
    let texto = saida_texto(&output);
    assert!(texto.contains("publicado e registrado"), "saída: {texto}");
}

/// Store travado por outro escritor: exit 1 e o estágio nomeado
/// no stderr.
#[test]
fn binario_recusa_store_em_uso() {
    let caminho = caminho_store("bin-uso");
    let (store, _) = abrir_com_conta(&caminho);
    drop(store);
    let outro = rusqlite::Connection::open(&caminho).unwrap();
    outro.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let output = rodar().arg("--store").arg(&caminho).output().unwrap();
    assert!(!output.status.success());
    let texto = erro_texto(&output);
    assert!(texto.contains("store-em-uso"), "stderr: {texto}");
    outro.execute_batch("ROLLBACK").unwrap();
}
