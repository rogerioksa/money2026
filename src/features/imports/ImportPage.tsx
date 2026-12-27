import { useEffect, useRef, useState } from "react";
import { useFormatting } from "../../app/SettingsContext";
import type { Account } from "../../domain/catalog";
import { sumMoney } from "../../domain/money";
import { listAccounts } from "../../services/catalog";
import {
  commitStatement,
  previewStatement,
  readImportFile,
  type StatementImportOptions,
  type StatementTransaction,
} from "../../services/imports";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

type ColumnPreset =
  "auto" | "date-desc-amount" | "date-amount-desc" | "desc-date-amount";

const COLUMN_PRESETS: Record<
  ColumnPreset,
  Pick<
    StatementImportOptions,
    "dateColumn" | "descriptionColumn" | "amountColumn"
  >
> = {
  auto: {},
  "date-desc-amount": { dateColumn: 0, descriptionColumn: 1, amountColumn: 2 },
  "date-amount-desc": { dateColumn: 0, descriptionColumn: 2, amountColumn: 1 },
  "desc-date-amount": { dateColumn: 1, descriptionColumn: 0, amountColumn: 2 },
};

/** Importador do Money 2026 legado: QIF / OFX / CSV / texto colado,
 * dedup por (data, valor assinado, descrição) e vínculo automático de categoria
 * pelo histórico da descrição. */
