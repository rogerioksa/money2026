"""Faturamento (Business): faturas que geram título a receber ao emitir.

Uma fatura nasce rascunho (sem efeito financeiro). Ao emitir, gera um
`Title` receivable vinculado (`title_id`/`invoice_id`) que é baixado pelos
caminhos já existentes (pagar pela tela do título ou conciliar uma
transação importada) — sem lançamento duplicado. A baixa de estoque de
produtos acontece na emissão e é restaurada no cancelamento.
"""

from __future__ import annotations

from datetime import date

from money99.db.repository import Repository
from money99.domain.business import Invoice, InvoiceItem, InvoiceStatus, parse_qty
from money99.domain.pix import build_pix_payload
from money99.domain.title import Title, TitleStatus


def _clean_int(value) -> int | None:
    if value is None or value == "":
        return None
    return int(value)


def get_invoice_title(repo: Repository, invoice: Invoice) -> Title | None:
    """Título vinculado à fatura (a fonte do vínculo é `titles.invoice_id`)."""
    if invoice.id is None:
        return None
    for title in repo.list_titles():
        if title.invoice_id == invoice.id:
            return title
    return None


def effective_status(repo: Repository, invoice: Invoice) -> str:
    """Status exibido: reflete o título vinculado quando já emitido."""
    if invoice.status == InvoiceStatus.CANCELLED:
        return InvoiceStatus.CANCELLED
    title = get_invoice_title(repo, invoice)
    if title is not None:
        return {
            TitleStatus.PAID: InvoiceStatus.PAID,
            TitleStatus.PARTIAL: InvoiceStatus.PARTIAL,
            TitleStatus.CANCELLED: InvoiceStatus.CANCELLED,
            TitleStatus.OPEN: InvoiceStatus.OPEN,
        }.get(title.status, invoice.status)
    return invoice.status


def _resolve_items(repo: Repository, specs, favorecido_id: int | None) -> list[InvoiceItem]:
    items: list[InvoiceItem] = []
    for spec in specs or []:
        if not isinstance(spec, dict):
            raise ValueError("item de fatura inválido")
        catalog_id = _clean_int(spec.get("catalog_item_id"))
        time_entry_id = _clean_int(spec.get("time_entry_id"))
        qty = parse_qty(spec.get("qty", 1)) if spec.get("qty") is not None else None
        if catalog_id is not None:
            catalog = repo.get_catalog_item(catalog_id)
            items.append(InvoiceItem(
                description=str(spec.get("description") or catalog.name),
                qty=qty if qty is not None else parse_qty(1),
                unit_price=(
                    int(spec["unit_price"]) if spec.get("unit_price") is not None
                    else catalog.unit_price
                ),
                kind=catalog.kind,
                catalog_item_id=catalog.id,
                tax_code=str(spec.get("tax_code") or catalog.tax_code or ""),
            ))
        elif time_entry_id is not None:
            entry = repo.get_time_entry(time_entry_id)
            if entry.invoice_id is not None:
                raise ValueError("apontamento de horas já faturado")
            if (
                entry.favorecido_id is not None
                and favorecido_id is not None
                and entry.favorecido_id != favorecido_id
            ):
                raise ValueError("apontamento pertence a outro cliente")
            items.append(InvoiceItem(
                description=str(spec.get("description") or entry.description),
                qty=entry.hours,
                unit_price=entry.hourly_rate,
                kind="time",
                time_entry_id=entry.id,
            ))
        else:
            items.append(InvoiceItem(
                description=str(spec.get("description") or ""),
                qty=qty if qty is not None else parse_qty(1),
                unit_price=int(spec.get("unit_price") or 0),
                kind=str(spec.get("kind") or "custom"),
                tax_code=str(spec.get("tax_code") or ""),
            ))
    return items


def _validate_refs(repo: Repository, invoice: Invoice) -> None:
    if invoice.favorecido_id is not None:
        repo.get_favorecido(invoice.favorecido_id)
    if invoice.account_id is not None:
        repo.get_account(invoice.account_id)
    if invoice.category_id is not None:
        repo.get_category(invoice.category_id)
    if invoice.cost_center_id is not None:
        repo.get_cost_center(invoice.cost_center_id)


