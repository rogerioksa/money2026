# 00 — Visão geral

Money 2026 é um gerenciador financeiro pessoal em Python, inspirado no Microsoft
Money: contas, transações com categorias/transferências/splits, orçamentos
mensais, relatórios e importação de extratos QIF/OFX.

| Item | Valor |
|---|---|
| Pacote Python | `money99` |
| Interface | SPA em `web/` servida por Flask, aberta em janela pywebview |
| Banco | SQLite (`data/money99.sqlite`), via SQLAlchemy 2.0 |
| Dinheiro | Inteiro em centavos — nunca `float` |
| Idioma/moeda | pt-BR / BRL |
| Executável | App Rust/Tauri em `rust/` (`docs/07-rust-migration.md`); EXE PyInstaller removido |
| Python | 3.11+ |

## Estrutura

```
src/money99/
  main.py                         # entrypoint (CLI)
  app.py                          # create_app() + launcher pywebview
  data_path.py                    # pasta de dados gravável
  domain/                         # regras puras (money, account, transaction, budget)
  db/                             # models, repository, session (_migrate + seed)
  services/                       # budget, reports, importer, reconcile
  api/                            # blueprints REST
  web/                            # templates/base.html + static/{css,js}
tests/                            # pytest
docs/                             # esta documentação
rust/                             # app Rust/Tauri (desktop + mobile)
```

## Telas (SPA, hash-routes)

- `#/painel` — resumo enxuto do mês (receitas, despesas, resultado e poupança),
  posição atual (saldos, patrimônio, títulos, futuros e crédito) e, lado a
  lado, sugestões priorizadas ("Precisa de atenção") e Propósito 90 dias.
- `#/movimentacao` — menu único do fluxo financeiro, com etapas em abas no
  topo da tela: **1 Conta → 2 Extrato → 3 Importar**. A rota abre o Extrato;
  as etapas mantêm as rotas `#/contas`, `#/extrato?conta=…` e `#/importar`.
- `#/contas` — CRUD de contas com saldo (etapa 1 de Movimentação).
- `#/cartao` — faturas do cartão de crédito por ciclo (aberta/fechada/paga):
  compras à vista ou parceladas viram parcelas nas faturas futuras, com
  limite comprometido e baixa integral a partir de outra conta.
- `#/investimentos` — carteira B3: posições com custo médio (RV) ou lotes
  com accrual por indexador (CDI/IPCA/prefixado via séries BCB em cache),
  eventos de compra/venda/dividendo/JCP/split, alocação por classe e
  importação CSV/XLSX idempotente.
- `#/extrato` — filtro único no topo (conta, busca por descrição com
  autofill das descrições já lançadas — aplica ao filtrar, sem busca
  instantânea ao digitar —, visão Correntes por padrão, com opção Somente
  futuras e Todas — por data até/depois de hoje, período) e a lista separada em
  **Movimentação corrente** (até hoje; títulos vencidos marcados) e
  **Movimentação futura** (lançamentos futuros e títulos previstos), cada uma
  com total próprio; lançamento rápido e conciliação (individual e em massa
  para itens visíveis) e edição em lote das parcelas a vencer (checkbox nas
  linhas de título, com os dados no formulário Lançamento). Títulos a
  pagar/receber em aberto ou parciais aparecem na seção do seu dia de
  vencimento (corrente quando vencidos/vencendo hoje; futura quando
  previstos) e não somam no saldo. Um lançamento importado pode
  ser vinculado ao título (**Baixar título**) para dar baixa sem criar
  transação duplicada; o vínculo fica em `transactions.title_id` e pode ser
  desfeito (**Desvincular**), reabrindo o título. O formulário único de
  lançamento (seletor **Lançamento**: movimentação, título a pagar ou título a
  receber) cria transações avulsas ou títulos (inclusive séries recorrentes de
  consórcio, financiamento, assinatura, aluguel ou outro).
  Centros de custo são uma dimensão independente da categoria e podem ser
  criados inline no formulário.
- `#/relatorios` — gastos por categoria, patrimônio líquido, fluxo de caixa
  (canvas), projeção (com títulos agendados), DRE, orçamento mensal/anual
  (despesas e receitas, com roll-up de subcategorias), aging de
  recebíveis/pagáveis, simulador de dívidas (SAC × Price;
  avalanche/bola de neve), planejador de longo prazo (Lifetime/FIRE),
  simulação de Carnê-Leão e exportações CSV (IRPF) e TXF do ano.
- `#/importar` — preview e importação de extrato QIF/OFX/CSV/texto
  (etapa 3 de Movimentação).
- `#/mei` — relatórios do MEI: Caderno mensal, faturamento, despesas, lucro,
  fluxo de caixa anual, limite anual e exportação CSV do ano; PDF do mês e do ano.
- `#/business` — hub Business (só perfil empresarial): atalhos, estoque baixo,
  apontamento de horas não faturadas.
- `#/contatos` — clientes/fornecedores (prazo de pagamento e limite de crédito)
  e demonstrativo imprimível por cliente.
- `#/catalogo` — produtos/serviços (preço, unidade, incidência de imposto,
  estoque e mínimo).
- `#/faturas` — faturas de cobrança: rascunho com itens de catálogo/avulsos/horas,
  emissão gera o título a receber (baixa no Extrato), impressão com Pix copia e cola,
  cobrança Pix com webhook de baixa e emissão de NFS-e (conector configurável).
- `#/config` — senha, tema, perfis, plataforma/integrações (Open Finance com tokens
  cifrados e sync idempotente, DDA em lote, exportar/apagar dados do perfil LGPD)
  e banco de dados (backup/restauração/reset).
- `#/proposito` — Propósito 90 dias: propósito + porquê, check-ins de leitura
  manhã/noite, sequência, calendário de 90 dias e card no painel.

## Dados em runtime

- Banco: `data/money99.sqlite` (ao lado do cwd/exe; fallback `%APPDATA%/Money99`).
- Exportações: `data/exports/`.
- Backups: `data/backups/` (manuais em Configurações → Banco de dados e
  automáticos `pre-migration`, `pre-restore` e `pre-reset`).

## Operação e garantia de qualidade

O sistema foi evoluído com práticas de operação e confiabilidade típicas de
ambientes críticos:

- foco inicial em campos de entrada para reduzir passos e erros em cadastros
- atalhos de teclado para navegação e edição rápida de registros
- confirmação antes de exclusões e indicações visuais de estado de gravação
- melhoria de acessibilidade com foco visível em botões, inputs e seleções
- textos de cadastro normalizados para MAIÚSCULAS na exibição e na gravação
- corretor ortográfico pt-BR offline (Hunspell/WASM) com dicionário pessoal local
- acompanhamento do Propósito 90 dias com leitura diária manhã/noite e sequência
- validação de build via smoke test do executável Rust/Tauri

Essas melhorias têm como objetivo reduzir erro humano, aumentar velocidade de uso
em tarefas repetitivas e manter a solução estável em operação local.

## Convenções atuais de uso

- O saldo de abertura é lançado manualmente no Extrato como transação.
- A tela de Extrato oferece ações de conciliação em massa para os lançamentos
  filtrados/visíveis.
- Campos de texto amigáveis exibem e gravam MAIÚSCULAS; o corretor ortográfico
  sublinha palavras fora do dicionário pt-BR (ignora siglas curtas) e permite
  acrescentar termos ao dicionário pessoal no próprio popover.
- O Propósito 90 dias é escopado por perfil; reiniciar o ciclo mantém o texto e
  o porquê, mas apaga os check-ins para começar uma nova contagem.
