# Spec — API e modelo de sessão do Sereno

**Ticket:** sereno#14 (`docs(sereno): spec da API e do modelo de sessão —
o contrato que o Cochicho consome`)
**Produto:** Sereno, o bouncer XMPP cuja cliente é o Cochicho
(ticket-mãe: lauda#249)
**Natureza:** documentação permanente + contrato. Este arquivo é a spec
vigente da API; o contrato executável é o OpenAPI 3.1 em
`docs/openapi.yaml`, e os dois nascem e mudam juntos. A implementação
da API e os tickets que dela derivam leem este documento primeiro.
**Status:** spec vigente, pronta pra virar tickets de implementação

## Fontes e âncoras

Cada escolha desta spec está ancorada numa fonte, citada no ponto:

- **[D] Decisões da Lumen no lauda#227** — as cinco decisões fechadas
  do bouncer (OMEMO inegociável; device no servidor, sempre ligado;
  bouncer é serviço próprio com API própria e o cliente não é dono
  dele; fan-out multi-device é requisito), com a revisão parcial de
  2026-12-22 (comentário 21210: OMEMO local existe no modo direto do
  Cochicho; no modo Sereno, quem cifra segue sendo o bouncer).
- **[R] lauda#249** — o ticket do produto: API própria pro cliente,
  contrato OpenAPI 3.1 type-first em `docs/openapi.yaml` (GOSPLAN
  §6), autenticação das sessões dela pelo canal autenticado dela,
  alinhada ao SSO do lauda#219; OMEMO legado primeiro; monousuária.
- **[C] Insumos das três cascas** — comentário 21215 deste ticket
  (2026-12-22): CORS por casca, token com escopo por casca, sessão
  nomeando casca e origem. Mapa completo fora do repo:
  `~/workspace/proactivity/cochicho-tres-modos/DECISAO-TRES-MODOS.md`.
- **[N] Spec do cochicho-core** — `docs/dev/cochicho-core.md` no repo
  do Lauda (lauda#268): a porta de sessão em nível de conversa (§4.2
  dela) é a interface que a casca consome; o adaptador `SessaoSereno`
  (§6 dela) é o cliente desta API. Esta spec é a contraparte daquele
  contrato: o que lá é "o que o núcleo pede", aqui é "o que o Sereno
  entrega". Também dela: o modelo de confiança por modo (§10) e as
  formas de autenticação (§11).
- **[S] Spec do store** — `docs/dev/store.md` (sereno#3): a tabela
  `entrega` (§3.4), a fronteira de segredo (§7.1) e o vocabulário de
  estágios de recusa (§3.5) são o chão desta API. Duas dependências
  que aquela spec deixou nomeadas pra cá — o formato do `conteudo`
  de `entrega` e a semântica da transição `entregue → confirmada` —
  esta spec fecha (§9).
- **[P] Pilha e protocolo** — `docs/dev/pilha-xmpp.md` (sereno#4) e
  `docs/dev/referencia-protocolo.md` (sereno#5): PEP/MAM/SM pelo lado
  do cliente, que é onde a superfície desta API encosta no XMPP.

## 1. O contrato em uma página

- A API é **HTTP + JSON sobre TLS**, com um fluxo de eventos
  **SSE** (server-sent events) pra entrega em tempo real. Nada de
  XMPP na API: a API não é stanza, e forçá-la a parecer stanza
  inventaria um protocolo falso dentro de casa [N §13.3, pelo
  espelho].
- Quem consome é o **Cochicho nas suas três cascas** (aba do Lauda,
  autônomo, embutido) pelo adaptador `SessaoSereno` [N §6]. O Sereno
  roda sem Cochicho e o Cochicho roda sem Sereno [D]; o contrato é
  toda a relação entre eles.
- A unidade de acesso é a **sessão de cliente** (§2): token opaco com
  escopo por casca, origem observada pelo servidor, revogável. Sem
  sessão, a API não responde nada além da emissão (§3).
- O **OpenAPI 3.1 em `docs/openapi.yaml` é type-first** [R, GOSPLAN
  §6]: ele é a fonte dos tipos; a implementação gera/valida contra
  ele, e divergência entre código e contrato é defeito do código.
  Este documento fixa a semântica que o YAML não carrega (ciclo de
  vida, fronteira de segredo, decisões recusadas).
- Versionamento: `/v1` no caminho (§7). Dentro da v1, só mudança
  aditiva.

## 2. Modelo de sessão

### 2.1 Três coisas com nomes distintos

O vocabulário separa o que a conversa costuma fundir:

| Nome | O que é | Onde mora |
|---|---|---|
| **Device do Sereno** | O endpoint OMEMO da conta: identidade, chaves, sessões de ratchet | Store (sereno#3), no servidor, sempre ligado [D] |
| **Sessão XMPP do Sereno** | A conexão c2s do device com o Prosody dela, com SM (XEP-0198) | Transporte do Sereno [P] |
| **Sessão de cliente** | O vínculo entre uma casca do Cochicho e esta API: quem é, de onde, com que escopo | Esta spec (§2.2) |

Mensagem que o cliente lê já foi decifrada pelo device; a sessão de
cliente não é sessão OMEMO nem sessão XMPP, e nenhum identificador
de uma aparece no lugar de outra.

### 2.2 O registro da sessão

Abrir sessão cria um registro com:

| Campo | Valor |
|---|---|
| `id` | Identificador opaco da sessão, gerado pelo Sereno |
| `casca` | `lauda` \| `autonomo` \| `embutido` — a casca que abriu [C] |
| `origem` | A origem **observada** pelo servidor (cabeçalho `Origin` do pedido de emissão), nunca um valor declarado no corpo [C] |
| `escopos` | Subconjunto do vocabulário da §2.4, **imutável** depois da emissão |
| `criada_em`, `expira_em` | ISO-8601 UTC (convenção do store [S]) |
| `ultimo_uso_em` | Atualizado a cada chamada autenticada |
| `revogada_em` | `null` enquanto vigente |

Auditabilidade [C]: toda chamada autenticada é atribuível a
`(sessao, casca, origem)`; o log do serviço carrega esses três e os
estágios de erro — nunca token, nunca conteúdo (a fronteira de log
do store [S §7.1] vale pra API inteira).

### 2.3 O token

- Token **opaco**, gerado com entropia do servidor, apresentado à
  casca **uma única vez**, na resposta da emissão. Depois disso, o
  Sereno guarda só o **SHA-256 do token** — token em claro não
  persiste, não aparece em log, não é recuperável: perdeu, revoga e
  emite outro. (É a forma tulipa de token federado: só hash.)
- Transporte: `Authorization: Bearer <token>`, só sobre TLS.
- **Escopo imutável**: mudar escopo é emitir sessão nova e revogar a
  antiga. É o que torna a revogação por casca (§2.5) um ato com
  significado, e não uma etiqueta.
- Expiração: `expira_em` = emissão + TTL configurável do serviço
  (padrão: **30 dias**). Renovação (§4.1) estende a mesma sessão com
  o mesmo token; sessão expirada ou revogada responde
  `sessao-invalida` e não ressuscita — emite-se outra.

### 2.4 Escopos por casca

Vocabulário fechado de escopos:

| Escopo | Cobre |
|---|---|
| `leitura` | Conversas, mensagens, histórico, eventos, devices (leitura), presença, salas (leitura), confirmação de mensagens |
| `envio` | Enviar mensagem |
| `confianca` | Marcar confiança de device (verificar/revogar) |
| `sessoes` | Listar e revogar sessões de cliente |

**Teto por casca** (configuração do serviço, não do cliente):

| Casca | Teto padrão |
|---|---|
| `lauda` | `leitura`, `envio`, `confianca`, `sessoes` |
| `autonomo` | `leitura`, `envio`, `confianca`, `sessoes` |
| `embutido` | `leitura`, `envio` |

O token recebe **pedido ∩ teto**: a casca pede os escopos na emissão
e o Sereno corta o que passar do teto dela — embutido em site de
terceiro não verifica nem revoga device por padrão, porque a origem
dele é a casa dos outros [C]. A configuração pode **restringir** um
teto, nunca expandir além desta tabela sem alteração desta spec.
Operação fora do escopo responde `token-escopo-insuficiente`
nomeando o escopo que falta (§6).

### 2.5 Ciclo de vida e revogação

1. **Emissão** — só pela troca de credencial da §3.
2. **Renovação** — a própria sessão, com o próprio token, estende
   `expira_em`. Não muda escopo, casca nem origem.
3. **Revogação** — por `id` (exige escopo `sessoes`), **por casca**
   (todas as sessões daquela casca de uma vez: é a resposta a "o
   token do embutido vazou" [C]) ou **de si mesma** (qualquer sessão
   revoga a si mesma, sem escopo extra). Revogada responde
   `sessao-invalida` na chamada seguinte.
4. **Listagem** — `GET /v1/sessoes` (escopo `sessoes`) devolve os
   registros da §2.2, sem hash nem token: é a tela de "quem está com
   a minha conta aberta, de onde" que a casca mostra pra ela.

### 2.6 CORS por casca — duas camadas

[C] pede CORS por casca; o desenho tem duas camadas que não se
substituem:

1. **Camada CORS**: o serviço mantém, por casca, a lista de origens
   registradas (configuração). A política CORS responde com a união
   das listas — e só ecoa `Access-Control-Allow-Origin` pra origem
   que conste de alguma lista. **Nunca `*`**: esta API entrega texto
   claro [C]. Preflight segue a mesma regra.
2. **Camada de vínculo**: o token amarra `(casca, origem)`. Chamada
   autenticada cujo `Origin` diverge da origem registrada da sessão
   é recusada com `origem-divergente` — mesmo que a origem divergente
   seja legítima pra outra casca. CORS decide quem o navegador deixa
   falar; o vínculo decide se aquela sessão pode falar daqui.

Na emissão, a origem observada precisa constar da lista **daquela
casca**: origem da aba do Lauda pedindo sessão de `embutido` é
`origem-nao-permitida`, não uma sessão com a casca trocada.

### 2.7 Persistência das sessões

Sessão de cliente é **feature nova do store**: tabela própria, por
migração aditiva, guardando o registro da §2.2 e o hash do token —
nunca o token. A forma da tabela é do ticket de implementação,
seguindo as regras do sereno#3 (tabelas por feature, migração
aditiva versionada); o contrato que ela tem de sustentar é o desta
seção, sem decisão em aberto.

## 3. Emissão: a troca OIDC

A única porta de emissão é a **troca de um token OIDC por uma sessão
do Sereno**:

```text
POST /v1/sessoes
{ "casca": "lauda", "token_oidc": "<id token>", "escopos": ["leitura", "envio"] }
→ 201 { "sessao_id": "…", "token": "…", "casca": "lauda",
        "origem": "https://lauda.exemplo", "escopos": ["leitura", "envio"],
        "criada_em": "…", "expira_em": "…" }
