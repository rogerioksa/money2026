import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { ImportWorkspace } from "./ImportWorkspace";
import * as erp from "../../services/erp";

const profileState = vi.hoisted(() => ({
  kind: "business" as "business" | "personal",
}));

vi.mock("../../app/AuthGate", () => ({
  useProfile: () => ({
    active: {
      id: 1,
      name: "Empresa",
      kind: profileState.kind,
      active: true,
      createdAt: "",
      updatedAt: "",
    },
    profiles: [],
    refresh: vi.fn(),
    logout: vi.fn(),
    activate: vi.fn(),
  }),
}));

vi.mock("../../services/catalog", () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
  listCategories: vi.fn().mockResolvedValue([]),
}));

vi.mock("../../services/erp", async (original) => {
  const actual = await original<typeof import("../../services/erp")>();
  return {
    ...actual,
    importNfeXmlProducts: vi.fn(),
  };
});

beforeEach(() => {
  vi.resetAllMocks();
  profileState.kind = "business";
});

afterEach(cleanup);

it("oferece XML de NF-e no menu Importar apenas no perfil Empresa", async () => {
  profileState.kind = "personal";
  render(<ImportWorkspace />);
  expect(screen.queryByRole("button", { name: "XML de NF-e" })).toBeNull();
  cleanup();

  profileState.kind = "business";
  render(<ImportWorkspace />);
  expect(screen.getByRole("button", { name: "XML de NF-e" })).toBeTruthy();
});

it("importa XML de NF-e, cadastra fornecedor e registra a NF-e com a chave", async () => {
  const key = "35261234567890000190550010000001231000001234";
  vi.mocked(erp.importNfeXmlProducts).mockResolvedValue({
    issuerName: "Fornecedor Exemplo LTDA",
    issuerDocument: "12.345.678/0001-90",
    partnerId: 1,
    partnerAction: "created",
    nfeId: 1,
    nfeAction: "created",
    invoiceNumber: "123",
    series: "1",
    accessKey: key,
    total: 9100,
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
  render(<ImportWorkspace />);
  fireEvent.click(screen.getByRole("button", { name: "XML de NF-e" }));
  await screen.findByRole("heading", { name: "Importar XML de NF-e" });
  const file = new File(["<nfeProc/>"], "nfe.xml", { type: "text/xml" });
  Object.defineProperty(file, "text", { value: async () => "<nfeProc/>" });
  fireEvent.change(screen.getByLabelText("Arquivo XML da NF-e"), {
    target: { files: [file] },
  });
  await waitFor(() =>
    expect(erp.importNfeXmlProducts).toHaveBeenCalledWith("<nfeProc/>", true),
  );
  await screen.findByText(/Fornecedor Exemplo LTDA/);
  expect(screen.getByText(key)).toBeTruthy();
  expect(screen.getByText("Caneca de Porcelana")).toBeTruthy();
  expect(screen.getByText(/1 produto\(s\) criado\(s\)/)).toBeTruthy();
});

it("avisa na importação quando a entrada de estoque do XML já foi registrada", async () => {
  vi.mocked(erp.importNfeXmlProducts).mockResolvedValue({
    issuerName: "Fornecedor Exemplo LTDA",
    issuerDocument: "12.345.678/0001-90",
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
  render(<ImportWorkspace />);
  fireEvent.click(screen.getByRole("button", { name: "XML de NF-e" }));
  await screen.findByRole("heading", { name: "Importar XML de NF-e" });
  const file = new File(["<nfeProc/>"], "nfe.xml", { type: "text/xml" });
  Object.defineProperty(file, "text", { value: async () => "<nfeProc/>" });
  fireEvent.change(screen.getByLabelText("Arquivo XML da NF-e"), {
    target: { files: [file] },
  });
  await screen.findByText(
    /entrada de estoque deste XML já havia sido registrada/,
  );
});
