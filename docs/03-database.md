# 03 — Banco de dados

SQLite por usuário (`data/money99.sqlite`), SQLAlchemy 2.0 (`db/models.py`).
Na inicialização, `prepare_database()` valida o arquivo, faz backup quando
necessário, roda `init_db()` (`create_all` + `_migrate` + seed) e grava a versão
do schema em `PRAGMA user_version`.

## Tabelas

- **profiles** — `id, name, kind (personal|business), cnpj, legal_name,
  trade_name, opened_on, annual_limit, activity, active`. Separa os dados por
  perfil; `activity` (comercio/industria/servicos) escolhe a seção do Caderno do
  MEI.
- **accounts** — `id, profile_id, name, type, active, credit_limit, closing_day,
  due_day, loan_rate (% a.m. em texto), loan_min_payment` e campos
  internos para composição do saldo base.
  `credit_limit` (centavos) é o limite de crédito/cheque especial; o painel mostra
  `available = saldo + limite` em todas as contas. `closing_day`/`due_day`
  definem o ciclo de fatura do cartão; `loan_*` guarda taxa e parcela mínima
  do empréstimo.
- **categories** — `id, profile_id, name, kind (income|expense), parent_id`.
- **transactions** — `id, profile_id, date (ISO), description, account_id, amount
  (centavos), category_id, transfer_account_id, notes, reconciled,
  reconciled_at, reconcile_session_id, doc_issued,
  cost_center_id, title_id`.
  `doc_issued` (MEI) indica venda com documento fiscal (PJ). `title_id` aponta
  para o título (CAR/CAP) baixado por esta transação na conciliação; `NULL` quando
  não há vínculo. Várias transações podem baixar o mesmo título (baixas
  parciais); excluir o título/série desvincula as transações.
- **splits** — `id, transaction_id, category_id, amount`.
- **budgets** — `id, profile_id, year, month, category_id, planned`.
- **titles** — `id, profile_id, type (receivable|payable), description, amount
  (centavos), due_date (ISO), status (open|partial|paid|cancelled), account_id,
  category_id, cost_center_id, favorecido, favorecido_id, notes, paid_date,
  paid_amount`. Séries recorrentes acrescentam `recurrence_id` (identifica a
  série), `recurrence_kind` (consortium|financing|subscription|rent|other),
  `recurrence_interval` (weekly|biweekly|monthly|bimonthly|quarterly|semiannual|
  annual), `installment_no` e `installment_total`. Títulos avulsos usam
  `recurrence_id = ""`, `installment_no = 1` e `installment_total = 1`; índice
  `ix_titles_recurrence_id` apoia a listagem/exclusão da série.
  `invoice_id` aponta para a fatura (Business) que originou o título;
  `card_invoice_id`, para a fatura de cartão que contém a parcela.
- **card_invoices** — `id, profile_id, account_id, period_start, period_end,
  due_date`, unique por `(account_id, period_end)`. Status e totais são
  derivados dos títulos vinculados (sem coluna de status).
- **favorecidos** — `id, profile_id, name, kind (customer|supplier|both),
  document, phone, email, notes, active, payment_terms_days, credit_limit`
  (centavos). Clientes/fornecedores do perfil; exclusão é recusada quando há
  títulos, faturas ou horas vinculados.
- **catalog_items** — `id, profile_id, name, kind (product|service), unit_price`
  (centavos), `unit, description, tax_code, stock_qty, min_stock` (quantidades
  como `Decimal` em texto), `active`.
- **invoices** — `id, profile_id, favorecido_id, issue_date, due_date,
  status (draft|open|partial|paid|cancelled — status gravado; `partial`/`paid`
  são derivados do título vinculado), account_id, category_id, cost_center_id,
  notes, pix_key, discount_amount` (centavos).
- **invoice_items** — `id, invoice_id, catalog_item_id, time_entry_id,
  description, kind, qty` (`Decimal` em texto), `unit_price` (centavos),
  `tax_code`. Totais são calculados dos itens (nunca do payload do cliente).
- **time_entries** — `id, profile_id, favorecido_id, cost_center_id, description,
  work_date, hours` (`Decimal` em texto), `hourly_rate` (centavos/hora),
  `invoice_id` (preenchido ao virar item de fatura).
- **investment_assets** — `id, profile_id, ticker, name, asset_class
  (stock|fii|etf|bdr|treasury|cdb|lci|lca), indexator (prefixado|cdi|ipca),
  contracted_rate` (texto `Decimal`), `current_price` (centavos), `active`;
  unique por `(profile_id, ticker)`.
- **investment_events** — `id, profile_id, asset_id, date, type
  (buy|sell|dividend|jcp|split), qty` (`Decimal` em texto), `unit_price` e
  `amount` (centavos), `external_id`, `notes`; índice único parcial por
  `(profile_id, external_id)` quando `external_id <> ''` (idempotência).
