# Money 2026

Gerenciador financeiro pessoal em Python, inspirado no Microsoft Money:
contas, transações com categorias, orçamentos, relatórios e importação QIF/OFX.

Interface web local (Flask + pywebview) empacotada em `.exe` único (PyInstaller).
Dados em SQLite, dinheiro em centavos (inteiros), interface pt-BR / BRL.

> **Migração para Rust em andamento** (`rust/`): núcleo de domínio puro +
> SQLite compartilhados por uma casca Tauri 2 para **desktop e mobile**
> (mesma base de código). O app Python continua sendo a versão utilizável
> até a paridade completa — detalhes, paridade por módulo e como rodar em
> `docs/07-rust-migration.md`.

Fluxo atual de abertura de conta: o saldo de abertura é lançado manualmente no
Extrato (não no cadastro da conta).

## Desenvolvimento

```powershell
.\.venv\Scripts\Activate.ps1
pip install -e ".[dev]"
money99            # abre janela pywebview
pytest             # testes
ruff check src tests
node --check "src\money99\web\static\js\app.js"
```

## Garantia operacional e UX

O projeto foi refinado para uso desktop com foco em produtividade e segurança:

- atalhos de teclado e foco automático para cadastro e edição de registros
- confirmação em ações destrutivas e feedback visual de carregamento
- ajustes de contraste e visibilidade para navegação acessível
- conciliação em massa no Extrato (conciliar/desfazer itens visíveis)
- contas a pagar/receber com séries recorrentes (consórcio, financiamento,
  assinatura, aluguel ou outro), cada parcela com vencimento próprio
- MEI com relatório anual de faturamento, despesas, lucro, fluxo de caixa e
  limite anual, com PDF do mês e do ano
- páginas de impressão com margens reduzidas para relatório e MEI
- textos de cadastro exibidos e gravados em MAIÚSCULAS (normalização na borda)
- corretor ortográfico pt-BR offline (Hunspell/WASM) nos campos de texto, com
  sugestões e dicionário pessoal salvo localmente
- Propósito 90 dias: propósito + porquê, leitura em voz alta manhã/noite,
  sequência, calendário de 90 dias e card no painel (dados por perfil)
- app Rust/Tauri (desktop e mobile) em `rust/` — ver `docs/07-rust-migration.md`

## Licença

Distribuído sob a licença **GPL-3.0-or-later** (ver `LICENSE`).
Software livre: pode ser usado, modificado e redistribuído, inclusive
comercialmente, desde que o código-fonte correspondente seja disponibilizado
sob a mesma licença.

Componentes de terceiros embarcados: Hunspell/hunspell-asm (GPL/LGPL/MPL e MIT;
textos em `src/money99/web/static/vendor/hunspell/`) e dicionário pt-BR VERO
(LGPLv3/MPL; ver `src/money99/web/static/dict/README_pt_BR.txt`).

## Instalação (Windows)

A partir do código-fonte:

```powershell
pip install -e ".[dev]"
money99
```

O aplicativo cria a pasta `data/` (ao lado do executável/código) com o banco
SQLite e a chave de sessão. Faça backup dessa pasta periodicamente.

> O EXE antigo (PyInstaller) foi removido do projeto e da Release. O
> executável atual é o app Rust/Tauri em `rust/` — ver
> `docs/07-rust-migration.md`.

## Documentação

Guias em `docs/` (visão geral, arquitetura, API, banco, build). Em caso de conflito
entre documentação e comportamento, o código e os testes são a fonte final de verdade.
