//! Sereno — o bouncer XMPP: o vigia noturno que segura a sessão.
//!
//! O Sereno é um device XMPP sempre ligado: identidade, chaves e
//! sessões OMEMO moram nele, e o Cochicho (nas suas cascas) é
//! cliente da API dele. Esta biblioteca traz, por ora, o **store
//! persistente** (sereno#8): a porta de persistência do serviço,
//! conforme `docs/dev/store.md` e as features de `docs/dev/api.md`.
//! O transporte XMPP (sereno#9), o módulo OMEMO e a API entram nos
//! tickets deles, consumindo esta fachada.

pub mod store;
