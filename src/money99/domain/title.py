"""Títulos a pagar/receber (CAR/CAP) — puro domínio."""

from __future__ import annotations

import calendar
from dataclasses import dataclass, field, replace
from datetime import date, timedelta


class TitleType(str):
    RECEIVABLE = "receivable"
    PAYABLE = "payable"


class TitleStatus(str):
    OPEN = "open"
    PARTIAL = "partial"
    PAID = "paid"
    CANCELLED = "cancelled"


class RecurrenceKind(str):
    """Origem/tipo de um pagamento ou recebimento recorrente."""

    CONSORTIUM = "consortium"  # consórcio
    FINANCING = "financing"  # financiamento
    SUBSCRIPTION = "subscription"  # assinatura/mensalidade
    RENT = "rent"  # aluguel
    OTHER = "other"  # outro pagamento recorrente


RECURRENCE_KINDS = (
    RecurrenceKind.CONSORTIUM,
    RecurrenceKind.FINANCING,
    RecurrenceKind.SUBSCRIPTION,
    RecurrenceKind.RENT,
    RecurrenceKind.OTHER,
)

RECURRENCE_KIND_LABELS = {
    RecurrenceKind.CONSORTIUM: "Consórcio",
    RecurrenceKind.FINANCING: "Financiamento",
    RecurrenceKind.SUBSCRIPTION: "Assinatura",
    RecurrenceKind.RENT: "Aluguel",
    RecurrenceKind.OTHER: "Recorrente",
}


class RecurrenceInterval(str):
    WEEKLY = "weekly"
    BIWEEKLY = "biweekly"
    MONTHLY = "monthly"
    BIMONTHLY = "bimonthly"
    QUARTERLY = "quarterly"
    SEMIANNUAL = "semiannual"
    ANNUAL = "annual"


RECURRENCE_INTERVALS = (
    RecurrenceInterval.WEEKLY,
    RecurrenceInterval.BIWEEKLY,
    RecurrenceInterval.MONTHLY,
    RecurrenceInterval.BIMONTHLY,
    RecurrenceInterval.QUARTERLY,
    RecurrenceInterval.SEMIANNUAL,
    RecurrenceInterval.ANNUAL,
)

RECURRENCE_INTERVAL_LABELS = {
    RecurrenceInterval.WEEKLY: "Semana",
    RecurrenceInterval.BIWEEKLY: "Quinzena",
    RecurrenceInterval.MONTHLY: "Mês",
    RecurrenceInterval.BIMONTHLY: "Bimestre",
    RecurrenceInterval.QUARTERLY: "Trimestre",
    RecurrenceInterval.SEMIANNUAL: "Semestre",
    RecurrenceInterval.ANNUAL: "Ano",
}

_INTERVAL_DAYS = {
    RecurrenceInterval.WEEKLY: 7,
    RecurrenceInterval.BIWEEKLY: 14,
}

_INTERVAL_MONTHS = {
    RecurrenceInterval.MONTHLY: 1,
    RecurrenceInterval.BIMONTHLY: 2,
    RecurrenceInterval.QUARTERLY: 3,
    RecurrenceInterval.SEMIANNUAL: 6,
    RecurrenceInterval.ANNUAL: 12,
}

MAX_INSTALLMENTS = 600


def _parse_iso(value: str) -> date:
    if not isinstance(value, str) or len(value) != 10:
        raise ValueError("data inválida (use AAAA-MM-DD)")
    return date.fromisoformat(value)


def _add_months(start: date, months: int) -> date:
    """Soma meses preservando o dia, limitado ao último dia do mês de destino."""
    total = start.month - 1 + months
    year = start.year + total // 12
    month = total % 12 + 1
    last_day = calendar.monthrange(year, month)[1]
    return date(year, month, min(start.day, last_day))


def add_interval(due_date: str, interval: str, steps: int = 1) -> str:
    """Retorna a data `due_date` avançada em `steps` intervalos.

    Para intervalos mensais, o dia é preservado e limitado ao último dia do mês
    (ex.: 31/01 + 1 mês = 28/02, e + 2 meses volta a 31/03).
    """
    if interval not in RECURRENCE_INTERVALS:
        raise ValueError("intervalo de recorrência inválido")
    if steps < 0:
        raise ValueError("passo de recorrência inválido")
    start = _parse_iso(due_date)
    if interval in _INTERVAL_DAYS:
        return (start + timedelta(days=_INTERVAL_DAYS[interval] * steps)).isoformat()
    return _add_months(start, _INTERVAL_MONTHS[interval] * steps).isoformat()


