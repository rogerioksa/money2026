import { useEffect, useState, type FormEvent } from "react";
import { Editor } from "../../components/Editor";
import { useFormatting } from "../../app/SettingsContext";
import { localDate } from "../../domain/transactions";
import {
  addErpStockMovement,
  deleteErpProduct,
  listErpProducts,
  listErpStockMovements,
  saveErpProduct,
  setErpProductActive,
  statusLabel,
  type ErpProduct,
  type ErpProductInput,
  type ErpStockMovement,
  type StockMovementKind,
} from "../../services/erp";
import { ConfirmDelete, ErpPageHeader, StatusBadge } from "./ErpCommon";

function formatStockQuantity(value: string, decimal: string): string {
  return decimal === "." ? value : value.replace(".", decimal);
}

function ProductForm({
  product,
  busy,
  onSave,
}: {
  product: ErpProduct | null;
  busy: boolean;
  onSave: (input: ErpProductInput) => Promise<void>;
}) {
  const { moneyInput, parseMoney, currencyLabel, decimal } = useFormatting();
  const [name, setName] = useState(product?.name ?? "");
  const [sku, setSku] = useState(product?.sku ?? "");
  const [unit, setUnit] = useState(product?.unit ?? "un");
  const [salePrice, setSalePrice] = useState(
    moneyInput(product?.salePrice ?? 0),
  );
  const [costPrice, setCostPrice] = useState(
    moneyInput(product?.costPrice ?? 0),
  );
  const [error, setError] = useState("");
  async function submit(event: FormEvent) {
    event.preventDefault();
    setError("");
    try {
      await onSave({
        id: product?.id ?? null,
        name: name.trim(),
        sku: sku.trim() || null,
        unit: unit.trim() || "un",
        salePrice: parseMoney(salePrice),
        costPrice: parseMoney(costPrice),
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
        <label htmlFor="erp-product-name">Nome do produto</label>
        <input
          id="erp-product-name"
          required
          maxLength={120}
          value={name}
          onChange={(e) => setName(e.target.value)}
          autoFocus
          autoComplete="off"
        />
        <label htmlFor="erp-product-sku">SKU / código</label>
        <input
          id="erp-product-sku"
          maxLength={60}
          value={sku}
          onChange={(e) => setSku(e.target.value)}
        />
        <label htmlFor="erp-product-unit">Unidade</label>
        <input
          id="erp-product-unit"
          maxLength={12}
          value={unit}
          onChange={(e) => setUnit(e.target.value)}
          placeholder="un"
        />
        <label htmlFor="erp-product-sale">
          Preço de venda ({currencyLabel})
        </label>
        <input
          id="erp-product-sale"
          inputMode="decimal"
          value={salePrice}
          onChange={(e) => setSalePrice(e.target.value)}
        />
        <label htmlFor="erp-product-cost">
          Preço de custo ({currencyLabel})
        </label>
        <input
          id="erp-product-cost"
          inputMode="decimal"
          value={costPrice}
          onChange={(e) => setCostPrice(e.target.value)}
        />
        <p className="field-help">
          Use {decimal} como separador decimal. O estoque é alterado pelas
          movimentações; as quantidades aceitam até quatro casas decimais.
        </p>
        <button className="action primary" type="submit">
          {busy ? "Salvando..." : "Salvar produto"}
        </button>
      </fieldset>
    </form>
  );
}

export function ErpProductsPage() {
  const { formatMoney, displayDate, currencyLabel, decimal } = useFormatting();
  const [products, setProducts] = useState<ErpProduct[] | null>(null);
  const [movements, setMovements] = useState<ErpStockMovement[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [editing, setEditing] = useState<ErpProduct | null | undefined>(
    undefined,
  );
  const [deleting, setDeleting] = useState<ErpProduct | null>(null);
  const [filter, setFilter] = useState<"active" | "all">("active");

  const [movementProductId, setMovementProductId] = useState("");
  const [movementKind, setMovementKind] = useState<StockMovementKind>("in");
  const [movementQuantity, setMovementQuantity] = useState("1");
  const [movementDate, setMovementDate] = useState(localDate());
  const [movementDescription, setMovementDescription] = useState("");

  async function reload() {
    setBusy(true);
    setError("");
    try {
      const [p, m] = await Promise.all([
        listErpProducts(),
        listErpStockMovements(),
      ]);
      setProducts(p);
      setMovements(m);
      setMovementProductId((current) =>
        current && p.some((item) => String(item.id) === current)
          ? current
          : (p.find((item) => item.active)?.id?.toString() ?? ""),
      );
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    void reload();
  }, []);

  async function mutateProducts(
    operation: () => Promise<ErpProduct[]>,
    message: string,
  ): Promise<boolean> {
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const rows = await operation();
      setProducts(rows);
      setNotice(message);
      return true;
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function save(input: ErpProductInput) {
    if (await mutateProducts(() => saveErpProduct(input), "Produto salvo.")) {
      setEditing(undefined);
    }
  }

  async function addMovement(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const productId = Number(movementProductId);
      const quantity = movementQuantity.trim();
      if (!productId) throw new Error("Selecione um produto.");
      if (!quantity) throw new Error("Informe a quantidade.");
      await addErpStockMovement({
        productId,
        kind: movementKind,
        quantity,
        date: movementDate,
        description: movementDescription.trim(),
      });
      const [p, m] = await Promise.all([
        listErpProducts(),
        listErpStockMovements(),
      ]);
      setProducts(p);
      setMovements(m);
      setMovementQuantity("1");
      setMovementDescription("");
      setNotice("Movimentação de estoque registrada.");
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  const visible = (products ?? []).filter((p) => filter === "all" || p.active);

  return (
    <section aria-label="Produtos e Estoque">
      <ErpPageHeader
        title="Produtos e Estoque"
        description="Cadastro de produtos e controle de entrada, saída e ajuste de estoque."
        action={
          <button
            className="action primary"
            disabled={busy || !products}
            onClick={() => {
              setError("");
              setNotice("");
              setEditing(null);
            }}
          >
            Novo produto
          </button>
        }
      />
      <div className="list-tools">
        <label>
          Exibir{" "}
          <select
            value={filter}
            onChange={(e) => setFilter(e.target.value as "active" | "all")}
          >
            <option value="active">Ativos</option>
            <option value="all">Todos</option>
          </select>
        </label>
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
      {busy && !products && <p role="status">Carregando...</p>}
      {products && (
        <div className="table-scroll">
          <table>
            <caption className="sr-only">Produtos cadastrados</caption>
            <thead>
              <tr>
                <th>Produto</th>
                <th>SKU</th>
                <th>Unidade</th>
                <th className="money">Custo</th>
                <th className="money">Venda</th>
                <th className="money">Estoque</th>
                <th>Situação</th>
                <th>Ações</th>
              </tr>
            </thead>
            <tbody>
              {visible.map((p) => (
                <tr key={p.id}>
                  <th scope="row">{p.name}</th>
                  <td>{p.sku || "—"}</td>
                  <td>{p.unit}</td>
                  <td className="money">{formatMoney(p.costPrice)}</td>
                  <td className="money">{formatMoney(p.salePrice)}</td>
                  <td className="money">
                    {formatStockQuantity(p.stockQuantity, decimal)}
                  </td>
                  <td>
                    <StatusBadge
                      status={p.active ? "paid" : "cancelled"}
                      label={p.active ? "Ativo" : "Arquivado"}
                    />
                  </td>
                  <td className="row-actions">
                    <button
                      className="text-action"
                      disabled={busy}
                      aria-label={`Editar ${p.name}`}
                      onClick={() => {
                        setError("");
                        setNotice("");
                        setEditing(p);
                      }}
                    >
                      Editar
                    </button>
                    <button
                      className="text-action"
                      disabled={busy}
                      aria-label={`${p.active ? "Arquivar" : "Reativar"} ${p.name}`}
                      onClick={() =>
                        void mutateProducts(
                          () => setErpProductActive(p.id, !p.active),
                          p.active
                            ? "Produto arquivado."
                            : "Produto reativado.",
                        )
                      }
                    >
                      {p.active ? "Arquivar" : "Reativar"}
                    </button>
                    <button
                      className="text-action"
                      disabled={busy}
                      aria-label={`Excluir ${p.name}`}
                      onClick={() => {
                        setError("");
                        setNotice("");
                        setDeleting(p);
                      }}
                    >
                      Excluir
                    </button>
                  </td>
                </tr>
              ))}
              {visible.length === 0 && (
                <tr>
                  <td colSpan={8} className="empty-row">
                    {(products ?? []).length === 0
                      ? "Nenhum produto cadastrado."
                      : "Nenhum produto neste filtro."}
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      )}

      <div className="settings-groups" style={{ marginTop: 24 }}>
        <fieldset>
          <legend>Movimentar estoque</legend>
          {products && products.length === 0 ? (
            <p className="field-help">
              Cadastre um produto antes de movimentar o estoque.
            </p>
          ) : (
            <form
              className="storage-gate-actions"
              onSubmit={(e) => void addMovement(e)}
            >
              <label htmlFor="erp-move-product">Produto</label>
              <select
                id="erp-move-product"
                value={movementProductId}
                onChange={(e) => setMovementProductId(e.target.value)}
              >
                {(products ?? []).map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} (estoque:{" "}
                    {formatStockQuantity(p.stockQuantity, decimal)})
                  </option>
                ))}
              </select>
              <label htmlFor="erp-move-kind">Tipo</label>
              <select
                id="erp-move-kind"
                value={movementKind}
                onChange={(e) =>
                  setMovementKind(e.target.value as StockMovementKind)
                }
              >
                <option value="in">Entrada</option>
                <option value="out">Saída</option>
                <option value="adjustment">Ajuste (definir saldo)</option>
              </select>
              <label htmlFor="erp-move-quantity">
                Quantidade{movementKind === "adjustment" ? " (novo saldo)" : ""}
              </label>
              <input
                id="erp-move-quantity"
                type="text"
                inputMode="decimal"
                required
                value={movementQuantity}
                onChange={(e) => setMovementQuantity(e.target.value)}
              />
              <label htmlFor="erp-move-date">Data</label>
              <input
                id="erp-move-date"
                type="date"
                required
                value={movementDate}
                onChange={(e) => setMovementDate(e.target.value)}
              />
              <label htmlFor="erp-move-description">Descrição</label>
              <input
                id="erp-move-description"
                maxLength={200}
                value={movementDescription}
                onChange={(e) => setMovementDescription(e.target.value)}
                placeholder="Ex.: compra inicial, venda, inventário"
              />
              <button className="action primary" type="submit" disabled={busy}>
                {busy ? "Registrando..." : "Registrar movimentação"}
              </button>
            </form>
          )}
        </fieldset>
      </div>

      {movements && (
        <div className="table-scroll" style={{ marginTop: 16 }}>
          <table>
            <caption className="sr-only">Movimentações de estoque</caption>
            <thead>
              <tr>
                <th>Data</th>
                <th>Produto</th>
                <th>Tipo</th>
                <th className="money">Quantidade</th>
                <th>Descrição</th>
              </tr>
            </thead>
            <tbody>
              {movements.map((m) => (
                <tr key={m.id}>
                  <td>{displayDate(m.date)}</td>
                  <td>{m.productName}</td>
                  <td>
                    <StatusBadge status={m.kind} label={statusLabel(m.kind)} />
                  </td>
                  <td className="money">
                    {formatStockQuantity(m.quantity, decimal)}
                  </td>
                  <td>{m.description || "—"}</td>
                </tr>
              ))}
              {movements.length === 0 && (
                <tr>
                  <td colSpan={5} className="empty-row">
                    Nenhuma movimentação de estoque registrada.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      )}

      {editing !== undefined && (
        <Editor
          modal={false}
          title={editing ? "Editar produto" : "Novo produto"}
          busy={busy}
          error={error}
          onClose={() => {
            setEditing(undefined);
            setError("");
          }}
        >
          <ProductForm product={editing} busy={busy} onSave={save} />
        </Editor>
      )}
      {deleting && (
        <ConfirmDelete
          title="Excluir produto"
          message={`Excluir "${deleting.name}"? As movimentações de estoque vinculadas também serão removidas.`}
          busy={busy}
          error={error}
          onCancel={() => {
            setDeleting(null);
            setError("");
          }}
          onConfirm={() =>
            void mutateProducts(
              () => deleteErpProduct(deleting.id),
              "Produto excluído.",
            ).then((ok) => {
              if (ok) setDeleting(null);
            })
          }
        />
      )}
      <p className="field-help">
        Valores em {currencyLabel}. O estoque aceita até quatro casas decimais e
        não permite saída maior que o saldo disponível.
      </p>
    </section>
  );
}
