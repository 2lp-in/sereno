//! Framing de stream sobre o parser incremental do rxml — núcleo
//! puro, sem I/O (transporte.md §2).
//!
//! Bytes entram por `alimentar`, eventos de quadro saem: a abertura
//! do `<stream:stream>`, cada elemento completo da profundidade 1
//! (stanza ou nonza) como `minidom::Element`, e o fecho do stream.
//! Stanza cortada por fronteira de leitura é o caso normal.

use minidom::Element;
use rxml::Parser;

use super::erro::{ErroTransporte, Resultado};

/// Namespace do elemento de stream (RFC 6120).
pub const NS_STREAM: &str = "http://etherx.jabber.org/streams";

/// Um evento de quadro: a unidade que a negociação consome.
#[derive(Debug, Clone, PartialEq)]
pub enum EventoQuadro {
    /// O par abriu (ou reabriu, num stream restart) o stream.
    AberturaStream {
        de: Option<String>,
        para: Option<String>,
        id: Option<String>,
    },
    /// Um elemento completo da profundidade 1.
    Elemento(Element),
    /// O par fechou o stream.
    FechoStream,
}

/// O leitor de quadros: parser + pilha de elementos em construção.
pub struct LeitorDeQuadros {
    parser: Parser,
    /// Elementos abertos abaixo do stream (o stream em si é a
    /// bandeira `aberto`, não um elemento da pilha).
    pilha: Vec<Element>,
    aberto: bool,
    /// Bytes ainda não consumidos pelo parser.
    restos: Vec<u8>,
}

impl Default for LeitorDeQuadros {
    fn default() -> Self {
        Self::novo()
    }
}

impl LeitorDeQuadros {
    pub fn novo() -> Self {
        LeitorDeQuadros {
            parser: Parser::default(),
            pilha: Vec::new(),
            aberto: false,
            restos: Vec::new(),
        }
    }

    /// Stream restart (transporte.md §2): parser novo, profundidade
    /// zero, mesma corrente. Só é chamado em ponto de sincronia da
    /// negociação; elemento pela metade nesse ponto é violação do
    /// par e é descartado com o estado velho.
    pub fn reiniciar(&mut self) {
        self.parser = Parser::default();
        self.pilha.clear();
        self.aberto = false;
        self.restos.clear();
    }

    /// Alimenta um pedaço de bytes e devolve os eventos que ele
    /// completou (possivelmente nenhum, possivelmente vários).
    pub fn alimentar(&mut self, _bytes: &[u8]) -> Resultado<Vec<EventoQuadro>> {
        Err(ErroTransporte::NaoImplementado {
            operacao: "quadro.alimentar",
        })
    }
}

/// O cabeçalho de abertura de stream que o cliente envia (RFC 6120
/// §4.2): sem declaração XML, como manda o perfil de stream.
pub fn abertura_stream(para: &str) -> String {
    format!(
        "<stream:stream xmlns='jabber:client' \
         xmlns:stream='http://etherx.jabber.org/streams' \
         to='{para}' version='1.0'>"
    )
}

/// O fecho de stream que o cliente envia ao encerrar.
pub fn fecho_stream() -> &'static str {
    "</stream:stream>"
}

/// Serializa um elemento pro fio, sem declaração XML.
pub fn serializar(_elemento: &Element) -> Resultado<Vec<u8>> {
    Err(ErroTransporte::NaoImplementado {
        operacao: "quadro.serializar",
    })
}
