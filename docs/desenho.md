# Sereno — desenho (ponteiro)

Este documento é só o mapa da documentação permanente. O desenho do
Sereno não se duplica aqui (SSOT):

- Desenho e decisões do Xampu/bouncer: ticket **lauda#227**
  (bouncer próprio e desacoplado, OMEMO inegociável, fan-out
  multi-device, Converse.js recusado).
- Ticket-mãe do produto: **lauda#249**.
- Spikes que sustentam o desenho: lauda#228 (OMEMO legado viável em
  Rust, interop provada com cliente real) e lauda#231 (perfil OMEMO 2:
  delta delimitado; causa do defeito de decifragem da fase viva
  diagnosticada como estado de sessão, com persistência como correção).

## Decisões que valem desde o nascimento

1. O Sereno é um serviço próprio, com API própria; o Lauda é cliente.
2. A v1 fala o perfil OMEMO legado; o perfil OMEMO 2 é camada
   posterior sobre o mesmo miolo de sessão.
3. Chaves e sessões OMEMO persistem entre restarts (requisito, não
   detalhe): bundle republicado após restart é idêntico.
4. Monousuária: nenhuma abstração multi-inquilino entra no desenho.
