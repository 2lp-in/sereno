-- Migração 0001 — meta e contas (docs/dev/store.md §3.0 e §3.1).
-- A versão do esquema não vive aqui: vive na tabela de controle do
-- migrador. `store_formato` é a versão do formato lógico do store.

CREATE TABLE meta (
    chave TEXT PRIMARY KEY NOT NULL,
    valor TEXT NOT NULL
) STRICT;

INSERT INTO meta (chave, valor) VALUES ('store_formato', '1');

CREATE TABLE contas (
    id INTEGER PRIMARY KEY,
    jid TEXT NOT NULL UNIQUE,          -- bare JID atual da conta servida
    rotulo TEXT,                       -- nome de exibição local, opcional
    criada_em TEXT NOT NULL
) STRICT;
