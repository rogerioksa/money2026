"""Models SQLAlchemy 2.0 (SQLite)."""

from __future__ import annotations

from sqlalchemy import Boolean, ForeignKey, Index, Integer, String, Text, UniqueConstraint
from sqlalchemy import text as sa_text
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column, relationship


class Base(DeclarativeBase):
    pass


class ProfileRow(Base):
    __tablename__ = "profiles"

    id: Mapped[int] = mapped_column(primary_key=True)
    name: Mapped[str] = mapped_column(String(120))
    kind: Mapped[str] = mapped_column(String(20), default="personal")  # personal | business
    cnpj: Mapped[str] = mapped_column(String(20), default="")
    legal_name: Mapped[str] = mapped_column(String(200), default="")  # razão social
    trade_name: Mapped[str] = mapped_column(String(200), default="")  # nome fantasia
    opened_on: Mapped[str] = mapped_column(String(10), default="")  # ISO
    annual_limit: Mapped[int] = mapped_column(Integer, default=8100000)  # R$ 81.000,00
    activity: Mapped[str] = mapped_column(String(20), default="servicos")  # MEI
    active: Mapped[bool] = mapped_column(Boolean, default=True)


class AccountRow(Base):
    __tablename__ = "accounts"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    name: Mapped[str] = mapped_column(String(120))
    type: Mapped[str] = mapped_column(String(20), default="bank")
    initial_balance: Mapped[int] = mapped_column(Integer, default=0)
    active: Mapped[bool] = mapped_column(Boolean, default=True)
    credit_limit: Mapped[int] = mapped_column(Integer, default=0)
    closing_day: Mapped[int | None] = mapped_column(Integer, nullable=True)
    due_day: Mapped[int | None] = mapped_column(Integer, nullable=True)
    loan_rate: Mapped[str] = mapped_column(String(20), default="")  # % a.m. (Decimal texto)
    loan_min_payment: Mapped[int] = mapped_column(Integer, default=0)  # centavos


class CategoryRow(Base):
    __tablename__ = "categories"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    name: Mapped[str] = mapped_column(String(120))
    kind: Mapped[str] = mapped_column(String(10))  # income | expense
    parent_id: Mapped[int | None] = mapped_column(ForeignKey("categories.id"), nullable=True)


