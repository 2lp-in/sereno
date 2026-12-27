//! Sereno — o bouncer XMPP: o vigia noturno que segura a sessão.
//!
//! O Sereno é um device XMPP sempre ligado: identidade, chaves e
//! sessões OMEMO moram nele, e o Cochicho (nas suas cascas) é
//! cliente da API dele. Esta biblioteca traz o **store
//! persistente** (sereno#8): a porta de persistência do serviço,
//! conforme `docs/dev/store.md` e as features de `docs/dev/api.md`;
//! e o **transporte XMPP** (sereno#9): o cliente c2s próprio sobre
//! minidom + rxml + jid, com SM e a cola da entrega, conforme
//! `docs/dev/pilha-xmpp.md` e `docs/dev/transporte.md`.
//! O módulo OMEMO e a API entram nos tickets deles, consumindo
//! estas fachadas.

pub mod store;
pub mod transporte;
