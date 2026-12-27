//! A conferência mecânica da decisão de pilha (sereno#4,
//! aceite do sereno#9): a árvore de dependências **não** contém
//! `chrono` — nem as crates recusadas que o trariam
//! (`xmpp-parsers`, `tokio-xmpp`). É este teste que o CI roda
//! com a suíte.

#[test]
fn arvore_sem_chrono_nem_a_pilha_recusada() {
    let lock = std::fs::read_to_string(format!(
        "{}/Cargo.lock",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("ler o Cargo.lock");
    for proibido in ["chrono", "xmpp-parsers", "tokio-xmpp"] {
        let marcador = format!("name = \"{proibido}\"");
        assert!(
            !lock.contains(&marcador),
            "a árvore contém {proibido}, contra a decisão do sereno#4"
        );
    }
    // E a pilha adotada está presente (o teste não passa no vazio).
    for adotada in ["minidom", "rxml", "jid", "sasl"] {
        let marcador = format!("name = \"{adotada}\"");
        assert!(lock.contains(&marcador), "a árvore devia ter {adotada}");
    }
}
