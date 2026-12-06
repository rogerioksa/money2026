# 01 — Arquitetura

## Camadas (dependência só para baixo)

```
web/ (SPA: base.html + style.css + app.js)
  │  HTTP JSON 127.0.0.1
  ▼
api/ (blueprints Flask) ──► services/ (budget, reports, importer, reconcile)
  │                              │
  │                              ▼
  │                        db/repository.py ──► db/models.py (SQLite)
  ▼
app.py (create_app() + sessão por request + launcher pywebview)
```

- `domain/` é puro (sem SQLAlchemy/Flask): `Account`, `Transaction`, `Split`,
  `BudgetEntry`, `PurposeCycle`, helpers de `Money`.
- `services/` orquestra domínio + repositório (`budget`, `reports`, `importer`,
  `reconcile`, `purpose`).
- `api/` é fina: parseia payload, chama serviço/repositório, serializa.

## Ciclo de request

1. `create_app()` cria o engine SQLite e chama `prepare_database()` (validação,
   backup pré-migração e `init_db`: create_all + `_migrate` + seed).
2. Cada request pega uma sessão via `g` (`app.extensions["get_repo"]`).
3. `teardown_appcontext` faz `commit()` no sucesso e `rollback()` em erro, e fecha a sessão.

## Launcher pywebview

`run_webview()` escolhe porta livre em `127.0.0.1`, sobe o Flask em thread daemon
e abre `webview.create_window("Money 2026", url)`. Recursos `templates/` e `static/`
são resolvidos via `_resource_base()` (usa `sys._MEIPASS` quando congelado).

## Corretor ortográfico offline

- `web/static/js/spellcheck.js` (carregado antes de `app.js`) mantém um espelho
  invisível de cada campo assistido, desenha o sublinhado ondulado em uma camada
  fixa (`position: fixed`, `pointer-events: none`) e abre o popover de sugestões.
  O valor do campo nunca é alterado pela camada visual.
- `web/static/js/spellcheck-worker.js` roda o Hunspell/WASM em um Web Worker e
  carrega `web/static/dict/pt_BR.aff|dic` (dicionário VERO). Nenhum texto sai da
  máquina; o WebView2 não precisa de rede.
- Dicionário pessoal em `localStorage` (`money99.spell.words`), consultado antes
  do worker. Siglas curtas (até 4 letras, ex.: PIX/TED/MEI) e campos técnicos
  (CNPJ, telefone, e-mail, valores) ficam fora da checagem.
- O corretor nativo do WebView2 permanece desligado (`spellcheck="false"`); quem
  desenha e sugere é o módulo embarcado.
- Os campos amigáveis são normalizados para MAIÚSCULAS no `blur`/envio (frontend)
  e no repositório (gravação); a checagem é refeita após a normalização.

## Propósito 90 dias

- Regras puras em `domain/purpose.py`: ciclo de 90 dias inclusive
  (`start + 89`), turnos `morning`/`evening`, resumo com dia atual, dias
  restantes, dias completos, sequência e mapa de check-ins.
- `services/purpose.py` monta o payload; `api/purpose_bp.py` expõe
  `GET/PUT /api/purpose`, `POST/DELETE /api/purpose/checkin` e
  `POST /api/purpose/restart`.
- Dados escopados por perfil (`purpose_cycles.profile_id`); `purpose_checkins`
  pertence ao ciclo e tem unicidade por `(cycle_id, check_date, slot)`.
- A SPA (`#/proposito`) mostra o propósito, o porquê, os check-ins de hoje, a
  sequência, o calendário de 90 dias e o card no Painel. Texto e porquê passam
  pelo mesmo corretor offline e pela normalização em MAIÚSCULAS.

## Invariantes

1. **Partidas dobradas simplificadas**: `Transaction.validate()` — valor ≠ 0;
   transferência sem categoria/splits; splits somam o valor.
2. **Dinheiro em centavos** (int); parsing pt-BR só nas bordas.
3. **Datas ISO na API**; exibição BR só no frontend.
4. **Sinal**: `amount` assinado do ponto de vista de `account_id`; a conta destino
   de uma transferência recebe `-amount`.
5. Filtro de fim de mês usa a string `AAAA-MM-31`.
