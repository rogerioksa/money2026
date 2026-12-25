import { useEffect, useState, type FormEvent } from "react";
import { Editor } from "../../components/Editor";
import { useFormatting } from "../../app/SettingsContext";
import {
  deleteErpNfe,
  listErpNfe,
  listErpPartners,
  listErpSales,
  saveErpNfe,
  setErpNfeStatus,
  statusLabel,
  type ErpNfe,
  type ErpNfeInput,
  type ErpPartner,
  type ErpSale,
  type NfeStatus,
} from "../../services/erp";
import { ConfirmDelete, ErpPageHeader, StatusBadge } from "./ErpCommon";

function NfeForm({
  nfe,
  sales,
  partners,
  busy,
  currencyLabel,
  decimal,
  parseMoney,
  moneyInput,
  onSave,
}: {
  nfe: ErpNfe | null;
  sales: ErpSale[];
  partners: ErpPartner[];
  busy: boolean;
  currencyLabel: string;
  decimal: string;
  parseMoney: (value: string) => number;
  moneyInput: (value: number) => string;
  onSave: (input: ErpNfeInput) => Promise<void>;
}) {
  const [saleId, setSaleId] = useState(nfe?.saleId ? String(nfe.saleId) : "");
  const [partnerId, setPartnerId] = useState(
    nfe?.partnerId ? String(nfe.partnerId) : "",
  );
  const [number, setNumber] = useState(nfe?.number ?? "");
  const [series, setSeries] = useState(nfe?.series ?? "");
  const [accessKey, setAccessKey] = useState(nfe?.accessKey ?? "");
  const [status, setStatus] = useState<NfeStatus>(nfe?.status ?? "draft");
  const [amount, setAmount] = useState(moneyInput(nfe?.amount ?? 0));
  const [issuedAt, setIssuedAt] = useState(nfe?.issuedAt ?? "");
  const [notes, setNotes] = useState(nfe?.notes ?? "");
  const [error, setError] = useState("");

  function onSaleChange(value: string) {
    setSaleId(value);
    const sale = sales.find((s) => String(s.id) === value);
    if (sale) {
      if (Number(amount.replace(/\./g, "").replace(",", ".")) === 0) {
        setAmount(moneyInput(sale.total));
      }
    }
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    setError("");
    try {
      await onSave({
        id: nfe?.id ?? null,
        saleId: saleId ? Number(saleId) : null,
        partnerId: partnerId ? Number(partnerId) : null,
        number: number.trim(),
        series: series.trim(),
        accessKey: accessKey.trim() || null,
        status,
        amount: parseMoney(amount),
        issuedAt: issuedAt || null,
        notes: notes.trim() || null,
      });
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    }
  }

  return (
    <form onSubmit={submit}>
      {error && (
        <p role="alert" className="form-error">
          {error}
        </p>
      )}
      <fieldset disabled={busy}>
        <label htmlFor="erp-nfe-sale">Venda vinculada</label>
        <select
          id="erp-nfe-sale"
          value={saleId}
          onChange={(e) => onSaleChange(e.target.value)}
        >
          <option value="">Sem vínculo</option>
          {sales.map((s) => (
            <option key={s.id} value={s.id}>
              {s.description} — {s.date}
            </option>
          ))}
        </select>
        <label htmlFor="erp-nfe-partner">Cliente/Fornecedor (emitente)</label>
        <select
          id="erp-nfe-partner"
          value={partnerId}
          onChange={(e) => setPartnerId(e.target.value)}
        >
          <option value="">Sem vínculo</option>
          {partners.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
              {p.active ? "" : " (arquivado)"}
            </option>
          ))}
        </select>
        <label htmlFor="erp-nfe-number">Número</label>
        <input
          id="erp-nfe-number"
          maxLength={30}
          value={number}
          onChange={(e) => setNumber(e.target.value)}
          autoFocus
          autoComplete="off"
        />
        <label htmlFor="erp-nfe-series">Série</label>
        <input
          id="erp-nfe-series"
          maxLength={10}
          value={series}
          onChange={(e) => setSeries(e.target.value)}
        />
        <label htmlFor="erp-nfe-key">Chave de acesso</label>
        <input
          id="erp-nfe-key"
          maxLength={44}
          inputMode="numeric"
          value={accessKey}
          onChange={(e) => setAccessKey(e.target.value)}
          placeholder="Opcional (44 dígitos)"
        />
        <label htmlFor="erp-nfe-amount">Valor ({currencyLabel})</label>
        <input
          id="erp-nfe-amount"
          inputMode="decimal"
          required
          value={amount}
          onChange={(e) => setAmount(e.target.value)}
        />
        <label htmlFor="erp-nfe-issued">Data de emissão</label>
        <input
          id="erp-nfe-issued"
          type="date"
          value={issuedAt}
          onChange={(e) => setIssuedAt(e.target.value)}
        />
        <label htmlFor="erp-nfe-status">Situação</label>
        <select
          id="erp-nfe-status"
          value={status}
          onChange={(e) => setStatus(e.target.value as NfeStatus)}
        >
          <option value="draft">Rascunho</option>
          <option value="issued">Emitida</option>
          <option value="cancelled">Cancelada</option>
        </select>
        <label htmlFor="erp-nfe-notes">Observações</label>
        <textarea
          id="erp-nfe-notes"
          rows={2}
          maxLength={500}
          value={notes}
          onChange={(e) => setNotes(e.target.value)}
        />
        <p className="field-help">
          Use {decimal} como separador decimal. A chave de acesso tem 44 dígitos
          e pode vir do XML importado ou da NF-e emitida. O controle é local
          (não emite NF-e automaticamente).
        </p>
        <button className="action primary" type="submit">
          {busy ? "Salvando..." : "Salvar NF-e"}
        </button>
      </fieldset>
    </form>
  );
}