```

Validação, nesta ordem, cada falha com o seu erro (§6):

1. O serviço tem emissor OIDC configurado (issuer + audiência do
   Sereno) — sem configuração, `emissao-nao-configurada`. Identidade
   é a forma tulipa de autenticar (LLDAP + Authelia) e o SSO do
   Lauda (lauda#219) é o emissor esperado [R]; issuer e audiência são
   **valores de configuração de deploy**, não decisões de contrato.
2. Assinatura do token contra o JWKS do issuer, `iss` igual ao
   configurado, `aud` igual à audiência do Sereno, `exp` vigente —
   qualquer falha é `credencial-recusada`.
3. O Sereno é monousuária [R]: o `sub` aceito é o configurado (a
   conta dela). Outro `sub` válido no mesmo emissor é
   `conta-divergente` — o token é bom, a conta não é a desta casa.
4. Casca conhecida e origem observada na lista da casca (§2.6):
   `origem-nao-permitida`.
5. Escopos cortados pelo teto da casca (§2.4) — corte não é erro: a
   resposta devolve os escopos **efetivos**, e a casca lê o que
   recebeu.

O que a emissão **não** é: não há senha própria do Sereno, não há
login local, e a senha XMPP da conta **nunca** atravessa esta API —
a credencial XMPP do device é configuração de deploy do serviço, do
lado de dentro. As recusas formais estão na §10.

## 4. Superfície v1

Resumo; os tipos normativos estão no OpenAPI (`docs/openapi.yaml`).

### 4.1 Sessões

| Método e caminho | Escopo | O que faz |
|---|---|---|
| `POST /v1/sessoes` | — (é a emissão, §3) | Troca OIDC → sessão |
| `GET /v1/sessoes` | `sessoes` | Lista os registros de sessão (§2.2) |
| `POST /v1/sessoes/atual/renovar` | o próprio token | Estende `expira_em` da sessão do token apresentado |
| `DELETE /v1/sessoes/{id}` | `sessoes`, ou a própria | Revoga uma sessão; `DELETE /v1/sessoes?casca=<casca>` revoga a casca inteira |

### 4.2 O device e a conta

| Método e caminho | Escopo | O que faz |
|---|---|---|
| `GET /v1/dispositivo` | `leitura` | Estado do bouncer: conectado ao Prosody (e desde quando), `device_id` do Sereno, fingerprint próprio, perfil (`legado`), `bundle_integro` (a checagem de boot do store [S §6.2] exposta como estado — nunca o estado cru) |
| `GET /v1/dispositivos` | `leitura` | Os devices da **conta**: o do Sereno (marcado `sereno: true`) e os outros devices dela, do cache de devicelist [S §3.3] |

### 4.3 Conversas e mensagens

| Método e caminho | Escopo | O que faz |
|---|---|---|
| `GET /v1/conversas` | `leitura` | Lista de conversas 1:1: JID do par, última mensagem (resumo), `nao_lidas`, presença básica do par (§4.6) |
| `GET /v1/conversas/{jid}/mensagens` | `leitura` | Mensagens da conversa, da mais recente pra trás, com paginação por cursor (§4.4) — recentes da `entrega` [S §3.4], antigas via MAM pelo device (§4.4) |
| `POST /v1/conversas/{jid}/mensagens` | `envio` | Envia texto: o Sereno cifra com fan-out multi-device [D] e a resposta é `202` com a mensagem em estado `pendente` (§4.5) |
| `POST /v1/conversas/{jid}/leitura` | `leitura` | Marca a conversa lida até `ate_id` (§4.4) |
| `POST /v1/mensagens/{id}/confirmacao` | `leitura` | A casca confirma que processou/exibiu a mensagem — é o ack que move `entregue → confirmada` na entrada (§9) |

### 4.4 Mensagens, histórico e leitura

A representação de mensagem é uma só, venha de onde vier:

| Campo | Valor |
|---|---|
| `id` | Identificador da API e **cursor de paginação**: string opaca, a casca não interpreta — só devolve em `antes_de` e em `ate_id` |
| `conversa_jid` | Bare JID do par |
| `direcao` | `entrada` \| `saida` |
| `texto` | O texto em claro; `null` **sse** a mensagem é ilegível neste device |
| `ilegivel` | `null`, ou `{ "estagio": "<estágio>" }` com o vocabulário do store [S §3.5] — a mensagem cifrada pra outro device, ou a que o Sereno recusou decifrar, aparece como **estado próprio**, nunca como ausência nem como erro [N §5.3, pelo espelho] |
| `estado` | Só saída: `pendente` \| `entregue` \| `confirmada` \| `falha` [S §3.4] |
| `enviada_em` | ISO-8601 UTC (do carimbo do servidor de arquivos, quando houver) |
| `arquivo_id` | O `stanza-id` de arquivo (XEP-0359) quando a mensagem passou pelo MAM; é a chave de deduplicação da casca entre histórico e tempo real |

- **Histórico é MAM pelo device**: consulta antiga é o Sereno
  perguntando ao arquivo do Prosody como o device que é [P §2], e
  decifrando o que foi cifrado pra ele. O que foi cifrado só pros
  outros devices dela volta `ilegivel` — por protocolo, não por
  defeito.
- **Paginação**: `?antes_de=<cursor>&limite=<n>`; padrão 50, teto
  100 por página (as constantes da referência de MAM [P §2.2],
  adotadas como contrato da API). A resposta traz `tem_mais`.
- **Leitura é da conta, não da sessão**: `lida_ate` é um marcador por
  conversa da conta — ler na aba do Lauda lê no autônomo, porque as
  sessões são janelas da mesma conta, não pessoas distintas.
  `nao_lidas` deriva dele. (Persistência: campo da conversa no
  store, migração aditiva — §9.)

### 4.5 Envio e fan-out

Enviar é **assíncrono por desenho**: o `POST` valida (texto não
vazio, até 64 KiB em UTF-8), grava a intenção na `entrega` [S §3.4]
e responde `202`. O desfecho chega pelo fluxo de eventos (§4.7) em
`mensagem.estado`, com:

- o `estado` final (`entregue`, `confirmada`, `falha` com estágio);
- a **cobertura do fan-out**: `cobertos` (device ids que receberam
  sessão) e `sem_sessao` (devices da devicelist sem sessão viva —
  o Sereno reporta em vez de pular em silêncio, como o núcleo faz no
  modo direto [N §5.3]) e `revogados` (devices fora por revogação de
  confiança, §4.8).

Sereno momentaneamente desconectado do Prosody **não é erro de
envio**: a mensagem fica `pendente` e sai quando a sessão XMPP
voltar — é pra isso que a `entrega` existe [S §3.4]. A casca mostra
o estado; ninguém finge entrega que não houve.

### 4.6 Presença básica

Presença entra embutida onde a casca precisa dela — em `GET
/v1/conversas` (por conversa) e em `GET /v1/contatos/{jid}` — sem
endpoint próprio na v1:

```json
{ "estado": "disponivel", "texto": "…" }
```

`estado` ∈ `disponivel`, `ausente`, `ocupado`, `nao-perturbe`,
`indisponivel`, `desconhecida`; `texto` é o status livre, ou `null`.
É a presença que o device vê dos contatos (e a própria, publicada
pelo device enquanto ligado — presença estendida, avatar e afins
ficam fora, §8).

### 4.7 Eventos (SSE)

`GET /v1/eventos` (escopo `leitura`) abre o fluxo
`text/event-stream` da sessão. Cada evento tem `id` (cursor),
`tipo` e `dados`:

| Tipo | Quando | `dados` |
|---|---|---|
| `mensagem.nova` | Chegou mensagem (decifrada ou `ilegivel`) | A mensagem (§4.4) |
| `mensagem.estado` | Saída mudou de estado, ou a cobertura fechou | `id`, `estado`, cobertura (§4.5) |
| `presenca.mudanca` | Presença de contato mudou | `jid`, presença (§4.6) |
| `dispositivos.mudanca` | Devicelist da conta ou de contato mudou | `jid` afetado |
| `confianca.mudanca` | Confiança de device mudou (em qualquer sessão) | `jid`, `device_id`, `confianca` |
| `sereno.conexao` | O device conectou/desconectou do Prosody | `conectado`, `desde` |
| `sincronizacao.necessaria` | O cursor da casca é mais velho que a retenção | — (a casca refaz `GET` de conversas/mensagens) |

Reconexão com `Last-Event-ID`: o Sereno reentrega os eventos depois
do cursor a partir do que a `entrega` e os eventos retêm [S §8]. Se
o cursor caiu fora da retenção, o fluxo abre com
`sincronizacao.necessaria` em vez de fingir continuidade — buraco
declarado, nunca silêncio. Um fluxo por sessão; a casca que quer
tempo real mantém o seu aberto, e o `GET` de mensagens é sempre a
fonte de reconciliação.

### 4.8 Devices de contatos e confiança

| Método e caminho | Escopo | O que faz |
|---|---|---|
| `GET /v1/contatos/{jid}/dispositivos` | `leitura` | Devices conhecidos do contato: `device_id`, `fingerprint`, `confianca`, `ativo` (na devicelist vigente) |
| `POST /v1/contatos/{jid}/dispositivos/{device_id}/confianca` | `confianca` | Marca a confiança: `{ "estado": "verificada" \| "revogada" \| "desconhecida" }` |

- **Fingerprint** é a forma de exibição da chave de identidade: 64
  caracteres hex em **8 grupos de 8** separados por espaço — a mesma
  forma que o núcleo expõe no modo direto, pra verificação da usuária
  não mudar de cara quando o modo muda. É o único material de chave
  que a API expõe, e é público por desenho (é o que se compara por
  outro canal).
- **Confiança** ∈ `desconhecida` (padrão), `verificada` (ela
  conferiu o fingerprint), `revogada`. Revogar tem efeito de
  protocolo, não só de etiqueta: o fan-out **exclui** o device
  revogado (e o reporta em `revogados`, §4.5) e mensagem dele é
  recusada com evento nomeado [S §3.5]. Verificar um contato no modo
  Sereno é verificar a visão que o bouncer tem dele [N §6] — a
  casca declara isso no modelo de confiança dela, a API não finge
  equivalência com o modo direto.
- Persistência da confiança: tabela própria no store, por
  `(conta, jid, device)`, migração aditiva (§9).

### 4.9 Salas (bookmarks, leitura)

`GET /v1/salas` (escopo `leitura`) devolve os bookmarks da conta
(XEP-0402 sobre PEP [P §1]): `jid` da sala, `nome`, `autojoin`. É
leitura: a casca enxerga as salas marcadas dela, mas **participar de
MUC está fora da v1** (§8) — quando entrar, a conversa ganha
`tipo: "grupo"` sem mudar o resto da superfície.

## 5. Representações e convenções

- JSON em UTF-8; timestamps ISO-8601 UTC; JIDs sempre **bare** nos
  caminhos e nas representações (resource é assunto do XMPP, não da
  API).
- Erro é sempre o envelope da §6 — nenhum endpoint inventa formato
  próprio, e erro nunca carrega conteúdo de mensagem nem material
  criptográfico.
- `POST` de envio é o único `202` da API; os demais sucessos são
  `200`/`201`/`204` conforme o OpenAPI.

## 6. Erros nomeados

Vocabulário fechado; erro novo exige alteração desta spec.

| Código | HTTP | Significado |
|---|---|---|
| `credencial-recusada` | 401 | Token OIDC inválido na emissão (assinatura, `iss`, `aud` ou `exp`) |
| `sessao-invalida` | 401 | Token de sessão ausente, expirado ou revogado |
| `conta-divergente` | 403 | OIDC válido, mas o `sub` não é a conta deste Sereno |
| `origem-nao-permitida` | 403 | Na emissão, a origem observada não consta da lista da casca |
| `origem-divergente` | 403 | O `Origin` da chamada diverge da origem registrada da sessão |
| `token-escopo-insuficiente` | 403 | A operação exige escopo que o token não tem (o envelope nomeia `escopo_faltante`) |
| `sessao-inexistente` | 404 | Revogar/listar sessão que não existe |
| `conversa-inexistente` | 404 | JID sem conversa nem histórico acessível |
| `dispositivo-inexistente` | 404 | `device_id` desconhecido praquele contato |
| `mensagem-vazia` | 422 | Envio sem texto |
| `mensagem-muito-grande` | 422 | Texto acima de 64 KiB em UTF-8 |
| `confianca-invalida` | 422 | Estado de confiança fora do vocabulário da §4.8 |
| `emissao-nao-configurada` | 503 | O serviço não tem emissor OIDC configurado |

Envelope:

```json
{ "erro": { "codigo": "token-escopo-insuficiente",
            "mensagem": "…", "escopo_faltante": "confianca" } }
