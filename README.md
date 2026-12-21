# Sereno

O bouncer XMPP do Xampu: o vigia noturno que segura a sessão dela.

## O que é

**Sereno** é o serviço que mantém a sessão XMPP da Lumen sempre ligada
no servidor, para o cliente Xampu (embutido no Lauda) nunca encontrar a
conversa desligada. É um bouncer: fica de plantão na rede, recebe e
guarda as mensagens e entrega quando um cliente dela aparece.

O nome é palavra comum do português, sem acento: o sereno é o vigia
noturno, o que faz a ronda enquanto todo mundo dorme — e também o
orvalho da noite.

## Desenho (resumo)

- Serviço próprio e desacoplado, em Rust, monousuária.
- OMEMO é inegociável: o Sereno é o device sempre ligado e cifra para
  todos os devices do destinatário e para os outros devices dela
  (fan-out multi-device). A v1 fala o perfil OMEMO legado; o perfil
  OMEMO 2 entra como camada posterior.
- Persistência de estado é requisito de nascença: chaves e sessões
  sobrevivem a restart, sem bundle órfão.
- O Lauda é cliente do Sereno por uma API própria; o Sereno não
  conhece a interface do Lauda.
- Desenho completo: ticket lauda#227; produto: lauda#249.

## Estado

Dia Zero (ticket #1): anatomia do repo conforme a norma GOST/Lilya.
Nenhuma funcionalidade ainda; a implementação vem em tickets próprios.

## Licença

GPL-3.0-or-later — ver `LICENSE`. É a mesma licença do Lauda.
