# Desenho — transporte XMPP do Sereno

**Ticket:** sereno#9 (`feat(sereno): transporte XMPP cliente sobre
minidom+rxml+jid (decisão no sereno#4)`)
**Produto:** Sereno, o bouncer XMPP cuja cliente é o Cochicho
(ticket-mãe: lauda#249)
**Natureza:** documentação permanente de desenho. A decisão de pilha
é do sereno#4 (`docs/dev/pilha-xmpp.md`); a semântica de protocolo é
da referência do sereno#5 (`docs/dev/referencia-protocolo.md`); este
arquivo fixa **como o transporte é construído** sobre as duas — os
módulos, as portas e as leituras que os documentos anteriores
deixaram nomeadas pra este ticket.
**Status:** desenho vigente, implementado pelo sereno#9.

## Fontes e âncoras

- **[P]** `docs/dev/pilha-xmpp.md` (sereno#4): minidom 0.19 +
  rxml 0.14 + jid 0.12, transporte cliente próprio e fino, SASL/SCRAM
  pela crate `sasl` 0.5, **sem `xmpp-parsers`, sem `tokio-xmpp`, sem
  `chrono` na árvore**.
- **[R]** `docs/dev/referencia-protocolo.md` (sereno#5): a máquina
  de SM pelo lado do cliente (§3.4 dela), a ordem SASL → bind →
  enable, o comportamento de `<resumed/>`/`<failed/>` e as lacunas
  honestas sobre o Prosody dela (§4 dela).
- **[S]** `docs/dev/store.md` (sereno#3): a máquina de estados da
  `entrega` (§3.4), o princípio 6 (estado de stream não é o store de
  sessões) e as dependências que a §9 dela deixou pra pilha — é este
  ticket que fecha a (b).
- **[A]** `docs/dev/api.md` (sereno#14): a semântica
  `entregue → confirmada` da saída (§9 dela): `entregue` = a stanza
  saiu pro Prosody; `confirmada` = o ack de SM do servidor.

## 1. Fronteiras: núcleo puro, casca assíncrona, serviço

Na forma da GOST-27 (domínio puro, comunicação por portas), o
transporte tem três camadas, e só a última conhece o mundo:

| Camada | Módulo | O que é |
|---|---|---|
| Núcleo puro | `transporte::quadro` | Framing de stream sobre o parser incremental do rxml: bytes entram, eventos de quadro saem (abertura de stream, elemento completo, fecho). Sem I/O, sem relógio, sem rede. |
| Núcleo puro | `transporte::negociacao` | A máquina da negociação c2s: features, STARTTLS, SASL/SCRAM, bind, enable/resume de SM. Elementos entram, ações saem (`Enviar`, `IniciarTls`, `SessaoPronta`, `Falhar`). |
| Núcleo puro | `transporte::sm` | A máquina de contadores do XEP-0198: `h` de recebidas tratadas, fila de enviadas não-confirmadas, aritmética de ack com wrap módulo 2³² [R §3.2]. |
| Casca | `transporte::sessao` | O laço assíncrono (tokio) que liga o núcleo a uma corrente qualquer (`AsyncRead + AsyncWrite`): lê bytes, alimenta o quadro, executa as ações da negociação, conta stanzas no SM, responde `<r/>` com `<a/>` sem demora [R §3.4]. |
| Serviço | `transporte::servico` | O device sempre-ligado: boot, reconexão com backoff, retomada antes de bind novo, e a cola com o store (§5). É a fachada que o processo consome. |

A corrente é uma **porta**: produção é TCP + STARTTLS
(`tokio-rustls`); a suíte usa correntes em memória e TCP de loopback
com um servidor roteirizado (§8). O núcleo não sabe qual é.

## 2. Framing (quadro)

- O parser é o `rxml::Parser` alimentado por fatias: cada leitura da
  corrente entra inteira, os eventos drenam até o `WouldBlock`, e o
  resto fica pro próximo pedaço. Stanza cortada no meio por fronteira
  de leitura é o caso normal, não exceção.
- Profundidade 0 é o `<stream:stream>`: abertura e fecho viram
  eventos próprios. Elemento que fecha na profundidade 1 é uma
  unidade completa (stanza ou nonza) e vira `minidom::Element`.
  Texto solto entre stanzas (o whitespace de keepalive) é ignorado;
  texto dentro de elemento é conteúdo dele.
- **Stream restart** (pós-STARTTLS e pós-SASL, RFC 6120): o cliente
  manda uma abertura nova sobre a mesma corrente e o servidor
  responde com outra — a abertura antiga nunca fecha. O quadro
  expõe `reiniciar()`: parser novo, profundidade zero, mesma
  corrente. Restart só acontece em ponto de sincronia
  pedido-resposta da negociação; elemento pela metade nesse ponto é
  violação do par, e o parser novo a descarta com o estado velho.
- XML malformado é erro nomeado (`xml-invalido`), nunca pânico nem
  reparo silencioso.

## 3. Negociação

A ordem é a da referência [R §3.1, §3.3]: **SASL → resume ou bind →
enable de SM**. Detalhes que este desenho fixa:

- **STARTTLS**: a política é de configuração, com dois valores
  nomeados — `exigir` (padrão do serviço: feature não oferecida é
  erro `tls-nao-oferecido`) e `permitir-claro` (só bancada e testes:
  o operador declara que esta conexão é clara). Não existe caminho
  em que a ausência de TLS seja aceita em silêncio: quem roda sem
  TLS **disse** que roda sem TLS.
- **SASL**: mecanismos aceitos, nesta ordem: `SCRAM-SHA-256`,
  `SCRAM-SHA-1` — via crate `sasl` [P §5], com a assinatura do
  servidor conferida no `<success/>` pela própria crate. `PLAIN` é
  recusado mesmo sobre TLS (a senha não viaja em claro por desenho;
  SCRAM é o mecanismo que o Prosody dela oferece e o que o spike
  provou). Servidor sem mecanismo aceitável:
  `sasl-sem-mecanismo-aceitavel`. `<failure/>` do servidor:
  `sasl-recusado`, com a condição dele nomeada no detalhe.
- **Channel binding declarado `None`**: a costura de canal não
  expõe o vínculo TLS, então este cliente **não** suporta channel
  binding e o gs2 do client-first diz `n` (`n,,`). Fixar é
  obrigatório: o default da crate `sasl` (`Unsupported`) gera o
  gs2 `y` ("suporto, mas acho que o servidor não") — e servidor
  que anuncia `SCRAM-…-PLUS` é **obrigado** pela RFC 5802 §6 a
  abortar o `y` com `malformed-request` (proteção contra
  downgrade). Foi a recusa da primeira prova viva contra o
  Prosody real (sereno#19, causa fechada por captura de fio); o
  Cochicho já tinha pago o mesmo preço na prova do lauda#314. A
  suíte roteirizada cobre o cenário -PLUS (§8) pra lição não se
  perder de novo.
- **Bind**: o resource é o do device (configuração do serviço); o
  JID completo devolvido pelo servidor é a identidade da sessão —
  o que o servidor disser, não o que pedimos.
- **SM é requisito do device**: sem a feature anunciada depois do
  bind, a sessão não serve ao contrato de entrega [A §9] e a
  negociação falha com `sm-nao-oferecido`. (Bancada que queira
  testar sem SM declara `permitir-ausencia` na configuração — de
  novo: declarado, nunca presumido.) Com SM, o `<enable/>` pede
  `resume='true'` sempre: sessão não-retomável não é opção do
  bouncer.
- **Resume antes de bind**: havendo `previd` vivo, a negociação
  pós-SASL tenta `<resume/>` primeiro [R §3.3]. `<resumed/>` =
  a sessão continua (contadores reconciliados pelo `h` dele);
  `<failed/>` = a sessão antiga acabou — o `previd` é descartado
  e a negociação segue pro bind **na mesma conexão**, com a perda
  declarada ao serviço (§4), nunca disfarçada de retomada.

## 4. Stream Management: estado em memória, destino nomeado

**Decisão que fecha a dependência [S §9(b)]: o estado de SM NÃO é
persistido.** Contadores, `previd` e fila de não-confirmadas vivem
na memória do processo, como no precedente [R §3.3: "SM não é
persistência"]. Quem precisa sobreviver a restart de processo é a
sessão OMEMO (o store) e o histórico (MAM/PEP no servidor); o SM
cobre a queda da **conexão**, não a do processo — processo novo é
sessão XMPP nova, com a fila de saída tratada pela regra do boot
(§5). Persistir SM criaria a ilusão de que a sessão sobrevive ao
processo, que é a confusão que o princípio 6 do store recusa [S §2].

Semântica da máquina (`transporte::sm`), espelho da referência
[R §3.4]:

- Toda stanza (message/presence/iq) que sai com SM ativo entra na
  fila de não-confirmadas, na ordem; toda stanza recebida e entregue
  à camada de cima soma no `h` que os `<a/>` carregam.
- `<a h>` do servidor confirma um prefixo da fila: a diferença é
  aritmética com wrap [R §3.2]; `h` além do total enviado é erro de
  stream (`ack-alem-do-enviado`) — ack não é palpite.
- O cliente pede `<r/>` depois de cada envio (rajada de um, no
  bouncer monousuária) pra fila do servidor não crescer [R §3.4], e
  responde ao `<r/>` do servidor na hora.
- **Destino das não-confirmadas quando a sessão morre** (resume
  recusado, ou fila devolvida na reconciliação do `<resumed/>`):
  elas **não são reenviadas em silêncio**. A máquina as devolve ao
  serviço como restantes nomeadas, e o serviço marca as entregas
  correspondentes `falha` (§5) — a mesma filosofia do boot [S §3.4]:
  reenvio automático fora de ordem com o ratchet é pior que a falha
  explícita; quem decide reenviar é a camada de cima, com a stanza
  na mão.

## 5. A cola com o store (entrega)

O transporte é quem chama as transições da `entrega` na saída
(laudo do sereno#8, comentário 27892; semântica de [A §9]):

| Momento | Chamada |
|---|---|
| Boot do serviço, antes de conectar | `falhar_saidas_pendentes(conta)` — saída `pendente` herdada do processo anterior vira `falha`, nunca reenvio [S §3.4]. Os ids afetados voltam no relatório de boot. |
| A stanza de uma entrega sai pela corrente | `marcar_entregue(id)` |
| O ack de SM cobre a stanza | `marcar_confirmada(id)` |
| A sessão morre com a stanza não-confirmada | `marcar_falha(id)` |

A ponte entre entrega e stanza é explícita: quem pede o envio
(a camada OMEMO/API, tickets próprios) entrega ao serviço o par
`(entrega_id, stanza)` — a linha da `entrega` já existe antes de a
stanza existir [S §3.4]. Envio sem entrega (stanzas de protocolo
das camadas de cima: PEP, disco, presença) usa a porta de stanza
crua do serviço e não toca a fila.

Fora desta cola, nomeado e **não** deste ticket: o nascimento e o
avanço das sessões OMEMO (`nascer_sessao`/`gravar_sessao`), os
eventos de decifragem (`registrar_evento`) e a republicação de
bundle pós-restart (`material_bundle`/`conferir_bundle`) são do
**módulo OMEMO**, que consome o transporte pela porta de stanzas.
O transporte não cifra, não decifra e não conhece bundle.

## 6. Reconexão

- O serviço é um laço: estabelecer → servir → cair → esperar →
  estabelecer. A espera é backoff exponencial com teto, os dois
  valores de configuração (padrão: 1 s dobrando até 60 s), e zera a
  cada sessão que alcança o estado pronta.
- **Toda tentativa que cai carrega o erro nomeado**: o desfecho de
  uma tentativa traz o `ErroTransporte` que a derrubou (conexão,
  TLS, negociação ou sessão), e o serviço emite o evento
  `TentativaFalhou` com ele **antes** da espera do backoff — falha
  de negociação nunca vira só "prazo esgotado" na mão do chamador
  (sereno#19: o laço descartava a causa e a diagnose custou três
  sondas). Havendo sessão estabelecida, o `Desconectado` continua
  emitido, depois do `TentativaFalhou`.
- Cair não apaga o `previd`: a próxima conexão tenta resume antes
  do bind (§3). Cair **durante** a negociação também volta ao laço.
- `<failed/>` de resume, ou SM expirado no servidor, é recomeço
  declarado: o serviço emite o evento de sessão nova, e a
  ressincronização (presença, PEP, MAM) é das camadas de cima —
  o transporte não finge continuidade que não houve [R §3.3].
- Presença inicial: estabelecida a sessão, o transporte publica
  `<presence/>` — é o que faz o servidor rotear e entregar PEP
  pro device [R §1.5]. Caps e presença estendida são das camadas
  de cima, por cima desta.

## 7. Erros nomeados

Vocabulário do transporte (`ErroTransporte::codigo()`); erro novo
exige alteração deste documento:

| Código | Significado |
|---|---|
| `nao-implementado` | Stub de fase (some na implementação) |
| `conexao-recusada` | A corrente TCP não estabeleceu (detalhe do SO) |
| `conexao-encerrada` | O par fechou a corrente/stream no meio da sessão |
| `xml-invalido` | O parser recusou os bytes do par |
| `tls-nao-oferecido` | Política `exigir` e o servidor não anunciou STARTTLS |
| `tls-recusado` | O servidor recusou o STARTTLS (`<failure/>`) ou o handshake falhou |
| `sasl-sem-mecanismo-aceitavel` | Nenhum SCRAM anunciado pelo servidor |
| `sasl-recusado` | `<failure/>` de SASL (condição no detalhe) |
| `sasl-divergente` | A prova do servidor no `<success/>` não conferiu |
| `bind-recusado` | O IQ de bind voltou erro (condição no detalhe) |
| `sm-nao-oferecido` | Política exige SM e a feature não foi anunciada |
| `sm-recusado` | `<failed/>` ao `<enable/>` |
| `ack-alem-do-enviado` | `<a h>` além do total de stanzas enviadas |
| `stanza-invalida` | Elemento que não é stanza nem nonza conhecida no contexto |
| `jid-invalido` | O JID da conta na configuração não é um bare JID válido |
| `conta-inexistente-no-store` | O boot não achou a conta do device no store |
| `store` | Um erro do store atravessou a cola (código dele preservado) |

## 8. Prova

- **Suíte**: o núcleo puro é testado por roteiros de elementos
  (features → ações), a máquina de SM por contadores (incluindo o
  wrap em 2³²), o SCRAM por troca completa contra o mecanismo
  servidor da própria crate `sasl`, e a sessão por um **servidor
  roteirizado** em processo: corrente em memória pro caminho claro
  declarado e TCP de loopback com STARTTLS de verdade (certificado
  de fixture) pro caminho de produção — conectar, autenticar,
  bind, enable, enviar, ack, cair, retomar.
- **Cenário -PLUS**: o servidor roteirizado anuncia
  `SCRAM-SHA-256-PLUS`/`SCRAM-SHA-1-PLUS` (tls-exporter) ao lado
  dos mecanismos sem PLUS, aplica a regra da RFC 5802 §6 sobre o
  gs2 (client-first que não abre com `n,,` é recusado, como o
  Prosody faz) e completa o SCRAM-SHA-256 até o sucesso — é o
  cenário que enxerga a diferença que o Prosody enxerga
  (sereno#19). A perna SCRAM dele é servida por um servidor
  SCRAM-SHA-256 mínimo do próprio roteiro: o mecanismo servidor
  da crate `sasl` só modela o mundo sem -PLUS (exige gs2 `y` de
  cliente sem binding), então quem encena o Prosody aqui é o
  roteiro, com a regra escrita nele.
- **Erro de negociação emergindo**: na perna do serviço, um
  servidor cujo certificado a configuração do cliente não valida
  faz a tentativa morrer com `TentativaFalhou` nomeado
  (`tls-recusado`) emitido na hora — nunca com o chamador
  esperando um prazo de prontidão.
- **Árvore sem `chrono`**: teste mecânico sobre o `Cargo.lock`
  (`chrono`, `xmpp-parsers` e `tokio-xmpp` ausentes), que é a
  conferência que o CI roda com a suíte [P, aceite do ticket].
- **Reprova viva**: o aceite do ticket pede o ciclo real contra o
  Prosody dela (contas de laboratório). Pela decisão dela de
  2026-12-24, prova contra servidor real é **aprovada caso a
  caso** — ela é passo nomeado posterior a este desenho, não parte
  automática da implementação. O instrumento descartável
  (`lumen/e2e_xmpp_federation`, e2e_xmpp#14) é o destino das
  rotinas quando houver contêineres disponíveis.

## 9. Decisões recusadas

1. **Persistir o estado de SM no store.** Recusada no §4: SM é
   estado de conexão, não de protocolo de longa duração; a
   retomada que ele promete é a da janela do servidor (minutos),
   e persistir criaria uma promessa que o servidor não assina.
2. **Reenvio automático das não-confirmadas após resume.**
   Recusado no §4: a stanza OMEMO reenviada fora de ordem com o
   ratchet é pior que a falha nomeada [S §3.4]; o transporte
   devolve as restantes e a decisão sobe.
3. **SASL PLAIN como fallback.** Recusado no §3: senha em claro
   não é desenho aceitável nem sobre TLS quando SCRAM está
   disponível nos dois lados — e está, nos dois servidores que
   importam (o Prosody dela e o roteirizado).
4. **Fallback silencioso pra texto claro quando o STARTTLS
   falha.** Recusado no §3: é exatamente o downgrade que a
   política nomeada existe pra impedir; claro só declarado.
5. **Sessão sem SM quando o servidor não oferece.** Recusada
   como padrão no §3 (idem, com `permitir-ausencia` declarado
   pra bancada): sem ack de SM não existe `confirmada`, e fingir
   o contrário quebraria o contrato da API [A §9] em silêncio.
