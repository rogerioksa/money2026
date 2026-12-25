import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { getNavigationGroups, getNavigationItems } from "../../app/navigation";
import { computeTotals } from "./meiReportPdf";
import { ErpPartnersPage } from "./ErpPartnersPage";
import { ErpProductsPage } from "./ErpProductsPage";
import { ErpNfePage } from "./ErpNfePage";
import { MeiReportPage } from "./MeiReportPage";
import * as erp from "../../services/erp";
import * as mei from "../../services/mei";
import { localDate } from "../../domain/transactions";

vi.mock("../../services/erp", async (original) => {
  const actual = await original<typeof import("../../services/erp")>();
  return {
    ...actual,
    listErpPartners: vi.fn(),
    saveErpPartner: vi.fn(),
    listErpProducts: vi.fn(),
    listErpStockMovements: vi.fn(),
    addErpStockMovement: vi.fn(),
    importNfeXmlProducts: vi.fn(),
    listErpNfe: vi.fn(),
    saveErpNfe: vi.fn(),
    setErpNfeStatus: vi.fn(),
    deleteErpNfe: vi.fn(),
    listErpSales: vi.fn(),
  };
});

vi.mock("../../services/mei", async (original) => {
  const actual = await original<typeof import("../../services/mei")>();
  return {
    ...actual,
    getMeiReport: vi.fn(),
    listMeiCategories: vi.fn(),
    saveCompanyProfile: vi.fn(),
    saveMeiTransaction: vi.fn(),
    setMeiCategoryActivity: vi.fn(),
  };
});

beforeEach(() => {
  vi.resetAllMocks();
});

afterEach(cleanup);

it("exibe os módulos ERP somente no perfil Empresa", () => {
  const erpIds = [
    "erp-mei-report",
    "erp-partners",
    "erp-sales",
    "erp-purchases",
    "erp-stock",
    "erp-nfe",
    "erp-billing",
  ];
  // Perfil Pessoal (ou ausente) não vê nenhum módulo ERP.
  expect(getNavigationItems("personal").map((i) => i.id)).not.toEqual(
    expect.arrayContaining(erpIds),
  );
  expect(getNavigationItems(undefined).map((i) => i.id)).not.toEqual(
    expect.arrayContaining(erpIds),
  );
  // Perfil Empresa vê o grupo ERP Empresa com todos os módulos.
  const businessGroups = getNavigationGroups("business");
  expect(businessGroups.some((g) => g.label === "ERP Empresa")).toBe(true);
  const businessIds = getNavigationItems("business").map((i) => i.id);
  for (const id of erpIds) expect(businessIds).toContain(id);
  // Pessoal não inclui grupo ERP.
  expect(
    getNavigationGroups("personal").some((g) => g.label === "ERP Empresa"),
  ).toBe(false);
});

it("calcula os totais do relatório MEI em centavos", () => {
  const totals = computeTotals({
    cnpj: "",
    empreendedor: "",
    periodo: "",
    localData: "",
    revendaSemDoc: 10_00,
    revendaComDoc: 20_00,
    industriaSemDoc: 5_00,
    industriaComDoc: 15_00,
    servicosSemDoc: 100_00,
    servicosComDoc: 50_00,
  });
  expect(totals.revenda).toBe(30_00);
  expect(totals.industria).toBe(20_00);
  expect(totals.servicos).toBe(150_00);
  expect(totals.total).toBe(200_00);
});

