# Referência de protocolo — PEP, MAM e Stream Management pelo lado do cliente

**Ticket:** sereno#5 (`docs(sereno): referência de protocolo — semântica
PEP/MAM/SM a partir do archelon e do Prosody`)
**Produto:** Sereno, o bouncer XMPP cuja cliente é a Prosa (ticket-mãe:
lauda#249)
**Natureza:** documentação permanente de referência. Registra as stanzas
e a semântica que o Sereno, como **device/cliente**, vai encontrar no
servidor — escritas do ponto de vista de quem pede, publica e recebe,
não de quem responde.

## Fontes, proveniência e licença

A fonte primária de comportamento é a implementação de servidor do
**archelon** (`mirrors/archelon`, clone somente-leitura conferido em
2026-12-21; acesso via tulipa-infra#238), que implementa o mesmo papel
que o Prosody desempenha pra nós e é testada pelo upstream contra o
próprio Prosody em contêiner (`tests/federation/xmpp/` dele, com
`prosody.cfg.lua`, `compose.yml` e `scenario.py`). Cada afirmação
abaixo ancora no arquivo dele ou na XEP correspondente; o mapa de
arquivos está na §7.

**Proveniência e licença:** o archelon é **AGPL-3.0-only** (com CLA do
upstream) e o Sereno é GPL-3.0-or-later. Esta referência é **leitura**:
as formas de stanza e as regras semânticas são fatos de protocolo
(XEP-0060/0163/0223, XEP-0313, XEP-0198) e a reimplementação é nossa.
Nenhum código do archelon foi copiado pra este documento ou pro
Sereno — o que se aproveita é o comportamento conferido, nunca o
texto-fonte.

**O que é o Prosody nesta referência:** o servidor da usuária
(`lumen.pink`), com quem o Sereno fala. Onde o comportamento dela foi
observado ao vivo, a §6 diz; onde não foi, está marcado como
**lacuna** — presumir configuração de servidor é como nascem os
defeitos de sessão do lauda#231.

Convenções: `eu@exemplo.org` é a conta dona nos exemplos (o Sereno é o
device dela); `ana@outro.example` é um contato. Os exemplos de stanza
são as formas exatas que o código do archelon produz/aceita (testes
dele incluídos), com JIDs trocados.

## 1. PEP (XEP-0163 sobre XEP-0060, publish-options XEP-0223)

Namespaces: `http://jabber.org/protocol/pubsub` (pedidos),
`http://jabber.org/protocol/pubsub#event` (notificações),
`http://jabber.org/protocol/pubsub#owner` (administração),
`http://jabber.org/protocol/pubsub#errors` (condições específicas),
`http://jabber.org/protocol/pubsub#publish-options` (o FORM_TYPE do
formulário de opções).

No PEP, os nós moram no **bare JID da dona**: o Sereno publica nos nós
da própria conta endereçando o IQ ao seu bare JID, e lê os nós dos
contatos endereçando o IQ ao bare JID deles.

### 1.1 Os nós que importam pro Sereno

São os nós do OMEMO legado (XEP-0384 v0), itens opacos pro servidor —
quem entende o conteúdo é o endpoint (o Sereno e os clientes):

| Nó | Item | Payload |
|---|---|---|
| `eu.siacs.conversations.axolotl.devicelist` | `current` | `<list xmlns='eu.siacs.conversations.axolotl'><device id='42'/>…</list>` |
| `eu.siacs.conversations.axolotl.bundles:<device_id>` | `current` | o `<bundle xmlns='eu.siacs.conversations.axolotl'>…` do device |

Âncoras: constante `DEVICELIST` e os testes em
`crates/archelon-xmpp/src/hub/tests.rs` (ex.:
`an_omemo_device_list_is_published_notified_and_read_by_a_contact`);
o nome do nó de bundle e o item `current` são a forma que o spike do
Sereno já publicou e leu ao vivo no Prosody dela (lauda#228,
`probe/src/bin/live.rs`, `publish_identity`/`fetch_bundle`).

### 1.2 Publicar — e o `precondition-not-met`

