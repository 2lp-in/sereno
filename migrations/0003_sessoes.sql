-- Migração 0003 — feature sessões OMEMO (docs/dev/store.md §3.3).
-- Uma linha por (conta, device remoto, perfil): é a unidade do
-- fan-out multi-device. `estado` é opaco pro store; quem serializa é
-- o módulo do perfil, e `formato_versao` é a versão daquele formato.
-- `dispositivos_remotos` é cache reconstruível da devicelist (PEP).

CREATE TABLE sessoes (
    conta_id INTEGER NOT NULL REFERENCES contas (id),
    jid_remoto TEXT NOT NULL,                -- bare JID do contato
    device_remoto_id INTEGER NOT NULL,       -- device OMEMO do contato
    perfil TEXT NOT NULL CHECK (perfil IN ('legado', 'omemo2')),
    estado BLOB NOT NULL,                    -- estado do ratchet serializado (§3.3.1 da spec)
    formato_versao INTEGER NOT NULL,         -- versão do formato de `estado`
    criada_em TEXT NOT NULL,
    atualizada_em TEXT NOT NULL,
    ultima_mensagem_em TEXT,
    PRIMARY KEY (conta_id, jid_remoto, device_remoto_id, perfil)
) STRICT;

CREATE TABLE dispositivos_remotos (
    conta_id INTEGER NOT NULL REFERENCES contas (id),
    jid_remoto TEXT NOT NULL,
    device_remoto_id INTEGER NOT NULL,
    visto_em TEXT NOT NULL,                  -- última devicelist que o anunciou
    ativo INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1)),
    PRIMARY KEY (conta_id, jid_remoto, device_remoto_id)
) STRICT;