it("lista e cadastra cliente/fornecedor no ERP Empresa", async () => {
  vi.mocked(erp.listErpPartners).mockResolvedValue([]);
  vi.mocked(erp.saveErpPartner).mockResolvedValue([
    {
      id: 1,
      name: "ACME",
      kind: "customer",
      document: null,
      email: null,
      phone: null,
      notes: null,
      active: true,
      createdAt: "",
      updatedAt: "",
    },
  ]);
  render(<ErpPartnersPage />);
  await screen.findByText("Nenhum cliente/fornecedor cadastrado.");
  fireEvent.click(
    screen.getByRole("button", { name: "Novo cliente/fornecedor" }),
  );
  fireEvent.change(screen.getByLabelText("Nome"), {
    target: { value: "ACME" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
  await waitFor(() =>
    expect(erp.saveErpPartner).toHaveBeenCalledWith({
      id: null,
      name: "ACME",
      kind: "customer",
      document: null,
      email: null,
      phone: null,
      notes: null,
    }),
  );
  await screen.findByText("ACME");
});

const sampleReport = (month: string): mei.MeiReportData => ({
  company: {
    id: 2,
    name: "Empresa",
    document: "12.345.678/0001-90",
    legalName: "Maria Souza",
    city: "São Paulo/SP",
  },
  month,
  periodLabel: `${month.slice(5, 7)}/${month.slice(0, 4)}`,
  transactions: [
    {
      transactionId: 10,
      description: "Venda de canecas",
      date: `${month}-05`,
      amount: 3100,
      categoryId: 3,
      categoryName: "Vendas",
      categoryActivity: "commerce",
      activityOverride: null,
      resolvedActivity: "commerce",
      activityFromCategory: true,
      docIssued: false,
    },
  ],
  totals: {
    revendaSemDoc: 3100,
    revendaComDoc: 0,
    industriaSemDoc: 0,
    industriaComDoc: 0,
    servicosSemDoc: 0,
    servicosComDoc: 0,
    total: 3100,
  },
  unclassifiedCount: 0,
});

it("preenche o relatório MEI automaticamente com os dados do sistema", async () => {
  const month = localDate().slice(0, 7);
  const report = sampleReport(month);
  vi.mocked(mei.getMeiReport).mockResolvedValue(report);
  vi.mocked(mei.listMeiCategories).mockResolvedValue([
    { id: 3, name: "Vendas", activity: "commerce" },
  ]);
  render(<MeiReportPage />);
  await waitFor(() => expect(mei.getMeiReport).toHaveBeenCalledWith(month));
  await screen.findByText("Venda de canecas");
  // Dados da empresa vindos do banco.
  expect((screen.getByLabelText("CNPJ/CPF") as HTMLInputElement).value).toBe(
    "12.345.678/0001-90",
  );
  expect(
    (screen.getByLabelText("Empreendedor individual") as HTMLInputElement)
      .value,
  ).toBe("Maria Souza");
  expect(
    (screen.getByLabelText("Cidade/UF (Local)") as HTMLInputElement).value,
  ).toBe("São Paulo/SP");
  // Valor calculado na prévia (R$ 31,00 em pt-BR).
  expect(screen.getAllByText(/31,00/).length).toBeGreaterThan(0);
  // Classificação da receita vem da categoria.
  expect(
    (
      screen.getByLabelText(
        "Atividade MEI: Venda de canecas",
      ) as HTMLSelectElement
    ).value,
  ).toBe("commerce");

  // Alterar o documento fiscal sobre a receita salva no backend e atualiza a prévia.
  vi.mocked(mei.saveMeiTransaction).mockResolvedValue({
    ...report,
    transactions: [{ ...report.transactions[0], docIssued: true }],
    totals: { ...report.totals, revendaSemDoc: 0, revendaComDoc: 3100 },
  });
  fireEvent.click(
    screen.getByLabelText("Documento fiscal emitido: Venda de canecas"),
  );
  await waitFor(() =>
    expect(mei.saveMeiTransaction).toHaveBeenCalledWith({
      transactionId: 10,
      activity: "commerce",
      docIssued: true,
    }),
  );
});

it("importa produtos via XML de NF-e na página de produtos", async () => {
  vi.mocked(erp.listErpProducts).mockResolvedValue([]);
  vi.mocked(erp.listErpStockMovements).mockResolvedValue([]);
  vi.mocked(erp.importNfeXmlProducts).mockResolvedValue({
    issuerName: "Fornecedor Exemplo LTDA",
    issuerDocument: "12345678000190",
    partnerId: 1,
    partnerAction: "created",
    nfeId: 1,
    nfeAction: "created",
    invoiceNumber: "123",
    series: "1",
    accessKey: null,
    total: 3100,
    items: [
      {
        productId: 1,
        code: "SKU-100",
        barcode: null,
        name: "Caneca de Porcelana",
        unit: "UN",
        quantity: "2",
        unitPrice: 1550,
        total: 3100,
        action: "created",
      },
    ],
    created: 1,
    updated: 0,
    unchanged: 0,
    stockEntered: "2",
    stockAlreadyImported: false,
  });
  render(<ErpProductsPage />);
  await screen.findByText("Nenhum produto cadastrado.");
  const file = new File(["<nfeProc/>"], "nfe.xml", { type: "text/xml" });
  Object.defineProperty(file, "text", { value: async () => "<nfeProc/>" });
  fireEvent.change(screen.getByLabelText("Arquivo XML da NF-e"), {
    target: { files: [file] },
  });
  await waitFor(() =>
    expect(erp.importNfeXmlProducts).toHaveBeenCalledWith("<nfeProc/>", true),
  );
  await screen.findByText("Caneca de Porcelana");
  expect(screen.getAllByText(/1 criado\(s\)/).length).toBeGreaterThan(0);
});

it("registra movimentação manual de estoque com quantidade fracionária", async () => {
  vi.mocked(erp.listErpProducts).mockResolvedValue([
    {
      id: 1,
      name: "Café",
      sku: null,
      unit: "kg",
      salePrice: 1000,
      costPrice: 500,
      stockQuantity: "0.5",
      active: true,
      createdAt: "",
      updatedAt: "",
    },
  ]);
  vi.mocked(erp.listErpStockMovements).mockResolvedValue([]);
  vi.mocked(erp.addErpStockMovement).mockResolvedValue([]);
  render(<ErpProductsPage />);
  await screen.findByText("Café");
  fireEvent.change(screen.getByLabelText("Quantidade"), {
    target: { value: "0,125" },
  });
  fireEvent.click(
    screen.getByRole("button", { name: "Registrar movimentação" }),
  );
  await waitFor(() =>
    expect(erp.addErpStockMovement).toHaveBeenCalledWith(
      expect.objectContaining({ quantity: "0,125", productId: 1 }),
    ),
  );
});

it("avisa quando a entrada do XML já foi registrada", async () => {
  vi.mocked(erp.listErpProducts).mockResolvedValue([]);
  vi.mocked(erp.listErpStockMovements).mockResolvedValue([]);
  vi.mocked(erp.importNfeXmlProducts).mockResolvedValue({
    issuerName: "Fornecedor Exemplo LTDA",
    issuerDocument: "12345678000190",
    partnerId: 1,
    partnerAction: "unchanged",
    nfeId: 1,
    nfeAction: "unchanged",
    invoiceNumber: "123",
    series: "1",
    accessKey: null,
    total: 3100,
    items: [],
    created: 0,
    updated: 0,
    unchanged: 0,
    stockEntered: "0",
    stockAlreadyImported: true,
  });
  render(<ErpProductsPage />);
  await screen.findByText("Nenhum produto cadastrado.");
  const file = new File(["<nfeProc/>"], "nfe.xml", { type: "text/xml" });
  Object.defineProperty(file, "text", { value: async () => "<nfeProc/>" });
  fireEvent.change(screen.getByLabelText("Arquivo XML da NF-e"), {
    target: { files: [file] },
  });
  await screen.findByText(
    /entrada de estoque deste XML já havia sido registrada/,
  );
});

it("exibe chave de acesso e emitente e salva NF-e com os dados do XML", async () => {
  const key = "35261234567890000190550010000001231000001234";
  vi.mocked(erp.listErpNfe).mockResolvedValue([
    {
      id: 1,
      saleId: null,
      saleDescription: null,
      partnerId: 7,
      partnerName: "Fornecedor Exemplo LTDA",
      number: "123",
      series: "1",
      accessKey: key,
      status: "issued",
      amount: 9100,
      issuedAt: "2026-12-10",
      notes: "Importada via XML de NF-e.",
      createdAt: "",
      updatedAt: "",
    },
  ]);
  vi.mocked(erp.listErpSales).mockResolvedValue([]);
  vi.mocked(erp.listErpPartners).mockResolvedValue([
    {
      id: 7,
      name: "Fornecedor Exemplo LTDA",
      kind: "supplier",
      document: "12.345.678/0001-90",
      email: null,
      phone: null,
      notes: null,
      active: true,
      createdAt: "",
      updatedAt: "",
    },
  ]);
  vi.mocked(erp.saveErpNfe).mockResolvedValue([]);
  render(<ErpNfePage />);
  await screen.findByText("Fornecedor Exemplo LTDA");
  expect(screen.getByText(key)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Nova NF-e" }));
  fireEvent.change(screen.getByLabelText("Cliente/Fornecedor (emitente)"), {
    target: { value: "7" },
  });
  fireEvent.change(screen.getByLabelText("Número"), {
    target: { value: "456" },
  });
  fireEvent.change(screen.getByLabelText("Chave de acesso"), {
    target: { value: key },
  });
  fireEvent.change(screen.getByLabelText("Valor (R$)"), {
    target: { value: "91,00" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Salvar NF-e" }));
  await waitFor(() =>
    expect(erp.saveErpNfe).toHaveBeenCalledWith(
      expect.objectContaining({
        partnerId: 7,
        number: "456",
        accessKey: key,
        amount: 9100,
      }),
    ),
  );
});
