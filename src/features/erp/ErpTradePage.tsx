import { useEffect, useMemo, useState, type FormEvent } from "react";
import { Editor } from "../../components/Editor";
import { useFormatting } from "../../app/SettingsContext";
import { localDate } from "../../domain/transactions";
import {
  deleteErpPurchase,
  deleteErpSale,
  listErpPartners,
  listErpProducts,
  listErpPurchases,
  listErpSales,
  saveErpPurchase,
  saveErpSale,
  setErpPurchaseStatus,
  setErpSaleStatus,
  statusLabel,
  type ErpPartner,
  type ErpProduct,
  type ErpStatus,
} from "../../services/erp";
import { ConfirmDelete, ErpPageHeader, StatusBadge } from "./ErpCommon";

type TradeItem = {
  id: number;
  partnerId: number | null;
  partnerName: string | null;
  productId: number | null;
  productName: string | null;
  description: string;
  quantity: number;
  unitPrice: number;
  total: number;
  date: string;
  status: ErpStatus;
  notes: string | null;
};
type TradeInput = {
  id: number | null;
  partnerId: number | null;
  productId: number | null;
  description: string;
  quantity: number;
  unitPrice: number;
  date: string;
  status: ErpStatus;
  notes: string | null;
};

function TradeForm({
  kind,
  item,
  partners,
  products,
  busy,
  currencyLabel,
  decimal,
  parseMoney,
  moneyInput,
  onSave,
}: {
  kind: "sale" | "purchase";
  item: TradeItem | null;
  partners: ErpPartner[];
  products: ErpProduct[];
  busy: boolean;
  currencyLabel: string;
  decimal: string;
  parseMoney: (value: string) => number;
  moneyInput: (value: number) => string;
  onSave: (input: TradeInput) => Promise<void>;
}) {
  const [partnerId, setPartnerId] = useState(
    item?.partnerId ? String(item.partnerId) : "",
  );
  const [productId, setProductId] = useState(
    item?.productId ? String(item.productId) : "",
  );
  const [description, setDescription] = useState(item?.description ?? "");
  const [quantity, setQuantity] = useState(String(item?.quantity ?? 1));
  const [unitPrice, setUnitPrice] = useState(moneyInput(item?.unitPrice ?? 0));
  const [date, setDate] = useState(item?.date ?? localDate());
  const [status, setStatus] = useState<ErpStatus>(item?.status ?? "open");
  const [notes, setNotes] = useState(item?.notes ?? "");
  const [error, setError] = useState("");

  const eligiblePartners = useMemo(
    () =>
      partners.filter(
        (p) =>
          p.active &&
          (kind === "sale" ? p.kind !== "supplier" : p.kind !== "customer"),
      ),
    [partners, kind],
  );
  const eligibleProducts = useMemo(
    () => products.filter((p) => p.active),
    [products],
  );

  function onProductChange(value: string) {
    setProductId(value);
    const product = products.find((p) => String(p.id) === value);
    if (!product) return;
    if (!description.trim()) setDescription(product.name);
    const current = Number(unitPrice.replace(/\./g, "").replace(",", ".")) || 0;
    if (current === 0) {
      setUnitPrice(
        moneyInput(kind === "sale" ? product.salePrice : product.costPrice),
      );
    }
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    setError("");
    try {
      const qty = Number(quantity);
      if (!Number.isInteger(qty) || qty < 1) {
        throw new Error(
          "Informe a quantidade como um número inteiro maior que zero.",
        );
      }
      await onSave({
        id: item?.id ?? null,
        partnerId: partnerId ? Number(partnerId) : null,
        productId: productId ? Number(productId) : null,
        description: description.trim(),
        quantity: qty,
        unitPrice: parseMoney(unitPrice),
        date,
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
        <label htmlFor={`erp-${kind}-partner`}>
          {kind === "sale" ? "Cliente" : "Fornecedor"}
        </label>
        <select
          id={`erp-${kind}-partner`}
          value={partnerId}
          onChange={(e) => setPartnerId(e.target.value)}
        >
          <option value="">Sem vínculo</option>
          {eligiblePartners.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
        </select>
        <label htmlFor={`erp-${kind}-product`}>Produto</label>
        <select
          id={`erp-${kind}-product`}
          value={productId}
          onChange={(e) => onProductChange(e.target.value)}
        >
          <option value="">Sem produto</option>
          {eligibleProducts.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
        </select>
        <label htmlFor={`erp-${kind}-description`}>Descrição</label>
        <input
          id={`erp-${kind}-description`}
          required
          maxLength={200}
          value={description}
          onChange={(e) => setDescription(e.target.value)}
          autoFocus
          autoComplete="off"
        />
        <label htmlFor={`erp-${kind}-quantity`}>Quantidade</label>
        <input
          id={`erp-${kind}-quantity`}
          type="number"
          min={1}
          step={1}
          required
          value={quantity}
          onChange={(e) => setQuantity(e.target.value)}
        />
        <label htmlFor={`erp-${kind}-unit-price`}>
          Valor unitário ({currencyLabel})
        </label>
        <input
          id={`erp-${kind}-unit-price`}
          inputMode="decimal"
          required
          value={unitPrice}
          onChange={(e) => setUnitPrice(e.target.value)}
        />
        <label htmlFor={`erp-${kind}-date`}>Data</label>
        <input
          id={`erp-${kind}-date`}
          type="date"
          required
          value={date}
          onChange={(e) => setDate(e.target.value)}
        />
        <label htmlFor={`erp-${kind}-status`}>Situação</label>
        <select
          id={`erp-${kind}-status`}
          value={status}
          onChange={(e) => setStatus(e.target.value as ErpStatus)}
        >
          <option value="open">Aberto</option>
          <option value="paid">Pago</option>
          <option value="cancelled">Cancelado</option>
        </select>
        <label htmlFor={`erp-${kind}-notes`}>Observações</label>
        <textarea
          id={`erp-${kind}-notes`}
          rows={2}
          maxLength={500}
          value={notes}
          onChange={(e) => setNotes(e.target.value)}
        />
        <p className="field-help">
          Use {decimal} como separador decimal. O total é calculado
          automaticamente (quantidade × valor unitário).
        </p>
        <button className="action primary" type="submit">
          {busy
            ? "Salvando..."
            : kind === "sale"
              ? "Salvar venda"
              : "Salvar compra"}
        </button>
      </fieldset>
    </form>
  );
}

export function ErpTradePageComponent({ kind }: { kind: "sale" | "purchase" }) {
  const {
    formatMoney,
    displayDate,
    currencyLabel,
    decimal,
    parseMoney,
    moneyInput,
  } = useFormatting();
  const label = kind === "sale" ? "Venda" : "Compra";
  const plural = kind === "sale" ? "Vendas" : "Compras";

  const list = kind === "sale" ? listErpSales : listErpPurchases;
  const save = kind === "sale" ? saveErpSale : saveErpPurchase;
  const setStatus = kind === "sale" ? setErpSaleStatus : setErpPurchaseStatus;
  const remove = kind === "sale" ? deleteErpSale : deleteErpPurchase;

  const [items, setItems] = useState<TradeItem[] | null>(null);
  const [partners, setPartners] = useState<ErpPartner[]>([]);
  const [products, setProducts] = useState<ErpProduct[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [editing, setEditing] = useState<TradeItem | null | undefined>(
    undefined,
  );
  const [deleting, setDeleting] = useState<TradeItem | null>(null);

  async function reload() {
    setBusy(true);
    setError("");
    try {
      const [rows, partnerRows, productRows] = await Promise.all([
        list(),
        listErpPartners(),
        listErpProducts(),
      ]);
      setItems(rows);
      setPartners(partnerRows);
      setProducts(productRows);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    void reload();
  }, [kind]);

  async function mutate(
    operation: () => Promise<TradeItem[]>,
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

  async function handleSave(input: TradeInput) {
    if (await mutate(() => save(input), `${label} salva.`))
      setEditing(undefined);
  }

  const rows = items ?? [];
  const totals = rows.reduce(
    (acc, item) => {
      if (item.status === "cancelled") return acc;
      if (item.status === "paid") acc.paid += item.total;
      else acc.open += item.total;
      return acc;
    },
    { paid: 0, open: 0 },
  );

  return (
    <section aria-label={plural}>
      <ErpPageHeader
        title={plural}
        description={
          kind === "sale"
            ? "Registro de vendas do negócio (totais em reais)."
            : "Registro de compras e pagamentos a fornecedores."
        }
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
            {kind === "sale" ? "Nova venda" : "Nova compra"}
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
              {plural} não canceladas: {formatMoney(totals.paid + totals.open)}{" "}
              · {kind === "sale" ? "Recebido" : "Pago"}:{" "}
              {formatMoney(totals.paid)} · Em aberto: {formatMoney(totals.open)}
            </span>
          </div>
          <div className="table-scroll">
            <table>
              <caption className="sr-only">{plural} cadastradas</caption>
              <thead>
                <tr>
                  <th>Data</th>
                  <th>{kind === "sale" ? "Cliente" : "Fornecedor"}</th>
                  <th>Descrição</th>
                  <th>Produto</th>
                  <th className="money">Qtd.</th>
                  <th className="money">Unitário</th>
                  <th className="money">Total</th>
                  <th>Situação</th>
                  <th>Ações</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((item) => (
                  <tr key={item.id}>
                    <td>{displayDate(item.date)}</td>
                    <td>{item.partnerName || "—"}</td>
                    <th scope="row">{item.description}</th>
                    <td>{item.productName || "—"}</td>
                    <td className="money">{item.quantity}</td>
                    <td className="money">{formatMoney(item.unitPrice)}</td>
                    <td className="money">{formatMoney(item.total)}</td>
                    <td>
                      <StatusBadge
                        status={item.status}
                        label={statusLabel(item.status)}
                      />
                    </td>
                    <td className="row-actions">
                      <button
                        className="text-action"
                        disabled={busy}
                        aria-label={`Editar ${item.description}`}
                        onClick={() => {
                          setError("");
                          setNotice("");
                          setEditing(item);
                        }}
                      >
                        Editar
                      </button>
                      {item.status !== "paid" && (
                        <button
                          className="text-action"
                          disabled={busy}
                          aria-label={`Marcar como pago: ${item.description}`}
                          onClick={() =>
                            void mutate(
                              () => setStatus(item.id, "paid"),
                              `${label} marcada como paga.`,
                            )
                          }
                        >
                          Marcar pago
                        </button>
                      )}
                      {item.status !== "cancelled" && (
                        <button
                          className="text-action"
                          disabled={busy}
                          aria-label={`Cancelar ${item.description}`}
                          onClick={() =>
                            void mutate(
                              () => setStatus(item.id, "cancelled"),
                              `${label} cancelada.`,
                            )
                          }
                        >
                          Cancelar
                        </button>
                      )}
                      {item.status !== "open" && (
                        <button
                          className="text-action"
                          disabled={busy}
                          aria-label={`Reabrir ${item.description}`}
                          onClick={() =>
                            void mutate(
                              () => setStatus(item.id, "open"),
                              `${label} reaberta.`,
                            )
                          }
                        >
                          Reabrir
                        </button>
                      )}
                      <button
                        className="text-action"
                        disabled={busy}
                        aria-label={`Excluir ${item.description}`}
                        onClick={() => {
                          setError("");
                          setNotice("");
                          setDeleting(item);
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
                      Nenhuma {kind === "sale" ? "venda" : "compra"} cadastrada.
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
          title={
            editing
              ? `Editar ${kind === "sale" ? "venda" : "compra"}`
              : kind === "sale"
                ? "Nova venda"
                : "Nova compra"
          }
          busy={busy}
          error={error}
          onClose={() => {
            setEditing(undefined);
            setError("");
          }}
        >
          <TradeForm
            kind={kind}
            item={editing}
            partners={partners}
            products={products}
            busy={busy}
            currencyLabel={currencyLabel}
            decimal={decimal}
            parseMoney={parseMoney}
            moneyInput={moneyInput}
            onSave={handleSave}
          />
        </Editor>
      )}
      {deleting && (
        <ConfirmDelete
          title={`Excluir ${kind === "sale" ? "venda" : "compra"}`}
          message={`Excluir "${deleting.description}"?`}
          busy={busy}
          error={error}
          onCancel={() => {
            setDeleting(null);
            setError("");
          }}
          onConfirm={() =>
            void mutate(() => remove(deleting.id), `${label} excluída.`).then(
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