```

`mensagem` é texto pra log e depuração; quem decide comportamento é
o `codigo`. Recusa de **decifragem** não é erro desta API: é
mensagem `ilegivel` com estágio (§4.4) e evento no store [S §3.5] —
a API não transforma divergência de protocolo em `500`.

## 7. Versionamento do contrato

- A versão vai **no caminho** (`/v1`): visível no log, roteável no
  deploy, sem header customizado pra depurar.
- Dentro da v1, só mudança **aditiva**: campo novo opcional,
  endpoint novo, valor novo em enum **de resposta** que a casca
  trate como desconhecido sem quebrar. Remover, renomear ou mudar
  semântica é quebra.
- Quebra = `/v2`, com convivência e prazo nomeados no ticket que a
  introduzir — nunca troca silenciosa sob a mesma versão.
- `info.version` do OpenAPI é a versão **deste contrato** (semver
  próprio, independente da `VERSION` do serviço): muda quando o
  contrato muda, pelo mesmo ciclo que muda este documento.

## 8. Fora da v1 (explícito)

- **Chamadas** (voz/vídeo, Jingle): fora — outro desenho, outra
  superfície.
- **OMEMO 2**: fora — o perfil da v1 é o legado [R]; o v2 entra
  como camada quando a prova viva dele fechar (lauda#231), pela
  costura de perfil do store [S §3.2], sem mudar o modelo de sessão.
- **Multiusuária / multiconta**: fora — o Sereno nasce monousuária
  [R]; `conta-divergente` (§6) é a fronteira mecânica disso.
- **MUC**: participação fora; bookmarks em leitura dentro (§4.9).
- **Presença estendida** (avatar, foto, tune, localização): fora.
- **Editar/retratar mensagem, reações**: fora.
- **Marcadores de leitura pro par** (XEP-0333): fora — a leitura da
  §4.4 é estado local da conta, não sinalização pros contatos.
- **Transporte alternativo da API** (WebSocket próprio, BOSH): fora
  — HTTP + SSE cobre a v1 (§10.1).

## 9. O que esta spec fecha pros outros tickets

- **Pro store (sereno#3, §9)**: (a) o formato do `conteudo` de
  `entrega` é o das representações da §4.4/§4.5 — é esse texto que
  entra e sai da fila; (b) a transição `entregue → confirmada`:
  na **entrada**, `entregue` = alguma sessão de cliente buscou a
  mensagem (SSE ou `GET`); `confirmada` = uma sessão confirmou via
  `POST /v1/mensagens/{id}/confirmacao`. Na **saída**, `entregue` =
  a stanza saiu pro Prosody; `confirmada` = o ack de SM (XEP-0198)
  do servidor [P §3] — a metade que era da pilha, nomeada aqui pra
  cadeia fechar.
- **Features novas de store que esta spec cria** (forma é do ticket
  de implementação, contrato é este): tabela de **sessões de
  cliente** (§2.7), tabela de **confiança** por device (§4.8) e o
  marcador **`lida_ate`** por conversa (§4.4) — todas por migração
  aditiva, tabelas por feature [S §4].
- **Pro lauda#271** (adaptador Sereno do Cochicho): o contrato está
  fechado — sessão, escopos, CORS, superfície, erros e eventos têm
  nome e semântica aqui e tipo no OpenAPI. **Nenhuma decisão de
  contrato fica aberta pro #271**; o que resta é valor de
  configuração de deploy (issuer/audiência OIDC, listas de origens
  por casca, TTL de sessão, tetos quando divergirem do padrão),
  nomeado como configuração nas seções próprias — não decisão.

## 10. Decisões recusadas

Registro no formato de sempre: o que foi considerado, o que foi
escolhido no lugar, e o porquê.

1. **WebSocket bidirecional como transporte da API** (eventos e
   comandos no mesmo socket). Recusado: o cliente→servidor já é
   HTTP comum; o servidor→cliente é SSE, que é protocolo padrão,
   atravessa proxy e casa a reconexão com o cursor da `entrega`
   (`Last-Event-ID`). WS traria framing, autenticação e reconexão
   próprios — uma segunda superfície de sessão pra sustentar sem
   ganho na v1. Reabre se um dia houver sinalização de chamada.
2. **Long-polling**. Recusado pelo mesmo motivo, sem o padrão: é o
   SSE feito à mão, com timeout e retry inventados por cliente.
3. **A API "ser XMPP"** (stanzas sobre WebSocket, estilo BOSH com
   payload de conversa). Recusada [N §13.3, pelo espelho]: a API do
   Sereno não é XMPP; vesti-la de stanza inventa um protocolo que
   nenhum servidor veria e esconde a fronteira real dos dois lados.
4. **Token perpétuo, ou token fixo por casca em configuração**.
   Recusado: nada perpétuo na forma tulipa de autenticar — e sem
   sessão como objeto, não há revogação por casca nem auditoria de
   origem, que são dois dos três insumos [C].
5. **Senha própria do Sereno / login local na API**. Recusada:
   identidade é LLDAP + Authelia; uma senha a mais é uma credencial
   a mais pra vazar, girar e esquecer, fora da forma da casa.
   Emissão é troca OIDC (§3).
6. **Aceitar a senha XMPP da conta como credencial da API**.
   Recusada: a API nunca vê a senha dela. A credencial XMPP do
   device é segredo de deploy do serviço; transformá-la em
   credencial de cliente faria cada casca uma guardiã da conta
   inteira — inclusive a casca embutida na casa dos outros [C].
7. **CORS `*` com autenticação por token**. Recusado [C]: token não
   anonimiza origem — com `*`, qualquer site que obtenha um token
   vazado fala com a API do navegador dela. A API entrega texto
   claro; origem é parte da autenticação (§2.6).
8. **Origem declarada no corpo do pedido**. Recusada: corpo é
   alegação de quem pede. Origem auditável é a observada pelo
   servidor (`Origin`), e divergência entre as duas é exatamente o
   sinal que a §2.6 existe pra captar.
9. **Escopo mutável no token** (endpoint de "elevar escopo").
   Recusado: escopo imutável é o que faz sessão ser unidade de
   auditoria; elevar escopo sem sessão nova apaga a fronteira entre
   "a casca pediu mais" e "alguém com o token pediu mais".
10. **Expor o bundle ou o estado OMEMO "pra depuração"**.
    Recusado [S §7.1]: a fronteira do store é o contrato que a API
    herda. Fingerprint (§4.8) é o material de verificação; bundle
    público quem pede é o par, pelo PEP [P §1] — não é assunto do
    cliente. Depuração de decifragem é o log de eventos com estágio
    [S §3.5], dentro do servidor.
11. **MUC completo na v1**. Recusado por ora: OMEMO em sala exige o
    device presente na sala e um desenho de fan-out próprio, e a
    estreia do cliente é 1:1. Os bookmarks entram em leitura (§4.9)
    pra casca não nascer cega; a superfície de conversa absorve
    `tipo: "grupo"` depois sem quebra (§7).
12. **Paginação por posição** (`offset`/`page`). Recusada: conversa
    é fluxo que anda enquanto pagina; cursor por `id` (o mesmo do
    MAM [P §2.2]) não pula nem repete item quando mensagem nova
    chega no meio da leitura.

## 11. Rastreabilidade do aceite (sereno#14)

| Item do escopo / aceite do ticket | Onde esta spec responde |
|---|---|
| Documento permanente `docs/dev/api.md` | Este arquivo |
| OpenAPI 3.1 em `docs/openapi.yaml`, type-first | `docs/openapi.yaml` (validado mecanicamente: parse + referências internas) |
| Modelo de sessão: autenticação pelo canal dela, ciclo de vida, device × sessões de cliente | §2 (nomes, registro, token, ciclo) + §3 (emissão OIDC) |
| Superfície mínima: conversas e mensagens com fan-out OMEMO via Sereno | §4.3–§4.5 |
| Recebimento e histórico/MAM | §4.4 + eventos §4.7 |
| Estado de devices e confiança OMEMO (fingerprints, verificação) | §4.2, §4.8 |
| Presença básica | §4.6 |
| Grupos/bookmarks no nível que o desenho do cliente pede | §4.9 (leitura na v1; participação fora com motivo, §8/§10.11) |
| Erros nomeados e versionamento | §6, §7 |
| O que é v1 e o que fica fora (chamadas, OMEMO 2, multiusuária) | §8 |
| Fronteira de segredo: nada de chave nem estado cru além do fingerprint | §4.8 + §10.10 (herda [S §7.1]) |
| Insumo 21215: CORS por casca | §2.6 (duas camadas) |
| Insumo 21215: token com escopo por casca | §2.3–§2.4 (teto por casca, escopo imutável) |
| Insumo 21215: sessão nomeando casca e origem | §2.2 (registro com casca e origem observada) |
| Dependências do store fechadas sem decisão aberta | §9 |
| Pronta pro lauda#271 sem decisão de contrato em aberto | §9 (com os valores de deploy nomeados como configuração) |
