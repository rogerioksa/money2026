import { useEffect, useMemo, useState } from "react";
import { useProfile } from "../../app/AuthGate";
import { getReport } from "../../services/reports";
import { localDate } from "../../domain/transactions";
import { computeTotals, downloadPdf, generateMeiReportPdf } from "./meiReportPdf";

function centsFromBrlInput(value: string): number {
  // aceita "1234,56" ou "1234.56" ou "1.234,56"
  const clean = value.trim().replace(/\s/g, "").replace(/\./g, "").replace(",", ".");
  const n = Number(clean);
  if (!Number.isFinite(n)) return 0;
  return Math.round(n * 100);
}
function brlInputFromCents(cents: number): string {
  const abs = Math.abs(Math.round(cents));
  const int = Math.floor(abs / 100);
  const frac = String(abs % 100).padStart(2, "0");
  return `${int},${frac}`;
}

type Form = {
  cnpj: string;
  empreendedor: string;
  periodo: string;
  localData: string;
  revendaSemDoc: string;
  revendaComDoc: string;
  industriaSemDoc: string;
  industriaComDoc: string;
  servicosSemDoc: string;
  servicosComDoc: string;
};

const STORAGE_KEY = "money26.meiReport";

function loadSaved() {
  try { return JSON.parse(localStorage.getItem(STORAGE_KEY) || "{}"); } catch { return {}; }
}
function saveSaved(v: Partial<Form>) {
  try { localStorage.setItem(STORAGE_KEY, JSON.stringify({ ...loadSaved(), ...v })); } catch {}
}