export function ImportPage({ onImported }: { onImported?: () => void }) {
  const { formatMoney, displayDate } = useFormatting();
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [accountId, setAccountId] = useState(0);
  const [loading, setLoading] = useState(true);
  const [catalogAttempt, setCatalogAttempt] = useState(0);
  const [pasted, setPasted] = useState("");
  const [transactions, setTransactions] = useState<StatementTransaction[]>([]);
  const [skipped, setSkipped] = useState(0);
  const [sourceName, setSourceName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");
  const [format, setFormat] = useState("auto");
  const [delimiter, setDelimiter] = useState("");
  const [dateFormat, setDateFormat] = useState("");
  const [decimal, setDecimal] = useState("");
  const [columnOrder, setColumnOrder] = useState<ColumnPreset>("auto");
  const [hasHeader, setHasHeader] = useState("auto");
  const [invertSign, setInvertSign] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);
  const lock = useRef(false);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError("");
    Promise.resolve()
      .then(() => listAccounts())
      .then((list) => {
        if (active) {
          const loaded = list ?? [];
          setAccounts(loaded);
          setAccountId(loaded.find((a) => a.active)?.id ?? 0);
        }
      })
      .catch((e) => {
        if (active) setError(message(e));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [catalogAttempt]);

  async function run(work: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError("");
    try {
      await work();
    } catch (e) {
      setError(message(e));
    } finally {
      lock.current = false;
      setBusy(false);
    }
  }

  function clearSource() {
    setTransactions([]);
    setSkipped(0);
    setSourceName("");
    setPasted("");
    setError("");
    if (fileRef.current) fileRef.current.value = "";
  }

  const accountName = accounts.find((a) => a.id === accountId)?.name ?? "Conta";
  const total = sumMoney(transactions.map((t) => Math.abs(t.amount)));
  const activeAccounts = accounts.filter((a) => a.active);

  function customOptions(): StatementImportOptions | null {
    if (
      format === "auto" &&
      delimiter === "" &&
      dateFormat === "" &&
      decimal === "" &&
      columnOrder === "auto" &&
      hasHeader === "auto" &&
      !invertSign
    ) {
      return null;
    }
    return {
      format,
      delimiter,
      dateFormat,
      decimal,
      ...COLUMN_PRESETS[columnOrder],
      hasHeader: hasHeader === "auto" ? null : hasHeader === "yes",
      invertSign,
    };
  }

  return (
    <section className="import-page" aria-label="Importar extrato">
      <p>
        Importe extratos QIF, OFX/QFX, CSV ou texto colado do banco. Categorias
        já conhecidas são vinculadas automaticamente pelo histórico da
        descrição; ajuste no Extrato se necessário.
      </p>
      {error && (
        <p role="alert" className="form-error">
          {error}
        </p>
      )}
      {status && <p role="status">{status}</p>}
      <fieldset disabled={busy || loading || !!transactions.length}>
        <legend>Arquivo ou texto do extrato</legend>
        <label>
          Conta{" "}
          <select
            name="account_id"
            value={accountId}
            onChange={(e) => setAccountId(Number(e.target.value))}
            required
          >
            <option value={0}>Selecione</option>
            {activeAccounts.map((a) => (
              <option key={a.id} value={a.id}>
                {a.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          Arquivo{" "}
          <input
            ref={fileRef}
            type="file"
            name="file"
            accept=".qif,.ofx,.qfx,.txt,.csv"
            onChange={(e) => {
              setTransactions([]);
              setSkipped(0);
              setError("");
              setStatus("");
              if (e.target.files?.length) setPasted("");
            }}
          />
        </label>
        <button
          className="action primary"
          type="button"
          disabled={busy || !accountId}
          onClick={() =>
            void run(async () => {
              const file = fileRef.current?.files?.[0] ?? null;
              const pastedText = pasted.trim();
              if (!file && !pastedText) {
                setError("Selecione um arquivo ou cole o texto do extrato.");
                return;
              }
              if (!accountId) {
                setError("Selecione a conta de destino.");
                return;
              }
              let content = pastedText.toUpperCase();
              let filename = "extrato-colado.txt";
              // Texto colado tem prioridade sobre arquivo selecionado antes.
              if (file && !pastedText) {
                content = (
                  await readImportFile(file, "utf-8").catch(() =>
                    readImportFile(file, "windows-1252"),
                  )
                ).toUpperCase();
                filename = file.name;
              }
              const options = customOptions();
              const result = options
                ? await previewStatement(content, filename, accountId, options)
                : await previewStatement(content, filename, accountId);
              setTransactions(result.transactions);
              setSkipped(result.skipped);
              setSourceName(file && !pastedText ? file.name : "texto colado");
              setStatus("");
            })
          }
        >
          Pré-visualizar
        </button>
        <label htmlFor="import-paste">Ou cole o extrato aqui</label>
        <textarea
          id="import-paste"
          rows={12}
          data-spellcheck="false"
          value={pasted}
          placeholder={
            "Cole a movimentação do banco aqui, por exemplo:\n22/10/2026 Pix enviado-R$ 49,42 R$ 800,62 Caixa Economica Feder"
          }
          onChange={(e) => {
            setPasted(e.target.value);
            setTransactions([]);
            setSkipped(0);
            setError("");
            setStatus("");
            if (e.target.value.trim() && fileRef.current) {
              fileRef.current.value = "";
            }
          }}
        />
        <p className="muted">
          Formato do texto/CSV (opcional): informe separador, data, colunas e
          sinal quando a detecção automática não reconhecer o extrato. QIF e OFX
          seguem o próprio formato.
        </p>
        <div
          className="form-grid"
          role="group"
          aria-label="Opções de formato do texto"
        >
          <label>
            Formato do arquivo ou texto
            <select value={format} onChange={(e) => setFormat(e.target.value)}>
              <option value="auto">Automático</option>
              <option value="text">Texto colado ou delimitado</option>
              <option value="csv">CSV</option>
              <option value="ofx">OFX/QFX</option>
              <option value="qif">QIF</option>
            </select>
          </label>
          <label>
            Separador de colunas
            <select
              value={delimiter}
              onChange={(e) => setDelimiter(e.target.value)}
            >
              <option value="">Automático</option>
              <option value=";">Ponto e vírgula (;)</option>
              <option value=",">Vírgula (,)</option>
              <option value={"\t"}>Tabulação</option>
              <option value="|">Barra vertical (|)</option>
            </select>
          </label>
          <label>
            Formato da data
            <select
              value={dateFormat}
              onChange={(e) => setDateFormat(e.target.value)}
            >
              <option value="">Automático</option>
              {[
                "DD/MM/AAAA",
                "DD/MM/AA",
                "DD-MM-AAAA",
                "DD.MM.AAAA",
                "MM/DD/AAAA",
                "AAAA-MM-DD",
              ].map((f) => (
                <option key={f} value={f}>
                  {f}
                </option>
              ))}
            </select>
          </label>
          <label>
            Separador decimal
            <select
              value={decimal}
              onChange={(e) => setDecimal(e.target.value)}
            >
              <option value="">Automático</option>
              <option value=",">Vírgula (12,34)</option>
              <option value=".">Ponto (12.34)</option>
            </select>
          </label>
          <label>
            Ordem das colunas
            <select
              value={columnOrder}
              onChange={(e) => setColumnOrder(e.target.value as ColumnPreset)}
            >
              <option value="auto">Automática</option>
              <option value="date-desc-amount">Data; Descrição; Valor</option>
              <option value="date-amount-desc">Data; Valor; Descrição</option>
              <option value="desc-date-amount">Descrição; Data; Valor</option>
            </select>
          </label>
          <label>
            Primeira linha
            <select
              value={hasHeader}
              onChange={(e) => setHasHeader(e.target.value)}
            >
              <option value="auto">Detectar automaticamente</option>
              <option value="yes">É cabeçalho (ignorar)</option>
              <option value="no">É lançamento</option>
            </select>
          </label>
          <label>
            Sinal dos valores
            <select
              value={invertSign ? "invert" : "standard"}
              onChange={(e) => setInvertSign(e.target.value === "invert")}
            >
              <option value="standard">Negativo = débito (padrão)</option>
              <option value="invert">Positivo = débito (inverter)</option>
            </select>
          </label>
        </div>
        <div className="toolbar">
          <button
            className="action"
            type="button"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                try {
                  const text = await navigator.clipboard.readText();
                  if (!text.trim()) {
                    setError("Clipboard vazio.");
                    return;
                  }
                  setPasted(text);
                  setStatus("Texto colado do clipboard.");
                } catch {
                  setError("Não foi possível ler o clipboard neste ambiente.");
                }
              })
            }
          >
            Colar do clipboard
          </button>
          <button
            className="action"
            type="button"
            disabled={busy}
            onClick={clearSource}
          >
            Limpar
          </button>
          {!loading && !activeAccounts.length && (
            <>
              <p>
                Crie ou reative uma conta na tela Contas antes de importar um
                extrato.
              </p>
              <button
                className="action"
                type="button"
                onClick={() => setCatalogAttempt((n) => n + 1)}
              >
                Tentar carregar contas
              </button>
            </>
          )}
        </div>
      </fieldset>
      <div id="preview" className="statement-preview">
        {transactions.length ? (
          <>
            <div className="preview-summary">
              <h2>{transactions.length} lançamento(s) encontrado(s)</h2>
              <div className="preview-meta">
                <span>
                  Total movimentado: <strong>{formatMoney(total)}</strong>
                </span>
                <span>
                  Conta destino: <strong>{accountName}</strong>
                </span>
                <span>
                  Origem: <strong>{sourceName}</strong>
                </span>
              </div>
              <p className="muted">
                Revise os itens abaixo antes de confirmar a importação.
                Descrições já conhecidas recebem categoria automaticamente;
                ajuste no Extrato se necessário.
              </p>
              {skipped > 0 && (
                <p className="muted">
                  {skipped} lançamento(s) já existente(s) foram ignorados.
                </p>
              )}
            </div>
            <div className="table-scroll">
              <table>
                <thead>
                  <tr>
                    <th>Data</th>
                    <th>Descrição</th>
                    <th className="money">Valor</th>
                  </tr>
                </thead>
                <tbody>
                  {transactions.map((t, index) => (
                    <tr key={index}>
                      <td>{displayDate(t.date)}</td>
                      <td>{t.description}</td>
                      <td
                        className={`money ${t.amount < 0 ? "money-negative" : "money-positive"}`}
                      >
                        {formatMoney(t.amount)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <p>
              <button
                id="import-confirm"
                className="action primary"
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    const summary = `Confirmar importação de ${transactions.length} transação(ões) no valor total de ${formatMoney(total)} na conta ${accountName}?\n\nDescrições já conhecidas serão categorizadas automaticamente. Essa ação não pode ser revertida pela interface.`;
                    if (!window.confirm(summary)) return;
                    const result = await commitStatement(
                      accountId,
                      transactions,
                    );
                    setStatus(
                      `Importados: ${result.imported}, ignorados (duplicados): ${result.skipped}`,
                    );
                    clearSource();
                    onImported?.();
                  })
                }
              >
                Confirmar importação
              </button>
            </p>
          </>
        ) : skipped > 0 ? (
          <p className="muted">
            Nenhum lançamento novo encontrado; {skipped} lançamento(s) já
            existente(s) foram ignorados.
          </p>
        ) : null}
      </div>
      {busy && <p role="status">Processando…</p>}
    </section>
  );
}
