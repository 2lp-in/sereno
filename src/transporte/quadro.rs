//! Framing de stream sobre o parser incremental do rxml — núcleo
//! puro, sem I/O (transporte.md §2).
//!
//! Bytes entram por `alimentar`, eventos de quadro saem: a abertura
//! do `<stream:stream>`, cada elemento completo da profundidade 1
//! (stanza ou nonza) como `minidom::Element`, e o fecho do stream.
//! Stanza cortada por fronteira de leitura é o caso normal.

use minidom::Element;
use rxml::error::EndOrError;
use rxml::{AttrMap, Event, NcName, Namespace, Parse, Parser};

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
    pub fn alimentar(&mut self, bytes: &[u8]) -> Resultado<Vec<EventoQuadro>> {
        self.restos.extend_from_slice(bytes);
        let dados = std::mem::take(&mut self.restos);
        let mut cursor: &[u8] = &dados;
        let mut eventos = Vec::new();
        let resultado = loop {
            match self.parser.parse(&mut cursor, false) {
                Ok(Some(evento)) => {
                    if let Err(e) = self.processar(evento, &mut eventos) {
                        break Err(e);
                    }
                }
                Ok(None) => break Ok(()),
                Err(EndOrError::NeedMoreData) => break Ok(()),
                Err(EndOrError::Error(e)) => {
                    break Err(ErroTransporte::XmlInvalido {
                        detalhe: e.to_string(),
                    });
                }
            }
        };
        self.restos = cursor.to_vec();
        resultado.map(|()| eventos)
    }

    /// Um evento do parser vira zero ou um evento de quadro,
    /// montando elementos na pilha.
    fn processar(
        &mut self,
        evento: Event,
        saida: &mut Vec<EventoQuadro>,
    ) -> Resultado<()> {
        match evento {
            Event::XmlDeclaration(..) => Ok(()),
            Event::StartElement(_, (ns, nome), attrs) => {
                if !self.aberto {
                    if nome.as_str() == "stream" && ns.as_str() == NS_STREAM {
                        self.aberto = true;
                        saida.push(EventoQuadro::AberturaStream {
                            de: atributo(&attrs, "from"),
                            para: atributo(&attrs, "to"),
                            id: atributo(&attrs, "id"),
                        });
                        Ok(())
                    } else {
                        Err(ErroTransporte::StanzaInvalida {
                            detalhe: format!(
                                "esperava <stream:stream>, veio <{}> em '{}'",
                                nome.as_str(),
                                ns.as_str()
                            ),
                        })
                    }
                } else {
                    self.pilha.push(montar_elemento(ns, nome, attrs));
                    Ok(())
                }
            }
            Event::Text(_, texto) => {
                // Texto fora de elemento (o whitespace entre
                // stanzas) não é conteúdo de nada: ignora.
                if let Some(topo) = self.pilha.last_mut() {
                    topo.append_text(texto);
                }
                Ok(())
            }
            // O pareamento abertura × fecho quem confere é o
            // próprio rxml (Error::ElementMismatch → xml-invalido
            // no alimentar); aqui o fecho é sempre do topo.
            Event::EndElement(_) => match self.pilha.pop() {
                Some(elemento) => {
                    match self.pilha.last_mut() {
                        Some(pai) => {
                            pai.append_child(elemento);
                        }
                        None => saida.push(EventoQuadro::Elemento(elemento)),
                    }
                    Ok(())
                }
                None => {
                    if self.aberto {
                        self.aberto = false;
                        saida.push(EventoQuadro::FechoStream);
                        Ok(())
                    } else {
                        Err(ErroTransporte::XmlInvalido {
                            detalhe: "fecho de elemento sem abertura".to_string(),
                        })
                    }
                }
            },
        }
    }
}

/// Lê um atributo sem namespace do mapa do rxml.
fn atributo(attrs: &AttrMap, nome: &str) -> Option<String> {
    attrs
        .iter()
        .find(|((ns, n), _)| {
            ns.as_str().is_empty() && n.as_str() == nome
        })
        .map(|(_, valor)| valor.clone())
}

/// Monta o `Element` do minidom a partir do evento do rxml,
/// com os atributos (namespaces preservados).
fn montar_elemento(ns: Namespace<'static>, nome: NcName, attrs: AttrMap) -> Element {
    let mut elemento = Element::bare(nome.as_str(), ns.as_str());
    for ((ans, anome), valor) in attrs.iter() {
        elemento.set_attr(ans.clone(), anome.clone(), valor.clone());
    }
    elemento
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
pub fn serializar(elemento: &Element) -> Resultado<Vec<u8>> {
    let mut bytes = Vec::new();
    elemento
        .write_to(&mut bytes)
        .map_err(|e| ErroTransporte::StanzaInvalida {
            detalhe: format!("serializar o elemento falhou: {e}"),
        })?;
    Ok(bytes)
}
