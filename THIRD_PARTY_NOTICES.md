# Avisos de terceiros

Money26 usa o Dinheirovisky como base de interface e aplicação desktop local-first.
Conceitos/funcionalidades do ERP Aberto serão adaptados em fases futuras.

## Dinheirovisky (MIT)
- Origem: https://github.com/DanielLinsAndrade/dinheirovisky
- Licença: MIT — Copyright (c) 2026 Daniel Lins Andrade
- Uso: base do aplicativo (Tauri + React + Rust/SQLite), estrutura de UI, migrações, backup/anexos/busca e demais módulos locais existentes.

Texto de licença (MIT) preservado no arquivo `LICENSE` deste repositório.

## ERP Aberto (MIT)
- Origem: https://github.com/gustacg/erp-aberto
- Licença: MIT — Copyright (c) 2026 ERP Aberto contributors
- Uso planejado/adaptado: conceitos de financeiro/ERP (plano de contas, títulos, DRE, conciliação), cadastros, vendas/PDV, estoque/compras, auditoria/LGPD e relatórios. A implementação será própria, local-first (SQLite/Rust), sem portar Supabase/RLS/Edge Functions.

```
MIT License

Copyright (c) 2026 ERP Aberto contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Dependências do Dinheirovisky
Os avisos de dependências do Dinheirovisky permanecem em `public/licenses/` e no `docs/` herdado desta base.