A publicação da devicelist, na forma exata do teste do archelon:

```xml
<iq type='set' id='p'>
  <pubsub xmlns='http://jabber.org/protocol/pubsub'>
    <publish node='eu.siacs.conversations.axolotl.devicelist'>
      <item id='current'><list xmlns='eu.siacs.conversations.axolotl'><device id='42'/></list></item>
    </publish>
    <publish-options>
      <x xmlns='jabber:x:data' type='submit'>
        <field var='FORM_TYPE'><value>http://jabber.org/protocol/pubsub#publish-options</value></field>
        <field var='pubsub#access_model'><value>open</value></field>
      </x>
    </publish-options>
  </pubsub>
</iq>
```

Semântica que o cliente tem de respeitar (`crates/archelon-xmpp/src/pep.rs`,
`hub/pep.rs`; XEP-0060 §7.1.5, XEP-0223):

- **Publish cria o nó se ele não existe** (auto-create), aplicando as
  publish-options como configuração inicial. Num nó **existente**, as
  publish-options precisam **concordar** com a configuração vigente:
  divergência é recusada com erro de stanza `conflict` e a condição
  específica `<precondition-not-met xmlns='http://jabber.org/protocol/pubsub#errors'/>`.
  Consequência prática pro Sereno: **as publish-options da primeira
  publicação são a configuração do nó pra sempre** (salvo reconfiguração
  explícita via `#owner`); repetir options diferentes "só pra garantir"
  quebra a publicação. O spike publica devicelist com
  `access_model=open`, `persist_items=true`, `max_items=1` — é esse o
  contrato que fica valendo.
- **Um item por publish, um payload por item**: publish sem item →
  `bad-request` + `item-required`; item com dois payloads →
  `bad-request` + `invalid-payload`. Publicar com o mesmo `id` de item
  **substitui** o item (é assim que `current` se atualiza).
- **Só a dona publica** (e retrai, cria, configura, apaga): pedido
  `set` de outra conta, local ou remota, recebe `forbidden`. Um
  contato lê a devicelist aberta, mas não a altera — testado no
  archelon nos dois sentidos.
- O resultado da publicação devolve o `id` do item publicado
  (`<publish node='…'><item id='current'/></publish>` no IQ result);
  publicar sem `id` no item faz o servidor gerar um — pro OMEMO, o
  Sereno sempre nomeia `current`.
- **Retenção do nó**: o nó guarda no máximo `pubsub#max_items` itens
  (os mais recentes). Devicelist e bundle vivem com `max_items=1`:
  quem lê recebe o item vigente, não um histórico.

**Configuração de nó (os campos que existem)** — `pep.rs` (`Config`,
defaults da XEP-0163 §4.1):

| Campo | Valores | Default (nó novo sem options) |
|---|---|---|
| `pubsub#access_model` | `open` / `presence` / `whitelist` | `presence` |
| `pubsub#max_items` | inteiro ≥ 1 ou `max` | `1` |
| `pubsub#persist_items` | booleano | `true` |
| `pubsub#send_last_published_item` | `never` / `on_sub` / `on_sub_and_presence` | `on_sub_and_presence` |

Campos fora dessa lista no formulário são **ignorados** pelo archelon
(outros servidores podem recusar — não presumir). Valor inválido num
campo conhecido → `bad-request`. Reconfigurar depois é ato da dona via
`pubsub#owner` (`<configure node='…'>` get/set com o formulário
`…pubsub#node_config`).

### 1.3 Quem pode ler — os três modelos de acesso

Do lado de quem lê (`hub/pep.rs`, `may_read`):

- **`open`**: qualquer um lê, inclusive contato remoto **sem
  assinatura de presença**. É o modelo da devicelist e dos bundles —
  sem ele, o fan-out OMEMO não descobre devices.
- **`presence`**: lê quem tem assinatura `from` ou `both` no roster da
  dona. Sem ela, a leitura é recusada com `not-authorized` +
  `<presence-subscription-required/>` (em `#errors`).
- **`whitelist`**: na prática, só a dona. Pra qualquer outro, o nó
  **responde como se não existisse** (`item-not-found`) — nem a
  existência vaza.

