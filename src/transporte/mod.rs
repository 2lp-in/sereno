//! O transporte XMPP do Sereno — cliente próprio e fino sobre
//! minidom + rxml + jid (decisão do sereno#4,
//! `docs/dev/pilha-xmpp.md`), com o desenho em
//! `docs/dev/transporte.md` (sereno#9).
//!
//! Três camadas (GOST-27): o núcleo puro (`quadro`, `negociacao`,
//! `sm`) não faz I/O; a casca (`sessao`) liga o núcleo a uma
//! corrente qualquer; o serviço (`servico`) é o device
//! sempre-ligado, com a cola da entrega do store e a reconexão.
//! OMEMO não mora aqui: o transporte é a porta de stanzas do
//! módulo OMEMO (ticket próprio).

pub mod erro;
pub mod negociacao;
pub mod quadro;
pub mod servico;
pub mod sessao;
pub mod sm;

pub use erro::{ErroTransporte, Resultado};
pub use negociacao::{
    Acao, ConfigNegociacao, InfoSessao, InfoSm, PoliticaSm, PoliticaTls,
};
pub use quadro::{EventoQuadro, LeitorDeQuadros};
pub use servico::{ConfigTransporte, EventoTransporte, RelatorioBoot, Transporte, iniciar};
pub use sessao::{ComandoSessao, EnderecoServidor, EventoSessao, StanzaDeSaida};
pub use sm::{MaquinaSm, Retomada, StanzaRastreada};
