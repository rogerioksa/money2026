import type { ReactNode } from "react";
import { Editor } from "../../components/Editor";
import { Badge } from "../../components/Surface";

export function ConfirmDelete({
  title,
  message,
  busy,
  error,
  onConfirm,
  onCancel,
}: {
  title: string;
  message: string;
  busy: boolean;
  error: string;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <Editor title={title} busy={busy} error={error} onClose={onCancel}>
      <p>{message}</p>
      <div className="storage-gate-actions">
        <button
          className="action primary"
          type="button"
          disabled={busy}
          onClick={onConfirm}
        >
          {busy ? "Excluindo..." : "Excluir"}
        </button>
        <button
          className="action"
          type="button"
          disabled={busy}
          onClick={onCancel}
        >
          Cancelar
        </button>
      </div>
    </Editor>
  );
}

export function ErpBusinessOnly() {
  return (
    <section className="card" aria-label="Módulo empresarial">
      <h2>Módulo empresarial</h2>
      <p className="intro">
        Este módulo está disponível apenas no perfil Empresa. Troque o perfil na
        barra superior.
      </p>
    </section>
  );
}

export function StatusBadge({
  status,
  label,
}: {
  status: string;
  label: string;
}) {
  const tone =
    status === "paid" || status === "issued" || status === "in"
      ? "positive"
      : status === "cancelled"
        ? "negative"
        : status === "pending" || status === "open"
          ? "warning"
          : "neutral";
  return <Badge tone={tone}>{label}</Badge>;
}

export function ErpPageHeader({
  title,
  description,
  action,
}: {
  title: string;
  description: string;
  action?: ReactNode;
}) {
  return (
    <div className="page-tools">
      <div>
        <p className="eyebrow">ERP Empresa</p>
        <h2>{title}</h2>
        <p className="intro">{description}</p>
      </div>
      {action}
    </div>
  );
}
