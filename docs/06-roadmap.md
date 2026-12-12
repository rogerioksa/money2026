# 06 — Planejamento de evolução (Money BR)

Roteiro incremental a partir do estado atual (base commitada `73e4818` +
updater automático implementado e ainda não commitado). Cada fase fecha com:
suíte completa, `ruff`, `node --check`, `build:css` quando tocar CSS, e smoke
do EXE quando tocar build. Dinheiro segue **inteiro em centavos**; quantidades
e taxas de simulação usam `Decimal` e só viram centavos na borda.

## Invariantes que valem para todas as fases

- Nova coluna/tabela: `models.py` + `_migrate` (com backfill de `NULL`) +
  `repository` + teste de migração legada em `tests/test_db.py`. Banco antigo
  nunca pode quebrar.
- Nova tabela de dados é **escopada por perfil** (`profile_id`); `get_repo()`
  sem args continua sendo o perfil da sessão.
- Novo endpoint: blueprint registrado em `api/__init__.py` + testes.
- UI: preservar rotas/IDs/classes em uso; tela nova entra como menu/aba nova.
- Datas na API ISO `AAAA-MM-DD`; vencimento em dia não útil bancário é
  ajustado por calendário compartilhado (módulo `domain/calendar.py`:
  feriados nacionais + fim de semana, com override do usuário depois).
- Impostos/tabelas oficiais (DAS-MEI, Carnê-Leão, IPCA/CDI) entram como
  **dados parametrizáveis versionados**, nunca como constante escondida no
  meio de uma regra.

## Fase 0 — Higiene e vitórias rápidas (sem schema novo) (concluída)

| # | Entrega | Onde |
|---|---|---|
| 0.1 | Commitar e publicar o **updater automático** já implementado (serviço, `version.py`, spec com `build_info.json`, workflow de Release) e conferir a Release `latest` no GitHub | `services/updater.py`, `.github/workflows/release.yml` |
| 0.2 | **Projeção incluindo títulos agendados**: `cash_flow_forecast` passa a somar, por mês de vencimento, o saldo em aberto dos títulos (hoje só lê transações futuras) | `services/reports.py` |
| 0.3 | **Aging de recebíveis 30/60/90**: serviço + `GET /api/reports/aging` + seção em Relatórios (só leitura sobre `titles`) | `services/reports.py`, `api/reports_bp.py` |
| 0.4 | **Alerta preventivo de orçamento a 80%** nos insights (antes do estouro >100%) e exposição na conciliação das sugestões de pares (`suggest_matches`, hoje só endpoint) | `services/insights.py`, tela Extrato |
| 0.5 | **Exportação estruturada MEI/IRPF (CSV)**: download dedicado por ano (não blob) a partir de `monthly_report`/`monthly_caderno` (receita mensal por linha do Caderno, despesas por categoria) | `api/mei_bp.py` |

Critério de aceite: nenhum schema novo; testes novos de forecast/aging/alertas.

## Fase 1 — Fundação Business (schema aditivo) (concluída)

Pré-requisito barato: o domínio/tabela de **Favorecidos** já existe, só está
sem API/UI. 

| # | Entrega | Detalhes |
|---|---|---|
| 1.1 | **Reativar Favorecidos** | Novo `api/favorecidos_bp.py` (CRUD que já existe no `repository`), campos novos `payment_terms_days` e `credit_limit` (centavos) c/ migração+backfill; serializar/aceitar `favorecido_id` no título; tela **Contatos** no menu Movimentação/Business |
| 1.2 | **Menu Business** | Item de navegação visível só para perfil `business` (padrão atual do MEI), agrupando Faturas, Contatos, Catálogo, Estoque, Horas e Relatórios do negócio |
| 1.3 | **Catálogo** | Tabela `catalog_items` (perfil, nome, tipo produto/serviço, preço centavos, unidade, `tax_code` texto, estoque atual/mínimo p/ produto) + CRUD + tela |
| 1.4 | **Fatura (Invoice + itens)** | Cabeçalho (favorecido, emissão, vencimento, observações), itens de catálogo/avulsos/horas, totais em centavos; status `rascunho/aberta/parcial/paga/cancelada`; **emitir = gerar Title `receivable` vinculado** (`invoice_id` no título) e baixa pelo `settle_title` existente; impressão HTML de fatura/orçamento/recibo (padrão `report_print`) com **Pix estático** (chave+valor+txid, CRC16) na fase 1 |
| 1.5 | **Demonstrativo por cliente** | Endpoint + impressão com títulos/faturas em aberto e vencidos do favorecido (Customer Statement) |

Critério de aceite: fatura→título→baixa sem duplicar lançamento (reusa
`services/titles.py`); testes de migração legada dos campos novos.

## Fase 2 — Personal estrutural (concluída)

| # | Entrega | Detalhes |
|---|---|---|
| 2.1 | **Conciliação formal** | Sessão de reconciliação (`account_id`, data e saldo do extrato, diferença, fechada em) + `reconciled_at` na transação; período conciliado **travado** p/ edição/exclusão (desconciliar só reabrindo a sessão); banner passa a comparar com o saldo informado do banco |
| 2.2 | **Transações recorrentes agendadas (Bills & Deposits)** | Tabela de templates (conta, categoria, valor assinado, próxima data, frequência, fim/contagem, gerar transação ou título); job na abertura do app materializa as devidas; alimenta orçamento e projeção da Fase 0.2 |
| 2.3 | **Subcategorias e orçamento mensal real** | `parent_id` na UI (select de pai, indentação), validação (pai existe, mesmo perfil/`kind`, sem ciclo), roll-up pai nos relatórios; orçamento mensal independente usando `BudgetRow.planned` (hoje o mensal é anual/12) e teto também para receita |
| 2.4 | **Advisor configurável** | Tabela `alert_rules` (escopo categoria/conta, tipo: % do orçamento, saldo mínimo, vencimento, duplicidade provável; limiar %) avaliada pelo motor de insights; substitui gradualmente as constantes fixas |

