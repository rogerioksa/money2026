type Props = {
  title: string;
  description: string;
  items: string[];
};

export function ErpModulePage({ title, description, items }: Props) {
  return (
    <section className="card" aria-label={title}>
      <p className="eyebrow">ERP Empresa (base ERP Aberto)</p>
      <h2>{title}</h2>
      <p className="intro">{description}</p>
      <ul>
        {items.map((item) => (
          <li key={item}>{item}</li>
        ))}
      </ul>
      <p className="field-help">
        Módulo disponível no perfil Empresa. Os dados do perfil Empresa não se misturam com o perfil Pessoal.
        Integrações externas (ex.: NF-e/Asaas) não são habilitadas por padrão; funcionamento local-first.
      </p>
    </section>
  );
}

export const ERP_MODULES = {
  "erp-partners": {
    title: "Clientes e Fornecedores",
    description: "Cadastro e gestão de clientes e fornecedores para uso em vendas, compras e cobranças.",
    items: ["Cadastro de clientes", "Cadastro de fornecedores", "Contatos e dados básicos", "Uso nos lançamentos da empresa"],
  },
  "erp-sales": {
    title: "Vendas",
    description: "Registro de vendas e recebimentos do negócio.",
    items: ["Pedidos/orçamentos de venda", "Registro de venda", "Recebimentos vinculados", "Relatório de vendas"],
  },
  "erp-purchases": {
    title: "Compras",
    description: "Registro de compras e pagamentos a fornecedores.",
    items: ["Pedidos de compra", "Registro de compra", "Pagamentos vinculados", "Relatório de compras"],
  },
  "erp-stock": {
    title: "Estoque",
    description: "Controle local de produtos e movimentação de estoque.",
    items: ["Cadastro de produtos", "Entrada/saída de estoque", "Saldo por produto", "Movimentações"],
  },
  "erp-nfe": {
    title: "Notas fiscais (NF-e)",
    description: "Estrutura para emissão/controle de NF-e (integração externa opcional).",
    items: ["Rascunho de nota", "Itens e impostos (base)", "Status de emissão", "Integração NF-e (a configurar)"],
  },
  "erp-billing": {
    title: "Cobranças",
    description: "Controle de cobranças e recebimentos (integração externa opcional).",
    items: ["Cobranças a receber", "Vínculo com cliente/venda", "Status de pagamento", "Integração cobrança (a configurar)"],
  },
} as const;
