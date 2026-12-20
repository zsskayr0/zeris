# ZERIS

Sistema interno de gestão de pessoas, documentos e fechamento mensal de uma instituição de longa permanência para idosos (ILPI).

Substitui planilhas avulsas e pastas de documentos por:
- um cadastro central com histórico de vigências;
- documentos com backup contínuo;
- um fechamento mensal auditável.

> **Estado:** em produção, com dados reais da instituição. O repositório, os testes e o ambiente de desenvolvimento continuam usando só dados sintéticos (ADR 0016).

## Stack
- Rust (Axum) com SQLite.
- React com TypeScript (Vite), como PWA.
- Docker Compose numa VPS acessível só via Tailscale.
- Backup contínuo com restic.

## Estrutura
```
crates/zeris-dominio   tipos e regras puras (sem I/O)
crates/zeris-servidor  banco, blobs, API HTTP (/api/v1) e o binário `zeris`
web/                   interface React (SPA servida pelo próprio servidor)
```

## Rodar localmente
```
cd web && npm ci && npm run build && cd ..
cargo run -p zeris-servidor -- criar-admin --login direcao --nome "Direção"
cargo run -p zeris-servidor -- serve      # http://127.0.0.1:8480
```

## Licença
Todos os direitos reservados. Veja [LICENSE](LICENSE).