### 1.4 Ler itens

```xml
<iq type='get' id='r'>
  <pubsub xmlns='http://jabber.org/protocol/pubsub'>
    <items node='eu.siacs.conversations.axolotl.devicelist' max_items='1'/>
  </pubsub>
</iq>
```

ou pedindo o item pelo id: `<items node='…'><item id='current'/></items>`.
A resposta traz `<items node='…'><item id='current'>…payload…</item></items>`
no IQ result. Sem `node` no pedido → `bad-request` + `nodeid-required`.
Nó inexistente (ou invisível pro leitor, §1.3) → `item-not-found`.
É esta a leitura que o Sereno faz da devicelist e do bundle de cada
contato antes de cifrar (a forma do spike, `items_iq`, é a segunda).

### 1.5 Notificações `+notify` — como as mudanças chegam

Publicar não é só gravar: o servidor avisa quem quer saber
(`hub/pep.rs`, `pep_notify`; `hub/caps.rs`; XEP-0163 §4.3, XEP-0115):

- A notificação é um `<message type='headline'>` vindo do bare JID da
  dona, com `<event xmlns='http://jabber.org/protocol/pubsub#event'><items node='…'><item id='…'>…payload…</item></items></event>`.
- Ela vai pros **resources cujas capabilities (XEP-0115) anunciam
  `<node>+notify`** — a "assinatura" do PEP é a presença + caps, não
  um subscribe armazenado (§1.6).
- Os **resources da própria dona recebem sempre** (inclusive o que
  publicou), mesmo com caps ainda desconhecidas — é assim que os
  outros devices dela veem a própria devicelist mudar.
- Contato com assinatura `from` cujas caps o servidor **não conhece**
  recebe o evento no **bare JID** (o servidor não tem resource pra
  filtrar). Contato de nó `whitelist`: nunca é notificado.
- **Último item na presença** (XEP-0163 §6): quando as caps de um
  resource ficam conhecidas e o nó tem
  `send_last_published_item=on_sub_and_presence` (o default), o
  servidor **envia o último item** de cada nó que aquele resource
  quer (`+notify`) e pode ver. É o mecanismo que entrega a devicelist
  vigente a quem acabou de aparecer, sem pedido explícito.

Pro Sereno, os dois lados importam: como device, ele **anuncia
`eu.siacs.conversations.axolotl.devicelist+notify` nas próprias caps**
pra receber as devicelists dos contatos; e conta com as notificações
da própria conta pra manter o cache de devices (§3.3 da spec do
store, `docs/dev/store.md`).

### 1.6 Subscribe/unsubscribe em PEP — é só um ack

PEP não guarda subscrição: ela deriva da presença (XEP-0163 §4). O
`<subscribe node='…' jid='…'/>` recebe um ack com
`<subscription node='…' jid='…' subscription='subscribed'/>` e **nada
muda**; `<unsubscribe/>` idem, result vazio. Detalhes que o cliente
encontra (`hub/pep.rs`, `pep_subscribe`):

- Assinar **antes do nó existir** é normal e aceito (clientes assinam
  antes de publicar).
- Assinar **por outro JID** → `bad-request` + `invalid-jid`; JID
  malformado → `jid-malformed`.
- Remoto assinando nó `presence` sem a assinatura de presença →
  `not-authorized` + `presence-subscription-required`. Remoto
  assinando nó `whitelist` ou inexistente → ack normal (nada se
  revela).

### 1.7 Retract, delete, purge

`<retract node='…'><item id='…'/></retract>` remove o item; a
notificação de retract (`<items node='…'><retract id='…'/></items>` no
evento) só sai se o pedido trouxer `notify='true'`. `<delete/>` e
`<purge/>` (via `#owner`) avisam os assinantes que podiam ler o nó.
Pro Sereno, o uso realista é um só: **retirar um device da
devicelist é republicar a lista sem ele** (§1.2), não retract do nó.

### 1.8 O que um cliente real verifica antes de ligar o OMEMO