export function MeiReportPage() {
  const profile = useProfile();
  const today = localDate();
  const [month, setMonth] = useState(today.slice(0, 7));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [incomeCents, setIncomeCents] = useState<number | null>(null);
  const saved = loadSaved();
  const [form, setForm] = useState<Form>({
    cnpj: saved.cnpj || "",
    empreendedor: saved.empreendedor || profile.active?.name || "",
    periodo: month.replace("-", "/").split("/").reverse().join("/"), // MM/YYYY
    localData: saved.localData || "",
    revendaSemDoc: saved.revendaSemDoc || "0,00",
    revendaComDoc: saved.revendaComDoc || "0,00",
    industriaSemDoc: saved.industriaSemDoc || "0,00",
    industriaComDoc: saved.industriaComDoc || "0,00",
    servicosSemDoc: saved.servicosSemDoc || "0,00",
    servicosComDoc: saved.servicosComDoc || "0,00",
  });

  useEffect(() => {
    const [y, m] = month.split("-");
    setForm((f) => ({ ...f, periodo: `${m}/${y}` }));
  }, [month]);

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const [y, m] = month.split("-").map(Number);
        const start = `${y}-${String(m).padStart(2, "0")}-01`;
        const endDay = new Date(y, m, 0).getDate();
        const end = `${y}-${String(m).padStart(2, "0")}-${String(endDay).padStart(2, "0")}`;
        const report = await getReport({ from: start, to: end, accountId: null });
        if (!active) return;
        const income = Number(BigInt(report.income || "0"));
        setIncomeCents(income);
        // pr?-preenche servi?os sem doc se tudo estiver zerado
        setForm((f) => {
          const allZero = [f.revendaSemDoc,f.revendaComDoc,f.industriaSemDoc,f.industriaComDoc,f.servicosSemDoc,f.servicosComDoc].every(v => centsFromBrlInput(v) === 0);
          if (allZero && income > 0) return { ...f, servicosSemDoc: brlInputFromCents(income) };
          return f;
        });
      } catch {
        if (active) setIncomeCents(null);
      }
    })();
    return () => { active = false; };
  }, [month]);

  const totals = useMemo(() => computeTotals({
    cnpj: form.cnpj, empreendedor: form.empreendedor, periodo: form.periodo, localData: form.localData,
    revendaSemDoc: centsFromBrlInput(form.revendaSemDoc),
    revendaComDoc: centsFromBrlInput(form.revendaComDoc),
    industriaSemDoc: centsFromBrlInput(form.industriaSemDoc),
    industriaComDoc: centsFromBrlInput(form.industriaComDoc),
    servicosSemDoc: centsFromBrlInput(form.servicosSemDoc),
    servicosComDoc: centsFromBrlInput(form.servicosComDoc),
  }), [form]);

  function set<K extends keyof Form>(k: K, v: Form[K]) {
    setForm((f) => ({ ...f, [k]: v }));
  }

  async function handleDownload() {
    setBusy(true); setError(""); setNotice("");
    try {
      saveSaved({ cnpj: form.cnpj, empreendedor: form.empreendedor, localData: form.localData,
        revendaSemDoc: form.revendaSemDoc, revendaComDoc: form.revendaComDoc,
        industriaSemDoc: form.industriaSemDoc, industriaComDoc: form.industriaComDoc,
        servicosSemDoc: form.servicosSemDoc, servicosComDoc: form.servicosComDoc });
      const bytes = await generateMeiReportPdf({
        cnpj: form.cnpj,
        empreendedor: form.empreendedor,
        periodo: form.periodo,
        localData: form.localData,
        revendaSemDoc: centsFromBrlInput(form.revendaSemDoc),
        revendaComDoc: centsFromBrlInput(form.revendaComDoc),
        industriaSemDoc: centsFromBrlInput(form.industriaSemDoc),
        industriaComDoc: centsFromBrlInput(form.industriaComDoc),
        servicosSemDoc: centsFromBrlInput(form.servicosSemDoc),
        servicosComDoc: centsFromBrlInput(form.servicosComDoc),
      });
      const [mm, yyyy] = form.periodo.split("/");
      downloadPdf(bytes, `relatorio-mensal-mei-${yyyy || "ano"}-${mm || "mes"}.pdf`);
      setNotice("PDF gerado.");
    } catch (e) {
      setError(String(e instanceof Error ? e.message : e));
    } finally {
      setBusy(false);
    }
  }

  const field = (id: string, label: string, key: keyof Form, placeholder?: string) => (
    <label htmlFor={id}>
      {label}
      <input id={id} value={form[key]} onChange={(e) => set(key, e.target.value)} placeholder={placeholder} />
    </label>
  );
  const money = (id: string, label: string, key: keyof Form) => (
    <label htmlFor={id}>
      {label}
      <input id={id} inputMode="decimal" value={form[key]} onChange={(e) => set(key, e.target.value)} placeholder="0,00" />
    </label>
  );

  return (
    <section className="card" aria-label="Relat?rio Mensal MEI">
      <p className="eyebrow">ERP Empresa / MEI</p>
      <h2>Relat?rio Mensal das Receitas Brutas</h2>
      <p className="intro">
        Preencha os dados e baixe o PDF no modelo oficial (Receita Bruta Mensal).
        {incomeCents !== null ? ` Receitas (entradas) no m?s selecionado: R$ ${brlInputFromCents(incomeCents)}.` : ""}
      </p>
      {error && <p className="form-error" role="alert">{error}</p>}
      {notice && <p role="status">{notice}</p>}

      <div className="settings-groups">
        <fieldset>
          <legend>Identifica??o</legend>
          <label htmlFor="mei-month">M?s de apura??o</label>
          <input id="mei-month" type="month" value={month} onChange={(e) => setMonth(e.target.value)} />
          {field("mei-cnpj", "CNPJ", "cnpj", "00.000.000/0000-00")}
          {field("mei-nome", "Empreendedor individual", "empreendedor")}
          {field("mei-periodo", "Per?odo de apura??o (no PDF)", "periodo", "MM/AAAA")}
          {field("mei-local", "Local e data", "localData", "Cidade, dia de m?s de ano")}
        </fieldset>

        <fieldset>
          <legend>Revenda de mercadorias (com?rcio)</legend>
          {money("mei-r1", "I - Com dispensa de documento fiscal (R$)", "revendaSemDoc")}
          {money("mei-r2", "II - Com documento fiscal emitido (R$)", "revendaComDoc")}
          <p className="field-help">III - Total com?rcio: R$ {brlInputFromCents(totals.revenda)}</p>
        </fieldset>

        <fieldset>
          <legend>Produtos industrializados (ind?stria)</legend>
          {money("mei-i1", "IV - Com dispensa de documento fiscal (R$)", "industriaSemDoc")}
          {money("mei-i2", "V - Com documento fiscal emitido (R$)", "industriaComDoc")}
          <p className="field-help">VI - Total ind?stria: R$ {brlInputFromCents(totals.industria)}</p>
        </fieldset>

        <fieldset>
          <legend>Presta??o de servi?os</legend>
          {money("mei-s1", "VII - Com dispensa de documento fiscal (R$)", "servicosSemDoc")}
          {money("mei-s2", "VIII - Com documento fiscal emitido (R$)", "servicosComDoc")}
          <p className="field-help">IX - Total servi?os: R$ {brlInputFromCents(totals.servicos)}</p>
        </fieldset>

        <fieldset>
          <legend>Total</legend>
          <p><strong>X - Total geral das receitas brutas no m?s: R$ {brlInputFromCents(totals.total)}</strong></p>
          <div className="storage-gate-actions">
            <button className="action primary" type="button" onClick={() => void handleDownload()} disabled={busy}>
              {busy ? "Gerando PDF..." : "Baixar PDF preenchido"}
            </button>
          </div>
          <p className="field-help">O PDF ? gerado no modelo oficial. Confira os valores antes de assinar/entregar.</p>
        </fieldset>
      </div>
    </section>
  );
}
