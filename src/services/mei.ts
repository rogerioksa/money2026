import { invoke, isTauri } from "@tauri-apps/api/core";

function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri())
    return Promise.reject(
      new Error(
        "Abra a aplicação desktop com npm run tauri dev para acessar os dados do MEI.",
      ),
    );
  return invoke<T>(command, args);
}

export type MeiActivity = "commerce" | "industry" | "services";

export interface CompanyProfile {
  id: number;
  name: string;
  document: string | null;
  legalName: string | null;
  city: string | null;
}
export interface CompanyProfileInput {
  document: string;
  legalName: string;
  city: string;
}

export interface MeiCategory {
  id: number;
  name: string;
  activity: MeiActivity | null;
}

export interface MeiTransactionRow {
  transactionId: number;
  description: string;
  date: string;
  amount: number;
  categoryId: number | null;
  categoryName: string | null;
  categoryActivity: MeiActivity | null;
  activityOverride: MeiActivity | null;
  resolvedActivity: MeiActivity;
  activityFromCategory: boolean;
  docIssued: boolean;
}

export interface MeiTotals {
  revendaSemDoc: number;
  revendaComDoc: number;
  industriaSemDoc: number;
  industriaComDoc: number;
  servicosSemDoc: number;
  servicosComDoc: number;
  total: number;
}

export interface MeiReportData {
  company: CompanyProfile;
  month: string;
  periodLabel: string;
  transactions: MeiTransactionRow[];
  totals: MeiTotals;
  unclassifiedCount: number;
}

export interface MeiTransactionInput {
  transactionId: number;
  activity: MeiActivity;
  docIssued: boolean;
}

export const getCompanyProfile = () =>
  call<CompanyProfile>("get_company_profile");
export const saveCompanyProfile = (input: CompanyProfileInput) =>
  call<CompanyProfile>("save_company_profile", { input });
export const listMeiCategories = () =>
  call<MeiCategory[]>("list_mei_categories");
export const setMeiCategoryActivity = (
  categoryId: number,
  activity: MeiActivity | null,
) => call<MeiCategory[]>("set_mei_category_activity", { categoryId, activity });
export const getMeiReport = (month: string) =>
  call<MeiReportData>("get_mei_report", { month });
export const saveMeiTransaction = (input: MeiTransactionInput) =>
  call<MeiReportData>("save_mei_transaction", { input });

export const meiActivityLabel = (activity: MeiActivity | null | undefined) =>
  activity === "commerce"
    ? "Comércio (revenda de mercadorias)"
    : activity === "industry"
      ? "Indústria (produtos industrializados)"
      : activity === "services"
        ? "Serviços (prestação de serviços)"
        : "Não classificada (padrão: serviços)";