- **reconcile_sessions** — `id, profile_id, account_id, statement_date,
  statement_balance` (centavos), `status (open|closed), created_at, closed_at`.
  Transações conciliadas na sessão guardam `reconcile_session_id` +
  `reconciled_at`; sessão fechada trava edição/exclusão/desconciliação.
- **scheduled_transactions** — `id, profile_id, account_id, category_id,
  cost_center_id, description, amount` (centavos assinados), `frequency,
  next_date, anchor_date, end_date, total_count, generated_count,
  generate_as (transaction|title), active`.
- **alert_rules** — `id, profile_id, type, scope_type (global|category|account),
  scope_id, threshold_pct, min_balance_cents, active`.
- **users** — `id, username (único), password_hash, salt`. Senha nunca em claro
  (PBKDF2-SHA256, `services/auth.py`).
- **purpose_cycles** — `id, profile_id, text, reason, start_date (ISO),
  created_at`. O ciclo mais recente do perfil é o ativo; `start_date + 89` é o
  último dia.
- **purpose_checkins** — `id, cycle_id, check_date (ISO), slot
  (morning|evening), created_at`, com unicidade em
  `(cycle_id, check_date, slot)`.

## Perfis (isolamento)

Contas, categorias, transações, orçamentos e o propósito carregam `profile_id`.
O `Repository` é escopado por perfil (`Repository(session, profile_id)`), e o
perfil ativo vem da sessão (`app.py`). Migração de banco antigo cria o perfil
"Pessoal" e atribui as linhas órfãs a ele (`_seed_profiles`).

## Sinal e saldo

`amount` é assinado do ponto de vista de `account_id`. O saldo exibido de uma
conta considera apenas transações até **hoje**:

```
saldo_base_da_conta
  + SUM(amount WHERE account_id = conta AND date <= hoje)
  + SUM(-amount WHERE transfer_account_id = conta AND date <= hoje)
```

No uso padrão da aplicação, o saldo de abertura é registrado manualmente no
Extrato.

Transações com `date > hoje` não entram no saldo; o repository as expõe em
`future` (`account_balances`) para a interface mostrar como lançamentos futuros.

## Migração e preparação do banco

Na inicialização do EXE, `create_app()` chama `db/session.prepare_database()`:

1. Valida o arquivo com `PRAGMA integrity_check`; se estiver corrompido, aborta
   com erro claro em vez de gravar em cima dos dados.
2. Lê `PRAGMA user_version` e recusa abrir um banco criado por versão mais nova
   do aplicativo (`version > SCHEMA_VERSION`).
3. Se houver tabela/coluna faltante ou o banco vier de versão anterior, copia o
   arquivo via `sqlite3.Connection.backup()` para
   `data/backups/money99-AAAAMMDD-HHMMSS-pre-migration.sqlite`. Backups nunca são
   apagados e aparecem na lista de Configurações → Banco de dados.
4. Roda `init_db()` e grava `PRAGMA user_version = SCHEMA_VERSION`.

`db/session._migrate()` compara as colunas esperadas com as existentes via
`inspect()` e faz `ALTER TABLE ... ADD COLUMN` das que faltarem — nunca apaga
dados; colunas numéricas/booleanas novas também recebem backfill de `NULL`
(`credit_limit`, `activity`, `doc_issued`; em `titles`, `installment_no` e
`installment_total` recebem `1` e os campos de recorrência recebem `""`).
Coberto por
`tests/test_db.py::test_legacy_migration_adds_missing_column`,
`::test_legacy_migration_adds_credit_limit`,
`::test_migration_adds_mei_columns`,
`::test_legacy_database_gets_purpose_tables`,
`::test_legacy_migration_adds_title_cost_center`,
`::test_migration_adds_transaction_title_link` e
`::test_prepare_database_backs_up_legacy_and_sets_version`.

## Seed

`DEFAULT_CATEGORIES` (12 categorias de receita/despesa) é inserido apenas se a
tabela `categories` estiver vazia.

## Backup, restauração e reset

Configurações → **Banco de dados** (`/api/maintenance/*`) permite:

- **Backup**: copia consistente via `sqlite3.Connection.backup()` para
  `data/backups/money99-AAAAMMDD-HHMMSS.sqlite` (não usa cópia simples do
  arquivo). A lista mostra caminho, tamanho e data.
- **Restauração**: por um backup da lista ou upload de `.sqlite`; valida
  `integrity_check` e as tabelas obrigatórias, cria backup `pre-restore` e só
  então substitui o arquivo. Em falha, tenta voltar ao backup de segurança.
- **Reset**: cria backup `pre-reset`, apaga `data/money99.sqlite` e roda
  `init_db()` (schema + seed). O login também é apagado; a SPA volta ao setup.
- Backups nunca são apagados pelo reset.

## Regra do .gitignore

O diretório de dados chama-se `data/`. **Nunca** colocar `DB/` no `.gitignore`:
no Windows (case-insensitive) casaria com o pacote de código `src/money99/db/`.
