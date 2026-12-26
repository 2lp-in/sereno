# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Dia Zero do repositório (#1): anatomia essencial conforme a norma
  GOST v3 e o perfil Lilya 2.4.0, esqueleto Rust do binário `sereno`
  e CI hermética em `.forgejo/workflows/ci.yml`.
- Spec do store persistente (#3): `docs/dev/store.md` — SQLite único,
  migrações aditivas versionadas, tabelas por feature, garantia de
  restart como teste permanente e fronteira de segredo.
- Decisão da pilha XMPP (#4): `docs/dev/pilha-xmpp.md` — o Sereno
  nasce sobre minidom + rxml + jid, com transporte cliente próprio e
  fino; sem `xmpp-parsers`, sem `tokio-xmpp`, sem `chrono` na árvore.
- Referência de protocolo (#5): `docs/dev/referencia-protocolo.md` —
  stanzas e semântica de PEP, MAM e Stream Management pelo lado do
  cliente/device, a partir do archelon e do Prosody.
- Spec da API e do modelo de sessão (#14): `docs/dev/api.md` +
  `docs/openapi.yaml` (OpenAPI 3.1 type-first) — o contrato que o
  Cochicho consome: sessão de cliente com casca e origem observada,
  token com escopo por casca, CORS por casca, emissão por troca
  OIDC, superfície v1 de conversas/mensagens/devices/confiança e
  erros nomeados.