O teste do archelon que reproduz o Monal (`hub/tests.rs`,
`monal_finds_pep_and_subscriptions_are_acknowledged`, citando o
`MLIQProcessor.m` do Monal) lista as features de disco#info da conta
que o Monal exige pra habilitar OMEMO — todas no namespace
`http://jabber.org/protocol/pubsub#`: `filtered-notifications`,
`publish-options`, `publish`, `subscribe`, `create-nodes`,
`delete-items`, `delete-nodes`, `persistent-items`, `retrieve-items`,
`auto-create`, `item-ids`, `multi-items`, `config-node-max` (a lista
completa que o archelon anuncia está em `pep.rs`, `FEATURES`).
Lição pro Sereno: **descobrir as features do servidor por disco#info
antes de presumir comportamento** — é barato e é o que os clientes
que funcionam fazem.

## 2. MAM (XEP-0313)

Namespaces: `urn:xmpp:mam:2` (e `urn:xmpp:mam:2#extended`), formulário
em `jabber:x:data`, paginação em `http://jabber.org/protocol/rsm`
(XEP-0059), resultados encapsulados em `urn:xmpp:forward:0` com
`urn:xmpp:delay`. Âncoras: `crates/archelon-xmpp/src/mam.rs` e
`hub.rs` (`mam_query`, `mam_metadata`).

### 2.1 O que entra no arquivo

O servidor arquiva mensagem `chat`/`normal` quando ela tem `<body/>`,
ou a hint `<store/>` (XEP-0334), **ou um filho `<encrypted/>`** — ou
seja: **mensagem OMEMO entra no arquivo mesmo sem body legível** (no
máximo com o body-fallback). Não entra: mensagem com `<no-store/>` ou
`<no-permanent-store/>`, carbons (XEP-0280) e resultados de MAM.
Toda mensagem arquivada ganha `<stanza-id xmlns='urn:xmpp:sid:0'
id='…' by='<bare JID da dona>'/>` (XEP-0359) — e um `<stanza-id/>` que
a stanza recebida alegue ser do próprio servidor é **removido** por
ele (só o servidor emite os seus). O `id` do `<result/>` (§2.3) é
esse id de arquivo: é a chave de paginação e de deduplicação do
cliente.

### 2.2 A consulta

```xml
<iq type='set' id='q1'>
  <query xmlns='urn:xmpp:mam:2' queryid='f27'>
    <x xmlns='jabber:x:data' type='submit'>
      <field var='FORM_TYPE' type='hidden'><value>urn:xmpp:mam:2</value></field>
      <field var='with'><value>ana@outro.example</value></field>
      <field var='start'><value>2026-12-20T00:00:00Z</value></field>
    </x>
    <set xmlns='http://jabber.org/protocol/rsm'>
      <max>50</max>
      <after>YWxwaGE</after>
    </set>
  </query>
</iq>
```

- Sem formulário, um `iq get` com `<query xmlns='urn:xmpp:mam:2'/>`
  devolve **o formulário que o servidor aceita** (`mam::form()`):
  `FORM_TYPE` (hidden, `urn:xmpp:mam:2`), `with` (jid-single),
  `start`/`end` (text-single, datas XEP-0082), `before-id`/`after-id`
  (text-single), `ids` (list-multi) e
  `{urn:xmpp:fulltext:0}fulltext` (busca no body — extensão do
  archelon, não presumir em outro servidor).
- `with` como **bare JID casa qualquer resource** daquela conta;
  como full JID, casa só aquele resource (XEP-0313 §4.1.1).
- **Página**: default de 50 resultados quando o cliente não pede
  `<max/>`, teto de 100 por página — **constantes do archelon**
  (`mam.rs`: `DEFAULT_PAGE`, `MAX_PAGE`); outro servidor tem as suas.
  O cliente pede a página seguinte com `<after>` = último id da
  página anterior, e a anterior com `<before>`.
- O `queryid` é devolvido em cada `<result/>`: é como o cliente
  separa respostas de consultas concorrentes.
- `<flip-page/>` (extensão `#extended`) inverte a ordem da página.

### 2.3 Os resultados e o `<fin/>` — fim de página

