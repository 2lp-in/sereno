-- Migração 0002 — feature identidade (docs/dev/store.md §3.2).
-- Identidade é singleton por store: trocar de identidade é destruir
-- o store, não atualizar a linha. Signed prekey aposentada não é
-- apagada (janela de graça de 30 dias); consumo de prekey é marcação,
-- nunca DELETE imediato.

CREATE TABLE device_identidade (
    id INTEGER PRIMARY KEY CHECK (id = 1),   -- singleton por store
    conta_id INTEGER NOT NULL REFERENCES contas (id),
    device_id INTEGER NOT NULL,              -- id OMEMO deste device
    perfil TEXT NOT NULL CHECK (perfil IN ('legado', 'omemo2')),
    algoritmo TEXT NOT NULL CHECK (algoritmo IN ('ed25519', 'x25519')),
    segredo BLOB NOT NULL,                   -- semente Ed25519 (v2) ou privada da identidade (legado)
    publica BLOB NOT NULL,                   -- chave pública da identidade, na forma do perfil
    criada_em TEXT NOT NULL
) STRICT;

CREATE TABLE signed_prekeys (
    spk_id INTEGER PRIMARY KEY,
    conta_id INTEGER NOT NULL REFERENCES contas (id),
    segredo BLOB NOT NULL,
    publica BLOB NOT NULL,
    assinatura BLOB NOT NULL,                -- assinatura da identidade sobre a pública do spk
    criada_em TEXT NOT NULL,
    aposentada_em TEXT                       -- NULL = vigente
) STRICT;

CREATE TABLE one_time_prekeys (
    prekey_id INTEGER NOT NULL,
    conta_id INTEGER NOT NULL REFERENCES contas (id),
    segredo BLOB NOT NULL,
    publica BLOB NOT NULL,
    criada_em TEXT NOT NULL,
    consumida_em TEXT,                       -- NULL = disponível
    PRIMARY KEY (conta_id, prekey_id)
) STRICT;
