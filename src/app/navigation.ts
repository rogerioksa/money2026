export type Page =
  | "home"
  | "transactions"
  | "accounts"
  | "cards"
  | "categories"
  | "budgets"
  | "recurrences"
  | "goals"
  | "reports"
  | "imports"
  | "backup"
  | "settings"
  | "about"
  | "erp-sales"
  | "erp-purchases"
  | "erp-stock"
  | "erp-nfe"
  | "erp-billing"
  | "erp-partners"
  | "erp-mei-report";

export type NavItem = {
  id: Page;
  label: string;
  title: string;
  shortcut?: string;
};
export type NavGroup = { label: string; items: NavItem[] };

const personalGroups: NavGroup[] = [
  {
    label: "Principal",
    items: [
      { id: "home", label: "Início", title: "Dashboard", shortcut: "Alt+1" },
      {
        id: "transactions",
        label: "Transações",
        title: "Transações",
        shortcut: "Alt+2",
      },
      { id: "accounts", label: "Contas", title: "Contas", shortcut: "Alt+3" },
      { id: "cards", label: "Cartões", title: "Cartões", shortcut: "Alt+4" },
      {
        id: "categories",
        label: "Categorias",
        title: "Categorias",
        shortcut: "Alt+5",
      },
    ],
  },
  {
    label: "Planejamento",
    items: [
      {
        id: "budgets",
        label: "Orçamento",
        title: "Orçamento",
        shortcut: "Alt+6",
      },
      {
        id: "recurrences",
        label: "Recorrências",
        title: "Recorrências",
        shortcut: "Alt+7",
      },
      { id: "goals", label: "Metas", title: "Metas", shortcut: "Alt+8" },
      {
        id: "reports",
        label: "Relatórios",
        title: "Relatórios",
        shortcut: "Alt+9",
      },
    ],
  },
  {
    label: "Ferramentas",
    items: [
      { id: "imports", label: "Importar", title: "Importação" },
      {
        id: "backup",
        label: "Backup e restauração",
        title: "Backup e restauração",
      },
      {
        id: "settings",
        label: "Configurações",
        title: "Configurações",
        shortcut: "Alt+0",
      },
      { id: "about", label: "Sobre", title: "Sobre o Money26" },
    ],
  },
];

const erpGroup: NavGroup = {
  label: "ERP Empresa",
  items: [
    {
      id: "erp-mei-report",
      label: "Relatório MEI",
      title: "Relatório Mensal MEI",
    },
    {
      id: "erp-partners",
      label: "Clientes/Fornecedores",
      title: "Clientes e Fornecedores",
    },
    { id: "erp-sales", label: "Vendas", title: "Vendas" },
    { id: "erp-purchases", label: "Compras", title: "Compras" },
    { id: "erp-stock", label: "Estoque", title: "Estoque" },
    { id: "erp-nfe", label: "NF-e", title: "Notas fiscais (NF-e)" },
    { id: "erp-billing", label: "Cobranças", title: "Cobranças" },
  ],
};

export function getNavigationGroups(
  kind: "personal" | "business" | undefined,
): NavGroup[] {
  if (kind === "business") {
    return [personalGroups[0], personalGroups[1], erpGroup, personalGroups[2]];
  }
  return personalGroups;
}

// Compatibilidade: export padrão (pessoal) para código legado.
export const navigationGroups = personalGroups;
export const navigationItems = personalGroups.flatMap((group) => [
  ...group.items,
]);

export function getNavigationItems(
  kind: "personal" | "business" | undefined,
): NavItem[] {
  return getNavigationGroups(kind).flatMap((group) => [...group.items]);
}

export function pageTitle(page: Page): string {
  const all = getNavigationItems("business");
  return all.find((item) => item.id === page)?.title ?? "Money26";
}
