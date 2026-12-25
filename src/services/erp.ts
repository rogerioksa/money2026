import { invoke, isTauri } from "@tauri-apps/api/core";

function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri())
    return Promise.reject(
      new Error(
        "Abra a aplicação desktop com npm run tauri dev para acessar os dados do ERP.",
      ),
    );
  return invoke<T>(command, args);
}

export type PartnerKind = "customer" | "supplier" | "both";
export type ErpStatus = "open" | "paid" | "cancelled";
export type NfeStatus = "draft" | "issued" | "cancelled";
export type BillingStatus = "pending" | "paid" | "cancelled";
export type StockMovementKind = "in" | "out" | "adjustment";

export interface ErpPartner {
  id: number;
  name: string;
  kind: PartnerKind;
  document: string | null;
  email: string | null;
  phone: string | null;
  notes: string | null;
  active: boolean;
  createdAt: string;
  updatedAt: string;
}
export interface ErpPartnerInput {
  id: number | null;
  name: string;
  kind: PartnerKind;
  document: string | null;
  email: string | null;
  phone: string | null;
  notes: string | null;
}

export interface ErpProduct {
  id: number;
  name: string;
  sku: string | null;
  unit: string;
  salePrice: number;
  costPrice: number;
  stockQuantity: string;
  active: boolean;
  createdAt: string;
  updatedAt: string;
}
export interface ErpProductInput {
  id: number | null;
  name: string;
  sku: string | null;
  unit: string;
  salePrice: number;
  costPrice: number;
}

export interface ErpStockMovement {
  id: number;
  productId: number;
  productName: string;
  kind: StockMovementKind;
  quantity: string;
  date: string;
  description: string;
  createdAt: string;
}
export interface ErpStockMovementInput {
  productId: number;
  kind: StockMovementKind;
  quantity: string;
  date: string;
  description: string;
}

export interface ErpSale {
  id: number;
  partnerId: number | null;
  partnerName: string | null;
  productId: number | null;
  productName: string | null;
  description: string;
  quantity: number;
  unitPrice: number;
  total: number;
  date: string;
  status: ErpStatus;
  notes: string | null;
  createdAt: string;
  updatedAt: string;
}
export interface ErpSaleInput {
  id: number | null;
  partnerId: number | null;
  productId: number | null;
  description: string;
  quantity: number;
  unitPrice: number;
  date: string;
  status: ErpStatus;
  notes: string | null;
}

export interface ErpPurchase {
  id: number;
  partnerId: number | null;
  partnerName: string | null;
  productId: number | null;
  productName: string | null;
  description: string;
  quantity: number;
  unitPrice: number;
  total: number;
  date: string;
  status: ErpStatus;
  notes: string | null;
  createdAt: string;
  updatedAt: string;
}
export interface ErpPurchaseInput {
  id: number | null;
  partnerId: number | null;
  productId: number | null;
  description: string;
  quantity: number;
  unitPrice: number;
  date: string;
  status: ErpStatus;
  notes: string | null;
}

export interface ErpNfe {
  id: number;
  saleId: number | null;
  saleDescription: string | null;
  partnerId: number | null;
  partnerName: string | null;
  number: string;
  series: string;
  accessKey: string | null;
  status: NfeStatus;
  amount: number;
  issuedAt: string | null;
  notes: string | null;
  createdAt: string;
  updatedAt: string;
}
export interface ErpNfeInput {
  id: number | null;
  saleId: number | null;
  partnerId: number | null;
  number: string;
  series: string;
  accessKey: string | null;
  status: NfeStatus;
  amount: number;
  issuedAt: string | null;
  notes: string | null;
}

export interface ErpBilling {
  id: number;
  partnerId: number | null;
  partnerName: string | null;
  saleId: number | null;
  saleDescription: string | null;
  description: string;
  amount: number;
  dueDate: string;
  status: BillingStatus;
  paidAt: string | null;
  notes: string | null;
  createdAt: string;
  updatedAt: string;
}
export interface ErpBillingInput {
  id: number | null;
  partnerId: number | null;
  saleId: number | null;
  description: string;
  amount: number;
  dueDate: string;
  status: BillingStatus;
  notes: string | null;
}

// Clientes e Fornecedores
export const listErpPartners = () => call<ErpPartner[]>("list_erp_partners");
export const saveErpPartner = (input: ErpPartnerInput) =>
  call<ErpPartner[]>("save_erp_partner", { input });
export const setErpPartnerActive = (id: number, active: boolean) =>
  call<ErpPartner[]>("set_erp_partner_active", { id, active });
