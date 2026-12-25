import { useEffect, useMemo, useState, type FormEvent } from "react";
import { useFormatting } from "../../app/SettingsContext";
import { localDate } from "../../domain/transactions";
import {
  getMeiReport,
  listMeiCategories,
  meiActivityLabel,
  saveCompanyProfile,
  saveMeiTransaction,
  setMeiCategoryActivity,
  type MeiActivity,
  type MeiCategory,
  type MeiReportData,
  type MeiTransactionRow,
} from "../../services/mei";
import {
  computeTotals,
  downloadPdf,
  generateMeiReportPdf,
} from "./meiReportPdf";
import { ErpPageHeader, StatusBadge } from "./ErpCommon";

function activityLabelShort(activity: MeiActivity) {
  return activity === "commerce"
    ? "Comércio"
    : activity === "industry"
      ? "Indústria"
      : "Serviços";
}

function localDateText(city: string | null): string {
  const cityName = (city ?? "").trim();
  const formatted = new Intl.DateTimeFormat("pt-BR", {
    day: "numeric",
    month: "long",
    year: "numeric",
  }).format(new Date());
  return cityName ? `${cityName}, ${formatted}` : formatted;
}

export function MeiReportPage() {
  const { formatMoney, displayDate } = useFormatting();
  const today = localDate();
  const [month, setMonth] = useState(today.slice(0, 7));
  const [report, setReport] = useState<MeiReportData | null>(null);
  const [categories, setCategories] = useState<MeiCategory[]>([]);
  const [companyDraft, setCompanyDraft] = useState({
    document: "",
    legalName: "",
    city: "",
  });
  const [busy, setBusy] = useState(true);
  const [downloading, setDownloading] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  async function load(targetMonth: string) {
    setBusy(true);
    setError("");
    try {
      const [data, cats] = await Promise.all([
        getMeiReport(targetMonth),
        listMeiCategories(),
      ]);
      setReport(data);
      setCategories(cats);
      setCompanyDraft({
        document: data.company.document ?? "",
        legalName: data.company.legalName ?? "",
        city: data.company.city ?? "",
      });
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
      setReport(null);
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    void load(month);
  }, [month]);

  const totals = useMemo(
    () =>
      report
        ? computeTotals({
            cnpj: "",
            empreendedor: "",
            periodo: "",
            localData: "",
            revendaSemDoc: report.totals.revendaSemDoc,
            revendaComDoc: report.totals.revendaComDoc,
            industriaSemDoc: report.totals.industriaSemDoc,
            industriaComDoc: report.totals.industriaComDoc,
            servicosSemDoc: report.totals.servicosSemDoc,
            servicosComDoc: report.totals.servicosComDoc,
          })
        : null,
    [report],
  );

  async function handleSaveCompany(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await saveCompanyProfile({
        document: companyDraft.document,
        legalName: companyDraft.legalName,
        city: companyDraft.city,
      });
      const cats = await listMeiCategories();
      const data = await getMeiReport(month);
      setCategories(cats);
      setReport(data);
      setNotice("Dados da empresa salvos.");
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  async function handleCategoryActivity(categoryId: number, value: string) {
    setError("");
    setNotice("");
    setBusy(true);
    try {
      const cats = await setMeiCategoryActivity(
        categoryId,
        value === "" ? null : (value as MeiActivity),
      );
      setCategories(cats);
      const data = await getMeiReport(month);
      setReport(data);
      setNotice("Atividade da categoria atualizada.");
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  async function handleTransactionUpdate(
    tx: MeiTransactionRow,
    changes: { activity?: MeiActivity; docIssued?: boolean },
  ) {
    const activity =
      changes.activity ??
      tx.activityOverride ??
      tx.categoryActivity ??
      tx.resolvedActivity;
    const docIssued = changes.docIssued ?? tx.docIssued;
    setError("");
    setNotice("");
    setBusy(true);
    try {
      const data = await saveMeiTransaction({
        transactionId: tx.transactionId,
        activity,
        docIssued,
      });
      setReport(data);
      setNotice("Classificação da receita atualizada.");
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  async function handleDownload() {
    if (!report || !totals) return;
    setError("");
    setNotice("");
    const cnpj = companyDraft.document.trim();
    if (!cnpj) {
      setError("Informe o CNPJ/CPF em Dados da empresa antes de gerar o PDF.");
      return;
    }
    setDownloading(true);
    try {
      const bytes = await generateMeiReportPdf({
        cnpj,
        empreendedor: (
          companyDraft.legalName.trim() ||
          report.company.name ||
          ""
        ).trim(),
        periodo: report.periodLabel,
        localData: localDateText(companyDraft.city),
        revendaSemDoc: report.totals.revendaSemDoc,
        revendaComDoc: report.totals.revendaComDoc,
        industriaSemDoc: report.totals.industriaSemDoc,
        industriaComDoc: report.totals.industriaComDoc,
        servicosSemDoc: report.totals.servicosSemDoc,
        servicosComDoc: report.totals.servicosComDoc,
      });
      downloadPdf(bytes, `relatorio-mensal-mei-${month}.pdf`);
      setNotice("PDF gerado com os dados do sistema.");
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setDownloading(false);
    }
  }

  return (
    <section className="card" aria-label="Relatório Mensal MEI">
      <ErpPageHeader
        title="Relatório Mensal das Receitas Brutas (MEI)"
        description="Preenchido automaticamente com os dados da empresa e as receitas do mês (transações efetivadas de receita)."
      />
      {error && (
        <p role="alert" className="form-error">
          {error}
        </p>
      )}
      {notice && (
        <p role="status" className="success-message">
          {notice}
        </p>
      )}

      <div className="storage-gate-actions">
        <label htmlFor="mei-month">Mês de apuração</label>
        <input
          id="mei-month"
          type="month"
          value={month}
          onChange={(e) => setMonth(e.target.value)}
        />
      </div>

      <div className="settings-groups">
        <fieldset>
          <legend>Dados da empresa (MEI)</legend>
          <form className="storage-gate-actions" onSubmit={handleSaveCompany}>
            <label htmlFor="mei-company-document">CNPJ/CPF</label>
            <input
              id="mei-company-document"
              value={companyDraft.document}
              onChange={(e) =>
                setCompanyDraft({ ...companyDraft, document: e.target.value })
              }
              placeholder="00.000.000/0000-00"
              maxLength={40}
              autoComplete="off"
            />
            <label htmlFor="mei-company-name">Empreendedor individual</label>
            <input
              id="mei-company-name"
              value={companyDraft.legalName}
              onChange={(e) =>
                setCompanyDraft({ ...companyDraft, legalName: e.target.value })
              }
              placeholder="Nome do empreendedor"
              maxLength={120}
              autoComplete="off"
            />
            <label htmlFor="mei-company-city">Cidade/UF (Local)</label>
            <input
              id="mei-company-city"
              value={companyDraft.city}
              onChange={(e) =>
                setCompanyDraft({ ...companyDraft, city: e.target.value })
              }
              placeholder="Ex.: São Paulo/SP"
              maxLength={120}
              autoComplete="off"
            />
            <button className="action" type="submit" disabled={busy}>
              {busy ? "Salvando..." : "Salvar dados da empresa"}
            </button>
          </form>
          <p className="field-help">
            Estes dados ficam salvos no perfil Empresa e são usados no cabeçalho
            e na assinatura do PDF.
          </p>
        </fieldset>

        {report && totals && (
          <fieldset>
            <legend>Prévia do relatório ({report.periodLabel})</legend>
            <div className="table-scroll">
              <table>
                <caption className="sr-only">
                  Valores calculados do relatório MEI
                </caption>
                <thead>
                  <tr>
                    <th>Linha</th>
                    <th className="money">Valor</th>
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <td>I - Revenda de mercadorias sem documento fiscal</td>
                    <td className="money">
                      {formatMoney(report.totals.revendaSemDoc)}
                    </td>
                  </tr>
                  <tr>
                    <td>II - Revenda de mercadorias com documento fiscal</td>
                    <td className="money">
                      {formatMoney(report.totals.revendaComDoc)}
                    </td>
                  </tr>
                  <tr>
                    <th scope="row">III - Total comércio (I + II)</th>
                    <td className="money">{formatMoney(totals.revenda)}</td>
                  </tr>
                  <tr>
                    <td>IV - Produtos industrializados sem documento fiscal</td>
                    <td className="money">
                      {formatMoney(report.totals.industriaSemDoc)}
                    </td>
                  </tr>
                  <tr>
                    <td>V - Produtos industrializados com documento fiscal</td>
                    <td className="money">
                      {formatMoney(report.totals.industriaComDoc)}
                    </td>
                  </tr>
                  <tr>
                    <th scope="row">VI - Total indústria (IV + V)</th>
                    <td className="money">{formatMoney(totals.industria)}</td>
                  </tr>
                  <tr>
                    <td>VII - Prestação de serviços sem documento fiscal</td>
                    <td className="money">
                      {formatMoney(report.totals.servicosSemDoc)}
                    </td>
                  </tr>
                  <tr>
                    <td>VIII - Prestação de serviços com documento fiscal</td>
                    <td className="money">
                      {formatMoney(report.totals.servicosComDoc)}
                    </td>
                  </tr>
                  <tr>
                    <th scope="row">IX - Total serviços (VII + VIII)</th>
                    <td className="money">{formatMoney(totals.servicos)}</td>
                  </tr>
                  <tr>
                    <th scope="row">
                      X - Total geral das receitas brutas no mês
                    </th>
                    <td className="money">{formatMoney(totals.total)}</td>
                  </tr>
                </tbody>
              </table>
            </div>
            <p className="field-help">
              Local e data no PDF: {localDateText(companyDraft.city)}.
            </p>
            {report.unclassifiedCount > 0 && (
              <p role="status">
                {report.unclassifiedCount} receita(s) sem atividade definida:
                por padrão entram como prestação de serviços sem documento
                fiscal. Classifique abaixo ou na categoria para maior precisão.
              </p>
            )}
          </fieldset>
        )}

        {report && (
          <fieldset>
            <legend>Receitas do mês ({report.transactions.length})</legend>
            {report.transactions.length === 0 ? (
              <p className="field-help">
                Nenhuma receita efetivada neste mês no perfil Empresa.
              </p>
            ) : (
              <div className="table-scroll">
                <table>
                  <caption className="sr-only">
                    Receitas do mês e classificação MEI
                  </caption>
                  <thead>
                    <tr>
                      <th>Data</th>
                      <th>Descrição</th>
                      <th>Categoria</th>
                      <th className="money">Valor</th>
                      <th>Atividade</th>
                      <th>Documento fiscal emitido</th>
                    </tr>
                  </thead>
                  <tbody>
                    {report.transactions.map((tx) => (
                      <tr key={tx.transactionId}>
                        <td>{displayDate(tx.date)}</td>
                        <th scope="row">{tx.description}</th>
                        <td>{tx.categoryName || "—"}</td>
                        <td className="money">{formatMoney(tx.amount)}</td>
                        <td>
                          <select
                            aria-label={`Atividade MEI: ${tx.description}`}
                            title={meiActivityLabel(
                              tx.activityOverride ??
                                tx.categoryActivity ??
                                tx.resolvedActivity,
                            )}
                            disabled={busy}
                            value={
                              tx.activityOverride ??
                              tx.categoryActivity ??
                              tx.resolvedActivity
                            }
                            onChange={(e) =>
                              void handleTransactionUpdate(tx, {
                                activity: e.target.value as MeiActivity,
                              })
                            }
                          >
                            <option value="commerce">Comércio</option>
                            <option value="industry">Indústria</option>
                            <option value="services">Serviços</option>
                          </select>
                          {tx.activityOverride ? (
                            <StatusBadge
                              status="paid"
                              label="Definida na receita"
                            />
                          ) : tx.categoryActivity ? (
                            <StatusBadge status="issued" label="Da categoria" />
                          ) : (
                            <StatusBadge
                              status="pending"
                              label="Padrão: serviços"
                            />
                          )}
                        </td>
                        <td>
                          <input
                            type="checkbox"
                            aria-label={`Documento fiscal emitido: ${tx.description}`}
                            disabled={busy}
                            checked={tx.docIssued}
                            onChange={(e) =>
                              void handleTransactionUpdate(tx, {
                                docIssued: e.target.checked,
                              })
                            }
                          />
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </fieldset>
        )}

        <fieldset>
          <legend>Atividade padrão por categoria de receita</legend>
          {categories.length === 0 ? (
            <p className="field-help">
              Nenhuma categoria de receita cadastrada no perfil Empresa.
            </p>
          ) : (
            <div className="table-scroll">
              <table>
                <caption className="sr-only">
                  Atividade MEI por categoria
                </caption>
                <thead>
                  <tr>
                    <th>Categoria</th>
                    <th>Atividade padrão</th>
                  </tr>
                </thead>
                <tbody>
                  {categories.map((cat) => (
                    <tr key={cat.id}>
                      <th scope="row">{cat.name}</th>
                      <td>
                        <select
                          aria-label={`Atividade da categoria ${cat.name}`}
                          disabled={busy}
                          value={cat.activity ?? ""}
                          onChange={(e) =>
                            void handleCategoryActivity(cat.id, e.target.value)
                          }
                        >
                          <option value="">Sem classificação</option>
                          <option value="commerce">Comércio</option>
                          <option value="industry">Indústria</option>
                          <option value="services">Serviços</option>
                        </select>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          <p className="field-help">
            A atividade da categoria vale para todas as receitas daquela
            categoria. A atividade definida em uma receita específica tem
            prioridade.
          </p>
        </fieldset>

        <fieldset>
          <legend>Gerar PDF</legend>
          <div className="storage-gate-actions">
            <button
              className="action primary"
              type="button"
              onClick={() => void handleDownload()}
              disabled={busy || downloading || !report}
            >
              {downloading ? "Gerando PDF..." : "Baixar PDF preenchido"}
            </button>
          </div>
          <p className="field-help">
            O PDF é gerado no modelo oficial da Receita Federal com os valores
            calculados acima (atividades: {activityLabelShort("commerce")},{" "}
            {activityLabelShort("industry")}, {activityLabelShort("services")}).
          </p>
        </fieldset>
      </div>
    </section>
  );
}
