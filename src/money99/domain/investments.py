"""Investimentos (B3) — puro domínio.

Dinheiro em centavos inteiros; quantidades em `Decimal` exato.
Renda variável usa o método brasileiro do custo médio (compras compõem o
preço médio, vendas realizam ganho sobre ele, dividendos/JCP não alteram
o custo, splits ajustam quantidade e preço médio proporcionalmente).
Renda fixa é controlada por lotes (FIFO) com accrual pelo indexador.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from decimal import ROUND_HALF_UP, Decimal

from money99.domain.business import line_total_cents, parse_qty
from money99.domain.money import parse_iso_date


class AssetClass(str):
    STOCK = "stock"
    FII = "fii"
    ETF = "etf"
    BDR = "bdr"
    TREASURY = "treasury"
    CDB = "cdb"
    LCI = "lci"
    LCA = "lca"


VARIABLE_CLASSES = (AssetClass.STOCK, AssetClass.FII, AssetClass.ETF, AssetClass.BDR)
FIXED_CLASSES = (AssetClass.TREASURY, AssetClass.CDB, AssetClass.LCI, AssetClass.LCA)
ALL_CLASSES = VARIABLE_CLASSES + FIXED_CLASSES


class Indexator(str):
    PREFIXED = "prefixado"
    CDI = "cdi"
    IPCA = "ipca"


class EventType(str):
    BUY = "buy"
    SELL = "sell"
    DIVIDEND = "dividend"
    JCP = "jcp"
    SPLIT = "split"


@dataclass
class InvestmentAsset:
    ticker: str
    asset_class: str = AssetClass.STOCK
    name: str = ""
    indexator: str = Indexator.PREFIXED  # só renda fixa
    contracted_rate: Decimal = Decimal("0")  # % a.a. (prefixado/IPCA+) ou % do CDI
    current_price_cents: int | None = None  # cotação manual (renda variável)
    active: bool = True
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        self.ticker = str(self.ticker or "").strip().upper()
        if not self.ticker:
            raise ValueError("ticker é obrigatório")
        if self.asset_class not in ALL_CLASSES:
            raise ValueError("classe de ativo inválida")
        if self.asset_class in FIXED_CLASSES and self.indexator not in (
            Indexator.PREFIXED,
            Indexator.CDI,
            Indexator.IPCA,
        ):
            raise ValueError("indexador inválido para renda fixa")
        if isinstance(self.contracted_rate, float):
            raise ValueError("taxa deve ser decimal exato, nunca float")
        self.contracted_rate = Decimal(str(self.contracted_rate))
        if self.contracted_rate < 0:
            raise ValueError("taxa contratada não pode ser negativa")
        if self.current_price_cents is not None:
            self.current_price_cents = int(self.current_price_cents)
            if self.current_price_cents < 0:
                raise ValueError("cotação não pode ser negativa")

    @property
    def is_variable(self) -> bool:
        return self.asset_class in VARIABLE_CLASSES


@dataclass
class InvestmentEvent:
    asset_id: int
    date: str
    type: str  # buy|sell|dividend|jcp|split
    qty: Decimal = Decimal("0")
    unit_price_cents: int = 0
    amount_cents: int = 0  # dividendos/JCP: total recebido
    external_id: str = ""
    notes: str = ""
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        parse_iso_date(self.date)
        if self.type not in (
            EventType.BUY,
            EventType.SELL,
            EventType.DIVIDEND,
            EventType.JCP,
            EventType.SPLIT,
        ):
            raise ValueError("tipo de evento inválido")
        self.qty = parse_qty(self.qty)
        self.unit_price_cents = int(self.unit_price_cents or 0)
        self.amount_cents = int(self.amount_cents or 0)
        if self.qty < 0 or self.unit_price_cents < 0 or self.amount_cents < 0:
            raise ValueError("valores do evento não podem ser negativos")
        if self.type in (EventType.BUY, EventType.SELL):
            if self.qty <= 0:
                raise ValueError("quantidade deve ser positiva")
            if self.unit_price_cents <= 0:
                raise ValueError("preço unitário deve ser positivo")
        elif self.type == EventType.SPLIT:
            if self.qty <= 0:
                raise ValueError("fator do desdobramento deve ser positivo")
        elif self.amount_cents <= 0 and self.qty <= 0:
            raise ValueError("informe o valor recebido ou a quantidade de referência")

    @property
    def trade_total_cents(self) -> int:
        if self.type in (EventType.BUY, EventType.SELL):
            return line_total_cents(self.qty, self.unit_price_cents)
        return self.amount_cents


@dataclass
class Position:
    asset: InvestmentAsset
    qty: Decimal = Decimal("0")
    avg_cost_cents: Decimal = Decimal("0")  # custo médio por unidade (RV)
    cost_basis_cents: int = 0  # compra - custo dos vendidos (RV) / lotes (RF)
    realized_gain_cents: int = 0
    income_cents: int = 0  # dividendos + JCP
    # Lotes FIFO da renda fixa: [data_iso, qty_restante, unit_price_cents]
    lots: list[list] = field(default_factory=list)


def compute_position(asset: InvestmentAsset, events: list[InvestmentEvent]) -> Position:
    """Reconstrói a posição a partir dos eventos em ordem cronológica."""
    ordered = sorted(events, key=lambda e: (e.date, e.id or 0))
    pos = Position(asset=asset)
    total_cost = Decimal("0")  # custo total das compras (RV, em centavos exatos)
    for event in ordered:
        if asset.is_variable:
            if event.type == EventType.BUY:
                total_cost += Decimal(event.trade_total_cents)
                pos.qty += event.qty
                if pos.qty > 0:
                    pos.avg_cost_cents = total_cost / pos.qty
            elif event.type == EventType.SELL:
                if event.qty > pos.qty:
                    raise ValueError(
                        f"venda maior que a posição em {asset.ticker}"
                    )
                pos.realized_gain_cents += (
                    event.trade_total_cents
                    - int(pos.avg_cost_cents * event.qty)
                )
                pos.qty -= event.qty
                total_cost -= pos.avg_cost_cents * event.qty
                if pos.qty == 0:
                    total_cost = Decimal("0")
                    pos.avg_cost_cents = Decimal("0")
            elif event.type == EventType.SPLIT:
                if pos.qty > 0:
                    pos.qty *= event.qty
                    total_cost = total_cost  # custo total preservado
                    pos.avg_cost_cents = total_cost / pos.qty if pos.qty > 0 else Decimal("0")
            elif event.type in (EventType.DIVIDEND, EventType.JCP):
                pos.income_cents += event.amount_cents or event.trade_total_cents
        else:
            # Renda fixa: lotes FIFO.
            if event.type == EventType.BUY:
                pos.lots.append([event.date, event.qty, event.unit_price_cents])
                pos.qty += event.qty
            elif event.type == EventType.SELL:
                remaining = event.qty
                proceeds = event.trade_total_cents
                cost_sold = 0
                while remaining > 0 and pos.lots:
                    lot_date, lot_qty, lot_price = pos.lots[0]
                    take = min(lot_qty, remaining)
                    cost_sold += line_total_cents(take, lot_price)
                    lot_qty -= take
                    remaining -= take
                    if lot_qty <= 0:
                        pos.lots.pop(0)
                    else:
                        pos.lots[0] = [lot_date, lot_qty, lot_price]
                if remaining > 0:
                    raise ValueError(f"venda maior que a posição em {asset.ticker}")
                pos.realized_gain_cents += proceeds - cost_sold
                pos.qty -= event.qty
            elif event.type == EventType.SPLIT:
                for lot in pos.lots:
                    lot[1] = lot[1] * event.qty
                pos.qty *= event.qty
            elif event.type in (EventType.DIVIDEND, EventType.JCP):
                pos.income_cents += event.amount_cents or event.trade_total_cents
    if asset.is_variable:
        pos.cost_basis_cents = (
            int(total_cost.quantize(Decimal("1"), rounding=ROUND_HALF_UP))
            if total_cost
            else 0
        )
    else:
        pos.cost_basis_cents = sum(
            line_total_cents(qty, price) for _d, qty, price in pos.lots
        )
        if pos.qty > 0:
            pos.avg_cost_cents = (
                Decimal(pos.cost_basis_cents) / pos.qty if pos.qty else Decimal("0")
            )
    return pos