def validate_recurrence_kind(kind: str) -> str:
    kind = str(kind or "")
    if kind and kind not in RECURRENCE_KINDS:
        raise ValueError("tipo de recorrência inválido")
    return kind


def validate_recurrence_interval(interval: str) -> str:
    interval = str(interval or "")
    if interval and interval not in RECURRENCE_INTERVALS:
        raise ValueError("intervalo de recorrência inválido")
    return interval


@dataclass
class Title:
    type: str  # receivable | payable
    description: str
    amount: int  # centavos, positivo
    due_date: str  # ISO AAAA-MM-DD
    status: str = TitleStatus.OPEN
    account_id: int | None = None
    category_id: int | None = None
    cost_center_id: int | None = None
    favorecido: str = ""
    favorecido_id: int | None = None
    notes: str = ""
    paid_date: str = ""
    paid_amount: int = 0
    recurrence_id: str = ""  # identifica a série de parcelas
    recurrence_kind: str = ""  # consortium | financing | subscription | rent | other
    recurrence_interval: str = ""  # weekly | biweekly | monthly | ...
    installment_no: int = 1
    installment_total: int = 1
    invoice_id: int | None = None  # fatura (Business) que originou este título
    card_invoice_id: int | None = None  # fatura de cartão que contém a parcela
    updated_at: str = ""  # carimbo da última escrita (sync incremental)
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        if self.type not in (TitleType.RECEIVABLE, TitleType.PAYABLE):
            raise ValueError("tipo inválido")
        if not self.description.strip():
            raise ValueError("descrição é obrigatória")
        if self.amount <= 0:
            raise ValueError("valor deve ser positivo")
        _parse_iso(self.due_date)
        if self.status not in (
            TitleStatus.OPEN,
            TitleStatus.PARTIAL,
            TitleStatus.PAID,
            TitleStatus.CANCELLED,
        ):
            raise ValueError("status inválido")
        if self.paid_amount < 0:
            raise ValueError("valor pago não pode ser negativo")

        self.recurrence_kind = validate_recurrence_kind(self.recurrence_kind)
        self.recurrence_interval = validate_recurrence_interval(self.recurrence_interval)
        self.installment_no = int(self.installment_no)
        self.installment_total = int(self.installment_total)
        if self.installment_total < 1:
            raise ValueError("total de parcelas inválido")
        if not 1 <= self.installment_no <= self.installment_total:
            raise ValueError("número da parcela inválido")
        if self.recurrence_id:
            if self.installment_total < 2:
                raise ValueError("a série precisa de pelo menos 2 parcelas")
            if not self.recurrence_interval:
                raise ValueError("intervalo da recorrência é obrigatório")
            if not self.recurrence_kind:
                self.recurrence_kind = RecurrenceKind.OTHER
        elif self.installment_total != 1:
            raise ValueError("parcela avulsa não pode ter total de parcelas")


def build_series(
    base: Title,
    *,
    interval: str,
    count: int,
    recurrence_id: str,
    kind: str = "",
) -> list[Title]:
    """Materializa `count` parcelas a partir de `base`, compartilhando a série."""
    interval = validate_recurrence_interval(interval)
    if not interval:
        raise ValueError("escolha o intervalo da recorrência")
    count = int(count)
    if count < 2:
        raise ValueError("a recorrência precisa de pelo menos 2 parcelas")
    if count > MAX_INSTALLMENTS:
        raise ValueError(f"o máximo é {MAX_INSTALLMENTS} parcelas")
    if not recurrence_id:
        raise ValueError("série sem identificador")
    if base.id is not None:
        raise ValueError("não é possível reaproveitar um título existente em uma série")
    kind = validate_recurrence_kind(kind) or RecurrenceKind.OTHER

    return [
        replace(
            base,
            due_date=add_interval(base.due_date, interval, index),
            recurrence_id=recurrence_id,
            recurrence_kind=kind,
            recurrence_interval=interval,
            installment_no=index + 1,
            installment_total=count,
        )
        for index in range(count)
    ]