export function ErpNfePage() {
  const {
    formatMoney,
    displayDate,
    currencyLabel,
    decimal,
    parseMoney,
    moneyInput,
  } = useFormatting();
  const [items, setItems] = useState<ErpNfe[] | null>(null);
  const [sales, setSales] = useState<ErpSale[]>([]);
  const [partners, setPartners] = useState<ErpPartner[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [editing, setEditing] = useState<ErpNfe | null | undefined>(undefined);
  const [deleting, setDeleting] = useState<ErpNfe | null>(null);

  async function reload() {
    setBusy(true);
    setError("");
    try {
      const [nfeRows, saleRows, partnerRows] = await Promise.all([
        listErpNfe(),
        listErpSales(),
        listErpPartners(),
      ]);
      setItems(nfeRows);
      setSales(saleRows);
      setPartners(partnerRows);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    void reload();
  }, []);

  async function mutate(
    operation: () => Promise<ErpNfe[]>,
    message: string,
  ): Promise<boolean> {
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const rows = await operation();
      setItems(rows);
      setNotice(message);
      return true;
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function save(input: ErpNfeInput) {
    if (await mutate(() => saveErpNfe(input), "NF-e salva."))
      setEditing(undefined);
  }

  const rows = items ?? [];
  const totalIssued = rows
    .filter((n) => n.status === "issued")
    .reduce((sum, n) => sum + n.amount, 0);

  return (
    <section aria-label="Notas fiscais (NF-e)">
      <ErpPageHeader
        title="Notas fiscais (NF-e)"
        description="Controle local de NF-e recebidas (XML) e emitidas, com chave de acesso e emitente (integração de emissão não habilitada)."
        action={
          <button
            className="action primary"
            disabled={busy || !items}
            onClick={() => {
              setError("");
              setNotice("");
              setEditing(null);
            }}
          >
            Nova NF-e
          </button>
        }
      />
      <div className="list-tools">
        <button
          className="action"
          disabled={busy}
          onClick={() => void reload()}
        >
          Atualizar
        </button>
      </div>
      {notice && (
        <p role="status" className="success-message">
          {notice}
        </p>
      )}
      {error && editing === undefined && deleting === null && (
        <p role="alert" className="form-error">
          {error}
        </p>
      )}
      {busy && !items && <p role="status">Carregando...</p>}
      {items && (
        <>
          <div className="balance-summary">
            <span>
              Total emitido: <strong>{formatMoney(totalIssued)}</strong>
            </span>
          </div>
          <div className="table-scroll">
            <table>
              <caption className="sr-only">Notas fiscais cadastradas</caption>
              <thead>
                <tr>
                  <th>Número</th>
                  <th>Série</th>
                  <th>Cliente/Fornecedor</th>
                  <th>Chave de acesso</th>
                  <th>Venda</th>
                  <th className="money">Valor</th>
                  <th>Emissão</th>
                  <th>Situação</th>
                  <th>Ações</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((n) => (
                  <tr key={n.id}>
                    <th scope="row">{n.number || "—"}</th>
                    <td>{n.series || "—"}</td>
                    <td>{n.partnerName || "—"}</td>
                    <td className="access-key">{n.accessKey || "—"}</td>
                    <td>{n.saleDescription || "—"}</td>
                    <td className="money">{formatMoney(n.amount)}</td>
                    <td>{n.issuedAt ? displayDate(n.issuedAt) : "—"}</td>
                    <td>
                      <StatusBadge
                        status={n.status}
                        label={statusLabel(n.status)}
                      />
                    </td>
                    <td className="row-actions">
                      <button
                        className="text-action"
                        disabled={busy}
                        aria-label={`Editar NF-e ${n.number || n.id}`}
                        onClick={() => {
                          setError("");
                          setNotice("");
                          setEditing(n);
                        }}
                      >
                        Editar
                      </button>
                      {n.status === "draft" && (
                        <button
                          className="text-action"
                          disabled={busy}
                          aria-label={`Emitir NF-e ${n.number || n.id}`}
                          onClick={() =>
                            void mutate(
                              () => setErpNfeStatus(n.id, "issued"),
                              "NF-e marcada como emitida.",
                            )
                          }
                        >
                          Emitir
                        </button>
                      )}
                      {n.status !== "cancelled" && (
                        <button
                          className="text-action"
                          disabled={busy}
                          aria-label={`Cancelar NF-e ${n.number || n.id}`}
                          onClick={() =>
                            void mutate(
                              () => setErpNfeStatus(n.id, "cancelled"),
                              "NF-e cancelada.",
                            )
                          }
                        >
                          Cancelar
                        </button>
                      )}
                      <button
                        className="text-action"
                        disabled={busy}
                        aria-label={`Excluir NF-e ${n.number || n.id}`}
                        onClick={() => {
                          setError("");
                          setNotice("");
                          setDeleting(n);
                        }}
                      >
                        Excluir
                      </button>
                    </td>
                  </tr>
                ))}
                {rows.length === 0 && (
                  <tr>
                    <td colSpan={9} className="empty-row">
                      Nenhuma NF-e cadastrada.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </>
      )}
      {editing !== undefined && (
        <Editor
          modal={false}
          title={editing ? "Editar NF-e" : "Nova NF-e"}
          busy={busy}
          error={error}
          onClose={() => {
            setEditing(undefined);
            setError("");
          }}
        >
          <NfeForm
            nfe={editing}
            sales={sales}
            partners={partners}
            busy={busy}
            currencyLabel={currencyLabel}
            decimal={decimal}
            parseMoney={parseMoney}
            moneyInput={moneyInput}
            onSave={save}
          />
        </Editor>
      )}
      {deleting && (
        <ConfirmDelete
          title="Excluir NF-e"
          message={`Excluir a NF-e ${deleting.number || deleting.id}?`}
          busy={busy}
          error={error}
          onCancel={() => {
            setDeleting(null);
            setError("");
          }}
          onConfirm={() =>
            void mutate(() => deleteErpNfe(deleting.id), "NF-e excluída.").then(
              (ok) => {
                if (ok) setDeleting(null);
              },
            )
          }
        />
      )}
    </section>
  );
}
