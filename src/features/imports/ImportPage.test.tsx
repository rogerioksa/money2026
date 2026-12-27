import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { ImportPage } from "./ImportPage";
import * as imports from "../../services/imports";
import { listAccounts } from "../../services/catalog";

vi.mock("../../services/imports", () => ({
  previewStatement: vi.fn(),
  commitStatement: vi.fn(),
  readImportFile: vi.fn(),
}));
vi.mock("../../services/catalog", () => ({
  listAccounts: vi.fn(),
}));

const account = {
  id: 1,
  name: "Banco",
  kind: "checking" as const,
  initialBalance: 0,
  active: true,
  createdAt: "",
  updatedAt: "",
};

const sample = {
  date: "2026-10-22",
  amount: -4942,
  description: "PIX ENVIADO CAIXA ECONOMICA FEDER",
  externalId: "",
  rawCategory: "",
  categoryId: null,
};

afterEach(cleanup);

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(listAccounts).mockResolvedValue([account]);
  vi.mocked(imports.readImportFile).mockResolvedValue(
    "!Type:Bank\nD22/10/2026\nT-49.42\nPPIX ENVIADO\n^\n",
  );
  vi.mocked(imports.previewStatement).mockResolvedValue({
    count: 1,
    skipped: 2,
    transactions: [sample],
  });
  vi.mocked(imports.commitStatement).mockResolvedValue({
    imported: 1,
    skipped: 0,
  });
});

it("allows retrying catalog load and guides when there is no active account", async () => {
  vi.mocked(listAccounts)
    .mockRejectedValueOnce(new Error("Banco ocupado"))
    .mockResolvedValue([]);
  render(<ImportPage />);
  await screen.findByText("Banco ocupado");
  fireEvent.click(screen.getByText("Tentar carregar contas"));
  await screen.findByText(
    "Crie ou reative uma conta na tela Contas antes de importar um extrato.",
  );
});

it("previews pasted text in uppercase, shows dedup, and commits only after confirmation", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(true);
  const onImported = vi.fn();
  render(<ImportPage onImported={onImported} />);
  await screen.findByRole("option", { name: "Banco" });
  const pasted =
    "22/10/2026 Pix enviado-R$ 49,42 R$ 800,62 Caixa Economica Feder";
  fireEvent.change(screen.getByLabelText("Ou cole o extrato aqui"), {
    target: { value: pasted },
  });
  fireEvent.click(screen.getByText("Pré-visualizar"));
  await waitFor(() =>
    expect(imports.previewStatement).toHaveBeenCalledWith(
      pasted.toUpperCase(),
      "extrato-colado.txt",
      1,
    ),
  );
  expect(imports.commitStatement).not.toHaveBeenCalled();
  await screen.findByText("1 lançamento(s) encontrado(s)");
  expect(
    screen.getByText("2 lançamento(s) já existente(s) foram ignorados."),
  ).toBeTruthy();
  expect(screen.getByText("PIX ENVIADO CAIXA ECONOMICA FEDER")).toBeTruthy();
  expect(screen.getByRole("cell", { name: "-R$ 49,42" })).toBeTruthy();
  fireEvent.click(screen.getByText("Confirmar importação"));
  await waitFor(() =>
    expect(imports.commitStatement).toHaveBeenCalledWith(1, [sample]),
  );
  expect(confirm).toHaveBeenCalledTimes(1);
  expect(onImported).toHaveBeenCalledTimes(1);
  await screen.findByText("Importados: 1, ignorados (duplicados): 0");
  confirm.mockRestore();
});

it("does not commit when confirmation is cancelled", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  render(<ImportPage />);
  await screen.findByRole("option", { name: "Banco" });
  fireEvent.change(screen.getByLabelText("Ou cole o extrato aqui"), {
    target: { value: "22/10/2026 Pix enviado-R$ 49,42" },
  });
  fireEvent.click(screen.getByText("Pré-visualizar"));
  await screen.findByText("Confirmar importação");
  fireEvent.click(screen.getByText("Confirmar importação"));
  expect(imports.commitStatement).not.toHaveBeenCalled();
  confirm.mockRestore();
});

