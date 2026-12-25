# Money26

Base desktop local-first (Tauri + Rust + SQLite) criada a partir do **Dinheirovisky** (interface padrão), para evoluir com módulos inspirados no **ERP Aberto** (financeiro/ERP, PDV, estoque/compras), separados por perfil.

## Estado atual
- Código base: Dinheirovisky (UI e app desktop local); sem código do Money 2026.
- Login local (senha única com PBKDF2) e perfis **Pessoal** e **Empresa** com dados isolados por `profile_id`.
- Próximas fases: cadastros compartilhados, financeiro ERP, vendas/PDV, estoque/compras, relatórios/auditoria.

## Desenvolvimento
```bash
npm install
npm run tauri dev
```

## Licença
MIT. Veja `LICENSE` e `THIRD_PARTY_NOTICES.md`.
