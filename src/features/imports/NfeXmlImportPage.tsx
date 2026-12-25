import { useState, type ChangeEvent } from "react";
import { useFormatting } from "../../app/SettingsContext";
import {
  importNfeXmlProducts,
  type NfeXmlImportResult,
} from "../../services/erp";

function entityActionLabel(action: string | null | undefined): string {
  switch (action) {
    case "created":
      return "cadastrado";
    case "updated":
      return "atualizado";
    case "unchanged":
      return "sem alteração";
    default:
      return "não identificado";
  }
}

function itemActionLabel(action: string): string {
  switch (action) {
    case "created":
      return "Criado";
    case "updated":
      return "Atualizado";
    default:
      return "Sem alteração";
  }
}

function formatQuantity(value: string, decimal: string): string {
  return decimal === "." ? value : value.replace(".", decimal);
}

export function NfeXmlImportPage() {
  const { formatMoney, decimal } = useFormatting();
  const [addStock, setAddStock] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [result, setResult] = useState<NfeXmlImportResult | null>(null);

  async function handleXmlSelected(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    setBusy(true);
    setError("");
    setResult(null);
    try {
      const xml = await file.text();
      const imported = await importNfeXmlProducts(xml, addStock);
      setResult(imported);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section aria-label="Importar XML de NF-e">
      <h2>Importar XML de NF-e</h2>
      <p className="field-help">
        Selecione o XML da NF-e (modelo 4.00). O emitente é cadastrado como
        fornecedor quando ainda não existe, os produtos são criados ou
        atualizados pelo código (cProd) ou nome e a NF-e fica registrada no
        módulo NF-e com a chave de acesso.
      </p>
      <fieldset disabled={busy}>
        <label>
          <input
            type="checkbox"
            checked={addStock}
            onChange={(e) => setAddStock(e.target.checked)}
            disabled={busy}
          />
          Dar entrada no estoque pela quantidade da NF-e
        </label>
        <label htmlFor="nfe-xml-import-file">Arquivo XML da NF-e</label>
        <input
          id="nfe-xml-import-file"
          type="file"
          accept=".xml,text/xml,application/xml"
          disabled={busy}
          onChange={(e) => void handleXmlSelected(e)}
        />
      </fieldset>
      {busy && <p role="status">Lendo XML e importando NF-e...</p>}
      {error && (
        <p role="alert" className="form-error">
          {error}
        </p>
      )}
      {result && (
        <div>
          <p role="status" className="success-message">
            XML de NF-e importado: {result.created} produto(s) criado(s),{" "}
            {result.updated} atualizado(s), {result.unchanged} sem alteração
            {result.stockAlreadyImported
              ? "; a entrada de estoque deste XML já havia sido registrada."
              : result.stockEntered !== "0"
                ? `, entrada de ${formatQuantity(result.stockEntered, decimal)} unidade(s) no estoque.`
                : "."}
          </p>
          <ul className="import-summary">
            <li>
              <strong>Emitente/Fornecedor:</strong> {result.issuerName || "—"}
              {result.issuerDocument ? ` — ${result.issuerDocument}` : ""} (
              {entityActionLabel(result.partnerAction)})
            </li>
            <li>
              <strong>NF-e:</strong> nº {result.invoiceNumber || "—"}, série{" "}
              {result.series || "—"} ({entityActionLabel(result.nfeAction)})
            </li>
            <li>
              <strong>Chave de acesso:</strong>{" "}
              <span className="access-key">{result.accessKey || "—"}</span>
            </li>
            <li>
              <strong>Valor total:</strong> {formatMoney(result.total)}
            </li>
          </ul>
          {result.items.length > 0 && (
            <div className="table-scroll">
              <table>
                <caption className="sr-only">
                  Produtos importados do XML
                </caption>
                <thead>
                  <tr>
                    <th>Produto</th>
                    <th>Código</th>
                    <th>Unidade</th>
                    <th className="money">Qtd.</th>
                    <th className="money">Valor unitário</th>
                    <th className="money">Total</th>
                    <th>Ação</th>
                  </tr>
                </thead>
                <tbody>
                  {result.items.map((item, index) => (
                    <tr key={`${item.productId}-${index}`}>
                      <th scope="row">{item.name}</th>
                      <td>{item.code || "—"}</td>
                      <td>{item.unit}</td>
                      <td className="money">
                        {formatQuantity(item.quantity, decimal)}
                      </td>
                      <td className="money">{formatMoney(item.unitPrice)}</td>
                      <td className="money">{formatMoney(item.total)}</td>
                      <td>{itemActionLabel(item.action)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}
    </section>
  );
}