it("reads QIF files with UTF-8 fallback to Windows-1252 and passes the filename", async () => {
  render(<ImportPage />);
  await screen.findByRole("option", { name: "Banco" });
  fireEvent.change(screen.getByLabelText("Arquivo"), {
    target: { files: [new File(["!Type:Bank"], "extrato.qif")] },
  });
  vi.mocked(imports.readImportFile)
    .mockRejectedValueOnce(new Error("codificação"))
    .mockResolvedValueOnce("!TYPE:BANK\nD22/10/2026\nT-49.42\nPPIX\n^\n");
  fireEvent.click(screen.getByText("Pré-visualizar"));
  await waitFor(() =>
    expect(imports.readImportFile).toHaveBeenCalledWith(
      expect.any(File),
      "windows-1252",
    ),
  );
  await waitFor(() =>
    expect(imports.previewStatement).toHaveBeenCalledWith(
      "!TYPE:BANK\nD22/10/2026\nT-49.42\nPPIX\n^\n",
      "extrato.qif",
      1,
    ),
  );
});

it("passes custom text format options to previewStatement", async () => {
  render(<ImportPage />);
  await screen.findByRole("option", { name: "Banco" });
  fireEvent.change(screen.getByLabelText("Formato do arquivo ou texto"), {
    target: { value: "text" },
  });
  fireEvent.change(screen.getByLabelText("Separador de colunas"), {
    target: { value: ";" },
  });
  fireEvent.change(screen.getByLabelText("Formato da data"), {
    target: { value: "DD/MM/AAAA" },
  });
  fireEvent.change(screen.getByLabelText("Separador decimal"), {
    target: { value: "," },
  });
  fireEvent.change(screen.getByLabelText("Ordem das colunas"), {
    target: { value: "date-desc-amount" },
  });
  fireEvent.change(screen.getByLabelText("Primeira linha"), {
    target: { value: "no" },
  });
  fireEvent.change(screen.getByLabelText("Sinal dos valores"), {
    target: { value: "invert" },
  });
  fireEvent.change(screen.getByLabelText("Ou cole o extrato aqui"), {
    target: { value: "Data; Descrição; Valor\n15/03/2026; Padaria; 25,90" },
  });
  fireEvent.click(screen.getByText("Pré-visualizar"));
  await waitFor(() =>
    expect(imports.previewStatement).toHaveBeenCalledWith(
      "DATA; DESCRIÇÃO; VALOR\n15/03/2026; PADARIA; 25,90",
      "extrato-colado.txt",
      1,
      {
        format: "text",
        delimiter: ";",
        dateFormat: "DD/MM/AAAA",
        decimal: ",",
        dateColumn: 0,
        descriptionColumn: 1,
        amountColumn: 2,
        hasHeader: false,
        invertSign: true,
      },
    ),
  );
});

it("gives pasted text priority over a previously selected file and renders descriptions as text", async () => {
  vi.mocked(imports.previewStatement).mockResolvedValue({
    count: 1,
    skipped: 0,
    transactions: [{ ...sample, description: "<script>alert(1)</script>" }],
  });
  render(<ImportPage />);
  await screen.findByRole("option", { name: "Banco" });
  fireEvent.change(screen.getByLabelText("Arquivo"), {
    target: { files: [new File(["arquivo"], "extrato.csv")] },
  });
  fireEvent.change(screen.getByLabelText("Ou cole o extrato aqui"), {
    target: { value: "22/10/2026 Pix enviado-R$ 49,42" },
  });
  fireEvent.click(screen.getByText("Pré-visualizar"));
  await waitFor(() =>
    expect(imports.previewStatement).toHaveBeenCalledWith(
      "22/10/2026 PIX ENVIADO-R$ 49,42",
      "extrato-colado.txt",
      1,
    ),
  );
  expect(screen.getByText("<script>alert(1)</script>")).toBeTruthy();
  expect(document.querySelector("script")).toBeNull();
});