Cada resultado é um `<message>` endereçado ao resource que perguntou:

```xml
<message from='eu@exemplo.org' to='eu@exemplo.org/sereno'>
  <result xmlns='urn:xmpp:mam:2' id='YWxwaGE' queryid='f27'>
    <forwarded xmlns='urn:xmpp:forward:0'>
      <delay xmlns='urn:xmpp:delay' stamp='2026-12-20T15:04:05Z'/>
      <message xmlns='jabber:client' from='ana@outro.example/phone' to='eu@exemplo.org'>
        …
      </message>
    </forwarded>
  </result>
</message>
```

E a página fecha com o **result do IQ** carregando o `<fin/>`:

```xml
<iq type='result' id='q1'>
  <fin xmlns='urn:xmpp:mam:2' complete='true'>
    <set xmlns='http://jabber.org/protocol/rsm'>
      <first>YWxwaGE</first><last>YmV0YQ</last><count>237</count>
    </set>
  </fin>
</iq>
```

Semântica (`hub.rs`, `mam_query`; `mam.rs`, `page_set`):

- **`complete='true'` só aparece quando a página alcança o fim** dos
  resultados na direção da paginação. Sem `complete`, há mais página:
  continua com `<after>` = `<last/>`. Sem `<fin/>`, a consulta não
  terminou — página e `<fin/>` saem juntos ou não saem; um cliente
  sem `<fin/>` espera até o próprio timeout.
- `<count/>` é o total de resultados do filtro, ignorando a
  paginação. `<first/>`/`<last/>` são os ids de arquivo da página —
  os cursores da próxima consulta.
- A ordem dentro da página é cronológica (do arquivo), inclusive
  paginando pra trás com `<before>` (o servidor inverte a página
  antes de entregar).

### 2.4 Erros e limites da consulta

- Paginar de um id **que não está no arquivo** (`<after>`, `<before>`,
  `after-id`, `before-id`) → `item-not-found`.
- Campo de formulário **desconhecido** → `feature-not-implemented`
  nomeando o campo; `<index/>` no RSM → idem (paginação é por id, não
  por posição). `FORM_TYPE` errado ou data fora do XEP-0082 →
  `bad-request`.
- Metadados do arquivo: `iq get` com
  `<metadata xmlns='urn:xmpp:mam:2'/>` devolve a primeira e a última
  mensagem arquivadas (XEP-0313 §7.1) — o cliente descobre os limites
  antes de paginar.

## 3. Stream Management (XEP-0198)

Namespace: `urn:xmpp:sm:3`. Âncoras: `crates/archelon-xmpp/src/c2s/sm.rs`
(a máquina de contadores) e `c2s.rs` (`bind`, `resume`, `sm_element`).
Tudo nesta seção é nonza (elemento de stream, fora de stanza): SM não
é IQ nem message.

### 3.1 Enable — depois do bind, nunca antes

Com a sessão ligada (bind feito), o cliente pede:

```xml
<enable xmlns='urn:xmpp:sm:3' resume='true'/>
```

E o servidor responde:

```xml
<enabled xmlns='urn:xmpp:sm:3' id='<id-da-sessao>' resume='true' max='300'/>
```

- O `id` é o **previd**: o identificador que o cliente guarda pra
  retomar esta sessão (§3.3). Sem `resume='true'` no pedido, não há
  `id` — a sessão conta stanzas, mas não é retomável.
- `max` é a janela de retomada em segundos que o servidor oferece
  (no archelon, o `resume_timeout` dele, mínimo 1).
- `<enable/>` **antes do bind** é recusado com
  `<failed xmlns='urn:xmpp:sm:3'><unexpected-request xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/></failed>`
  — a ordem é SASL → bind → enable. Pedir enable duas vezes na mesma
  sessão: o mesmo `<failed/>`.

### 3.2 Contadores, `<r/>` e `<a/>`

- Cada lado conta as stanzas **tratadas** (message/presence/iq) num
  contador `h` **módulo 2³²**, que envolve (wrap) — a aritmética de
  ack é toda em diferenças com wrap (`sm.rs`: `h_in`, `h_out`,
  `wrapping_add`/`wrapping_sub`).
