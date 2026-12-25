import { useState, type FormEvent } from "react";
import { useCatalog } from "../useCatalog";
import { Editor } from "../../components/Editor";
import {
  deleteErpPartner,
  listErpPartners,
  partnerKindLabel,
  saveErpPartner,
  setErpPartnerActive,
  type ErpPartner,
  type ErpPartnerInput,
  type PartnerKind,
} from "../../services/erp";
import { ConfirmDelete, ErpPageHeader, StatusBadge } from "./ErpCommon";

function PartnerForm({
  partner,
  busy,
  onSave,
}: {
  partner: ErpPartner | null;
  busy: boolean;
  onSave: (input: ErpPartnerInput) => Promise<void>;
}) {
  const [name, setName] = useState(partner?.name ?? "");
  const [kind, setKind] = useState<PartnerKind>(partner?.kind ?? "customer");
  const [document, setDocument] = useState(partner?.document ?? "");
  const [email, setEmail] = useState(partner?.email ?? "");
  const [phone, setPhone] = useState(partner?.phone ?? "");
  const [notes, setNotes] = useState(partner?.notes ?? "");
  const [error, setError] = useState("");
  async function submit(event: FormEvent) {
    event.preventDefault();
    setError("");
    try {
      await onSave({
        id: partner?.id ?? null,
        name: name.trim(),
        kind,
        document: document.trim() || null,
        email: email.trim() || null,
        phone: phone.trim() || null,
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
        <label htmlFor="erp-partner-name">Nome</label>
        <input
          id="erp-partner-name"
          required
          maxLength={120}
          value={name}
          onChange={(e) => setName(e.target.value)}
          autoFocus
          autoComplete="off"
        />
        <label htmlFor="erp-partner-kind">Tipo</label>
        <select
          id="erp-partner-kind"
          value={kind}
          onChange={(e) => setKind(e.target.value as PartnerKind)}
        >
          <option value="customer">Cliente</option>
          <option value="supplier">Fornecedor</option>
          <option value="both">Cliente e fornecedor</option>
        </select>
        <label htmlFor="erp-partner-document">CPF/CNPJ</label>
        <input
          id="erp-partner-document"
          maxLength={40}
          value={document}
          onChange={(e) => setDocument(e.target.value)}
        />
        <label htmlFor="erp-partner-email">E-mail</label>
        <input
          id="erp-partner-email"
          type="email"
          maxLength={200}
          value={email}
          onChange={(e) => setEmail(e.target.value)}
        />
        <label htmlFor="erp-partner-phone">Telefone</label>
        <input
          id="erp-partner-phone"
          maxLength={40}
          value={phone}
          onChange={(e) => setPhone(e.target.value)}
        />
        <label htmlFor="erp-partner-notes">Observações</label>
        <textarea
          id="erp-partner-notes"
          maxLength={500}
          rows={3}
          value={notes}
          onChange={(e) => setNotes(e.target.value)}
        />
        <button className="action primary" type="submit">
          {busy ? "Salvando..." : "Salvar"}
        </button>
      </fieldset>
    </form>
  );
}

export function ErpPartnersPage() {
  const catalog = useCatalog(listErpPartners);
  const [filter, setFilter] = useState<"active" | "all">("active");
  const [editing, setEditing] = useState<ErpPartner | null | undefined>(
    undefined,
  );
  const [deleting, setDeleting] = useState<ErpPartner | null>(null);
  const partners = catalog.items ?? [];
  const visible = partners.filter((p) => filter === "all" || p.active);

  async function save(input: ErpPartnerInput) {
    if (
      await catalog.mutate(
        () => saveErpPartner(input),
        "Cliente/fornecedor salvo.",
      )
    ) {
      setEditing(undefined);
    }
  }

  return (
    <section aria-label="Clientes e Fornecedores">
      <ErpPageHeader
        title="Clientes e Fornecedores"
        description="Cadastro de clientes e fornecedores do perfil Empresa."
        action={
          <button
            className="action primary"
            disabled={catalog.busy || !catalog.items}
            onClick={() => {
              catalog.clearFeedback();
              setEditing(null);
            }}
          >
            Novo cliente/fornecedor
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
          disabled={catalog.busy}
          onClick={catalog.reload}
        >
          Atualizar
        </button>
      </div>
      {catalog.notice && (
        <p role="status" className="success-message">
          {catalog.notice}
        </p>
      )}
      {catalog.error && editing === undefined && deleting === null && (
        <p role="alert" className="form-error">
          {catalog.error}
        </p>
      )}
      {catalog.busy && !catalog.items && <p role="status">Carregando...</p>}
      {catalog.items && (
        <div className="table-scroll">
          <table>
            <caption className="sr-only">
              Clientes e fornecedores cadastrados
            </caption>
            <thead>
              <tr>
                <th>Nome</th>
                <th>Tipo</th>
                <th>Documento</th>
                <th>Contato</th>
                <th>Situação</th>
                <th>Ações</th>
              </tr>
            </thead>
            <tbody>
              {visible.map((p) => (
                <tr key={p.id}>
                  <th scope="row">{p.name}</th>
                  <td>{partnerKindLabel(p.kind)}</td>
                  <td>{p.document || "—"}</td>
                  <td>
                    {[p.email, p.phone].filter(Boolean).join(" · ") || "—"}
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
                      disabled={catalog.busy}
                      aria-label={`Editar ${p.name}`}
                      onClick={() => {
                        catalog.clearFeedback();
                        setEditing(p);
                      }}
                    >
                      Editar
                    </button>
                    <button
                      className="text-action"
                      disabled={catalog.busy}
                      aria-label={`${p.active ? "Arquivar" : "Reativar"} ${p.name}`}
                      onClick={() =>
                        void catalog.mutate(
                          () => setErpPartnerActive(p.id, !p.active),
                          p.active
                            ? "Registro arquivado."
                            : "Registro reativado.",
                        )
                      }
                    >
                      {p.active ? "Arquivar" : "Reativar"}
                    </button>
                    <button
                      className="text-action"
                      disabled={catalog.busy}
                      aria-label={`Excluir ${p.name}`}
                      onClick={() => {
                        catalog.clearFeedback();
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
                  <td colSpan={6} className="empty-row">
                    {partners.length === 0
                      ? "Nenhum cliente/fornecedor cadastrado."
                      : "Nenhum registro neste filtro."}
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
          title={
            editing ? "Editar cliente/fornecedor" : "Novo cliente/fornecedor"
          }
          busy={catalog.busy}
          error={catalog.error}
          onClose={() => {
            setEditing(undefined);
            catalog.clearFeedback();
          }}
        >
          <PartnerForm partner={editing} busy={catalog.busy} onSave={save} />
        </Editor>
      )}
      {deleting && (
        <ConfirmDelete
          title="Excluir cliente/fornecedor"
          message={`Excluir "${deleting.name}"? Vendas, compras e cobranças vinculadas permanecerão, mas perderão o vínculo.`}
          busy={catalog.busy}
          error={catalog.error}
          onCancel={() => {
            setDeleting(null);
            catalog.clearFeedback();
          }}
          onConfirm={() =>
            void catalog
              .mutate(() => deleteErpPartner(deleting.id), "Registro excluído.")
              .then((ok) => {
                if (ok) setDeleting(null);
              })
          }
        />
      )}
    </section>
  );
}
