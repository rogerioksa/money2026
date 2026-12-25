import { PDFDocument, StandardFonts, rgb } from "pdf-lib";

export type MeiReportInput = {
  cnpj: string;
  empreendedor: string;
  periodo: string; // ex: 01/2026
  // valores em centavos (inteiros)
  revendaSemDoc: number;
  revendaComDoc: number;
  industriaSemDoc: number;
  industriaComDoc: number;
  servicosSemDoc: number;
  servicosComDoc: number;
  localData: string;
};

function fmtCents(cents: number): string {
  const sign = cents < 0 ? "-" : "";
  const abs = Math.abs(Math.round(cents));
  const int = Math.floor(abs / 100);
  const frac = String(abs % 100).padStart(2, "0");
  const intStr = String(int).replace(/\B(?=(\d{3})+(?!\d))/g, ".");
  return `${sign}${intStr},${frac}`;
}

export function computeTotals(input: MeiReportInput) {
  const revenda = input.revendaSemDoc + input.revendaComDoc;
  const industria = input.industriaSemDoc + input.industriaComDoc;
  const servicos = input.servicosSemDoc + input.servicosComDoc;
  const total = revenda + industria + servicos;
  return { revenda, industria, servicos, total };
}

export async function generateMeiReportPdf(
  input: MeiReportInput,
): Promise<Uint8Array> {
  const res = await fetch("/templates/relatorio-mei.pdf");
  if (!res.ok)
    throw new Error("Não foi possível carregar o modelo do relatório MEI.");
  const template = await res.arrayBuffer();
  const pdf = await PDFDocument.load(template);
  const font = await pdf.embedFont(StandardFonts.Helvetica);
  const page = pdf.getPages()[0];
  const { revenda, industria, servicos, total } = computeTotals(input);

  const draw = (text: string, x: number, y: number, size = 10) => {
    if (!text) return;
    page.drawText(text, { x, y, size, font, color: rgb(0, 0, 0) });
  };
  const drawRight = (text: string, rightX: number, y: number, size = 10) => {
    if (!text) return;
    const w = font.widthOfTextAtSize(text, size);
    page.drawText(text, { x: rightX - w, y, size, font, color: rgb(0, 0, 0) });
  };

  // Cabeçalho
  draw(input.cnpj, 90, 729);
  draw(input.empreendedor, 190, 702);
  draw(input.periodo, 160, 675);

  // Valores (alinhados ? direita, antes da margem direita)
  const valueX = 540;
  drawRight(fmtCents(input.revendaSemDoc), valueX, 623.6);
  drawRight(fmtCents(input.revendaComDoc), valueX, 593.4);
  drawRight(fmtCents(revenda), valueX, 566.5);

  drawRight(fmtCents(input.industriaSemDoc), valueX, 515.0);
  drawRight(fmtCents(input.industriaComDoc), valueX, 475.4);
  drawRight(fmtCents(industria), valueX, 448.5);

  drawRight(fmtCents(input.servicosSemDoc), valueX, 397.0);
  drawRight(fmtCents(input.servicosComDoc), valueX, 357.4);
  drawRight(fmtCents(servicos), valueX, 330.5);

  drawRight(fmtCents(total), valueX, 303.6);

  // Local e data
  draw(input.localData, 130, 278.7);

  return pdf.save();
}

export function downloadPdf(bytes: Uint8Array, filename: string) {
  const blob = new Blob([bytes as BlobPart], { type: "application/pdf" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}
