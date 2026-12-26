-- Migração 0006 — feature sessões de cliente (docs/dev/api.md §2.7).
-- Feature nova criada pela spec da API: tabela própria, guardando o
-- registro da sessão (§2.2 da api.md) e o SHA-256 do token — o token
-- em claro nunca persiste (§2.3 da api.md). Escopos são imutáveis
-- depois da emissão: mudar escopo é emitir sessão nova.

CREATE TABLE sessoes_cliente (
    id TEXT PRIMARY KEY NOT NULL,            -- identificador opaco gerado pelo Sereno
    conta_id INTEGER NOT NULL REFERENCES contas (id),
    casca TEXT NOT NULL CHECK (casca IN ('lauda', 'autonomo', 'embutido')),
    origem TEXT NOT NULL,                    -- origem observada pelo servidor, nunca declarada
    escopos TEXT NOT NULL,                   -- JSON: subconjunto do vocabulário da api.md §2.4
    token_hash TEXT NOT NULL UNIQUE,         -- SHA-256 hex do token opaco
    criada_em TEXT NOT NULL,
    expira_em TEXT NOT NULL,
    ultimo_uso_em TEXT NOT NULL,
    revogada_em TEXT                         -- NULL enquanto vigente
) STRICT;

CREATE INDEX sessoes_cliente_conta ON sessoes_cliente (conta_id, revogada_em);