def build_invoice(repo: Repository, payload: dict) -> Invoice:
    """Monta uma fatura (rascunho) a partir do payload, resolvendo os itens."""
    invoice = Invoice(
        favorecido_id=_clean_int(payload.get("favorecido_id")),
        issue_date=str(payload.get("issue_date") or ""),
        due_date=str(payload.get("due_date") or ""),
        status=InvoiceStatus.DRAFT,
        account_id=_clean_int(payload.get("account_id")),
        category_id=_clean_int(payload.get("category_id")),
        cost_center_id=_clean_int(payload.get("cost_center_id")),
        notes=str(payload.get("notes") or ""),
        pix_key=str(payload.get("pix_key") or "").strip(),
        discount_amount=int(payload.get("discount_amount") or 0),
    )
    invoice.items = _resolve_items(repo, payload.get("items"), invoice.favorecido_id)
    if invoice.discount_amount > invoice.subtotal_amount:
        raise ValueError("desconto maior que o subtotal")
    _validate_refs(repo, invoice)
    return invoice


def create_invoice(repo: Repository, payload: dict) -> Invoice:
    invoice = build_invoice(repo, payload)
    created = repo.add_invoice(invoice)
    for item in created.items:
        if item.time_entry_id is not None:
            entry = repo.get_time_entry(item.time_entry_id)
            entry.invoice_id = created.id
            repo.update_time_entry(entry)
    return repo.get_invoice(created.id)


def update_invoice_header(repo: Repository, invoice_id: int, payload: dict) -> Invoice:
    invoice = repo.get_invoice(invoice_id)
    if invoice.status != InvoiceStatus.DRAFT:
        raise ValueError("só é possível alterar uma fatura em rascunho")
    updated = Invoice(
        id=invoice.id,
        favorecido_id=_clean_int(payload.get("favorecido_id", invoice.favorecido_id)),
        issue_date=str(payload.get("issue_date", invoice.issue_date) or ""),
        due_date=str(payload.get("due_date", invoice.due_date) or ""),
        status=invoice.status,
        account_id=_clean_int(payload.get("account_id", invoice.account_id)),
        category_id=_clean_int(payload.get("category_id", invoice.category_id)),
        cost_center_id=_clean_int(payload.get("cost_center_id", invoice.cost_center_id)),
        notes=str(payload.get("notes", invoice.notes) or ""),
        pix_key=str(payload.get("pix_key", invoice.pix_key) or "").strip(),
        discount_amount=int(payload.get("discount_amount", invoice.discount_amount) or 0),
        items=invoice.items,
    )
    if updated.discount_amount > updated.subtotal_amount:
        raise ValueError("desconto maior que o subtotal")
    _validate_refs(repo, updated)
    return repo.update_invoice(updated)


def _unlink_time_entries(repo: Repository, invoice: Invoice) -> None:
    for item in invoice.items:
        if item.time_entry_id is not None:
            entry = repo.get_time_entry(item.time_entry_id)
            entry.invoice_id = None
            repo.update_time_entry(entry)


def _adjust_stock(repo: Repository, invoice: Invoice, sign: int) -> None:
    for item in invoice.items:
        if item.kind == "product" and item.catalog_item_id is not None:
            repo.adjust_catalog_stock(item.catalog_item_id, item.qty * sign)


