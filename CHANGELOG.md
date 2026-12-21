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
