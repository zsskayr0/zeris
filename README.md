# ZERIS

Sistema interno de gestão de pessoas, documentos e fechamento mensal de uma instituição de longa permanência para idosos (ILPI).

Substitui planilhas avulsas e pastas de documentos por:
- um cadastro central com histórico de vigências;
- documentos com backup contínuo;
- um fechamento mensal auditável.

> **Estado:** fase F0 (fundação) em andamento. Ainda não é usado com dados reais.

## Stack
- Rust (Axum) com SQLite.
- React com TypeScript (Vite), como PWA.
- Docker Compose numa VPS acessível só via Tailscale.
- Backup contínuo com restic.

## Estrutura
```
crates/zeris-dominio   tipos e regras puras (sem I/O)
crates/zeris-servidor  banco, blobs, HTTP e o binário `zeris`
```

## Licença
Todos os direitos reservados. Veja [LICENSE](LICENSE).
