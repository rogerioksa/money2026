# Planejamento

## Diretriz de execu??o com agentes

- Usar agente **OpenCode Go** para racioc?nio, verifica??o, testes e designa??o de tarefas.
- Delegar execu??o para **subagentes OpenCode Zen (free)** conforme a especialidade.
- Observar e gerenciar limites/quotas dos agentes para n?o estourar o limite m?ximo e obter melhor aproveitamento (lotes pequenos, reuso de contexto, evitar reexecu??o desnecess?ria).

## Pend?ncias funcionais

- [x] Relat?rio Mensal das Receitas Brutas (MEI) ? gera??o de PDF preenchido no modelo oficial, com bot?o de download (perfil Empresa).
- [ ] Validar posicionamento dos campos no PDF com caso real e ajustar coordenadas se necess?rio.
- [ ] Persistir dados do MEI (CNPJ/empreendedor) no perfil/DB (hoje salvo localmente no navegador).
- [ ] Mapear categorias/atividades (com?rcio/ind?stria/servi?os) para pr?-preenchimento autom?tico mais preciso.
- [ ] M?dulos ERP Empresa (base ERP Aberto): Clientes/Fornecedores, Vendas, Compras, Estoque, NF-e, Cobran?as ? implementar gradualmente, local-first.
- [ ] Integra??es externas (NF-e/Asaas) somente quando configuradas explicitamente.