## Fase 3 — Cartão BR, dívidas e boletos (concluída)

| # | Entrega | Detalhes |
|---|---|---|
| 3.1 | **Tipos de conta novos** | `savings`, `wallet`, `loan` em `AccountType` (+ campos opcionais: cartão `closing_day`/`due_day`, empréstimo taxa/min. parcela) — aditivo, contas atuais intocadas |
| 3.2 | **Ciclo de fatura do cartão** | Entidade `card_invoices` (período fechamento→vencimento ajustado por dia útil, total, status aberta/fechada/paga); compra parcelada no cartão gera títulos `payable` amarrados à fatura (reusa séries); limite comprometido = fatura aberta + fechada não paga; baixa da fatura via `settle` |
| 3.3 | **Simulador de dívidas** | Serviço puro `domain/debt.py`: tabelas SAC e Price, cenários avalanche/bola de neve com aporte extra, economia de juros e meses (simulação sem persistência na 1ª versão); parcelas de financiamento existentes ganham decomposição juros×principal via `splits` |
| 3.4 | **Boleto por linha digitável** | Parser do código de barras (DV, fator de vencimento, valor, CNPJ beneficiário) → cria título a pagar; base p/ uma futura captura DDA |

## Fase 4 — Carteira de investimentos (padrão B3) (concluída)

| # | Entrega | Detalhes |
|---|---|---|
| 4.1 | **Posições e eventos** | `investment_assets` (ticker, classe RV/RF, indexador) + `investment_events` (compra, venda, dividendo, JCP, split/bonificação) com quantidade `Decimal` e preço em centavos; preço médio (método brasileiro), ganho realizado na venda, não realizado por cotação informada/importada, alocação por classe |
| 4.2 | **Renda fixa indexada** | Tesouro/CDB/LCI/LCA com taxa contratada (prefixado, % do CDI, IPCA+) e séries de índices via API pública do BCB (SGS), cache local mensal |
| 4.3 | **Importação B3** | CSV/XLSX da Área do Investidor com idempotência por `external_id` (mesmo padrão do importador de extratos) |

## Fase 5 — Longo prazo e fiscal completo (concluída)

| # | Entrega | Detalhes |
|---|---|---|
| 5.1 | **Lifetime/FIRE Planner** | Premissas (idade, renda, inflação IPCA projetada, retorno real esperado) + metas (valor, ano) → projeção anual de patrimônio × metas; serviço puro + telas simples, sem tocar no ledger |
| 5.2 | **Apuração simplificada BR** | DAS-MEI informativo por anexo/atividade (tabela parametrizada), Carnê-Leão mensal PF (tabela progressiva vigente, parametrizável), exportação IRPF/DASN estruturada (CSV primeiro; arquivo oficial depois, com mapa categoria→ficha) e `.txf` PT_BR como export opcional somente se o requisito voltar |

## Fase 6 — Plataforma (concluída — camada local; provedores reais por configuração)

Gate de arquitetura resolvido sem fornecedor único: núcleo local (SQLite) mantido,
provedores externos **plugáveis por ambiente** (`mock` local para homologação;
`http` para agregador/PSP/município reais com credenciais do operador) e nenhuma
dependência nova. Hospedagem em nuvem/mobile segue como decisão de implantação
sobre a mesma API REST + manifesto de sync incremental (6.3).

| # | Entrega | Observação |
|---|---|---|
| 6.1 | **Open Finance** via agregador homologado (adapter `services/open_finance`, consentimento OAuth, tokens em cofre, sync idempotente reaproveitando `external_id`) | Depende de contrato/credenciais do agregador; LGPD por desenho |
| 6.2 | **Pix Cobrança + webhook de baixa** (PSP), **DDA** via agregador/banco, **NFS-e** por conector municipal com certificado A1 | Um conector por cidade/PSP, isolado do núcleo |
| 6.3 | **Nuvem + mobile** | Backend hospedado sobre a mesma API REST; política de sync/conflito offline-first; criptografia em repouso (SQLCipher ou envelope) e endpoints de titular LGPD (exportar/apagar) |

## Estimativa por fase (sessões de trabalho, só ordem de grandeza)

| Fase | Escopo | Estimativa |
|---|---|---|
| 0 | Quick wins + publicar updater | 2–3 sessões |
| 1 | Favorecidos + catálogo + fatura (+Pix estático) | 6–9 sessões |
| 2 | Conciliação formal, recorrentes, subcategorias, Advisor | 6–8 sessões |
| 3 | Cartão BR, dívidas (SAC/Price/avalanche), boleto | 5–7 sessões |
| 4 | Investimentos B3 (posições, eventos, RF, importação) | 8–12 sessões |
| 5 | Lifetime/FIRE + apurações/exportações fiscais | 5–7 sessões |
| 6 | Open Finance, Pix PSP/webhook, DDA, NFS-e, nuvem/mobile | Sob consulta (depende de fornecedores/decisão de hosting) |
