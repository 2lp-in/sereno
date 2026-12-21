# Decisão — pilha XMPP do Sereno

**Ticket:** sereno#4 (`feat(sereno): decisão da pilha XMPP — precedente
archelon × spike atual`)
**Produto:** Sereno, o bouncer XMPP cuja cliente é a Prosa (ticket-mãe:
lauda#249)
**Natureza:** decisão permanente. Este arquivo é o registro que o ticket
de transporte lê antes de qualquer código.
**Status:** decisão adotada pela Lumen em 2026-12-21 (registrada no
comentário 20323 do sereno#4), a partir da investigação de evidência
conduzida no mesmo dia (crates.io/docs.rs/lib.rs, repositórios das
crates, `Cargo.toml`/`Cargo.lock` do spike, clone do archelon).

## A decisão

**O Sereno nasce sobre `minidom` 0.19 + `rxml` 0.14 + `jid` 0.12, com
transporte cliente próprio e fino. Sem `xmpp-parsers`, sem `tokio-xmpp`
— e portanto sem `chrono` na árvore de dependências.**

O SASL/SCRAM do lado cliente não precisa ser manuscrito: a crate `sasl`
0.5 é o cliente SCRAM independente que o próprio archelon usa nos
testes dele.

## Contexto

O spike do bouncer (lauda#228/#231) se apoia em `xmpp-parsers` +
`tokio-xmpp`. O survey do archelon (`mirrors/archelon`, servidor
ActivityPub monousuária em Rust com servidor XMPP embutido) achou o
precedente inverso: o upstream **recusou** `xmpp-parsers`/`tokio-xmpp`
e escreveu stream/stanzas à mão sobre `minidom` + `rxml` + `jid`, com a
decisão documentada no registro dele (**decisão #212**, 2026-11-17,
`docs/design.md`): as crates recusadas exigem `chrono`, sinalizado como
não mantido e sem upgrade seguro. A pilha do produto não podia ser
herdada do spike sem conferir a premissa — este documento é a
conferência e o desfecho.

## Evidência

### 1. A cadeia `xmpp-parsers`/`tokio-xmpp` hoje

| Crate | Atual | Releases recentes | Quem mantém |
|---|---|---|---|
| `xmpp-parsers` | **0.23.0** (2026-06-11) | 0.22.0 (2025-11-01), 0.21.0 (2024-07-25), 0.20.0 (2023-08-20) | Projeto xmpp-rs (GitLab `xmpp-rs/xmpp-rs`) |
| `tokio-xmpp` | **6.0.0** (2026-06-11) | 5.0.0 (2025-11-01), 4.0.0 (2024-07-28), 3.5.0 (2023-10-24) | Idem — releases sincronizados com a família |
| `minidom` | **0.19.0** (2026-06-09) | 0.18.0 (2025-10-28), 0.17.0 (2025-09-17) | xmpp-rs |
| `rxml` | **0.14.0** (2026-02-21) | 0.13.3 (2025-10-03), 0.13.1 (2025-04-22) | jssfr (Codeberg `jssfr/rxml`), commits ativos pós-release |
| `jid` | **0.12.4** (resolvido no lock do spike) | série 0.12 vigente | xmpp-rs |

A família xmpp-rs **está viva** — trem de releases coordenado em
2025-11 e 2026-06 (parsers, tokio-xmpp, minidom e `xso` juntos). O
ritmo é de ~1 trem maior por ano desde 2024, não de manutenção
contínua, e a API quebra entre majors (0.21 → 0.22 → 0.23 em ~19
meses): "ficar" inclui migrações periódicas de qualquer forma.

### 2. A dependência problemática da decisão #212 — segue na cadeia, e piorou

- **`xmpp-parsers` 0.23.0 depende de `chrono ^0.4.5`, dependência
  normal e não-opcional** (página de dependências do docs.rs,
  conferida em 2026-12-21). Não há feature flag que a desligue.
  `tokio-xmpp` 6.0.0 depende de `xmpp-parsers`, logo **não existe
  configuração dessa pilha que expulse o `chrono`** — ele entra
  transitivo e inevitável. O lock do spike confirma:
  `xmpp-parsers 0.23.0 → chrono 0.4.46`, via `tokio-xmpp 6.0.0`.
- **O estado do `chrono` se agravou desde a decisão do archelon:**
  - **RUSTSEC-2026-0543** (2026-09-14): "chrono is unmaintained" —
    todas as versões afetadas, **"No fixed upgrade is available"**;
    alternativas recomendadas: `jiff` ou `time`.
  - O `lib.rs` atual do próprio `chrono` declara: *"Chrono is
    deprecated and no longer maintained"*, recomendando migração pra
    `jiff` (ou `time`).
  - O aviso antigo de som (RUSTSEC-2020-0159, `localtime_r`) está
    corrigido desde o 0.4.20 — **o problema atual não é uma
    vulnerabilidade conhecida, é status de manutenção**: qualquer
    problema futuro não terá correção, e o aviso dispara em
    `cargo audit`/`cargo deny` pra sempre, exigindo exceção
    permanente e justificada na política de dependências.

Ou seja: a premissa da #212 não só segue verdadeira como foi
formalizada pela própria RustSec depois que o archelon decidiu.

### 3. O que o spike usa de fato (a parte que a decisão costuma errar)

Medido nos `Cargo.toml`/`Cargo.lock` e no código dos probes do spike
(`probe/src/bin/live.rs`, 402 linhas; `probe2/src/bin/live2.rs`, 427):

- **`xmpp-parsers` não é dependência direta de nada do spike** — entra
  só como transitiva do `tokio-xmpp`, reexportada como
  `tokio_xmpp::parsers`. Do `parsers`, o código usa exatamente **três
  tipos**: `message::Message`, `presence::Presence` e
  `stanza::Stanza`. Todo o resto é transporte do `tokio-xmpp`.
- **Tudo que é OMEMO e PEP é XML montado à mão**: os IQs de
  publish/fetch de devicelist e bundle são strings XML construídas no
  próprio `live.rs` e parseadas por extração manual de elementos
  minidom. Os parsers tipados de pubsub do `xmpp-parsers` **não são
  usados**.
- A cripto OMEMO (`dziber-omemo 0.0.3`) depende só de `minidom 0.18`
  — **não toca `xmpp-parsers` nem `tokio-xmpp`**.
- Fricção já presente no spike: o lock carrega **duas versões de
  minidom** (0.18.0, da dziber e do uso direto; 0.19.0, do
  tokio-xmpp/xmpp-parsers) e duas de rxml (0.13.3 e 0.14.0), e o
  `live.rs` tem funções de conversão entre os dois tipos de `Element`.
  A pilha "pronta" já custa uma camada de conversão hoje.
- O que o transporte do spike exercita (via `Client` simples do
  tokio-xmpp): conexão TCP + STARTTLS, SASL, bind, presença inicial,
  IQ set/get com correlação por id, envio/recebimento de message.
  **Não exercita** XEP-0198 (stream management), carbons nem MAM — o
  `Client` usado é a API simples; o `StanzaStream` do tokio-xmpp 6,
  que faz SM + reconexão automática, **não foi usado em nenhuma fase
  viva**.

### 4. A alternativa cobre o lado cliente?

As versões que o archelon usa **são as atuais**: minidom 0.19.0, rxml
0.14.0, jid 0.12.x — nenhuma defasagem. As três são MPL-2.0
(compatível com o GPL-3.0-or-later do Sereno; aqui se adotam as
*dependências públicas*, não o código AGPL do archelon). Detalhe
estrutural: **a base é a mesma família** — minidom é construído sobre
rxml e o próprio `xmpp-parsers` é minidom + `xso` por baixo. Trocar
não é trocar de ecossistema; é descer um andar no mesmo prédio.

minidom/rxml/jid dão: parser de stream XML restrito (rxml), DOM
(minidom) e JIDs validados (jid). **Não dão** conexão nem sessão. O
que o Sereno escreve na mão, medido pelos módulos análogos do archelon
(`crates/archelon-xmpp/src/`, contagem de 2026-12-21):

| Peça cliente | Análogo no archelon (servidor) | Linhas dele | Nota pro lado cliente |
|---|---|---|---|
| Framing de stream XML (abrir stream, separar stanzas, nonzas) | `stream.rs` 496 + `xml.rs` 324 | 820 | O desenho transfere; o lado cliente é um subconjunto (não roteia, não aceita) |
| SASL/SCRAM (prover, não verificar) | `scram.rs` 538 | 538 | A matemática é espelhada; alternativa com evidência: a crate `sasl` 0.5, usada pelo archelon como cliente SCRAM independente nos testes |
| Sessão c2s: negociação de features, STARTTLS, bind, session | `c2s.rs` 1.001 (servidor, inclui aceitar/rotear) | 1.001 | O subconjunto cliente (conectar, negociar, bind, presença) é fração disso |
| XEP-0198 stream management (enable/resume, `h`, fila de não-confirmadas) | `c2s/sm.rs` 263 | 263 | Lógica espelhada quase linha a linha: contadores e fila são os mesmos, muda quem pede |
| TLS cliente | `tls.rs` 342 (lado accept) | — | Lado cliente é `tokio-rustls` padrão, bem menor |
| **Total de referência** | | **~2.600** (sem testes) | Estimativa do análogo cliente: **1.500–3.000 linhas próprias + testes** |

Fora da conta, porque o Sereno precisa de qualquer jeito, com
qualquer pilha: stanzas de PEP/OMEMO (já escritas à mão no spike),
MAM/carbons quando vierem, e a máquina de reconexão do bouncer.

Comparação honesta do outro lado: ficar no `tokio-xmpp` **também**
não é custo zero pro Sereno final — o spike usou o `Client` simples,
e o bouncer precisa de SM e reconexão resiliente; isso significa
migrar pro `StanzaStream` (API diferente, não exercitada em nenhuma
prova viva) ou escrever a resiliência em volta do `Client`. A
vantagem "já está provado" é menor do que parece: o que está provado
é a API simples, sem SM.

Quanto aos parsers tipados de XEPs que o `xmpp-parsers` oferece
(MUC, pubsub parcial, carbons, SM, disco): perdê-los significa montar
à mão, em minidom, cada payload que o Sereno usar. O tamanho real
dessa perda, medido pelo spike: **os payloads que o Sereno v1 usa
(PEP devicelist/bundle, message OMEMO, presença) já são montados à
mão hoje** — a perda tipada medida é de três structs. MAM
(XEP-0313) e carbons (XEP-0280), quando entrarem, seriam trabalho
novo nos dois caminhos.

### 5. Custo de troca × permanência — e a prova do lauda#228

A prova viva do lauda#228 (interop OMEMO legado com o Conversations
real, nos dois sentidos) tem três pernas, com dependências distintas:

1. **Cripto OMEMO legado** (dziber-omemo: X3DH, Double Ratchet,
   bundles, payload v0) — depende só de minidom 0.18. **Intocada pela
   troca de transporte.** É a perna cara e a que provou interop com
   cliente real.
2. **Formato das stanzas PEP/OMEMO no fio** — XML montado à mão no
   spike, independente de parser tipado; a serialização sai de
   elementos minidom nos dois mundos. **Sobrevive**, com uma
   ressalva: hoje a serialização final passa pela conversão minidom
   0.18→0.19 do tokio-xmpp; sem tokio-xmpp, o Sereno monta direto no
   minidom do seu transporte e a conversão some (a fricção 0.18/0.19
   com a dziber continua existindo enquanto a dziber pinar 0.18 —
   igual nos dois caminhos).
3. **Transporte** (conectar, STARTTLS, SASL, bind no Prosody dela) —
   é a perna do `tokio-xmpp`. **Esta a troca invalida**, e precisa
   ser reprovada: um ciclo vivo completo contra o Prosody (o mesmo
   roteiro da fase 1 do #228: publicar identidade, buscar bundle do
   par, cifrar, enviar, receber, decifrar). É a perna mais barata das
   três — o roteiro e as contas de teste já existem.

**Trocar a pilha não invalida a prova OMEMO; invalida só a prova de
transporte, cuja reprova é um ciclo vivo de roteiro conhecido.** Quem
afirma que "trocar joga fora o #228" está fundindo as pernas 1 e 3.

**Custo de permanecer:** `chrono` permanente na árvore (sem feature
que o desligue, sem upgrade que o salve), com exceção eterna no
`cargo deny`/`cargo audit`; a dívida já visível de duas versões de
minidom/rxml com camada de conversão; dependência do trem anual do
xmpp-rs pra qualquer correção. Em troca: zero código de transporte
próprio, `StanzaStream` com SM pronto (não provado por nós) e os
parsers tipados disponíveis se o escopo crescer.

**Custo de trocar:** escrever e manter ~1.500–3.000 linhas de
transporte cliente (stream, SASL via crate `sasl` ou própria, bind,
SM) + testes — código de protocolo é onde moram os bugs sutis de
sessão (a lição do lauda#231 foi exatamente um bug de estado de
sessão, não de cripto); reprovar o transporte ao vivo (um ciclo,
roteiro pronto); perder os parsers tipados futuros. Em troca: árvore
**sem `chrono`**, uma versão só de minidom no transporte, controle
total sobre reconexão/SM (o coração de um bouncer sempre-ligado) e
alinhamento com o precedente do archelon — que sustenta um *servidor*
inteiro, com fuzz no parser de stream, sobre exatamente essas três
crates.

Fato que pesa na balança do Sereno especificamente: ele é
**monousuária e fala com um único servidor conhecido** (o Prosody
dela, configuração conhecida e testada). A superfície de transporte
que precisa funcionar é estreita e fixa — não é um cliente genérico
que precisa negociar com o mundo. Isso encolhe o risco da pilha
própria e encolhe o valor do `tokio-xmpp` genérico.

## Fundamentos da decisão

Na ordem do peso:

1. O motivo da recusa do archelon (#212) está **mais forte hoje** do
   que quando ele decidiu: RUSTSEC-2026-0543 formalizou o `chrono`
   como não mantido, sem upgrade corretivo, e os autores recomendam
   migrar. Permanecer é assinar uma exceção de auditoria eterna por
   uma dependência que só entra por tipos de data/hora.
2. Medido no código, o Sereno quase não usa o que a pilha oferece:
   três tipos de stanza do `xmpp-parsers`, nenhum parser de PEP/OMEMO
   (tudo à mão em minidom), e a API de transporte provada é a simples,
   sem SM — a parte valiosa do `tokio-xmpp` moderno (`StanzaStream`)
   teria de ser adotada e provada do zero de qualquer jeito.
3. A prova cara (OMEMO legado com cliente real, lauda#228) **não
   depende da pilha**: vive na dziber-omemo sobre minidom. A troca só
   reabre a perna de transporte, reprovável com um ciclo vivo de
   roteiro existente.
4. Há precedente forte e auditável: um servidor XMPP completo, com
   fuzz e testes contra 12 servidores (incl. Prosody), roda sobre
   essas três crates. O análogo cliente é uma fração disso
   (~1.500–3.000 linhas pela medição dos módulos dele), e a
   superfície do Sereno é estreita por desenho (uma usuária, um
   servidor).
5. SASL/SCRAM não precisa ser escrito à mão: a crate `sasl` 0.5 é
   usada pelo próprio archelon como cliente SCRAM independente nos
   testes dele.

## Alternativas recusadas

- **Permanecer em `tokio-xmpp` 6 + `xmpp-parsers` 0.23.** Recusada
  pelo fundamento 1: o `chrono` é não-opcional e não-removível nessa
  cadeia, e o benefício medido (fundamento 2) não paga a exceção
  permanente. Seria a escolha certa pra um cliente genérico e
  multi-servidor; o Sereno não é.
- **Híbrido: manter `tokio-xmpp` só pelo transporte, sem usar
  `xmpp-parsers` diretamente.** Recusada por ser impossível no
  objetivo: o `chrono` entra pelo `tokio-xmpp → xmpp-parsers` mesmo
  sem uso direto — paga o custo inteiro sem remover o problema. (O
  spike atual já é esse híbrido de fato, e o lock dele tem o `chrono`
  do mesmo jeito.)
- **Híbrido inverso: base minidom/rxml/jid + `StanzaStream` do
  tokio-xmpp.** Recusada: o `StanzaStream` é construído sobre os
  tipos do `xmpp-parsers` — importá-lo reimporta a cadeia inteira,
  incluindo o `chrono`. SM cliente é a peça de lógica espelhada mais
  bem delimitada (~263 linhas no análogo servidor); escrever a nossa
  é viável.
- **Trocar `chrono` por `jiff`/`time` via patch/fork do
  `xmpp-parsers`.** Recusada: manter fork de parser de protocolo
  alheio é custo maior que escrever o transporte fino, e cria uma
  dependência que só nós mantemos — o pior dos dois mundos.

## Condições e ressalvas

- A reprova de transporte ao vivo (ciclo completo contra o Prosody
  dela, roteiro da fase 1 do lauda#228) é **critério de aceite** do
  ticket de transporte que nasce desta decisão, não acompanhamento
  opcional.
- A fricção minidom 0.18 (dziber) × 0.19 (transporte) **persiste**
  nos dois caminhos enquanto a dziber-omemo 0.0.3 pinar 0.18; a
  troca não a resolve nem a piora. Resolver isso é assunto do
  fork/vendor da dziber, outro ticket.
- Não conferido na investigação: ritmo de commits internos do
  repositório xmpp-rs (só releases); comportamento em runtime de
  qualquer das pilhas além do que os spikes lauda#228/#231 já
  provaram; tamanho final do transporte próprio (a estimativa é por
  analogia medida, não por protótipo).
