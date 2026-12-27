import { useEffect, useRef, useState } from "react";
import { useFormatting } from "../../app/SettingsContext";
import type { Account } from "../../domain/catalog";
import { sumMoney } from "../../domain/money";
import { listAccounts } from "../../services/catalog";
import {
  commitStatement,
  previewStatement,
  readImportFile,
  type StatementTransaction,
} from "../../services/imports";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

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
              const result = await previewStatement(
                content,
                filename,
                accountId,
              );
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