def emit_invoice(repo: Repository, invoice_id: int) -> Invoice:
    """Emite o rascunho: gera o título a receber e baixa o estoque."""
    invoice = repo.get_invoice(invoice_id)
    if invoice.status != InvoiceStatus.DRAFT:
        raise ValueError("só é possível emitir uma fatura em rascunho")
    if invoice.favorecido_id is None:
        raise ValueError("informe o cliente da fatura")
    if not invoice.items:
        raise ValueError("a fatura precisa de pelo menos um item")
    if invoice.total_amount <= 0:
        raise ValueError("o total da fatura deve ser positivo")
    if not invoice.issue_date or not invoice.due_date:
        raise ValueError("informe emissão e vencimento")
    if invoice.due_date < invoice.issue_date:
        raise ValueError("vencimento anterior à emissão")
    favorecido = repo.get_favorecido(invoice.favorecido_id)
    repo.add_title(Title(
        type="receivable",
        description=f"Fatura #{invoice.id} — {favorecido.name}",
        amount=invoice.total_amount,
        due_date=invoice.due_date,
        account_id=invoice.account_id,
        category_id=invoice.category_id,
        cost_center_id=invoice.cost_center_id,
        favorecido=favorecido.name,
        favorecido_id=favorecido.id,
        notes=invoice.notes,
        invoice_id=invoice.id,
    ))
    _adjust_stock(repo, invoice, sign=-1)
    invoice.status = InvoiceStatus.OPEN
    return repo.update_invoice(invoice)


def cancel_invoice(repo: Repository, invoice_id: int) -> Invoice:
    invoice = repo.get_invoice(invoice_id)
    status = effective_status(repo, invoice)
    if status == InvoiceStatus.CANCELLED:
        raise ValueError("a fatura já está cancelada")
    title = get_invoice_title(repo, invoice)
    if invoice.status == InvoiceStatus.DRAFT and title is None:
        _unlink_time_entries(repo, invoice)
        invoice.status = InvoiceStatus.CANCELLED
        return repo.update_invoice(invoice)
    if status != InvoiceStatus.OPEN or title is None:
        raise ValueError("só é possível cancelar fatura aberta ou em rascunho")
    if (title.paid_amount or 0) > 0:
        raise ValueError("fatura com pagamento parcial não pode ser cancelada")
    title.status = TitleStatus.CANCELLED
    repo.update_title(title)
    _adjust_stock(repo, invoice, sign=1)
    _unlink_time_entries(repo, invoice)
    invoice.status = InvoiceStatus.CANCELLED
    return repo.update_invoice(invoice)


def delete_invoice(repo: Repository, invoice_id: int) -> None:
    invoice = repo.get_invoice(invoice_id)
    if invoice.status != InvoiceStatus.DRAFT or get_invoice_title(repo, invoice) is not None:
        raise ValueError("só é possível excluir fatura em rascunho")
    _unlink_time_entries(repo, invoice)
    repo.delete_invoice(invoice_id)


def customer_statement(repo: Repository, favorecido_id: int) -> dict:
    """Posição do cliente/fornecedor: títulos e faturas em aberto."""
    favorecido = repo.get_favorecido(favorecido_id)
    today = date.today().isoformat()
    titles = [
        title for title in repo.list_titles()
        if title.favorecido_id == favorecido_id
        and title.status in ("open", "partial")
    ]
    invoices = repo.list_invoices(favorecido_id=favorecido_id)

    def remaining(title: Title) -> int:
        return max(0, title.amount - max(0, title.paid_amount or 0))

    totals = {
        "receivable_open": sum(remaining(t) for t in titles if t.type == "receivable"),
        "payable_open": sum(remaining(t) for t in titles if t.type == "payable"),
        "overdue_receivable": sum(
            remaining(t) for t in titles
            if t.type == "receivable" and t.due_date < today
        ),
        "overdue_payable": sum(
            remaining(t) for t in titles
            if t.type == "payable" and t.due_date < today
        ),
        "open_count": len(titles),
    }
    return {
        "favorecido": favorecido,
        "titles": titles,
        "invoices": invoices,
        "totals": totals,
    }


def pix_payload_for_invoice(repo: Repository, invoice: Invoice) -> str | None:
    """Payload BR Code (copia e cola) da fatura, quando há chave Pix."""
    if not invoice.pix_key or invoice.total_amount <= 0:
        return None
    name = ""
    if repo.profile_id:
        profile = repo.get_profile(repo.profile_id)
        name = profile.trade_name or profile.legal_name or profile.name
    return build_pix_payload(
        pix_key=invoice.pix_key,
        amount_cents=invoice.total_amount,
        txid=f"FATURA{invoice.id}",
        receiver_name=name,
    )