- O cliente pede a contagem do servidor com `<r/>`; o servidor
  responde na hora com `<a xmlns='urn:xmpp:sm:3' h='<quantas tratou das tuas/>'/>`.
- O cliente responde aos `<r/>` do servidor com o seu `<a/>` — e é
  esse ack que **esvazia a fila de não-confirmadas** do servidor: ele
  descarta as stanzas até o `h` ackado e guarda o resto.
- Um `<a/>` com `h` **maior que o total enviado** é erro de stream
  (no archelon, encerra a sessão): ack não é palpite, é contagem
  exata do que foi processado.
- O servidor tem um **teto de não-confirmadas** por sessão (no
  archelon, 500 — política dele, não da XEP): estourar encerra a
  sessão com `resource-constraint`. Um cliente que nunca acka segura
  a fila do servidor até cair — o Sereno acka sempre.

### 3.3 Resume — a sessão sobrevive à conexão

Conexão nova, depois do SASL, **em vez do bind**, o cliente manda
como primeiro elemento:

```xml
<resume xmlns='urn:xmpp:sm:3' h='<quantas tratou das do servidor>' previd='<id-da-sessao>'/>
```

Resposta de sucesso:

```xml
<resumed xmlns='urn:xmpp:sm:3' previd='<id-da-sessao>' h='<quantas o servidor tratou das tuas>'/>
```

E na sequência, ainda na retomada (`c2s.rs`, `resume`):

1. O servidor **reenvia as stanzas não-confirmadas** da sessão
   caída — as que o `h` do `<resume/>` não cobriu — renumeradas a
   partir desse `h`. O que o cliente já tinha tratado mas cujo ack
   se perdeu **vem de novo**: duplicata é preferível a perda, e a
   deduplicação é problema do cliente (id de stanza / id de arquivo
   MAM, §2.1).
2. Se sobrou não-confirmada reenviada, o servidor manda um `<r/>`
   pedindo o ack do reenvio.
3. Um `h` que não fecha com o que foi enviado (cliente que perdeu o
   próprio estado) faz o servidor **reenviar tudo** o que tem na
   fila — de novo: duplicata antes que perda.

Falhas da retomada:

- `previd` desconhecido ou expirado →
  `<failed xmlns='urn:xmpp:sm:3'><item-not-found/></failed>`.
- `<resume/>` sem `previd` ou sem `h` → `<failed/>` com
  `bad-request`. Depois de um `<failed/>`, o caminho é **bind novo +
  ressincronização completa** (presença, PEP, MAM) — a sessão antiga
  acabou.
- A janela é finita: a sessão caída fica retomável **em memória**
  (no archelon, 5 minutos; `docs/design.md` dele) e depois expira.
  SM **não é persistência**: quem precisa que estado sobreviva a
  restart de servidor é o MAM (§2) e o PEP (§1) — confusão que a
  spec do store já recusou pelo outro lado (`docs/dev/store.md`,
  princípio 6).

### 3.4 O espelho do lado cliente (o que o Sereno implementa)

A máquina é simétrica (`sm.rs` é a metade do servidor; a do cliente é
a mesma lógica com os papéis trocados):

- Guardar, por sessão: `previd`, o contador de **recebidas
  tratadas** (o `h` que vai nos `<a/>` e no `<resume/>`) e a **fila
  de enviadas não-confirmadas** (o que reenviar mentalmente — quem
  reenvia é o servidor; o cliente precisa saber o que pode ter se
  perdido se a retomada falhar).
- Responder `<r/>` com `<a/>` sem demora, e pedir `<r/>` depois de
  rajadas de envio, pra fila do servidor não crescer.
- Ao reconectar: tentar `<resume/>` **antes** de qualquer bind;
  tratar `<resumed/>` + reenvios como continuação (deduplicando);
  tratar `<failed/>` como sessão nova.
