-- Migração 0004 — feature entrega (docs/dev/store.md §3.4; o formato
-- do `conteudo` e a semântica entregue → confirmada foram fechados
-- pela spec da API, docs/dev/api.md §9). Linha `pendente` nunca é
-- apagada por faxina; saída pendente encontrada no restart é marcada
-- `falha` (não reenvia sozinha) — a transição é operação do store,
-- quem a dispara no boot é o serviço.

CREATE TABLE entrega (
    id INTEGER PRIMARY KEY,
    conta_id INTEGER NOT NULL REFERENCES contas (id),
    direcao TEXT NOT NULL CHECK (direcao IN ('entrada', 'saida')),
    jid_remoto TEXT NOT NULL,
    stanza_id TEXT,                          -- id da stanza de origem, quando houver
    conteudo TEXT NOT NULL,                  -- entrada: texto em claro já decifrado;
                                             -- saida: texto a cifrar (formato da API)
    estado TEXT NOT NULL DEFAULT 'pendente'
        CHECK (estado IN ('pendente', 'entregue', 'confirmada', 'falha')),
    tentativas INTEGER NOT NULL DEFAULT 0,
    criada_em TEXT NOT NULL,
    entregue_em TEXT,
    confirmada_em TEXT
) STRICT;

CREATE INDEX entrega_pendentes ON entrega (conta_id, estado, id);
