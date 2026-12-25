import { useEffect, useState, type FormEvent } from "react";
import { Editor } from "../../components/Editor";
import { useFormatting } from "../../app/SettingsContext";
import { localDate } from "../../domain/transactions";
import {
  deleteErpBilling,
  listErpBillings,
  listErpPartners,
  listErpSales,
  saveErpBilling,
  setErpBillingStatus,
  statusLabel,
  type BillingStatus,
  type ErpBilling,
  type ErpBillingInput,
  type ErpPartner,
  type ErpSale,
} from "../../services/erp";
import { ConfirmDelete, ErpPageHeader, StatusBadge } from "./ErpCommon";

function BillingForm({
  billing,
  partners,
  sales,
  busy,
  currencyLabel,
  decimal,
  parseMoney,
  moneyInput,
  onSave,
}: {
  billing: ErpBilling | null;
  partners: ErpPartner[];
  sales: ErpSale[];
  busy: boolean;
  currencyLabel: string;
  decimal: string;
  parseMoney: (value: string) => number;
  moneyInput: (value: number) => string;
  onSave: (input: ErpBillingInput) => Promise<void>;
}) {
  const [partnerId, setPartnerId] = useState(
    billing?.partnerId ? String(billing.partnerId) : "",
  );
  const [saleId, setSaleId] = useState(
    billing?.saleId ? String(billing.saleId) : "",
  );
  const [description, setDescription] = useState(billing?.description ?? "");
  const [amount, setAmount] = useState(moneyInput(billing?.amount ?? 0));
  const [dueDate, setDueDate] = useState(billing?.dueDate ?? localDate());
  const [status, setStatus] = useState<BillingStatus>(
    billing?.status ?? "pending",
  );
  const [notes, setNotes] = useState(billing?.notes ?? "");
  const [error, setError] = useState("");

  function onSaleChange(value: string) {
    setSaleId(value);
    const sale = sales.find((s) => String(s.id) === value);
    if (sale) {
      if (!description.trim()) setDescription(`Cobrança: ${sale.description}`);
      if (sale.partnerId && !partnerId) setPartnerId(String(sale.partnerId));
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
        id: billing?.id ?? null,
        partnerId: partnerId ? Number(partnerId) : null,
        saleId: saleId ? Number(saleId) : null,
        description: description.trim(),
        amount: parseMoney(amount),
        dueDate,
        status,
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
        <label htmlFor="erp-billing-sale">Venda vinculada</label>
        <select
          id="erp-billing-sale"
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
        <label htmlFor="erp-billing-partner">Cliente</label>
        <select
          id="erp-billing-partner"
          value={partnerId}
          onChange={(e) => setPartnerId(e.target.value)}
        >
          <option value="">Sem vínculo</option>
          {partners
            .filter((p) => p.active)
            .map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
        </select>
        <label htmlFor="erp-billing-description">Descrição</label>
        <input
          id="erp-billing-description"
          required
          maxLength={200}
          value={description}
          onChange={(e) => setDescription(e.target.value)}
          autoFocus
          autoComplete="off"
        />
        <label htmlFor="erp-billing-amount">Valor ({currencyLabel})</label>
        <input
          id="erp-billing-amount"
          inputMode="decimal"
          required
          value={amount}
          onChange={(e) => setAmount(e.target.value)}
        />
        <label htmlFor="erp-billing-due">Vencimento</label>
        <input
          id="erp-billing-due"
          type="date"
          required
          value={dueDate}
          onChange={(e) => setDueDate(e.target.value)}
        />
        <label htmlFor="erp-billing-status">Situação</label>
        <select
          id="erp-billing-status"
          value={status}
          onChange={(e) => setStatus(e.target.value as BillingStatus)}
        >
          <option value="pending">Pendente</option>
          <option value="paid">Pago</option>
          <option value="cancelled">Cancelado</option>
        </select>
        <label htmlFor="erp-billing-notes">Observações</label>
        <textarea
          id="erp-billing-notes"
          rows={2}
          maxLength={500}
          value={notes}
          onChange={(e) => setNotes(e.target.value)}
        />
        <p className="field-help">Use {decimal} como separador decimal.</p>
        <button className="action primary" type="submit">
          {busy ? "Salvando..." : "Salvar cobrança"}
        </button>
      </fieldset>
    </form>
  );
}

export function ErpBillingsPage() {
  const {
    formatMoney,
    displayDate,
    currencyLabel,
    decimal,
    parseMoney,
    moneyInput,
  } = useFormatting();
  const [items, setItems] = useState<ErpBilling[] | null>(null);
  const [partners, setPartners] = useState<ErpPartner[]>([]);
  const [sales, setSales] = useState<ErpSale[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [editing, setEditing] = useState<ErpBilling | null | undefined>(
    undefined,
  );
  const [deleting, setDeleting] = useState<ErpBilling | null>(null);

  async function reload() {
    setBusy(true);
    setError("");
    try {
      const [billingRows, partnerRows, saleRows] = await Promise.all([
        listErpBillings(),
        listErpPartners(),
        listErpSales(),
      ]);
      setItems(billingRows);
      setPartners(partnerRows);
      setSales(saleRows);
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
    operation: () => Promise<ErpBilling[]>,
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

  async function save(input: ErpBillingInput) {
    if (await mutate(() => saveErpBilling(input), "Cobrança salva."))
      setEditing(undefined);
  }

  const rows = items ?? [];
  const pendingTotal = rows
    .filter((b) => b.status === "pending")
    .reduce((sum, b) => sum + b.amount, 0);
  const paidTotal = rows
    .filter((b) => b.status === "paid")
    .reduce((sum, b) => sum + b.amount, 0);

  return (
    <section aria-label="Cobranças">
      <ErpPageHeader
        title="Cobranças"
        description="Controle local de cobranças e recebimentos (integração de cobrança automática não habilitada)."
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
            Nova cobrança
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
              Pendente: <strong>{formatMoney(pendingTotal)}</strong> · Recebido:{" "}
              <strong>{formatMoney(paidTotal)}</strong>
            </span>
          </div>
          <div className="table-scroll">
            <table>
              <caption className="sr-only">Cobranças cadastradas</caption>
              <thead>
                <tr>
                  <th>Vencimento</th>
                  <th>Cliente</th>
                  <th>Descrição</th>
                  <th>Venda</th>
                  <th className="money">Valor</th>
                  <th>Situação</th>
                  <th>Ações</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((b) => (
                  <tr key={b.id}>
                    <td>{displayDate(b.dueDate)}</td>
                    <td>{b.partnerName || "—"}</td>
                    <th scope="row">{b.description}</th>
                    <td>{b.saleDescription || "—"}</td>
                    <td className="money">{formatMoney(b.amount)}</td>
                    <td>
                      <StatusBadge
                        status={b.status}
                        label={statusLabel(b.status)}
                      />
                    </td>
                    <td className="row-actions">
                      <button
                        className="text-action"
                        disabled={busy}
                        aria-label={`Editar ${b.description}`}
                        onClick={() => {
                          setError("");
                          setNotice("");
                          setEditing(b);
                        }}
                      >
                        Editar
                      </button>
                      {b.status === "pending" && (
                        <button
                          className="text-action"
                          disabled={busy}
                          aria-label={`Marcar como paga: ${b.description}`}
                          onClick={() =>
                            void mutate(
                              () => setErpBillingStatus(b.id, "paid"),
                              "Cobrança marcada como paga.",
                            )
                          }
                        >
                          Marcar paga
                        </button>
                      )}
                      {b.status !== "pending" && (
                        <button
                          className="text-action"
                          disabled={busy}
                          aria-label={`Reabrir ${b.description}`}
                          onClick={() =>
                            void mutate(
                              () => setErpBillingStatus(b.id, "pending"),
                              "Cobrança reaberta.",
                            )
                          }
                        >
                          Reabrir
                        </button>
                      )}
                      {b.status !== "cancelled" && (
                        <button
                          className="text-action"
                          disabled={busy}
                          aria-label={`Cancelar ${b.description}`}
                          onClick={() =>
                            void mutate(
                              () => setErpBillingStatus(b.id, "cancelled"),
                              "Cobrança cancelada.",
                            )
                          }
                        >
                          Cancelar
                        </button>
                      )}
                      <button
                        className="text-action"
                        disabled={busy}
                        aria-label={`Excluir ${b.description}`}
                        onClick={() => {
                          setError("");
                          setNotice("");
                          setDeleting(b);
                        }}
                      >
                        Excluir
                      </button>
                    </td>
                  </tr>
                ))}
                {rows.length === 0 && (
                  <tr>
                    <td colSpan={7} className="empty-row">
                      Nenhuma cobrança cadastrada.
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
          title={editing ? "Editar cobrança" : "Nova cobrança"}
          busy={busy}
          error={error}
          onClose={() => {
            setEditing(undefined);
            setError("");
          }}
        >
          <BillingForm
            billing={editing}
            partners={partners}
            sales={sales}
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
          title="Excluir cobrança"
          message={`Excluir "${deleting.description}"?`}
          busy={busy}
          error={error}
          onCancel={() => {
            setDeleting(null);
            setError("");
          }}
          onConfirm={() =>
            void mutate(
              () => deleteErpBilling(deleting.id),
              "Cobrança excluída.",
            ).then((ok) => {
              if (ok) setDeleting(null);
            })
          }
        />
      )}
    </section>
  );
}