class TransactionRow(Base):
    __tablename__ = "transactions"
    __table_args__ = (
        Index("ix_transactions_profile_description", "profile_id", "description"),
        Index(
            "uq_transactions_external_id",
            "profile_id",
            "account_id",
            "external_id",
            unique=True,
            sqlite_where=sa_text("external_id <> ''"),
        ),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    date: Mapped[str] = mapped_column(String(10))  # ISO AAAA-MM-DD
    description: Mapped[str] = mapped_column(String(240), default="")
    account_id: Mapped[int] = mapped_column(ForeignKey("accounts.id"))
    amount: Mapped[int] = mapped_column(Integer)  # centavos, assinado
    category_id: Mapped[int | None] = mapped_column(ForeignKey("categories.id"), nullable=True)
    transfer_account_id: Mapped[int | None] = mapped_column(
        ForeignKey("accounts.id"), nullable=True
    )
    notes: Mapped[str] = mapped_column(Text, default="")
    reconciled: Mapped[bool] = mapped_column(Boolean, default=False)
    reconciled_at: Mapped[str] = mapped_column(String(19), default="", server_default="")
    reconcile_session_id: Mapped[int | None] = mapped_column(
        ForeignKey("reconcile_sessions.id"), nullable=True
    )
    doc_issued: Mapped[bool] = mapped_column(Boolean, default=False)  # MEI: NF emitida
    cost_center_id: Mapped[int | None] = mapped_column(ForeignKey("cost_centers.id"), nullable=True)
    title_id: Mapped[int | None] = mapped_column(ForeignKey("titles.id"), nullable=True)
    external_id: Mapped[str] = mapped_column(String(120), default="", server_default="")
    updated_at: Mapped[str] = mapped_column(String(19), default="", server_default="")

    splits: Mapped[list[SplitRow]] = relationship(
        back_populates="transaction", cascade="all, delete-orphan"
    )


class SplitRow(Base):
    __tablename__ = "splits"

    id: Mapped[int] = mapped_column(primary_key=True)
    transaction_id: Mapped[int] = mapped_column(ForeignKey("transactions.id"))
    category_id: Mapped[int] = mapped_column(ForeignKey("categories.id"))
    amount: Mapped[int] = mapped_column(Integer)
    cost_center_id: Mapped[int | None] = mapped_column(ForeignKey("cost_centers.id"), nullable=True)

    transaction: Mapped[TransactionRow] = relationship(back_populates="splits")


class FavorecidoRow(Base):
    __tablename__ = "favorecidos"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    name: Mapped[str] = mapped_column(String(160))
    kind: Mapped[str] = mapped_column(String(12), default="supplier")
    document: Mapped[str] = mapped_column(String(20), default="")
    phone: Mapped[str] = mapped_column(String(40), default="")
    email: Mapped[str] = mapped_column(String(160), default="")
    notes: Mapped[str] = mapped_column(Text, default="")
    active: Mapped[bool] = mapped_column(Boolean, default=True)
    payment_terms_days: Mapped[int] = mapped_column(Integer, default=0)
    credit_limit: Mapped[int] = mapped_column(Integer, default=0)  # centavos


class TitleRow(Base):
    __tablename__ = "titles"
    __table_args__ = (Index("ix_titles_recurrence_id", "recurrence_id"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    type: Mapped[str] = mapped_column(String(12), default="payable")  # receivable | payable
    description: Mapped[str] = mapped_column(String(240), default="")
    amount: Mapped[int] = mapped_column(Integer)  # centavos
    due_date: Mapped[str] = mapped_column(String(10))  # ISO
    status: Mapped[str] = mapped_column(String(12), default="open")  # open | paid | cancelled
    account_id: Mapped[int | None] = mapped_column(ForeignKey("accounts.id"), nullable=True)
    category_id: Mapped[int | None] = mapped_column(ForeignKey("categories.id"), nullable=True)
    cost_center_id: Mapped[int | None] = mapped_column(
        ForeignKey("cost_centers.id"), nullable=True
    )
    favorecido: Mapped[str] = mapped_column(String(160), default="")
    favorecido_id: Mapped[int | None] = mapped_column(ForeignKey("favorecidos.id"), nullable=True)
    notes: Mapped[str] = mapped_column(Text, default="")
    paid_date: Mapped[str] = mapped_column(String(10), default="")
    paid_amount: Mapped[int] = mapped_column(Integer, default=0)
    # Série de parcelas (consórcio, financiamento, assinatura, aluguel etc.).
    recurrence_id: Mapped[str] = mapped_column(String(32), default="")
    recurrence_kind: Mapped[str] = mapped_column(String(20), default="")
    recurrence_interval: Mapped[str] = mapped_column(String(12), default="")
    installment_no: Mapped[int] = mapped_column(Integer, default=1)
    installment_total: Mapped[int] = mapped_column(Integer, default=1)
    invoice_id: Mapped[int | None] = mapped_column(ForeignKey("invoices.id"), nullable=True)
    card_invoice_id: Mapped[int | None] = mapped_column(
        ForeignKey("card_invoices.id"), nullable=True
    )
    updated_at: Mapped[str] = mapped_column(String(19), default="", server_default="")


class CardInvoiceRow(Base):
    """Fatura de cartão: um ciclo (fechamento→vencimento) de uma conta credit."""

    __tablename__ = "card_invoices"
    __table_args__ = (
        UniqueConstraint("account_id", "period_end", name="uq_card_invoice_account_period"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    account_id: Mapped[int] = mapped_column(ForeignKey("accounts.id"))
    period_start: Mapped[str] = mapped_column(String(10), default="")
    period_end: Mapped[str] = mapped_column(String(10), default="")
    due_date: Mapped[str] = mapped_column(String(10), default="")


class CatalogItemRow(Base):
    __tablename__ = "catalog_items"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    name: Mapped[str] = mapped_column(String(160))
    kind: Mapped[str] = mapped_column(String(12), default="product")  # product | service
    unit_price: Mapped[int] = mapped_column(Integer, default=0)  # centavos
    unit: Mapped[str] = mapped_column(String(20), default="UN")
    description: Mapped[str] = mapped_column(Text, default="")
    tax_code: Mapped[str] = mapped_column(String(60), default="")
    stock_qty: Mapped[str] = mapped_column(String(30), default="0")  # Decimal como texto
    min_stock: Mapped[str] = mapped_column(String(30), default="0")
    active: Mapped[bool] = mapped_column(Boolean, default=True)


class InvoiceRow(Base):
    __tablename__ = "invoices"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    favorecido_id: Mapped[int | None] = mapped_column(ForeignKey("favorecidos.id"), nullable=True)
    issue_date: Mapped[str] = mapped_column(String(10), default="")
    due_date: Mapped[str] = mapped_column(String(10), default="")
    status: Mapped[str] = mapped_column(String(12), default="draft")
    account_id: Mapped[int | None] = mapped_column(ForeignKey("accounts.id"), nullable=True)
    category_id: Mapped[int | None] = mapped_column(ForeignKey("categories.id"), nullable=True)
    cost_center_id: Mapped[int | None] = mapped_column(
        ForeignKey("cost_centers.id"), nullable=True
    )
    notes: Mapped[str] = mapped_column(Text, default="")
    pix_key: Mapped[str] = mapped_column(String(120), default="")
    pix_txid: Mapped[str] = mapped_column(String(40), default="")
    pix_status: Mapped[str] = mapped_column(String(20), default="")
    nfse_protocol: Mapped[str] = mapped_column(String(80), default="")
    nfse_status: Mapped[str] = mapped_column(String(20), default="")
    discount_amount: Mapped[int] = mapped_column(Integer, default=0)  # centavos

    items: Mapped[list[InvoiceItemRow]] = relationship(
        back_populates="invoice", cascade="all, delete-orphan"
    )


class InvoiceItemRow(Base):
    __tablename__ = "invoice_items"

    id: Mapped[int] = mapped_column(primary_key=True)
    invoice_id: Mapped[int] = mapped_column(ForeignKey("invoices.id"))
    catalog_item_id: Mapped[int | None] = mapped_column(
        ForeignKey("catalog_items.id"), nullable=True
    )
    time_entry_id: Mapped[int | None] = mapped_column(
        ForeignKey("time_entries.id"), nullable=True
    )
    description: Mapped[str] = mapped_column(String(240), default="")
    kind: Mapped[str] = mapped_column(String(12), default="custom")
    qty: Mapped[str] = mapped_column(String(30), default="1")  # Decimal como texto
    unit_price: Mapped[int] = mapped_column(Integer, default=0)  # centavos
    tax_code: Mapped[str] = mapped_column(String(60), default="")

    invoice: Mapped[InvoiceRow] = relationship(back_populates="items")


class TimeEntryRow(Base):
    __tablename__ = "time_entries"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    favorecido_id: Mapped[int | None] = mapped_column(ForeignKey("favorecidos.id"), nullable=True)
    cost_center_id: Mapped[int | None] = mapped_column(
        ForeignKey("cost_centers.id"), nullable=True
    )
    description: Mapped[str] = mapped_column(String(240), default="")
    work_date: Mapped[str] = mapped_column(String(10), default="")
    hours: Mapped[str] = mapped_column(String(30), default="0")  # Decimal como texto
    hourly_rate: Mapped[int] = mapped_column(Integer, default=0)  # centavos/hora
    invoice_id: Mapped[int | None] = mapped_column(ForeignKey("invoices.id"), nullable=True)


class InvestmentAssetRow(Base):
    __tablename__ = "investment_assets"
    __table_args__ = (
        UniqueConstraint("profile_id", "ticker", name="uq_investment_asset_ticker"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    ticker: Mapped[str] = mapped_column(String(24))
    name: Mapped[str] = mapped_column(String(160), default="")
    asset_class: Mapped[str] = mapped_column(String(16), default="stock")
    indexator: Mapped[str] = mapped_column(String(16), default="prefixado")
    contracted_rate: Mapped[str] = mapped_column(String(30), default="0")  # Decimal texto
    current_price: Mapped[int | None] = mapped_column(Integer, nullable=True)  # centavos
    active: Mapped[bool] = mapped_column(Boolean, default=True)


class InvestmentEventRow(Base):
    __tablename__ = "investment_events"
    __table_args__ = (
        Index(
            "uq_investment_events_external_id",
            "profile_id",
            "external_id",
            unique=True,
            sqlite_where=sa_text("external_id <> ''"),
        ),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    asset_id: Mapped[int] = mapped_column(ForeignKey("investment_assets.id"))
    date: Mapped[str] = mapped_column(String(10), default="")
    type: Mapped[str] = mapped_column(String(12), default="buy")
    qty: Mapped[str] = mapped_column(String(30), default="0")  # Decimal texto
    unit_price: Mapped[int] = mapped_column(Integer, default=0)  # centavos
    amount: Mapped[int] = mapped_column(Integer, default=0)  # centavos (dividendos/JCP)
    external_id: Mapped[str] = mapped_column(String(120), default="")
    notes: Mapped[str] = mapped_column(Text, default="")


class ReconcileSessionRow(Base):
    __tablename__ = "reconcile_sessions"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    account_id: Mapped[int] = mapped_column(ForeignKey("accounts.id"))
    statement_date: Mapped[str] = mapped_column(String(10), default="")
    statement_balance: Mapped[int] = mapped_column(Integer, default=0)  # centavos
    status: Mapped[str] = mapped_column(String(12), default="open")  # open|closed
    created_at: Mapped[str] = mapped_column(String(19), default="")
    closed_at: Mapped[str] = mapped_column(String(19), default="")


class ScheduledTransactionRow(Base):
    __tablename__ = "scheduled_transactions"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    account_id: Mapped[int] = mapped_column(ForeignKey("accounts.id"))
    category_id: Mapped[int | None] = mapped_column(ForeignKey("categories.id"), nullable=True)
    cost_center_id: Mapped[int | None] = mapped_column(
        ForeignKey("cost_centers.id"), nullable=True
    )
    description: Mapped[str] = mapped_column(String(240), default="")
    amount: Mapped[int] = mapped_column(Integer, default=0)  # centavos assinados
    frequency: Mapped[str] = mapped_column(String(12), default="monthly")
    next_date: Mapped[str] = mapped_column(String(10), default="")
    anchor_date: Mapped[str] = mapped_column(String(10), default="")
    end_date: Mapped[str] = mapped_column(String(10), default="")
    total_count: Mapped[int] = mapped_column(Integer, default=0)
    generated_count: Mapped[int] = mapped_column(Integer, default=0)
    generate_as: Mapped[str] = mapped_column(String(12), default="transaction")
    active: Mapped[bool] = mapped_column(Boolean, default=True)


class AlertRuleRow(Base):
    __tablename__ = "alert_rules"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    type: Mapped[str] = mapped_column(String(20), default="percent_budget")
    scope_type: Mapped[str] = mapped_column(String(12), default="global")
    scope_id: Mapped[int | None] = mapped_column(Integer, nullable=True)
    threshold_pct: Mapped[int] = mapped_column(Integer, default=80)
    min_balance_cents: Mapped[int] = mapped_column(Integer, default=0)
    active: Mapped[bool] = mapped_column(Boolean, default=True)


class OpenFinanceConnectionRow(Base):
    __tablename__ = "open_finance_connections"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    provider: Mapped[str] = mapped_column(String(30), default="mock")
    external_account_id: Mapped[str] = mapped_column(String(120), default="")
    account_id: Mapped[int] = mapped_column(ForeignKey("accounts.id"))
    status: Mapped[str] = mapped_column(String(12), default="active")
    scopes: Mapped[str] = mapped_column(String(200), default="accounts,transactions")
    access_token_enc: Mapped[str] = mapped_column(Text, default="")
    refresh_token_enc: Mapped[str] = mapped_column(Text, default="")
    token_expires_at: Mapped[str] = mapped_column(String(19), default="")
    consent_expires_at: Mapped[str] = mapped_column(String(19), default="")
    created_at: Mapped[str] = mapped_column(String(19), default="")


class CostCenterRow(Base):
    __tablename__ = "cost_centers"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    name: Mapped[str] = mapped_column(String(120))
    active: Mapped[bool] = mapped_column(Boolean, default=True)


class BudgetRow(Base):
    __tablename__ = "budgets"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    year: Mapped[int] = mapped_column(Integer)
    month: Mapped[int] = mapped_column(Integer)
    category_id: Mapped[int] = mapped_column(ForeignKey("categories.id"))
    planned: Mapped[int] = mapped_column(Integer)


class AnnualBudgetRow(Base):
    __tablename__ = "annual_budgets"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    year: Mapped[int] = mapped_column(Integer)
    category_id: Mapped[int] = mapped_column(ForeignKey("categories.id"))
    annual_planned: Mapped[int] = mapped_column(Integer, default=0)


class PurposeCycleRow(Base):
    __tablename__ = "purpose_cycles"

    id: Mapped[int] = mapped_column(primary_key=True)
    profile_id: Mapped[int | None] = mapped_column(ForeignKey("profiles.id"), nullable=True)
    text: Mapped[str] = mapped_column(Text, default="")
    reason: Mapped[str] = mapped_column(Text, default="")
    start_date: Mapped[str] = mapped_column(String(10))  # ISO AAAA-MM-DD
    created_at: Mapped[str] = mapped_column(String(19), default="")


class PurposeCheckinRow(Base):
    __tablename__ = "purpose_checkins"
    __table_args__ = (
        UniqueConstraint("cycle_id", "check_date", "slot", name="uq_purpose_checkin"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    cycle_id: Mapped[int] = mapped_column(ForeignKey("purpose_cycles.id"))
    check_date: Mapped[str] = mapped_column(String(10))  # ISO AAAA-MM-DD
    slot: Mapped[str] = mapped_column(String(10), default="morning")  # morning | evening
    created_at: Mapped[str] = mapped_column(String(19), default="")


class UserRow(Base):
    __tablename__ = "users"

    id: Mapped[int] = mapped_column(primary_key=True)
    username: Mapped[str] = mapped_column(String(120), unique=True)
    password_hash: Mapped[str] = mapped_column(String(255))
    salt: Mapped[str] = mapped_column(String(64))
