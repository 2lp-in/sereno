-- Migração 0008 — marcador de leitura por conversa (docs/dev/api.md
-- §4.4). Leitura é da conta, não da sessão: `lida_ate` é um marcador
-- por conversa da conta, e `nao_lidas` deriva dele. O valor é o id
-- opaco de mensagem da API (§4.4 da api.md) — o store o guarda como
-- texto, sem interpretar.

CREATE TABLE leitura (
    conta_id INTEGER NOT NULL REFERENCES contas (id),
    jid_remoto TEXT NOT NULL,                -- bare JID do par (a conversa)
    lida_ate TEXT NOT NULL,                  -- id opaco da última mensagem lida
    atualizada_em TEXT NOT NULL,
    PRIMARY KEY (conta_id, jid_remoto)
) STRICT;
