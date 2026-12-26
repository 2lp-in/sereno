-- Migração 0005 — feature eventos de decifragem (docs/dev/store.md
-- §3.5). Recusa de decifragem é evento logável com estágio nomeado,
-- nunca crash. `stanza_crua` só em recusa: é o <encrypted> como
-- chegou pelo fio (payload cifrado — guardá-la não expõe conteúdo).

CREATE TABLE decifragem_eventos (
    id INTEGER PRIMARY KEY,
    conta_id INTEGER NOT NULL REFERENCES contas (id),
    jid_remoto TEXT NOT NULL,
    device_remoto_id INTEGER,                -- NULL quando nem isso se sabe
    perfil TEXT NOT NULL CHECK (perfil IN ('legado', 'omemo2')),
    direcao TEXT NOT NULL CHECK (direcao IN ('entrada', 'saida')),
    resultado TEXT NOT NULL CHECK (resultado IN ('ok', 'recusa')),
    estagio TEXT,                            -- NULL sse resultado = 'ok'
    stanza_crua TEXT,                        -- o <encrypted> como chegou (só recusa)
    criada_em TEXT NOT NULL
) STRICT;

CREATE INDEX decifragem_eventos_recentes
    ON decifragem_eventos (conta_id, criada_em);
