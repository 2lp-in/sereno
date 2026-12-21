# Spec — Store persistente do Sereno

**Ticket:** sereno#3 (`feat(sereno): store persistente — SQLite, migrações
aditivas, tabelas por feature`)
**Produto:** Sereno, o bouncer XMPP cuja cliente é a Prosa (ticket-mãe:
lauda#249)
**Natureza:** documentação permanente (GOSPLAN: a spec vive em `docs/`,
não em arquivo efêmero por ticket). Este arquivo é a spec vigente do
store; a implementação é ticket posterior a ela.
**Status:** spec vigente, pronta pra virar ticket de implementação

## Fontes e âncoras

Cada escolha desta spec está ancorada numa de três fontes, citada no ponto:

- **[A] Precedente do archelon** — survey do `mirrors/archelon`
  (2026-12-21, acesso de leitura via tulipa-infra#238; a referência de
  protocolo derivada dele vive em `docs/dev/referencia-protocolo.md`,
  sereno#5) e o código dele (migrações `0030`–`0038`,
  `crates/archelon-db/src/lib.rs`, `AGENTS.md` do upstream). A **forma** é
  dele; o conteúdo é nosso — lá não há chave OMEMO nenhuma.
- **[S] Prova do spike** — crates `omemo`/`omemo2` do spike do bouncer
  (lauda#228/#231) e o diagnóstico de bancada do lauda#231. O que o spike
  demonstrou em bancada vira requisito permanente aqui.
- **[R] Requisito do produto** — lauda#249 (persistência como requisito de
  nascença) e lauda#231 (o custo demonstrado de não persistir).

## 1. O requisito

O Sereno é um device XMPP sempre-ligado que **é** endpoint OMEMO: a
identidade, as chaves e as sessões moram nele. O diagnóstico do #231 provou
o que acontece quando esse estado é efêmero [S][R]:

- bundle novo a cada restart invalida toda sessão que qualquer cliente
  abriu contra o bundle anterior;
- cliente bem-comportado **repete o key exchange da sessão morta**
  (XEP-0384 §4.3) em vez de reconstruir a sessão, e a decifragem vira
  criptograficamente impossível — a recusa cai no estágio
  `nascimento-da-sessao-x3dh-ou-mac`;
- recusa sem estágio nomeado não distingue "sessão raiz de bundle morto"
  de divergência de protocolo, e custou um diagnóstico inteiro.

Portanto, neste store, persistir não é durabilidade de dados: é
**requisito de protocolo**. As garantias da §6 são a forma executável
desse requisito.

Fora de escopo (do próprio ticket): implementação (ticket posterior a
esta spec) e sincronização/backup do store (decisão separada, no desenho
de deploy).

## 2. Princípios

1. **Um único arquivo SQLite** [A]. Um arquivo só = uma transação pode
   cobrir features diferentes — e o nascimento de uma sessão precisa
   cobrir consumo de prekey + criação de sessão + avanço de ratchet na
   mesma transação (§5).
2. **Migrações aditivas versionadas, nunca editadas depois de
   publicadas** [A — regra literal do `AGENTS.md` do archelon:
   "Additive-only migrations: never edit a committed migration"].
3. **Tabelas por feature** [A — migrações `0030`–`0038` do archelon, uma
   por feature XMPP]. Cada feature do Sereno tem suas tabelas e sua
   migração; nenhuma tabela mistura conteúdo de duas features.
4. **Nada chaveado por identificador volátil** [A — o archelon não
   chaveia nada pelo JID da dona, "the data stays theirs if
   `server.domain` changes"]. Aqui: a conta é referenciada por um
   `conta_id` interno e estável; o JID é atributo, não chave. Se a conta
   trocar de domínio/JID, identidade e sessões sobrevivem.
5. **Tabelas `STRICT`, timestamps em texto ISO-8601 UTC** [A — DDL das
   migrações `0030`/`0034`].
6. **Estado de sessão OMEMO é persistente; estado de stream (XEP-0198)
   não é este store.** O archelon não persiste stream management
   (contadores e fila vivem em memória, retomáveis por 5 min) [A] — e
   isso está certo *pra stream*. Sessão OMEMO é estado de protocolo de
   longa duração: confundi-los foi a causa do #231 [S]. Se a pilha XMPP
   (sereno#4) quiser persistir SM, é decisão e tabela dela, não desta
   spec (ver §9).

## 3. Esquema por feature

DDL ilustrativo-normativo: nomes, colunas, tipos e restrições são a
spec; detalhes de sintaxe são da implementação. `BLOB` de segredo segue
a §7. Toda tabela tem `criada_em`/`atualizada_em` quando a linha tem
história, omitidos aqui só onde não agregam.

### 3.0 Meta (migração 0001)

```sql
CREATE TABLE meta (
    chave TEXT PRIMARY KEY NOT NULL,
    valor TEXT NOT NULL
) STRICT;
```

Chaves definidas:

| chave | valor |
|---|---|
| `store_formato` | `1` (versão do formato lógico deste store) |
| `bundle_hash` | SHA-256 hex do bundle atualmente publicado (ver §6.2) |
| `criado_por_versao` | versão do Sereno que criou o banco |

A versão do **esquema** não vive aqui: vive na tabela de controle das
migrações (§4).

### 3.1 Contas (migração 0001)

O Sereno nasce monousuária [R, lauda#249], mas nenhuma tabela usa o JID
como chave (princípio 4). `contas` terá uma linha na prática; o desenho
não finge que JID é identidade estável.

```sql
CREATE TABLE contas (
    id INTEGER PRIMARY KEY,
    jid TEXT NOT NULL UNIQUE,          -- bare JID atual da conta servida
    rotulo TEXT,                       -- nome de exibição local, opcional
    criada_em TEXT NOT NULL
) STRICT;
```

### 3.2 Feature identidade (migração 0002)

A identidade do device e o material público/privado que compõe o
bundle. É a tradução em tabelas do que o `export_state` do spike guarda
em texto [S — `omemo2/src/lib.rs`, `export_state`/`import_state`]:
`device_id`, `spk_id`, semente da identidade, segredo do spk, segredos
das prekeys.

```sql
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
```

Decisões embutidas:

- **Identidade é singleton por store** (`CHECK (id = 1)`): o Sereno é um
  device de uma conta [R]. Trocar de identidade é destruir o store, não
  atualizar a linha — qualquer código que tente um segundo `INSERT`
  falha na restrição, em voz alta (fail-fast, sem fallback).
- **`algoritmo` e `perfil` são colunas, não convenção**: o perfil legado
  (dziber-omemo, X25519) [S — crate `omemo`] e o perfil v2 (identidade
  Ed25519 nativa) [S — crate `omemo2`] guardam formas diferentes de
  chave. O store registra qual é; quem lê não adivinha.
- **Signed prekey aposentada não é apagada**: `aposentada_em` marca a
  rotação. Um kex que referencia um `spk_id` aposentado dentro da
  janela de graça ainda decifra; fora dela, a recusa é o estágio
  `kex-spk-id-divergente` (§3.5). Janela de graça: **30 dias** após a
  aposentadoria, a linha pode ser removida por faxina (§8). Rotação de
  spk em si (quando, por quê) é política do módulo OMEMO, não desta
  spec; o store só garante que histórico e vigente coexistem.
- **Consumo de prekey é marcação, nunca `DELETE` imediato**: o consumo
  grava `consumida_em` na mesma transação que cria a sessão (§5). A
  linha consumida permanece (auditoria e defesa contra replay de kex) e
  só sai na faxina (§8). Um kex que referencia prekey desconhecida ou
  já consumida recusa com `kex-prekey-desconhecida` [S].

### 3.3 Feature sessões (migração 0003)

Uma linha por (conta, device remoto), onde "device remoto" = (bare JID,
device id) — é a chave natural das sessões nos dois perfis [S —
`Device2.sessions: HashMap<JID, HashMap<device_id, Session2>>`;
dziber-omemo idem por (JID, device)] e é a unidade do fan-out
multi-device [R, lauda#227 decisão 5]: cifrar pra um contato é iterar
as linhas dele.

```sql
CREATE TABLE sessoes (
    conta_id INTEGER NOT NULL REFERENCES contas (id),
    jid_remoto TEXT NOT NULL,                -- bare JID do contato
    device_remoto_id INTEGER NOT NULL,       -- device OMEMO do contato
    perfil TEXT NOT NULL CHECK (perfil IN ('legado', 'omemo2')),
    estado BLOB NOT NULL,                    -- estado do ratchet serializado (§3.3.1)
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
```

`dispositivos_remotos` é **cache** da devicelist publicada via PEP
[S — `Device2.device_lists`]: não é segredo, é reconstruível
reconsultando o PEP, e persiste pra que o fan-out funcione e seja
auditável mesmo antes de qualquer sincronização nova. Perder esta
tabela degrada (reconsulta), não quebra sessão.

#### 3.3.1 Formato do `estado` serializado

O store trata `estado` como **opaco**: quem serializa/desserializa é o
módulo do perfil, e `formato_versao` é a versão *daquele* formato —
bump de formato de sessão não é migração de esquema, é conversão na
leitura pelo módulo do perfil (com recusa nomeada se a versão for
desconhecida, §3.5). O que cada perfil precisa que sobreviva ao
round-trip, ancorado no código do spike:

- **omemo2** [S — `Session2`, `omemo2/src/lib.rs`]: `root_key`; par de
  ratchet próprio (`our_ratchet`) e pública de ratchet do par
  (`their_ratchet`); cadeia de envio (`sending`: chain key + contador)
  e de recebimento por pública remota (`receiving`); chaves de mensagem
  puladas (`skipped`: pública do ratchet, contador, message keys); AD
  da sessão (IK iniciador ‖ IK par, forma Ed25519); identidades Ed
  local e remota; kex pendente (`pending`), se houver.
- **legado**: o registro de sessão exatamente como a dziber-omemo o
  serializa pro `Store` dela [S — crate `omemo` usa `MemoryStore`; o
  Sereno implementa o mesmo trait sobre este store]. O conteúdo é da
  crate; o store guarda os bytes e a `formato_versao` que a crate
  declarar.

Regra dura: **nenhum campo de sessão vive só em memória entre
mensagens.** Processou uma mensagem (cifrou ou decifrou), o estado novo
está gravado antes de qualquer efeito externo (§5). É a negação direta
do desenho que causou o #231 [S][R].

### 3.4 Feature entrega (migração 0004)

Fila e estado de entrega entre o bouncer e o cliente (o Lauda). O
bouncer decifra; o cliente pode estar fora do ar. O que o bouncer
decifrou ou recebeu pra cifrar não se perde porque o cliente não
buscou.

```sql
CREATE TABLE entrega (
    id INTEGER PRIMARY KEY,
    conta_id INTEGER NOT NULL REFERENCES contas (id),
    direcao TEXT NOT NULL CHECK (direcao IN ('entrada', 'saida')),
    jid_remoto TEXT NOT NULL,
    stanza_id TEXT,                          -- id da stanza de origem, quando houver
    conteudo TEXT NOT NULL,                  -- envelope em claro já decifrado (entrada)
                                             -- ou texto a cifrar (saida), formato da API
    estado TEXT NOT NULL DEFAULT 'pendente'
        CHECK (estado IN ('pendente', 'entregue', 'confirmada', 'falha')),
    tentativas INTEGER NOT NULL DEFAULT 0,
    criada_em TEXT NOT NULL,
    entregue_em TEXT,
    confirmada_em TEXT
) STRICT;
CREATE INDEX entrega_pendentes ON entrega (conta_id, estado, id);
```

Decisões embutidas:

- `conteudo` de entrada é **texto em claro decifrado** — é o produto do
  bouncer, é pra isso que ele existe [R, lauda#227]. Ele não é "chave"
  (§7), mas é conteúdo privado da usuária: vive sob as mesmas regras de
  arquivo (§7.2) e nunca aparece em log (só id e estado).
- `saida` registra a intenção antes do envio: o cliente confirma o
  envio só depois de a linha existir. Se o processo morre entre o
  pedido do cliente e a stanza sair, o restart encontra a linha
  `pendente` e o comportamento é definido: **não reenvia sozinho** —
  marca `falha` com evento (§3.5) e o cliente decide. Reenvio
  automático de mensagem OMEMO fora de ordem com o ratchet é pior que
  a falha explícita.
- `confirmada` (saída) = ack do servidor/cliente conforme a semântica
  que a pilha XMPP expuser — **dependência do sereno#4** (§9): o store
  guarda o estado; quem define a transição `entregue → confirmada` é o
  módulo de transporte.
- Retenção: linha entregue/confirmada sai na faxina (§8). Linha
  `pendente` **nunca** é apagada por faxina.

### 3.5 Feature eventos de decifragem (migração 0005)

O log permanente do requisito "recusa de decifragem é evento logável
com estágio nomeado, nunca crash" [R][S].

```sql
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
```

- **Estágios nomeados** — o vocabulário é o que a bancada do #231
  fixou [S — `decrypt_message_traced`, `omemo2/src/lib.rs`]. Recusa
  nova sem estágio novo nomeado nesta lista é defeito da spec, não
  detalhe de implementação:
  `sem-jid-proprio`, `sem-grupo-de-chaves-pro-nosso-jid`,
  `sem-slot-pro-nosso-device`, `kex-decode`, `kex-sessao-sumiu`,
  `kex-spk-id-divergente`, `kex-prekey-desconhecida`,
  `nascimento-da-sessao-x3dh-ou-mac`,
  `kex-repetido-mensagem-autenticada`, `sem-sessao-pro-remetente`,
  `mensagem-autenticada-mac-ou-aes`, `sem-payload`,
  `payload-hmac-ou-aes`, `sce-utf8`, `sce-xml`, `sce-estrutura`,
  `estado-formato-desconhecido` (sessão gravada em `formato_versao`
  que o binário não lê, §3.3.1),
  `sessao-raiz-de-bundle-morto` (reservado: kex cuja raiz é um bundle
  que este store nunca publicou — o retrato exato do #231, detectável
  quando o `spk_id` não consta nem como vigente nem como aposentado).
  Pro perfil legado, o módulo mapeia as recusas da dziber-omemo pros
  mesmos estágios quando houver correspondência, e propõe estágios
  novos via alteração desta spec quando não houver.
- **`stanza_crua` só em recusa** [S — a ausência da stanza real das
  18:25 tornou o diagnóstico do #231 indireto; o receiver do spike
  passou a imprimi-la *antes* de decifrar]. A stanza é payload cifrado
  — guardá-la não expõe conteúdo (§7) — e é o artefato que transforma
  a próxima divergência em bancada local em vez de janela viva.
  Sucesso não guarda stanza (o conteúdo decifrado já vive em
  `entrega`).
- **Nunca crash**: o caminho de decifragem escreve o evento e segue;
  evento que não consegue ser escrito (store indisponível) é falha de
  boot/operação, não da mensagem — o processo não processa mensagem
  sem store (§5).

## 4. Migrações

Forma [A — archelon: arquivos `NNNN_descricao.sql` em `migrations/`,
embarcados no binário via `sqlx::migrate!`, aplicados numa conexão
própria antes de servir, com o banco posto em WAL antes
(`archelon-db/src/lib.rs`)]:

1. Arquivos SQL numerados em sequência sem buracos:
   `0001_meta_contas.sql`, `0002_identidade.sql`, `0003_sessoes.sql`,
   `0004_entrega.sql`, `0005_decifragem_eventos.sql`, embarcados no
   binário. Migração nova = arquivo novo com o próximo número.
2. **Aditiva, sempre**: permitidos `CREATE TABLE`, `CREATE INDEX`,
   `ALTER TABLE ... ADD COLUMN` (com `DEFAULT` que valha pras linhas
   existentes) e tabelas novas. Proibidos: editar migração já
   publicada, `DROP`, `RENAME`, mudar tipo/semântica de coluna
   existente, backfill que reescreva segredo.
   - Ressalva herdada [A — `AGENTS.md` do archelon, #183 deles]:
     `ADD COLUMN` em tabela `STRICT` grande relê a tabela inteira.
     Neste store as tabelas são pequenas por desenho (monousuária),
     mas se um dia uma crescer, a saída é **tabela nova chaveada pelo
     id da linha**, não `ADD COLUMN` — registrado pra não ser
     redescoberto.
3. Aplicação: no boot, antes de aceitar qualquer trabalho, numa
   conexão dedicada, cada migração na sua transação, com a versão
   aplicada registrada em tabela de controle (a do migrador usado).
   Falha em qualquer migração = **o processo não sobe** (fail-fast,
   erro nomeando a migração). Store pela metade não é estado válido.
4. O banco abre em **WAL** [A] — o processo é escritor único, mas WAL
   é o que permite leitura de diagnóstico (ex.: inspeção manual do
   log de eventos) sem travar o serviço.
5. A escolha da crate de acesso (sqlx, rusqlite, …) é **decisão de
   implementação, não de spec** — o que a spec fixa é o mecanismo
   acima (SQL numerado embarcado, transacional, fail-fast). Qualquer
   crate que não sustente o mecanismo está fora.

### 4.1 Teste de upgrade (permanente)

Toda migração nova nasce com o seu teste, e o teste fica na suíte:

1. Um **fixture de banco** por versão de esquema relevante, guardado
   no repo (`tests/fixtures/store-v<N>.sqlite`), gerado aplicando as
   migrações até `N` e populando linhas representativas de **todas**
   as features — incluindo identidade, prekey consumida e sessão com
   estado real serializado.
2. O teste abre o fixture com o migrador atual, roda até a versão
   corrente e afirma: (a) esquema final é o esperado; (b) **todas as
   linhas sobrevivem** — contagem e conteúdo de segredo byte a byte;
   (c) o bundle reconstruído a partir do fixture migrado é idêntico
   ao reconstruído antes da migração (amarra com §6).
3. Sem fixture + teste, a migração não entra. Upgrade sem prova é o
   #231 em câmera lenta: o defeito só aparece na primeira mensagem
   depois do restart.

## 5. Transações e ordem de escrita

Regras que a implementação não pode negociar:

1. **Nascimento de sessão é uma transação**: marcar a prekey
   consumida + inserir a sessão nascida do X3DH + gravar o evento
   `ok` — ou tudo, ou nada. Crash no meio não pode deixar prekey
   consumida sem sessão (o par repete o kex e cai em
   `kex-prekey-desconhecida` sobre uma sessão que existiu) nem sessão
   sem consumo (prekey reutilizável = replay).
2. **Avanço de ratchet grava antes do efeito externo**: decifrou →
   grava o estado novo da sessão → só então entrega ao cliente /
   confirma ao transporte. Cifrou → grava → só então a stanza sai.
   Inverter a ordem reabre a janela do #231: o estado "novo" morre com
   o processo e a próxima mensagem do par referencia um ratchet que,
   pro store, nunca existiu.
3. **Recusa também é escrita**: o evento de recusa (§3.5) é gravado
   na mesma passada que recusa a mensagem; a sessão existente **não**
   é tocada por mensagem recusada (estado só avança com sucesso —
   regra do próprio Double Ratchet, e é o que o controle da bancada
   provou [S]).
4. Escritor único: um processo Sereno por arquivo de store. Segundo
   processo no mesmo arquivo é erro de operação detectado no boot
   (lock do SQLite), não modo de funcionamento.

## 6. Garantia de restart (teste mecânico permanente)

A prova que o spike ganhou na bancada do #231 [S —
`estado_persistido_mantem_o_bundle_entre_encarnacoes`,
`omemo2/tests/bancada_231.rs`] vira requisito permanente do produto,
em nível de store:

### 6.1 O teste

Na suíte, rodando a cada mudança que toque store ou OMEMO:

1. Cria store temporário; gera identidade, spk e prekeys; monta o
   bundle público a partir do store; anota os bytes.
2. Abre uma sessão com um device de teste e processa uma mensagem
   (nascimento + decifragem).
3. **Fecha tudo** (drop da conexão, fim do "processo" lógico) e reabre
   o mesmo arquivo.
4. Afirma: (a) o bundle remontado é **byte a byte idêntico** ao do
   passo 1; (b) a sessão reaberta processa a **próxima** mensagem do
   ratchet (não uma repetição da primeira); (c) prekey consumida
   continua consumida.
5. O mesmo teste roda pros dois perfis (`legado` e `omemo2`) quando
   os dois existirem no produto.

### 6.2 A checagem de boot

Além do teste: a cada boot, o Sereno reconstrói o bundle a partir do
store e compara o SHA-256 com `meta.bundle_hash` (gravado na última
publicação). Divergência = **não publica nada, não processa mensagem,
sobe em erro nomeado** (`bundle-divergente-apos-restart`) e registra
evento. Bundle que muda em silêncio é exatamente o defeito que esta
spec existe pra matar; se um dia ele acontecer de verdade, acontece
gritando.

## 7. Fronteira de segredo

### 7.1 O que nunca sai do store

Material que **só existe** dentro do arquivo do store e na memória do
módulo OMEMO enquanto processa:

- `device_identidade.segredo` (semente/privada da identidade);
- `signed_prekeys.segredo`, `one_time_prekeys.segredo`;
- `sessoes.estado` — contém root key, chain keys e chaves de mensagem
  puladas: é material de sessão, com o mesmo estatuto das chaves.

Consequências mecânicas:

- **Sem log**: nenhum caminho de log imprime segredo, estado de
  sessão ou conteúdo de `entrega`. Log carrega ids, contadores,
  estágios (§3.5) — foi o suficiente pra bancada do #231 e é o teto.
- **Sem API**: a camada de API (ticket próprio) lê do store apenas
  material público (bundle, devicelist própria) e conteúdo de
  `entrega`. Não existe consulta "exportar estado" no produto — o
  `export_state`/`import_state` do spike é ferramenta de bancada e
  **não migra pro produto** (§10).
- **Sem evento**: `decifragem_eventos` guarda a stanza **cifrada**
  (§3.5) — é o que chegou pelo fio, não expõe conteúdo nem chave.
- O store não tem operação de leitura de segredo que não seja "pro
  módulo OMEMO, neste processo". Backup/sync, quando forem desenhados,
  tratam o arquivo como um todo (§7.2), nunca campo a campo.

### 7.2 Formato em repouso

- Segredos em repouso são **os bytes crus da chave** (32 bytes de
  semente/segredo) em coluna `BLOB`, dentro do arquivo SQLite único.
  Nada de hex, nada de base64, nada de serialização de struct: o
  formato texto do spike era pra leitura humana em bancada (§10).
- O arquivo vive em diretório de dados configurável do serviço
  (contêiner, GOSPLAN §5 [R]), com permissão **0600** no arquivo e
  **0700** no diretório, dono = usuário do processo. O boot verifica
  as permissões e recusa subir com arquivo exposto
  (`store-permissoes-expostas`), porque 0600 prometido e não conferido
  é o mesmo que nada.
- **Sem criptografia em repouso na v1** — decisão com motivo e
  condição de reabertura em §10.

## 8. Faxina (retenção)

Faxina é regra do store, não cron externo:

| tabela | regra |
|---|---|
| `one_time_prekeys` consumidas | remover 30 dias após `consumida_em` |
| `signed_prekeys` aposentadas | remover 30 dias após `aposentada_em` (fim da janela de graça, §3.2) |
| `decifragem_eventos` | manter os últimos 10.000 eventos ou 90 dias, o que for maior |
| `entrega` (`entregue`/`confirmada`/`falha`) | remover 30 dias após o estado final |
| `entrega` (`pendente`) | **nunca** remover por faxina |
| `sessoes`, `device_identidade` | **nunca** — são o produto |

Reposição de prekeys (manter o estoque publicado acima do mínimo do
perfil) é política do módulo OMEMO; o store expõe a contagem de
disponíveis e é só.

## 9. Dependências (decisões de outros tickets, não desta spec)

- **sereno#4 — pilha XMPP**: esta spec não escolhe a pilha nem a
  biblioteca de stanzas (precedente registrado no survey: o archelon
  recusou `xmpp-parsers`/`tokio-xmpp` pelo `chrono` e escreveu sobre
  minidom+rxml+jid [A]). O que depende dela aqui: (a) a semântica da
  transição `entregue → confirmada` em `entrega` (§3.4); (b) se o
  XEP-0198 terá estado persistido — se tiver, ganha tabela e migração
  próprias, sem tocar nas desta spec (princípio 6); (c) o formato do
  `conteudo` de `entrega`, que é o formato da API com o cliente.
- **Ticket da API com o cliente (Lauda)**: consome `entrega` e o
  material público; a fronteira da §7.1 é o contrato que ele herda.
- **lauda#231 (reteste vivo do OMEMO 2)**: não bloqueia esta spec. O
  desenho do store é o mesmo com ou sem a prova viva, porque nasceu
  dela.
- **Deploy/backup**: fora de escopo do ticket; a §7.2 define o que o
  desenho de deploy vai encontrar (um arquivo, 0600, dono único).

## 10. Decisões recusadas

Registro no formato de sempre: o que foi considerado, o que foi
escolhido no lugar, e o porquê — pra quem retomar isto daqui a seis
meses não precisar re-derivar (nem re-cometer) nada.

1. **Formato texto do spike (`export_state`/`import_state`, hex linha
   a linha) como formato final do store.** Recusado. Ele provou a
   garantia de bundle na bancada [S], mas é formato de depuração: sem
   transação, sem sessões, sem eventos, sem versão de esquema, e com
   segredo em texto legível por qualquer `cat`. O produto guarda
   bytes crus em SQLite transacional (§7.2). O spike **não** é
   migrado pro produto: devices de spike são descartáveis por
   desenho, e o estado do Sereno nasce novo, no Dia Zero dele.
2. **Store em memória com snapshot periódico** (o `MemoryStore` da
   dziber com despejo de tempos em tempos). Recusado. Snapshot tem
   janela de perda por desenho: tudo que o ratchet avançou desde o
   último despejo morre num crash — e mensagem do par que referencia
   esse avanço vira indecifrável. É a causa do #231 com outro nome
   [S]. Escrita transacional por mensagem (§5) custa um fsync por
   mensagem num serviço monousuária; a janela de perda custa a
   sessão.
3. **Um arquivo por feature (ou arquivos JSON/TOML por tabela).**
   Recusado. O nascimento de sessão precisa de atomicidade **entre**
   features (prekey + sessão + evento, §5.1); arquivos separados não
   têm transação comum. Um SQLite só é o menor desenho que dá a
   atomicidade exigida [A].
4. **Criptografia em repouso (SQLCipher / blob cifrado com chave
   externa) na v1.** Recusada **por ora**. A chave teria de viver no
   mesmo host (config/env do contêiner): protege contra roubo do
   arquivo isolado, não contra comprometimento do serviço — que é o
   caminho realista de ataque a um processo que detém as chaves em
   memória o tempo todo. O custo (dependência, recuperação, superfície
   nova de perda total por chave perdida) compra pouco na v1.
   Proteção da v1: 0600/0700 conferidos no boot (§7.2).
   **Reabre** quando o desenho de backup/sync existir: arquivo que
   sai da máquina muda o modelo de ameaça, e aí a decisão é outra.
5. **Chavear tabelas pelo JID da conta.** Recusado [A]: JID muda
   (domínio, migração de servidor); `conta_id` interno não. Quem
   chaveia por JID embute uma migração de dados no dia da troca.
6. **Não persistir sessões, "porque o archelon não persiste o estado
   dele".** Recusado por confusão de camadas: o que o archelon não
   persiste é stream management (efêmero por spec) [A]; sessão OMEMO
   é estado de protocolo de longa duração, e não persisti-la é o
   defeito diagnosticado no #231 [S]. As duas frases parecem a mesma
   decisão e são opostas.
7. **Corrigir migração já publicada quando aparecer um defeito.**
   Recusado [A]: migração publicada é história; correção é migração
   nova. Editar a antiga faz bancos da mesma "versão" terem esquemas
   diferentes — indetectável até a primeira divergência.
8. **Apagar prekey consumida e spk aposentado na hora.** Recusado
   (§3.2): a linha que some apaga a diferença entre "nunca existiu"
   (estágio `kex-prekey-desconhecida` por ataque/erro do par) e "já
   foi usada" (replay) — e diagnóstico é metade do produto, como o
   #231 cobrou [S].

## 11. Rastreabilidade do aceite (sereno#3)

| Item do aceite / escopo do ticket | Onde esta spec responde |
|---|---|
| Esquema por feature: identidade do device | §3.2 (`device_identidade`) |
| spk e prekeys, com consumo/marcação | §3.2 (`signed_prekeys`, `one_time_prekeys`) |
| Sessões por (conta, device remoto) com estado do ratchet | §3.3 + §3.3.1 |
| Fila/estado de entrega pro cliente | §3.4 |
| Log de eventos de decifragem com estágio | §3.5 |
| Migração só aditiva, versionada | §4 |
| Teste de upgrade a partir do esquema anterior | §4.1 |
| Garantia de restart: bundle byte a byte (teste mecânico permanente) | §6.1 (+ §6.2, checagem de boot) |
| Fronteira de segredo: chaves nunca saem do store | §7.1 |
| Formato em repouso definido | §7.2 |
| Pronta pra virar implementação sem decisão pendente | §9 lista só dependências de **outros** tickets, nomeadas; nenhuma decisão desta spec fica em aberto |