export const deleteErpPartner = (id: number) =>
  call<ErpPartner[]>("delete_erp_partner", { id });

// Produtos e Estoque
export const listErpProducts = () => call<ErpProduct[]>("list_erp_products");
export const saveErpProduct = (input: ErpProductInput) =>
  call<ErpProduct[]>("save_erp_product", { input });
export const setErpProductActive = (id: number, active: boolean) =>
  call<ErpProduct[]>("set_erp_product_active", { id, active });
export const deleteErpProduct = (id: number) =>
  call<ErpProduct[]>("delete_erp_product", { id });
export const listErpStockMovements = () =>
  call<ErpStockMovement[]>("list_erp_stock_movements");
export const addErpStockMovement = (input: ErpStockMovementInput) =>
  call<ErpStockMovement[]>("add_erp_stock_movement", { input });

// Vendas
export const listErpSales = () => call<ErpSale[]>("list_erp_sales");
export const saveErpSale = (input: ErpSaleInput) =>
  call<ErpSale[]>("save_erp_sale", { input });
export const setErpSaleStatus = (id: number, status: ErpStatus) =>
  call<ErpSale[]>("set_erp_sale_status", { id, status });
export const deleteErpSale = (id: number) =>
  call<ErpSale[]>("delete_erp_sale", { id });

// Compras
export const listErpPurchases = () => call<ErpPurchase[]>("list_erp_purchases");
export const saveErpPurchase = (input: ErpPurchaseInput) =>
  call<ErpPurchase[]>("save_erp_purchase", { input });
export const setErpPurchaseStatus = (id: number, status: ErpStatus) =>
  call<ErpPurchase[]>("set_erp_purchase_status", { id, status });
export const deleteErpPurchase = (id: number) =>
  call<ErpPurchase[]>("delete_erp_purchase", { id });

// NF-e
export const listErpNfe = () => call<ErpNfe[]>("list_erp_nfe");
export const saveErpNfe = (input: ErpNfeInput) =>
  call<ErpNfe[]>("save_erp_nfe", { input });
export const setErpNfeStatus = (id: number, status: NfeStatus) =>
  call<ErpNfe[]>("set_erp_nfe_status", { id, status });
export const deleteErpNfe = (id: number) =>
  call<ErpNfe[]>("delete_erp_nfe", { id });

// Cobranças
export const listErpBillings = () => call<ErpBilling[]>("list_erp_billings");
export const saveErpBilling = (input: ErpBillingInput) =>
  call<ErpBilling[]>("save_erp_billing", { input });
export const setErpBillingStatus = (id: number, status: BillingStatus) =>
  call<ErpBilling[]>("set_erp_billing_status", { id, status });
export const deleteErpBilling = (id: number) =>
  call<ErpBilling[]>("delete_erp_billing", { id });

// Importação de produtos via XML de NF-e
export interface NfeXmlProductItem {
  productId: number;
  code: string | null;
  barcode: string | null;
  name: string;
  unit: string;
  quantity: string;
  unitPrice: number;
  total: number;
  action: "created" | "updated" | "unchanged" | string;
}
export interface NfeXmlImportResult {
  issuerName: string | null;
  issuerDocument: string | null;
  partnerId: number | null;
  partnerAction: "created" | "updated" | "unchanged" | null;
  nfeId: number | null;
  nfeAction: "created" | "updated" | "unchanged" | null;
  invoiceNumber: string | null;
  series: string | null;
  accessKey: string | null;
  total: number;
  items: NfeXmlProductItem[];
  created: number;
  updated: number;
  unchanged: number;
  stockEntered: string;
  stockAlreadyImported: boolean;
}
export const importNfeXmlProducts = (xml: string, addStock: boolean) =>
  call<NfeXmlImportResult>("import_nfe_xml_products", { xml, addStock });

export const partnerKindLabel = (kind: PartnerKind) =>
  kind === "customer"
    ? "Cliente"
    : kind === "supplier"
      ? "Fornecedor"
      : "Cliente/Fornecedor";
export const statusLabel = (status: string) => {
  switch (status) {
    case "open":
      return "Aberto";
    case "paid":
      return "Pago";
    case "cancelled":
      return "Cancelado";
    case "pending":
      return "Pendente";
    case "draft":
      return "Rascunho";
    case "issued":
      return "Emitida";
    case "in":
      return "Entrada";
    case "out":
      return "Saída";
    case "adjustment":
      return "Ajuste";
    default:
      return status;
  }
};
