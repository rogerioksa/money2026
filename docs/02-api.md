# 02 — API REST

Todos os endpoints são JSON em `/api/*` (exceto `GET /`, que serve a SPA, e
`GET /reports/print?year=`, HTML pronto para imprimir/salvar em PDF).
Dinheiro em centavos (int); datas em ISO `AAAA-MM-DD`.

## Autenticação — `/api/auth`

Um usuário local com senha (PBKDF2-SHA256). Sessão via cookie assinado
(`SECRET_KEY` persistida em `data/.secret_key`). Sem sessão, `GET /` redireciona
para `/login` e todo `/api/*` (fora de `/api/auth`) responde **401**.

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/auth/status` | `{has_user, authenticated, username}`. |
| POST | `/api/auth/setup` | Cria o usuário na 1ª execução `{username, password}`. |
| POST | `/api/auth/login` | `{username, password}` → inicia sessão. |
| POST | `/api/auth/logout` | Encerra a sessão. |
| POST | `/api/auth/change-password` | `{current_password, new_password}`. |
| PUT | `/api/auth/profile` | `{profile_id}` → troca o perfil ativo. |

Públicas: `/login`, `/static/*`, `/api/auth/*` e `POST /api/platform/pix/webhook`
(exige assinatura HMAC quando o segredo está configurado). Todo o resto exige login.

## Perfis — `/api/profiles`

Perfis separam **dados** (contas, categorias, transações, orçamentos). Cada perfil
tem um `kind`: `personal` ou `business` (MEI). A sessão guarda o perfil ativo
(`PUT /api/auth/profile`); as APIs de dados leem/escrevem apenas no perfil ativo.

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/profiles` | Lista perfis. |
| POST | `/api/profiles` | Cria perfil `{name, kind, cnpj, legal_name, trade_name, opened_on, annual_limit, activity}` (semeia categorias). |
| GET | `/api/profiles/<id>` | Detalhe. |
| PUT | `/api/profiles/<id>` | Atualiza. |
| DELETE | `/api/profiles/<id>` | Exclui (400 se tiver dados ou for o único). |

Empresarial/MEI usa `annual_limit` (centavos; padrão `R$ 81.000,00`) para o
controle do limite anual e `activities` (lista; ex.: `["comercio","servicos"]`)
para gerar as seções do Caderno do MEI.

## Propósito 90 dias — `/api/purpose`

Ciclo de 90 dias por perfil. Começa em `start_date` e termina 89 dias depois
(inclusive). Cada dia tem dois turnos de leitura: `morning` e `evening`.

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/purpose` | `{cycle: null}` ou resumo do ciclo. |
| PUT | `/api/purpose` | `{text, reason?, start_date?}` cria/atualiza o propósito. |
| POST | `/api/purpose/checkin` | `{slot, date?}` marca a leitura (padrão: hoje). |
| DELETE | `/api/purpose/checkin?date&slot` | Desfaz a leitura. |
| POST | `/api/purpose/restart` | Reinicia o ciclo hoje e apaga os check-ins. |

Resumo: `id, text, reason, start_date, end_date, today, day, days_left,
completed, complete_days, total_checkins, streak, checkins, today_slots,
cycle_days, slots`. `checkins` é um mapa `AAAA-MM-DD -> ["morning","evening"]`.
`streak` conta dias consecutivos com os dois turnos (terminando hoje ou ontem).
Check-in em data futura ou fora do ciclo retorna **400**; o texto e o porquê são
normalizados para MAIÚSCULAS.

## CNPJ — `/api/cnpj`

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/cnpj/<cnpj>` | Consulta a empresa na BrasilAPI (somente dígitos; 14). |

Retorna `{cnpj, legal_name, trade_name, opened_on, status, city, state, cnae,
cnae_description, activity, secondary_cnaes, activity_check}` — `activity` é
inferida do CNAE; `activity_check` compara os CNAEs com o Anexo XI da Receita.
400 para CNPJ inválido; 502 quando o serviço/rede estiver indisponível. Usado pelo
botão **Buscar** ao lado do CNPJ na tela de perfis.

## MEI — `/api/mei`

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/mei/report?year` | Faturamento mensal, despesas, lucro, fluxo de caixa e uso do limite anual. |
| GET | `/api/mei/caderno?year&month` | Dados mensais no formato do **Caderno do MEI** (receitas brutas por documento fiscal, vendas, despesas, resumo diário e lucro). |
| GET | `/api/mei/period?start&end` | Totais de receitas/despesas e fluxo de caixa no período. |
| GET | `/api/mei/export.csv?year` | CSV anual pt-BR (`;`) p/ apoio à DASN/IRPF: resumo mensal, totais e receitas/despesas por categoria (download dedicado). |

`/api/mei/report` retorna, por mês, `revenue`/`expense`/`result` (base do MEI,
somente categorias `income`/`expense`) e `inflow`/`outflow`/`net`/`cumulative`
(fluxo financeiro real, incluindo lançamentos sem categoria, exceto
transferências). Os totais incluem `inflow_total`, `outflow_total` e
`net_total`.

`GET /reports/mei?year=&month=` renderiza o Caderno do MEI do mês (Relatório
Mensal das Receitas Brutas + controle mensal) em HTML para impressão/PDF. Sem
`month`, mostra o resumo anual com faturamento, fluxo de caixa e limite anual.
A tela do MEI oferece **Gerar PDF do mês** e **Gerar PDF do ano**.

## Contas — `/api/accounts`

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/accounts[?active=1]` | Lista contas com `balance`, `future` e `credit_limit`. |
| POST | `/api/accounts` | Cria conta `{name, type, credit_limit}`. |
| GET | `/api/accounts/<id>` | Detalhe. |
| PUT | `/api/accounts/<id>` | Atualiza. |
| DELETE | `/api/accounts/<id>` | Exclui (400 se tiver transações). |
| GET | `/api/accounts/<id>/balance` | `{balance, future}` (saldo até hoje + lançamentos futuros). |
| GET | `/api/accounts/<id>/reconciliation` | Resumo de conciliação. |

No fluxo atual da aplicação, o saldo de abertura deve ser lançado manualmente no
Extrato como transação.

`type`: `bank|credit|cash|asset|investment|savings|wallet|loan`. `credit_limit`
(centavos) é o limite de crédito/cheque especial; no painel,
`available = balance + credit_limit` para toda conta com limite. Cartões entram
como passivo; contas bancárias com limite continuam compondo o saldo em contas.
Campos opcionais: `closing_day`/`due_day` (cartão, 1–31), `loan_monthly_rate`
(% a.m. como texto decimal exato) e `loan_min_payment` (centavos) para
empréstimo; contas `credit` expõem `card_committed` (parcelas em aberto das
faturas de cartão).

`balance` considera somente transações até a data atual; `future` é o efeito
líquido das transações com data posterior (transferências entram com sinal
invertido na conta de destino) e não é somado ao saldo.

## Categorias — `/api/categories`

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/categories[?kind=income\|expense]` | Lista. |
| POST | `/api/categories` | Cria `{name, kind, parent_id?}`. |

## Transações — `/api/transactions`

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/transactions?account_id&category_id&start&end&reconciled` | Lista/filtra. |
| POST | `/api/transactions` | Cria (valida invariantes). |
| PUT | `/api/transactions/<id>` | Atualiza. |
| DELETE | `/api/transactions/<id>` | Exclui (reabre o título vinculado, se houver). |
| POST | `/api/transactions/<id>/reconcile` | `{reconciled: bool}`. |
| POST | `/api/transactions/<id>/settle` | `{title_id}` → baixa o título com esta transação. |
| POST | `/api/transactions/<id>/unsettle` | Desfaz o vínculo e reabre o título. |

Campos aceitos/retornados incluem `notes`, `reconciled`, `doc_issued` (MEI:
documento fiscal emitido — venda para PJ; usado nas linhas do Caderno do MEI) e
`title_id` (título baixado pela transação, ou `null`). A SPA usa esse endpoint
tanto na conciliação individual (checkbox) quanto nas ações em massa para os
lançamentos visíveis no Extrato.

**Baixa por conciliação:** `POST /api/transactions/<id>/settle` vincula uma
transação já existente (tipicamente importada) a um título em aberto/parcial,
marca a transação como conciliada e atualiza `paid_amount`/`status` do título —
sem criar lançamento novo. O sinal precisa bater com o tipo (a pagar = saída,
a receber = entrada) e o valor não pode exceder o saldo em aberto. Baixas
parciais usam várias transações; desvincular ou excluir a transação devolve o
valor ao título. Editar uma transação vinculada mantém o título coerente.

## Orçamentos — `/api/budgets`

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/budgets?year&month` | Planejado (mensal derivado do anual) × realizado por categoria. |
| GET | `/api/budgets?year` | Visão anual por categoria. |
| PUT | `/api/budgets` | `{year, category_id, annual_planned}` (aceita `planned` legado). |
| GET | `/api/budgets/accounts?year&month` | Gastos realizados por conta. |
| GET | `/api/budgets/alerts?year&month` | Alertas de estouro mensal/anual. |

## Relatórios — `/api/reports`

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/reports/spending?start&end[&kind]` | Total por categoria. |
| GET | `/api/reports/net-worth[?as_of]` | Patrimônio líquido. |
| GET | `/api/reports/cash-flow?start&end` | Entradas/saídas por mês. |
| GET | `/api/reports/dashboard[?year&month]` | Saldos, resumo de crédito, fluxo do mês e sugestões. |
| GET | `/api/reports/forecast?months` | Projeção de fluxo de caixa. |
| GET | `/api/reports/income-statement?start&end` | DRE simplificado. |
| GET | `/api/reports/by-cost-center?start&end` | Totais por centro de custo. |
| GET | `/api/reports/by-account?start&end` | Totais por conta. |
| GET | `/api/reports/aging[?as_of]` | Envelhecimento de recebíveis/pagáveis (a vencer, 1–30, 31–60, 61–90, 90+ dias) pelo saldo em aberto. |

`/api/reports/forecast` soma às transações futuras o saldo em aberto dos
títulos com vencimento em cada mês (`titles_inflow`/`titles_outflow`).

## Cartão de crédito — `/api/card-invoices` e dívidas — `/api/debt`

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/card-invoices[?account_id]` | Faturas (ciclos) com status derivado (`open`/`closed`/`paid`), `overdue`, totais e parcelas. |
| POST | `/api/card-invoices/purchases` | Lança compra no cartão: 1x ou parcelada (1–60) virando títulos `payable` amarrados à fatura de cada parcela. |
| POST | `/api/card-invoices/<id>/pay` | Baixa integral da fatura a partir de uma conta de origem (um débito por parcela, via `settle`). |
| POST | `/api/debt/simulate` | Modo `compare`: SAC × Price (`principal_cents`, `monthly_rate_pct`, `months`). Modo `payoff`: avalanche/bola de neve com `debts[]` + `extra_monthly_cents` (sem persistência). |

O ciclo usa `closing_day` da conta; o vencimento usa `due_day` ajustado ao
próximo dia útil bancário nacional (`domain/calendar.py`). Compras exigem
conta `credit` com dia de fechamento definido. O valor é dividido em
parcelas inteiras (resto nas primeiras), com soma exata do total.

## Boleto — captura pela linha digitável

| Método | Rota | Descrição |
|---|---|---|
| POST | `/api/titles/boleto` | `{line, description?, account_id?, category_id?}` valida DVs (módulo 10/11), fator de vencimento e valor, e cria o título a pagar. |

O CNPJ do beneficiário não consta da linha digitável padrão e não é inferido;
a linha completa fica em `notes` do título para conferência.

`dashboard` retorna `accounts` (cada uma com `balance` até hoje, `future`,
`credit_limit` e `available`), `assets_total`, `net_worth` e `credit`
(`limit_total`, `used_total`, `available_total`, `used_pct`, `accounts`).
Transações futuras não entram nos saldos nem no patrimônio; aparecem em `future`.

Com `year`/`month` (padrão: mês atual), inclui ainda:

- `flow`: receitas, despesas, resultado, taxa de poupança (`savings_rate`, `null`
  sem receitas), totais do mês anterior e variações percentuais; transferências
  ficam fora do fluxo. Também traz contagens de lançamentos sem categoria e não
  conciliados.
- `titles`: títulos a pagar/receber em aberto (inclui parciais pelo saldo
  restante), vencidos e vencendo em 7 dias, com valores e contagens.
- `future`: efeito líquido e quantidade de lançamentos futuros.
- `category_increases`: categorias com alta relevante vs. mês anterior.
- `suggestions`: lista priorizada (`level` danger/warning/info, `title`,
  `detail`, `href`, `action`) para ações no painel.

`GET /reports/print?year=` renderiza o relatório consolidado em HTML pronto
para impressão (título, gastos por categoria, patrimônio, fluxo de caixa).
A SPA abre essa página e o usuário usa "Salvar como PDF" no diálogo de impressão
(pywebview ignora download via blob, então usamos página dedicada).

## Manutenção — `/api/maintenance`

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/maintenance/backups` | `{database, backups:[{name, path, size, created_at}]}`. |
| POST | `/api/maintenance/backup` | Cria cópia consistente em `data/backups/`. |
| GET | `/api/maintenance/backups/<name>` | Baixa o arquivo `.sqlite` como anexo. |
| POST | `/api/maintenance/backups/<name>/restore` | Restaura um backup existente `{confirm:"RESTAURAR"}`. |
| POST | `/api/maintenance/restore` | Restaura upload multipart (`file` + `confirm=RESTAURAR`; limite 64 MB). |
| POST | `/api/maintenance/reset` | Apaga e recria o banco vazio `{confirm:"APAGAR"}`. |

Restaurar e resetar criam antes um backup automático (`pre-restore`/`pre-reset`),
validam o arquivo (`integrity_check` + tabelas obrigatórias) e limpam a sessão —
a SPA redireciona para `/login` (reset volta ao setup inicial). Backups antigos
são mantidos.

## Centros de custo — `/api/cost-centers`

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/cost-centers[?active_only=1]` | Lista centros de custo. |
| POST | `/api/cost-centers` | Cria centro de custo. |
| PUT | `/api/cost-centers/<id>` | Atualiza. |
| DELETE | `/api/cost-centers/<id>` | Exclui. |

## Títulos (CAR/CAP) — `/api/titles`

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/titles[?type&status]` | Lista títulos. |
| POST | `/api/titles` | Cria título avulso. |
| POST | `/api/titles/series` | Cria uma série de parcelas recorrentes. |
| PUT | `/api/titles/<id>` | Atualiza. |
| POST | `/api/titles/batch-edit` | Edita vários títulos em aberto/parciais de uma vez (`ids` + `changes`). |
| DELETE | `/api/titles/<id>` | Exclui (desvincula transações). |
| DELETE | `/api/titles/series/<recurrence_id>` | Exclui as parcelas em aberto da série. |
| POST | `/api/titles/<id>/pay` | Baixa (parcial ou total). |
| GET | `/api/titles/alerts` | Vencidos e vencendo em 7 dias. |
| GET | `/api/titles/candidates?account_id&amount&date` | Títulos em aberto/parciais compatíveis com uma transação. |

`GET /api/titles/candidates` alimenta a conciliação no Extrato: filtra títulos
`open`/`partial` pelo tipo inferido do sinal de `amount`, pela conta (ou títulos
sem conta) e ordena por valor exato e vencimento mais próximo. Cada item inclui
`remaining` (saldo em aberto).

Títulos em aberto/parciais também aparecem no Extrato como `previsto`, dentro do
dia do vencimento; títulos pagos ou cancelados não aparecem (já existe a
transação correspondente).

**Séries recorrentes** (consórcio, financiamento, assinatura, aluguel ou outro
pagamento recorrente) são materializadas: cada parcela vira um título próprio,
com vencimento e valor, agrupado por `recurrence_id`.

`POST /api/titles/series` aceita o mesmo payload de `POST /api/titles` mais:

| Campo | Descrição |
|---|---|
| `recurrence_kind` | `consortium`, `financing`, `subscription`, `rent` ou `other`. |
| `interval` | `weekly`, `biweekly`, `monthly`, `bimonthly`, `quarterly`, `semiannual` ou `annual`. |
| `installments` | Número de parcelas (2 a 600). |

Resposta `201`: `{recurrence_id, items: [...]}`. Os títulos passam a expor
`recurrence_id`, `recurrence_kind`, `recurrence_interval`, `installment_no` e
`installment_total`; títulos avulsos usam `""`, `""`, `""`, `1` e `1`.

Vencimentos mensais preservam o dia e são limitados ao último dia do mês
(31/01 → 28/02 → 31/03). A baixa de uma parcela com `account_id` gera a
transação com descrição `DESCRICAO (PARCELA N/TOTAL)`, já vinculada ao título
(`title_id`) e conciliada; sem conta, apenas `paid_amount`/`status` do título são
atualizados. `DELETE /api/titles/series/<recurrence_id>` remove apenas parcelas
`open`/`cancelled` e preserva `paid`/`partial` (histórico), desvinculando
transações das parcelas removidas; retorna `{ok, deleted, kept}`.

`POST /api/titles/batch-edit` edita em lote as parcelas/títulos a vencer
(apenas `open`/`partial`): corpo `{ids: [...], changes: {...}}`, onde
`changes` aceita `category_id`, `cost_center_id`, `account_id` (inteiro ou
`null` para limpar), `description`, `amount` (novo valor em centavos para
todos; não pode ficar abaixo do já pago de nenhum deles) e
`due_date_shift_days` (desloca o
vencimento de todos pelo mesmo número de dias). Campos ausentes mantêm o
valor atual; a operação é atômica e responde `{updated, items}`. No Extrato,
a barra de lote seleciona por categoria ou por checkbox nas linhas de título.

## Business — favorecidos, catálogo, faturas e horas

| Método | Rota | Descrição |
|---|---|---|
| GET/POST | `/api/favorecidos[?kind&active_only]` | Lista/cria cliente ou fornecedor (`payment_terms_days`, `credit_limit` em centavos). |
| GET/PUT/DELETE | `/api/favorecidos/<id>` | Atualiza (campos ausentes mantêm) / exclui (recusa se vinculado a títulos, faturas ou horas). |
| GET/POST | `/api/catalog[?active_only]` | Lista/cria item de catálogo (`product`/`service`, preço em centavos, `stock_qty`/`min_stock` como texto decimal, `low_stock`). |
| PUT/DELETE | `/api/catalog/<id>` | Atualiza / exclui (recusa se usado em item de fatura). |
| GET/POST | `/api/time-entries[?favorecido_id&unbilled=1]` | Lista/cria apontamento de horas (`hours` texto decimal, `hourly_rate` centavos). |
| PUT/DELETE | `/api/time-entries/<id>` | Atualiza/exclui (recusa se já faturado). |
| GET/POST | `/api/invoices[?favorecido_id]` | Lista/cria fatura **rascunho** (itens resolvidos no servidor: catálogo, avulso ou hora não faturada; totais recalculados). |
| GET/PUT | `/api/invoices/<id>` | Detalhe (status efetivo derivado do título) / atualiza cabeçalho **só de rascunho**. |
| POST | `/api/invoices/<id>/emit` | Emite: gera o título a receber vinculado e baixa o estoque de produtos. |
| POST | `/api/invoices/<id>/cancel` | Cancela: rascunho libera as horas; aberta cancela o título e restaura o estoque (recusa parcial/paga). |
| DELETE | `/api/invoices/<id>` | Exclui somente rascunho (libera as horas vinculadas). |
| GET | `/api/invoices/statement/<favorecido_id>` | Posição do cliente: títulos em aberto, faturas e totais (a receber/pagar, vencidos). |

`GET /api/titles` e `POST/PUT /api/titles` passam a expor e aceitar
`favorecido`, `favorecido_id` (validado; 404 se inexistente) e `invoice_id`
(somente leitura, definido pela emissão da fatura). A baixa da fatura segue
os caminhos existentes de pagamento/conciliação do título — sem lançamento
duplicado. Impressão (HTML p/ PDF): `GET /reports/invoice?id=` (detalhes,
totais e Pix copia-e-cola BR Code quando há `pix_key`) e
`GET /reports/customer-statement?favorecido_id=` (demonstrativo).

## Investimentos (B3) — `/api/investments`

| Método | Rota | Descrição |
|---|---|---|
| GET/POST | `/api/investments/assets[?active_only]` | Lista/cria ativo (`ticker`, `asset_class`, `indexator`, `contracted_rate`, `current_price_cents`). |
| PUT/DELETE | `/api/investments/assets/<id>` | Atualiza (inclui cotação) / exclui (recusa com eventos). |
| GET | `/api/investments/assets/<id>/events` | Eventos do ativo em ordem cronológica. |
| POST | `/api/investments/events` | Lança compra/venda/dividendo/JCP/split; venda maior que a posição é recusada; `external_id` repetido devolve o evento existente (200). |
| DELETE | `/api/investments/events/<id>` | Exclui evento (ganhos recalculados). |
| GET | `/api/investments/summary[?as_of]` | Posições (custo médio RV / lotes RF), ganhos realizado/não realizado, renda, alocação por classe e `accrual_unavailable` quando a série BCB não pôde ser obtida. |
| POST | `/api/investments/import` | `{content, filename}` CSV ou XLSX (1ª planilha): importa eventos idempotente por `external_id` (ou composto determinístico), criando ativos ausentes; linhas inválidas são reportadas sem derrubar a importação. |

Séries BCB-SGS (432 CDI diária, 433 IPCA mensal) são cacheadas em
`data/bcb_cache/`. Renda fixa: prefixado `(1+taxa)^(dias/365)`, CDI por
`% do CDI` sobre a taxa diária e IPCA+ acumulando o IPCA mensal + spread.

## Conciliação formal, agendados e alertas — `/api/reconcile`, `/api/scheduled`, `/api/alerts`

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/reconcile/sessions?account_id` | Sessões com `statement_balance`, conciliado até a data, pendentes e diferença vs. extrato. |
| POST | `/api/reconcile/sessions` | Abre sessão `{account_id, statement_date, statement_balance}` (uma aberta por conta). |
| POST | `/api/reconcile/sessions/<id>/reconcile` | Concilia até a data do extrato (todos, ou `transaction_ids` informados) marcando sessão/carimbo. |
| POST | `/api/reconcile/sessions/<id>/close` | Fecha (exige zero pendentes até a data); transações da sessão ficam travadas. |
| POST | `/api/reconcile/sessions/<id>/reopen` | Reabre sessão fechada, destravando as transações. |
| GET/POST | `/api/scheduled` | Lista/cria recorrência `{account_id, amount (assinado), next_date, frequency, generate_as, total_count?, end_date?, category_id?}`. |
| PUT/DELETE | `/api/scheduled/<id>` | Atualiza (ex.: pausar com `active:false`) / exclui (lançamentos já gerados são mantidos). |
| POST | `/api/scheduled/run` | Materializa as ocorrências devidas agora (também roda na abertura do app). |
| GET/POST | `/api/alerts` | Lista/cria regra de alerta configurável (`percent_budget`, `min_balance`, `overdue_titles`, `duplicate_charge`). |
| PUT/DELETE | `/api/alerts/<id>` | Atualiza / exclui regra. |

Transação em sessão **fechada** não pode ser editada, excluída nem
desconciliada (400). `GET /api/budgets` aceita `kind=income|expense`;
`PUT /api/budgets` aceita `planned` (mensal real, com `month`) e/ou
`annual_planned` (sem mensal, vale a cota anual/12). Categorias aceitam
`parent_id` (pai precisa existir, ser do mesmo perfil e do mesmo `kind`);
o gasto de subcategoria soma no total do pai no orçamento.

## Lifetime, impostos e exportações — `/api/lifetime`, `/api/tax`, `/api/reports/export.*`

| Método | Rota | Descrição |
|---|---|---|
| POST | `/api/lifetime/projection` | Projeção Lifetime/FIRE pura (sem persistir): idades, renda/gasto mensal, patrimônio (ou o líquido atual), inflação/retorno real/crescimento em % e metas; devolve linhas anuais reais/nominais, cobertura da aposentadoria e viabilidade por meta. |
| GET | `/api/tax/das-mei?year[&activities]` | DAS-MEI mensal estimado parametrizável (INSS 5% do SM + ICMS/ISS por atividade), com `estimated` quando o ano usa a última tabela conhecida. |
| POST | `/api/tax/carna-leao/simulate` | `{year, monthly_income_cents, deductions_cents}` → imposto mensal estimado pela tabela progressiva do ano. |
| GET | `/api/tax/tables` | Tabelas vigentes utilizadas (SM por ano, componentes do DAS, anos do Carnê-Leão). |
| GET | `/api/reports/export-irpf.csv?year` | CSV anual de apoio à DIRPF: rendimentos/despesas por categoria e saldos em 31/12. |
| GET | `/api/reports/export.txf?year` | TXF (subconjunto GnuCash/TurboTax): contas-categoria (`Inc`/`Exp`, hierarquia com `:`) e transações do ano com splits. |

## Plataforma — `/api/platform`

Provedores plugáveis por ambiente (padrão `mock` local): Open Finance
(`MONEY99_OF_PROVIDER=http` + `MONEY99_OF_BASE_URL`), Pix PSP
(`MONEY99_PIX_PROVIDER=http` + `MONEY99_PIX_PSP_BASE_URL`/`_TOKEN`), NFS-e
(`MONEY99_NFSE_PROVIDER=http` + `MONEY99_NFSE_BASE_URL`/`_CERT`/`_KEY`).
Tokens ficam cifrados no cofre (`services/vault.py`, HMAC-SHA256) e nunca
são serializados.

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/platform/status` | Provedores ativos (nomes) e se o segredo do webhook está configurado. |
| GET/POST | `/api/platform/open-finance/connections` | Lista/cria conexão (token cifrado no cofre). |
| POST | `/api/platform/open-finance/connections/<id>/sync` | Importa lançamentos do provedor com deduplicação por `external_id`. |
| DELETE | `/api/platform/open-finance/connections/<id>` | Revoga a conexão e apaga os tokens. |
| POST | `/api/platform/invoices/<id>/pix-charge` | Cria cobrança Pix da fatura emitida (restante do título). |
| POST | `/api/platform/pix/webhook` | Baixa automática via `settle_title`; exige `X-Money-Signature` (HMAC do corpo) quando `MONEY99_PIX_WEBHOOK_SECRET` está definido, senão sessão autenticada. Resolve o perfil pelo `txid`. |
| POST | `/api/platform/invoices/<id>/nfse` | Emite NFS-e (RPS ABRASF mínimo) pelo conector configurado; idempotente por protocolo. |
| GET | `/api/platform/invoices/<id>/nfse.xml` | Prévia do XML do RPS para conferência/credenciamento municipal. |
| POST | `/api/platform/dda/import` | `{lines[], account_id?}` cria títulos `payable` em lote pela linha digitável, com dedup. |
| GET | `/api/platform/sync/manifest?since=&account_id=` | Manifesto de sync incremental (transações/títulos com `updated_at` posterior; legados sem carimbo entram sempre). |
| GET | `/api/platform/lgpd/export` | Download JSON com todos os dados do perfil (sem tokens). |
| POST | `/api/platform/lgpd/delete-profile-data` | `{confirm:"APAGAR"}` apaga os dados do perfil e recria as categorias padrão. |

## Importação — `/api/import`

| Método | Rota | Descrição |
|---|---|---|
| POST | `/api/import/preview` | `{content, filename}` → transações parseadas. |
| POST | `/api/import/commit` | `{account_id, transactions}` → importa **sem categoria**. |

Erros retornam `{"error": "..."}` com status 400/404.

Transações importadas entram sem categoria (pendente de categorização); a
categorização é feita no Extrato. `Transaction` sem categoria é válida.