- Detalhe vizinho, do mesmo arquivo (`sm.rs`, `Csi`): com CSI
  (XEP-0352), o cliente anuncia `<inactive xmlns='urn:xmpp:csi:0'/>`
  e o servidor **segura** presence e chat states até algo que importe
  (ou o `<active/>`). Pro Sereno, sempre-ligado, CSI é opcional —
  fica registrado porque divide o arquivo e a conversa de nonzas.

## 4. O Prosody dela: provado, presumido, lacunas

Esta referência descreve o comportamento a partir do archelon
(servidor de referência, testado contra Prosody em contêiner pelo
upstream). Sobre o **Prosody vivo da usuária**, o estado honesto é:

**Provado ao vivo (por nós):**

- **PEP de OMEMO legado**: publicar e ler devicelist e bundle com
  publish-options (`access_model=open`, `persist_items=true`,
  `max_items=1` na devicelist), item `current`, e a troca de mensagem
  OMEMO cifrada nos dois sentidos — lauda#228, contra o Prosody dela,
  com cliente real. A §1 inteira se apoia nisso.
- A devicelist dela (conta real) publica os nós legados
  `eu.siacs.conversations.axolotl.*` — observado nas faxinas de
  devices de 2026-12-20 (lauda#231/tulipa-infra#199).

**Presumido por spec e por interop de terceiros (não medido por nós):**

- MAM e SM no Prosody seguem as mesmas XEPs (o `mod_mam` e o
  `mod_smacks` são as implementações de referência do ecossistema, e
  o archelon passou nos testes de federação contra Prosody do
  upstream) — mas **as constantes dela** (tamanho de página, teto de
  não-confirmadas, janela de retomada do SM, expiração do arquivo
  MAM) são configuração do servidor dela e **não foram conferidas**.

**Lacunas (a fechar com nome próprio, não com presunção):**

- A configuração viva do Prosody dela (módulos e opções de
  `mod_pep`/`mod_mam`/`mod_smacks`) não foi lida nesta referência —
  é ato de infraestrutura (tulipa-infra) ou de disco#info na hora do
  uso (§1.8), não deste documento.
- SM contra o Prosody dela ainda não foi exercitado por nós: o spike
  usou a API simples do transporte antigo, sem SM (ver
  `docs/dev/pilha-xmpp.md`, §3). A primeira prova é a reprova viva
  do transporte novo, critério de aceite do ticket de transporte.
- MAM contra o Prosody dela, idem: nenhuma consulta nossa rodou
  ainda. Quando o Sereno for consumir arquivo, a consulta de
  metadados (§2.4) é a primeira conferência barata.

## 5. Fontes

Archelon (clone `mirrors/archelon`, somente leitura):

- PEP: `crates/archelon-xmpp/src/pep.rs` (configuração, publish,
  retenção), `crates/archelon-xmpp/src/hub/pep.rs` (dispatch, acesso,
  notificações, erros), `crates/archelon-xmpp/src/hub/caps.rs`
  (`+notify`, último item na presença), `crates/archelon-xmpp/src/hub/tests.rs`
  (stanzas exatas: devicelist, publish-options, Monal),
  `migrations/0034_xmpp_pep.sql`.
- MAM: `crates/archelon-xmpp/src/mam.rs` (arquivamento, consulta,
  paginação, formulário), `crates/archelon-xmpp/src/hub.rs`
  (`mam_query`, `mam_metadata`).
- SM: `crates/archelon-xmpp/src/c2s/sm.rs` (contadores, ack, resume,
  CSI), `crates/archelon-xmpp/src/c2s.rs` (enable/resume no fio,
  `<failed/>`).
- Interop com Prosody: `tests/federation/xmpp/` (config e cenários do
  upstream).

Spike do Sereno (prova viva contra o Prosody dela):

- `probe/src/bin/live.rs` (lauda#228): `publish_iq`, `items_iq`,
  `publish_identity`, `fetch_device_list`, `fetch_bundle`.

XEPs: 0060 (pubsub), 0163 (PEP), 0223 (publish-options), 0313
(MAM), 0059 (RSM), 0004 (data forms), 0198 (stream management),
0352 (CSI), 0115 (entity capabilities), 0359 (stanza ids), 0334
(message processing hints), 0280 (carbons), 0082 (date/time
profiles).
