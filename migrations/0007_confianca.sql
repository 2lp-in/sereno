-- Migração 0007 — feature confiança (docs/dev/api.md §4.8).
-- Confiança por (conta, jid, device): `desconhecida` é o padrão
-- (ausência de linha), `verificada` é ela ter conferido o
-- fingerprint, `revogada` tem efeito de protocolo — o fan-out exclui
-- o device revogado e mensagem dele é recusada com evento nomeado.

CREATE TABLE confianca (
    conta_id INTEGER NOT NULL REFERENCES contas (id),
    jid_remoto TEXT NOT NULL,
    device_remoto_id INTEGER NOT NULL,
    estado TEXT NOT NULL CHECK (estado IN ('desconhecida', 'verificada', 'revogada')),
    atualizada_em TEXT NOT NULL,
    PRIMARY KEY (conta_id, jid_remoto, device_remoto_id)
) STRICT;
