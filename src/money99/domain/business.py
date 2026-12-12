"""Catálogo, faturas e apontamento de horas (Business) — puro domínio.

Dinheiro em centavos (int). Quantidades e horas são `Decimal` exatos
(serializados como string nas bordas); o total da linha é
`quantidade * preço` arredondado HALF_UP para centavos inteiros.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from decimal import ROUND_HALF_UP, Decimal, InvalidOperation

from money99.domain.money import parse_iso_date


class CatalogItemKind(str):
    PRODUCT = "product"
    SERVICE = "service"


class InvoiceStatus(str):
    DRAFT = "draft"
    OPEN = "open"
    PARTIAL = "partial"
    PAID = "paid"
    CANCELLED = "cancelled"


def parse_qty(value) -> Decimal:
    """Converte a entrada (número/string) em Decimal exato, sem float."""
    if isinstance(value, bool):
        raise ValueError("quantidade inválida")
    try:
        if isinstance(value, str):
            qty = Decimal(str(value).strip().replace(",", "."))
        else:
            qty = Decimal(str(value))
    except (InvalidOperation, ValueError):
        raise ValueError("quantidade inválida") from None
    return qty


def line_total_cents(qty: Decimal, unit_price_cents: int) -> int:
    cents = (qty * Decimal(unit_price_cents)).quantize(Decimal("1"), rounding=ROUND_HALF_UP)
    return int(cents)


@dataclass
class CatalogItem:
    name: str
    kind: str = CatalogItemKind.PRODUCT  # product | service
    unit_price: int = 0  # centavos
    unit: str = "UN"
    description: str = ""
    tax_code: str = ""  # incidência fiscal (texto livre na fase 1)
    stock_qty: Decimal = Decimal("0")  # só produto; serviço ignora estoque
    min_stock: Decimal = Decimal("0")
    active: bool = True
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        if not self.name.strip():
            raise ValueError("nome do item é obrigatório")
        if self.kind not in (CatalogItemKind.PRODUCT, CatalogItemKind.SERVICE):
            raise ValueError("tipo de item inválido")
        self.unit_price = int(self.unit_price or 0)
        if self.unit_price < 0:
            raise ValueError("preço não pode ser negativo")
        self.stock_qty = parse_qty(self.stock_qty)
        self.min_stock = parse_qty(self.min_stock)
        if self.min_stock < 0:
            raise ValueError("estoque mínimo não pode ser negativo")

    @property
    def low_stock(self) -> bool:
        return (
            self.kind == CatalogItemKind.PRODUCT
            and self.min_stock > 0
            and self.stock_qty <= self.min_stock
        )


@dataclass
class InvoiceItem:
    description: str
    qty: Decimal = Decimal("1")
    unit_price: int = 0  # centavos
    kind: str = "custom"  # product | service | custom | time
    catalog_item_id: int | None = None
    time_entry_id: int | None = None
    tax_code: str = ""
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        if not self.description.strip():
            raise ValueError("descrição do item é obrigatória")
        self.qty = parse_qty(self.qty)
        if self.qty <= 0:
            raise ValueError("quantidade deve ser positiva")
        self.unit_price = int(self.unit_price or 0)
        if self.unit_price < 0:
            raise ValueError("preço unitário não pode ser negativo")

    @property
    def line_total(self) -> int:
        return line_total_cents(self.qty, self.unit_price)


@dataclass
class Invoice:
    favorecido_id: int | None = None
    issue_date: str = ""
    due_date: str = ""
    status: str = InvoiceStatus.DRAFT
    account_id: int | None = None
    category_id: int | None = None
    cost_center_id: int | None = None
    notes: str = ""
    pix_key: str = ""
    pix_txid: str = ""
    pix_status: str = ""  # pending|paid|...
    nfse_protocol: str = ""
    nfse_status: str = ""
    discount_amount: int = 0  # centavos
    items: list[InvoiceItem] = field(default_factory=list)
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        if self.status not in (
            InvoiceStatus.DRAFT,
            InvoiceStatus.OPEN,
            InvoiceStatus.PARTIAL,
            InvoiceStatus.PAID,
            InvoiceStatus.CANCELLED,
        ):
            raise ValueError("status de fatura inválido")
        if self.issue_date:
            parse_iso_date(self.issue_date)
        if self.due_date:
            parse_iso_date(self.due_date)
        self.discount_amount = int(self.discount_amount or 0)
        if self.discount_amount < 0:
            raise ValueError("desconto não pode ser negativo")

    @property
    def subtotal_amount(self) -> int:
        return sum(item.line_total for item in self.items)

    @property
    def total_amount(self) -> int:
        return max(0, self.subtotal_amount - self.discount_amount)


@dataclass
class CardInvoice:
    """Ciclo de fatura de uma conta de cartão (fechamento → vencimento)."""

    account_id: int
    period_start: str = ""
    period_end: str = ""
    due_date: str = ""
    id: int | None = field(default=None, compare=False)


@dataclass
class TimeEntry:
    description: str  # projeto/serviço executado
    work_date: str
    hours: Decimal = Decimal("1")
    hourly_rate: int = 0  # centavos por hora
    favorecido_id: int | None = None
    cost_center_id: int | None = None
    invoice_id: int | None = None  # preenchido ao virar item de fatura
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        if not self.description.strip():
            raise ValueError("descrição do apontamento é obrigatória")
        parse_iso_date(self.work_date)
        self.hours = parse_qty(self.hours)
        if self.hours <= 0:
            raise ValueError("horas devem ser positivas")
        self.hourly_rate = int(self.hourly_rate or 0)
        if self.hourly_rate < 0:
            raise ValueError("valor por hora não pode ser negativo")

    @property
    def amount(self) -> int:
        return line_total_cents(self.hours, self.hourly_rate)
