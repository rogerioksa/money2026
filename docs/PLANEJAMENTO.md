# Planejamento

## Diretriz de execução com agentes

- Usar agente **OpenCode Go** para raciocínio, verificação, testes e designação de tarefas.
- Delegar execução para **subagentes OpenCode Zen (free)** conforme a especialidade.
- Observar e gerenciar limites/quotas dos agentes para não estourar o limite máximo e obter melhor aproveitamento (lotes pequenos, reuso de contexto, evitar reexecução desnecessária).

## Pendências funcionais

- [x] Relatório Mensal das Receitas Brutas (MEI) — geração de PDF preenchido no modelo oficial, com botão de download (perfil Empresa).
- [x] PDF preenchido automaticamente com os dados do sistema: CNPJ/CPF, empreendedor e cidade do perfil Empresa (migração 0019), receitas efetivadas do mês classificadas por atividade (categoria ou override por receita) e documento fiscal emitido.
- [ ] Validar posicionamento dos campos no PDF com caso real e ajustar coordenadas se necessário.
- [x] Persistir dados do MEI (CNPJ/empreendedor/cidade) no perfil/DB (`profiles.document`, `profiles.legal_name`, `profiles.city`).
- [x] Mapear categorias/atividades (comércio/indústria/serviços) para pré-preenchimento automático (`categories.mei_activity` + `transaction_mei.activity`).
- [x] Importação de extratos e faturas: CSV, OFX, QIF e texto colado (extrato bancário e fatura de cartão), com parser portado do Money 2026 legado (`rust/crates/money-core/src/importer.rs`) e revisão antes de gravar.
- [x] Módulos ERP Empresa (base ERP Aberto), local-first e escopados por `profile_id`, disponíveis somente no perfil Empresa:
  - [x] Clientes/Fornecedores (cadastro, arquivar/reativar, excluir)
  - [x] Produtos e Estoque (cadastro, entrada/saída/ajuste, movimentações; quantidades decimais com até 4 casas)
  - [x] Importação de XML de NF-e no menu Importar: cadastra/reutiliza o fornecedor (emitente), cria/atualiza produtos por cProd/nome, entrada de estoque idempotente (sem duplicar na reimportação) e registra a NF-e
  - [x] Vendas (cadastro, status aberto/pago/cancelado, totais)
  - [x] Compras (cadastro, status aberto/pago/cancelado, totais)
  - [x] NF-e (controle local de número/série/chave de acesso de 44 dígitos/emitente/valor/status; sem emissão automática)
  - [x] Cobranças (cadastro, vencimento, status pendente/pago/cancelado)
  - [x] Unicidade case-insensitive por perfil no banco (contas, categorias, cartões, parceiros, produtos, SKU, chave de NF-e) e perfil ativo único em `profiles.active`
- [ ] Integrações externas (NF-e/Asaas) somente quando configuradas explicitamente.
- [x] Revisar codificação pt-BR de todos os textos da interface (substituições de acentos por `?` corrigidas em UI, backend e docs).
