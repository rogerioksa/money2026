"""Repository — mapeamento entre rows SQLAlchemy e objetos de domínio.

Escopo por perfil: instancie `Repository(session, profile_id)` para que todas as
consultas de contas/categorias/transações/orçamentos fiquem restritas ao perfil.
`profile_id=None` opera sem filtro (uso interno/migração e testes de baixo nível).
"""

from __future__ import annotations

from datetime import date, datetime

from sqlalchemy import case, delete, func, select, update
from sqlalchemy.orm import Session

from money99.db.models import (
    AccountRow,
    AlertRuleRow,
    AnnualBudgetRow,
    BudgetRow,
    CardInvoiceRow,
    CatalogItemRow,
    CategoryRow,
    CostCenterRow,
    FavorecidoRow,
    InvestmentAssetRow,
    InvestmentEventRow,
    InvoiceItemRow,
    InvoiceRow,
    OpenFinanceConnectionRow,
    ProfileRow,
    PurposeCheckinRow,
    PurposeCycleRow,
    ReconcileSessionRow,
    ScheduledTransactionRow,
    SplitRow,
    TimeEntryRow,
    TitleRow,
    TransactionRow,
    UserRow,
)
from money99.domain.account import Account, AccountType
from money99.domain.alerts import AlertRule
from money99.domain.business import (
    CardInvoice,
    CatalogItem,
    Invoice,
    InvoiceItem,
    TimeEntry,
    parse_qty,
)
from money99.domain.cost_center import CostCenter
from money99.domain.favorecido import Favorecido
from money99.domain.investments import InvestmentAsset, InvestmentEvent
from money99.domain.open_finance import OpenFinanceConnection
from money99.domain.profile import Profile, ProfileKind
from money99.domain.purpose import PurposeCheckin, PurposeCycle
from money99.domain.reconcile import ReconcileSession
from money99.domain.scheduled import ScheduledTransaction
from money99.domain.title import Title
from money99.domain.transaction import Split, Transaction

_SCOPED_TABLES = (
    AccountRow,
    CategoryRow,
    TransactionRow,
    BudgetRow,
    CostCenterRow,
    FavorecidoRow,
    TitleRow,
    AnnualBudgetRow,
    PurposeCycleRow,
    CatalogItemRow,
    InvoiceRow,
    TimeEntryRow,
    CardInvoiceRow,
    InvestmentAssetRow,
    InvestmentEventRow,
    ReconcileSessionRow,
    ScheduledTransactionRow,
    AlertRuleRow,
    OpenFinanceConnectionRow,
)


def _activity_value(activity) -> str:
    if isinstance(activity, (list, tuple)):
        values = [getattr(item, "value", item) or "servicos" for item in activity]
        return ",".join(values) if values else "servicos"
    return getattr(activity, "value", activity) or "servicos"


def _most_common(values):
    """Valor não-nulo mais frequente de um iterável (None se não houver)."""
    counts: dict[object, int] = {}
    for value in values:
        if value is None:
            continue
        if isinstance(value, str) and not value.strip():
            continue
        counts[value] = counts.get(value, 0) + 1
    if not counts:
        return None
    return max(counts, key=lambda key: counts[key])


def _now_stamp() -> str:
    return datetime.now().strftime("%Y-%m-%d %H:%M:%S")


def _norm_text(value, *, default: str = "") -> str:
    """Normaliza texto de conteúdo do usuário para maiúsculas."""
    if value is None:
        return default
    if not isinstance(value, str):
        value = str(value)
    return value.strip().upper()


class Repository:
    def __init__(self, session: Session, profile_id: int | None = None):
        self.session = session
        self.profile_id = profile_id

    def _scope(self, stmt, model):
        if self.profile_id is not None and model in _SCOPED_TABLES:
            stmt = stmt.where(model.profile_id == self.profile_id)
        return stmt

    # --- perfis ---

    def list_profiles(self, *, active_only: bool = False) -> list[Profile]:
        stmt = select(ProfileRow).order_by(ProfileRow.name)
        if active_only:
            stmt = stmt.where(ProfileRow.active.is_(True))
        return [self._to_profile(row) for row in self.session.scalars(stmt)]

    def get_profile(self, profile_id: int) -> Profile:
        row = self.session.get(ProfileRow, profile_id)
        if row is None:
            raise LookupError(f"perfil {profile_id} não encontrado")
        return self._to_profile(row)

    def add_profile(self, profile: Profile) -> Profile:
        row = ProfileRow(
            name=_norm_text(profile.name),
            kind=profile.kind.value,
            cnpj=_norm_text(profile.cnpj),
            legal_name=_norm_text(profile.legal_name),
            trade_name=_norm_text(profile.trade_name),
            opened_on=profile.opened_on,
            annual_limit=profile.annual_limit,
            activity=_activity_value(profile.activity),
            active=profile.active,
        )
        self.session.add(row)
        self.session.flush()
        return self._to_profile(row)

    def update_profile(self, profile: Profile) -> Profile:
        if profile.id is None:
            raise ValueError("perfil sem id")
        row = self.session.get(ProfileRow, profile.id)
        if row is None:
            raise LookupError(f"perfil {profile.id} não encontrado")
        row.name = _norm_text(profile.name)
        row.kind = profile.kind.value
        row.cnpj = _norm_text(profile.cnpj)
        row.legal_name = _norm_text(profile.legal_name)
        row.trade_name = _norm_text(profile.trade_name)
        row.opened_on = profile.opened_on
        row.annual_limit = profile.annual_limit
        row.activity = _activity_value(profile.activity)
        row.active = profile.active
        return self._to_profile(row)

    def delete_profile(self, profile_id: int) -> None:
        row = self.session.get(ProfileRow, profile_id)
        if row is None:
            raise LookupError(f"perfil {profile_id} não encontrado")
        if self.session.scalar(select(func.count()).select_from(ProfileRow)) <= 1:
            raise ValueError("não é possível excluir o único perfil")
        for model in (AccountRow, TransactionRow, TitleRow, FavorecidoRow,
                      CostCenterRow, BudgetRow, CategoryRow, AnnualBudgetRow,
                      CatalogItemRow, InvoiceRow, TimeEntryRow, CardInvoiceRow,
                      InvestmentAssetRow, InvestmentEventRow,
                      ReconcileSessionRow, ScheduledTransactionRow, AlertRuleRow,
                      OpenFinanceConnectionRow):
            used = self.session.scalar(
                select(func.count()).select_from(model).where(
                    model.profile_id == profile_id
                )
            ) or 0
            if used and model in (AccountRow, TransactionRow, TitleRow):
                raise ValueError("perfil possui dados; desative em vez de excluir")
        self.session.execute(
            delete(InvoiceItemRow).where(
                InvoiceItemRow.invoice_id.in_(
                    select(InvoiceRow.id).where(InvoiceRow.profile_id == profile_id)
                )
            )
        )
        for model in (BudgetRow, CategoryRow, CostCenterRow, FavorecidoRow,
                      TitleRow, AnnualBudgetRow, TransactionRow, AccountRow,
                      InvoiceRow, TimeEntryRow, CatalogItemRow,
                      CardInvoiceRow, InvestmentEventRow, InvestmentAssetRow,
                      ReconcileSessionRow, ScheduledTransactionRow, AlertRuleRow,
                      OpenFinanceConnectionRow):
            self.session.query(model).filter(model.profile_id == profile_id).delete()
        self.session.delete(row)

    # --- contas ---

    def list_accounts(self, *, active_only: bool = False) -> list[Account]:
        stmt = select(AccountRow).order_by(AccountRow.name)
        stmt = self._scope(stmt, AccountRow)
        if active_only:
            stmt = stmt.where(AccountRow.active.is_(True))
        return [self._to_account(row) for row in self.session.scalars(stmt)]

    def get_account(self, account_id: int) -> Account:
        row = self.session.get(AccountRow, account_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"conta {account_id} não encontrada")
        return self._to_account(row)

    def add_account(self, account: Account) -> Account:
        row = AccountRow(
            profile_id=self.profile_id,
            name=_norm_text(account.name),
            type=account.type.value,
            initial_balance=account.initial_balance,
            active=account.active,
            credit_limit=account.credit_limit,
            closing_day=account.closing_day,
            due_day=account.due_day,
            loan_rate=str(account.loan_monthly_rate),
            loan_min_payment=account.loan_min_payment,
        )
        self.session.add(row)
        self.session.flush()
        return self._to_account(row)

    def update_account(self, account: Account) -> Account:
        if account.id is None:
            raise ValueError("conta sem id")
        row = self.session.get(AccountRow, account.id)
        if row is None:
            raise LookupError(f"conta {account.id} não encontrada")
        row.name = _norm_text(account.name)
        row.type = account.type.value
        row.initial_balance = account.initial_balance
        row.active = account.active
        row.credit_limit = account.credit_limit
        row.closing_day = account.closing_day
        row.due_day = account.due_day
        row.loan_rate = str(account.loan_monthly_rate)
        row.loan_min_payment = account.loan_min_payment
        return self._to_account(row)

    def delete_account(self, account_id: int) -> None:
        row = self.session.get(AccountRow, account_id)
        if row is None:
            raise LookupError(f"conta {account_id} não encontrada")
        used = self.session.scalar(
            select(func.count())
            .select_from(TransactionRow)
            .where(
                (TransactionRow.account_id == account_id)
                | (TransactionRow.transfer_account_id == account_id)
            )
        ) or self.session.scalar(
            select(func.count())
            .select_from(CardInvoiceRow)
            .where(CardInvoiceRow.account_id == account_id)
        )
        if used:
            raise ValueError("conta possui transações; desative em vez de excluir")
        self.session.delete(row)

    def account_balances(self, account_id: int, *, as_of: str | None = None) -> dict:
        """Saldo até `as_of` (padrão: hoje) e lançamentos futuros.

        `balance` considera apenas transações com data <= hoje; `future` é o
        efeito líquido das transações com data posterior (transferências entram
        com o sinal invertido na conta de destino).
        """
        account = self.get_account(account_id)
        cutoff = as_of or date.today().isoformat()

        def totals(column) -> tuple[int, int]:
            current = func.coalesce(func.sum(
                case((TransactionRow.date <= cutoff, TransactionRow.amount), else_=0)
            ), 0)
            future = func.coalesce(func.sum(
                case((TransactionRow.date > cutoff, TransactionRow.amount), else_=0)
            ), 0)
            stmt = select(current, future).where(column)
            if self.profile_id is not None:
                stmt = stmt.where(TransactionRow.profile_id == self.profile_id)
            row = self.session.execute(stmt).one()
            return int(row[0] or 0), int(row[1] or 0)

        outgoing_current, outgoing_future = totals(TransactionRow.account_id == account_id)
        incoming_current, incoming_future = totals(
            TransactionRow.transfer_account_id == account_id
        )
        return {
            "balance": account.initial_balance + outgoing_current - incoming_current,
            "future": outgoing_future - incoming_future,
        }

    def account_balance(self, account_id: int, *, as_of: str | None = None) -> int:
        return self.account_balances(account_id, as_of=as_of)["balance"]

    def account_future_balance(self, account_id: int, *, as_of: str | None = None) -> int:
        return self.account_balances(account_id, as_of=as_of)["future"]

    # --- categorias ---

    def list_categories(self, kind: str | None = None) -> list[CategoryRow]:
        stmt = select(CategoryRow).order_by(CategoryRow.kind, CategoryRow.name)
        stmt = self._scope(stmt, CategoryRow)
        if kind:
            stmt = stmt.where(CategoryRow.kind == kind)
        return list(self.session.scalars(stmt))

    def get_category(self, category_id: int) -> CategoryRow:
        row = self.session.get(CategoryRow, category_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"categoria {category_id} não encontrada")
        return row

    def add_category(self, name: str, kind: str, parent_id: int | None = None) -> CategoryRow:
        if kind not in ("income", "expense"):
            raise ValueError(f"kind inválido: {kind!r}")
        if parent_id is not None:
            parent = self.get_category(parent_id)
            if parent.kind != kind:
                raise ValueError("a categoria pai deve ser do mesmo tipo (receita/despesa)")
        row = CategoryRow(
            profile_id=self.profile_id, name=_norm_text(name), kind=kind, parent_id=parent_id
        )
        self.session.add(row)
        self.session.flush()
        return row

    def seed_default_categories(self, profile_id: int) -> None:
        """Insere as categorias padrão para um perfil recém-criado."""
        from money99.db.session import DEFAULT_CATEGORIES

        existing = self.session.scalar(
            select(func.count())
            .select_from(CategoryRow)
            .where(CategoryRow.profile_id == profile_id)
        ) or 0
        if existing:
            return
        for name, kind in DEFAULT_CATEGORIES:
            self.session.add(
                CategoryRow(profile_id=profile_id, name=name, kind=kind, parent_id=None)
            )
        self.session.flush()

    # --- transações ---

    def add_transaction(self, txn: Transaction) -> Transaction:
        txn.validate()
        self._check_refs(txn)
        row = TransactionRow(
            profile_id=self.profile_id,
            date=txn.date,
            description=_norm_text(txn.description),
            account_id=txn.account_id,
            amount=txn.amount,
            category_id=txn.category_id,
            transfer_account_id=txn.transfer_account_id,
            notes=_norm_text(txn.notes),
            reconciled=txn.reconciled,
            reconciled_at=txn.reconciled_at or "",
            reconcile_session_id=txn.reconcile_session_id,
            doc_issued=txn.doc_issued,
            cost_center_id=txn.cost_center_id,
            title_id=txn.title_id,
            external_id=txn.external_id or "",
            updated_at=txn.updated_at or _now_stamp(),
        )
        for split in txn.splits:
            row.splits.append(
                SplitRow(
                    category_id=split.category_id,
                    amount=split.amount,
                    cost_center_id=split.cost_center_id,
                )
            )
        self.session.add(row)
        self.session.flush()
        return self._to_transaction(row)

    def update_transaction(self, txn: Transaction) -> Transaction:
        if txn.id is None:
            raise ValueError("transação sem id")
        txn.validate()
        self._check_refs(txn)
        row = self.session.get(TransactionRow, txn.id)
        if row is None:
            raise LookupError(f"transação {txn.id} não encontrada")
        self._assert_not_locked(row)
        was_reconciled = bool(row.reconciled)
        row.date = txn.date
        row.description = _norm_text(txn.description)
        row.account_id = txn.account_id
        row.amount = txn.amount
        row.category_id = txn.category_id
        row.transfer_account_id = txn.transfer_account_id
        row.notes = _norm_text(txn.notes)
        row.reconciled = txn.reconciled
        if txn.reconciled and not was_reconciled:
            row.reconciled_at = _now_stamp()
        elif not txn.reconciled:
            row.reconciled_at = ""
            row.reconcile_session_id = None
        row.doc_issued = txn.doc_issued
        row.cost_center_id = txn.cost_center_id
        row.title_id = txn.title_id
        row.external_id = txn.external_id or row.external_id or ""
        row.updated_at = _now_stamp()
        row.splits.clear()
        for split in txn.splits:
            row.splits.append(
                SplitRow(
                    category_id=split.category_id,
                    amount=split.amount,
                    cost_center_id=split.cost_center_id,
                )
            )
        return self._to_transaction(row)

    def delete_transaction(self, txn_id: int) -> None:
        row = self.session.get(TransactionRow, txn_id)
        if row is None:
            raise LookupError(f"transação {txn_id} não encontrada")
        self._assert_not_locked(row)
        self.session.delete(row)

    def get_transaction(self, txn_id: int) -> Transaction:
        row = self.session.get(TransactionRow, txn_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"transação {txn_id} não encontrada")
        return self._to_transaction(row)

    @staticmethod
    def _description_matches(item, needle: str) -> bool:
        return (getattr(item, "description", "") or "").strip().upper() == needle

    def suggest_link(self, description: str) -> dict:
        """Sugere categoria e centro de custo a partir da descrição.

        Categoria e centro são resolvidos de forma independente: o vínculo
        principal é descrição -> categoria; o centro de custo é um complemento
        e não impede a sugestão da categoria (nem vice-versa).
        """
        result = {"category_id": None, "cost_center_id": None}
        needle = (description or "").strip().upper()
        if not needle:
            return result
        categories = []
        cost_centers = []
        for txn in self.list_transactions():
            if not self._description_matches(txn, needle):
                continue
            if txn.category_id is not None:
                categories.append(txn.category_id)
            elif txn.splits:
                categories.extend(
                    split.category_id for split in txn.splits
                    if split.category_id is not None
                )
            if txn.cost_center_id is not None:
                cost_centers.append(txn.cost_center_id)
            elif txn.splits:
                cost_centers.extend(
                    split.cost_center_id for split in txn.splits
                    if split.cost_center_id is not None
                )
        result["category_id"] = _most_common(categories)
        result["cost_center_id"] = _most_common(cost_centers)
        return result

    def _description_index(self, model, query: str, limit: int) -> list[dict]:
        """Agrupa descrições distintas de uma tabela para autocomplete.

        `limit=0` retorna todas as descrições. Quando há busca, prioriza as que
        começam com o termo e depois as mais usadas.
        """
        try:
            limit = int(limit)
        except (TypeError, ValueError):
            limit = 0
        limit = min(limit, 10000) if limit > 0 else None

        uses = func.count(model.id)
        stmt = (
            select(model.description, uses.label("uses"))
            .where(model.description.is_not(None))
            .where(func.trim(model.description) != "")
            .group_by(model.description)
            .limit(limit)
        )
        stmt = self._scope(stmt, model)

        needle = (query or "").strip().upper()
        if needle:
            upper_desc = func.upper(model.description)
            stmt = stmt.where(upper_desc.contains(needle, autoescape=True))
            stmt = stmt.order_by(
                case((upper_desc.startswith(needle, autoescape=True), 0), else_=1),
                uses.desc(),
                model.description.asc(),
            )
        else:
            stmt = stmt.order_by(uses.desc(), model.description.asc())

        return [
            {"description": description, "count": int(count)}
            for description, count in self.session.execute(stmt)
        ]

    def list_descriptions(self, query: str = "", limit: int = 20) -> list[dict]:
        """Índice de descrições do extrato para autocomplete."""
        return self._description_index(TransactionRow, query, limit)

    def list_title_descriptions(self, query: str = "", limit: int = 0) -> list[dict]:
        """Índice de descrições dos títulos (CAR/CAP) para autocomplete."""
        return self._description_index(TitleRow, query, limit)

    def suggest_title_link(self, description: str) -> dict:
        """Sugere vínculos para títulos (CAR/CAP).

        Usa o histórico de títulos com a mesma descrição e, quando não houver
        categoria/centro ali, recorre ao histórico de transações.
        """
        result = {
            "category_id": None,
            "cost_center_id": None,
        }
        needle = (description or "").strip().upper()
        if not needle:
            return result
        titles = [t for t in self.list_titles() if self._description_matches(t, needle)]
        if titles:
            result["category_id"] = _most_common(t.category_id for t in titles)
            result["cost_center_id"] = _most_common(t.cost_center_id for t in titles)
        txn_link = self.suggest_link(description)
        if result["category_id"] is None:
            result["category_id"] = txn_link["category_id"]
        if result["cost_center_id"] is None:
            result["cost_center_id"] = txn_link["cost_center_id"]
        return result

    def list_transactions(
        self,
        *,
        account_id: int | None = None,
        category_id: int | None = None,
        start: str | None = None,
        end: str | None = None,
        reconciled: bool | None = None,
    ) -> list[Transaction]:
        stmt = select(TransactionRow).order_by(TransactionRow.date.desc(), TransactionRow.id.desc())
        stmt = self._scope(stmt, TransactionRow)
        if account_id is not None:
            stmt = stmt.where(
                (TransactionRow.account_id == account_id)
                | (TransactionRow.transfer_account_id == account_id)
            )
        if category_id is not None:
            stmt = stmt.where(
                (TransactionRow.category_id == category_id)
                | (TransactionRow.id.in_(select(SplitRow.transaction_id).where(
                    SplitRow.category_id == category_id
                )))
            )
        if start:
            stmt = stmt.where(TransactionRow.date >= start)
        if end:
            stmt = stmt.where(TransactionRow.date <= end)
        if reconciled is not None:
            stmt = stmt.where(TransactionRow.reconciled.is_(reconciled))
        return [self._to_transaction(row) for row in self.session.scalars(stmt)]

    def _assert_not_locked(self, row: TransactionRow) -> None:
        """Transação de sessão de conciliação fechada é imutável."""
        session_id = getattr(row, "reconcile_session_id", None)
        if session_id is None:
            return
        session_row = self.session.get(ReconcileSessionRow, session_id)
        if session_row is not None and session_row.status == "closed":
            raise ValueError(
                "transação de conciliação fechada; reabra a sessão para alterar"
            )

    def set_reconciled(
        self, txn_id: int, reconciled: bool, *, session_id: int | None = None
    ) -> None:
        row = self.session.get(TransactionRow, txn_id)
        if row is None:
            raise LookupError(f"transação {txn_id} não encontrada")
        self._assert_not_locked(row)
        row.reconciled = reconciled
        if reconciled:
            row.reconciled_at = _now_stamp()
            row.reconcile_session_id = session_id
        else:
            row.reconciled_at = ""
            row.reconcile_session_id = None

    def set_transaction_title(
        self,
        txn_id: int,
        title_id: int | None,
        *,
        reconciled: bool | None = None,
    ) -> None:
        """Vincula/desvincula uma transação a um título sem mexer no título."""
        row = self.session.get(TransactionRow, txn_id)
        if row is None:
            raise LookupError(f"transação {txn_id} não encontrada")
        self._assert_not_locked(row)
        row.title_id = title_id
        if reconciled is not None:
            row.reconciled = reconciled
            if reconciled:
                row.reconciled_at = _now_stamp()
            else:
                row.reconciled_at = ""
                row.reconcile_session_id = None

    # --- sessões de conciliação -------------------------------

    def create_reconcile_session(self, session_obj: ReconcileSession) -> ReconcileSession:
        self.get_account(session_obj.account_id)
        stmt = select(ReconcileSessionRow).where(
            ReconcileSessionRow.account_id == session_obj.account_id,
            ReconcileSessionRow.status == "open",
        )
        stmt = self._scope(stmt, ReconcileSessionRow)
        if self.session.scalar(stmt) is not None:
            raise ValueError("já existe uma conciliação aberta para esta conta")
        row = ReconcileSessionRow(
            profile_id=self.profile_id,
            account_id=session_obj.account_id,
            statement_date=session_obj.statement_date,
            statement_balance=session_obj.statement_balance,
            status="open",
            created_at=_now_stamp(),
            closed_at="",
        )
        self.session.add(row)
        self.session.flush()
        return self._to_reconcile_session(row)

    def get_reconcile_session(self, session_id: int) -> ReconcileSession:
        row = self.session.get(ReconcileSessionRow, session_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"conciliação {session_id} não encontrada")
        return self._to_reconcile_session(row)

    def list_reconcile_sessions(
        self, *, account_id: int | None = None
    ) -> list[ReconcileSession]:
        stmt = (
            select(ReconcileSessionRow)
            .order_by(ReconcileSessionRow.statement_date.desc(), ReconcileSessionRow.id.desc())
        )
        stmt = self._scope(stmt, ReconcileSessionRow)
        if account_id is not None:
            stmt = stmt.where(ReconcileSessionRow.account_id == account_id)
        return [self._to_reconcile_session(row) for row in self.session.scalars(stmt)]

    def set_reconcile_session_status(self, session_id: int, status: str) -> ReconcileSession:
        row = self.session.get(ReconcileSessionRow, session_id)
        if row is None:
            raise LookupError(f"conciliação {session_id} não encontrada")
        row.status = status
        row.closed_at = _now_stamp() if status == "closed" else ""
        self.session.flush()
        return self._to_reconcile_session(row)

    def _to_reconcile_session(self, row: ReconcileSessionRow) -> ReconcileSession:
        return ReconcileSession(
            id=row.id,
            account_id=row.account_id,
            statement_date=row.statement_date or "",
            statement_balance=row.statement_balance or 0,
            status=row.status or "open",
            created_at=row.created_at or "",
            closed_at=row.closed_at or "",
        )

    # --- transações agendadas ---------------------------------

    def list_scheduled(self, *, active_only: bool = False) -> list[ScheduledTransaction]:
        stmt = select(ScheduledTransactionRow).order_by(
            ScheduledTransactionRow.next_date, ScheduledTransactionRow.id
        )
        stmt = self._scope(stmt, ScheduledTransactionRow)
        if active_only:
            stmt = stmt.where(ScheduledTransactionRow.active.is_(True))
        return [self._to_scheduled(row) for row in self.session.scalars(stmt)]

    def get_scheduled(self, scheduled_id: int) -> ScheduledTransaction:
        row = self.session.get(ScheduledTransactionRow, scheduled_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"agendamento {scheduled_id} não encontrado")
        return self._to_scheduled(row)

    def add_scheduled(self, item: ScheduledTransaction) -> ScheduledTransaction:
        self._check_scheduled_refs(item)
        row = ScheduledTransactionRow(
            profile_id=self.profile_id,
            account_id=item.account_id,
            category_id=item.category_id,
            cost_center_id=item.cost_center_id,
            description=_norm_text(item.description),
            amount=item.amount,
            frequency=item.frequency,
            next_date=item.next_date,
            anchor_date=item.anchor_date or item.next_date,
            end_date=item.end_date or "",
            total_count=item.total_count,
            generated_count=item.generated_count,
            generate_as=item.generate_as,
            active=item.active,
        )
        self.session.add(row)
        self.session.flush()
        return self._to_scheduled(row)

    def update_scheduled(self, item: ScheduledTransaction) -> ScheduledTransaction:
        if item.id is None:
            raise ValueError("agendamento sem id")
        row = self.session.get(ScheduledTransactionRow, item.id)
        if row is None:
            raise LookupError(f"agendamento {item.id} não encontrado")
        self._check_scheduled_refs(item)
        row.account_id = item.account_id
        row.category_id = item.category_id
        row.cost_center_id = item.cost_center_id
        row.description = _norm_text(item.description)
        row.amount = item.amount
        row.frequency = item.frequency
        row.next_date = item.next_date
        row.anchor_date = item.anchor_date or row.anchor_date or item.next_date
        row.end_date = item.end_date or ""
        row.total_count = item.total_count
        row.generated_count = item.generated_count
        row.generate_as = item.generate_as
        row.active = item.active
        self.session.flush()
        return self._to_scheduled(row)

    def delete_scheduled(self, scheduled_id: int) -> None:
        row = self.session.get(ScheduledTransactionRow, scheduled_id)
        if row is None:
            raise LookupError(f"agendamento {scheduled_id} não encontrado")
        self.session.delete(row)

    def _check_scheduled_refs(self, item: ScheduledTransaction) -> None:
        self.get_account(item.account_id)
        if item.category_id is not None:
            self.get_category(item.category_id)
        if item.cost_center_id is not None:
            self.get_cost_center(item.cost_center_id)

    def _to_scheduled(self, row: ScheduledTransactionRow) -> ScheduledTransaction:
        return ScheduledTransaction(
            id=row.id,
            account_id=row.account_id,
            category_id=row.category_id,
            cost_center_id=row.cost_center_id,
            description=row.description or "",
            amount=row.amount or 0,
            frequency=row.frequency or "monthly",
            next_date=row.next_date or "",
            anchor_date=row.anchor_date or row.next_date or "",
            end_date=row.end_date or "",
            total_count=row.total_count or 0,
            generated_count=row.generated_count or 0,
            generate_as=row.generate_as or "transaction",
            profile_id=row.profile_id,
            active=bool(row.active),
        )

    # --- regras de alerta (Advisor) ----------------------------

    def list_alert_rules(self, *, active_only: bool = False) -> list[AlertRule]:
        stmt = select(AlertRuleRow).order_by(AlertRuleRow.id)
        stmt = self._scope(stmt, AlertRuleRow)
        if active_only:
            stmt = stmt.where(AlertRuleRow.active.is_(True))
        return [self._to_alert_rule(row) for row in self.session.scalars(stmt)]

    def get_alert_rule(self, rule_id: int) -> AlertRule:
        row = self.session.get(AlertRuleRow, rule_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"regra de alerta {rule_id} não encontrada")
        return self._to_alert_rule(row)

    def add_alert_rule(self, rule: AlertRule) -> AlertRule:
        self._check_alert_refs(rule)
        row = AlertRuleRow(
            profile_id=self.profile_id,
            type=rule.type,
            scope_type=rule.scope_type,
            scope_id=rule.scope_id,
            threshold_pct=rule.threshold_pct,
            min_balance_cents=rule.min_balance_cents,
            active=rule.active,
        )
        self.session.add(row)
        self.session.flush()
        return self._to_alert_rule(row)

    def update_alert_rule(self, rule: AlertRule) -> AlertRule:
        if rule.id is None:
            raise ValueError("regra sem id")
        row = self.session.get(AlertRuleRow, rule.id)
        if row is None:
            raise LookupError(f"regra de alerta {rule.id} não encontrada")
        self._check_alert_refs(rule)
        row.type = rule.type
        row.scope_type = rule.scope_type
        row.scope_id = rule.scope_id
        row.threshold_pct = rule.threshold_pct
        row.min_balance_cents = rule.min_balance_cents
        row.active = rule.active
        self.session.flush()
        return self._to_alert_rule(row)

    def delete_alert_rule(self, rule_id: int) -> None:
        row = self.session.get(AlertRuleRow, rule_id)
        if row is None:
            raise LookupError(f"regra de alerta {rule_id} não encontrada")
        self.session.delete(row)

    def _check_alert_refs(self, rule: AlertRule) -> None:
        if rule.scope_type == "category" and rule.scope_id is not None:
            self.get_category(rule.scope_id)
        if rule.scope_type == "account" and rule.scope_id is not None:
            self.get_account(rule.scope_id)

    def _to_alert_rule(self, row: AlertRuleRow) -> AlertRule:
        return AlertRule(
            id=row.id,
            type=row.type or "percent_budget",
            scope_type=row.scope_type or "global",
            scope_id=row.scope_id,
            threshold_pct=row.threshold_pct or 80,
            min_balance_cents=row.min_balance_cents or 0,
            active=bool(row.active),
        )

    def _check_refs(self, txn: Transaction) -> None:
        self.get_account(txn.account_id)
        if txn.transfer_account_id is not None:
            self.get_account(txn.transfer_account_id)
        if txn.category_id is not None:
            self.get_category(txn.category_id)
        if txn.cost_center_id is not None:
            self.get_cost_center(txn.cost_center_id)
        if txn.title_id is not None:
            self.get_title(txn.title_id)
        for split in txn.splits:
            self.get_category(split.category_id)
            if split.cost_center_id is not None:
                self.get_cost_center(split.cost_center_id)

    # --- orçamentos ---

    def set_budget(self, year: int, month: int, category_id: int, planned: int) -> None:
        stmt = select(BudgetRow).where(
            BudgetRow.year == year,
            BudgetRow.month == month,
            BudgetRow.category_id == category_id,
        )
        stmt = self._scope(stmt, BudgetRow)
        row = self.session.scalar(stmt)
        if row is None:
            self.session.add(
                BudgetRow(
                    profile_id=self.profile_id,
                    year=year,
                    month=month,
                    category_id=category_id,
                    planned=planned,
                )
            )
        else:
            row.planned = planned

    def list_budget(self, year: int, month: int) -> list[BudgetRow]:
        stmt = select(BudgetRow).where(BudgetRow.year == year, BudgetRow.month == month)
        stmt = self._scope(stmt, BudgetRow)
        return list(self.session.scalars(stmt))

    # --- orçamentos anuais ---
    def set_annual_budget(self, year: int, category_id: int, annual_planned: int) -> None:
        stmt = select(AnnualBudgetRow).where(
            AnnualBudgetRow.year == year,
            AnnualBudgetRow.category_id == category_id,
        )
        stmt = self._scope(stmt, AnnualBudgetRow)
        row = self.session.scalar(stmt)
        if row is None:
            self.session.add(AnnualBudgetRow(
                profile_id=self.profile_id,
                year=year,
                category_id=category_id,
                annual_planned=annual_planned,
            ))
        else:
            row.annual_planned = annual_planned

    def list_annual_budget(self, year: int) -> list[AnnualBudgetRow]:
        stmt = select(AnnualBudgetRow).where(AnnualBudgetRow.year == year)
        stmt = self._scope(stmt, AnnualBudgetRow)
        return list(self.session.scalars(stmt))

    def get_annual_budget(self, year: int, category_id: int) -> int:
        stmt = select(AnnualBudgetRow.annual_planned).where(
            AnnualBudgetRow.year == year,
            AnnualBudgetRow.category_id == category_id,
        )
        stmt = self._scope(stmt, AnnualBudgetRow)
        value = self.session.scalar(stmt)
        return int(value or 0)

    # --- títulos (CAR/CAP) ---
    def list_titles(self, *, type: str | None = None, status: str | None = None) -> list[Title]:
        stmt = select(TitleRow).order_by(TitleRow.due_date, TitleRow.id)
        stmt = self._scope(stmt, TitleRow)
        if type:
            stmt = stmt.where(TitleRow.type == type)
        if status:
            stmt = stmt.where(TitleRow.status == status)
        return [self._to_title(row) for row in self.session.scalars(stmt)]

    def get_title(self, title_id: int) -> Title:
        row = self.session.get(TitleRow, title_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"título {title_id} não encontrado")
        return self._to_title(row)

    def add_title(self, title: Title) -> Title:
        row = TitleRow(
            profile_id=self.profile_id,
            type=title.type,
            description=_norm_text(title.description),
            amount=title.amount,
            due_date=title.due_date,
            status=title.status,
            account_id=title.account_id,
            category_id=title.category_id,
            cost_center_id=title.cost_center_id,
            favorecido=_norm_text(title.favorecido),
            favorecido_id=title.favorecido_id,
            notes=_norm_text(title.notes),
            paid_date=title.paid_date,
            paid_amount=title.paid_amount,
            recurrence_id=title.recurrence_id,
            recurrence_kind=title.recurrence_kind,
            recurrence_interval=title.recurrence_interval,
            installment_no=title.installment_no,
            installment_total=title.installment_total,
            invoice_id=title.invoice_id,
            card_invoice_id=title.card_invoice_id,
            updated_at=title.updated_at or _now_stamp(),
        )
        self.session.add(row)
        self.session.flush()
        return self._to_title(row)

    def update_title(self, title: Title) -> Title:
        if title.id is None:
            raise ValueError("título sem id")
        row = self.session.get(TitleRow, title.id)
        if row is None:
            raise LookupError(f"título {title.id} não encontrado")
        row.type = title.type
        row.description = _norm_text(title.description)
        row.amount = title.amount
        row.due_date = title.due_date
        row.status = title.status
        row.account_id = title.account_id
        row.category_id = title.category_id
        row.cost_center_id = title.cost_center_id
        row.favorecido = _norm_text(title.favorecido)
        row.favorecido_id = title.favorecido_id
        row.notes = _norm_text(title.notes)
        row.paid_date = title.paid_date
        row.paid_amount = title.paid_amount
        row.recurrence_id = title.recurrence_id
        row.recurrence_kind = title.recurrence_kind
        row.recurrence_interval = title.recurrence_interval
        row.installment_no = title.installment_no
        row.installment_total = title.installment_total
        row.invoice_id = title.invoice_id
        row.card_invoice_id = title.card_invoice_id
        row.updated_at = _now_stamp()
        return self._to_title(row)

    def delete_title(self, title_id: int) -> None:
        row = self.session.get(TitleRow, title_id)
        if row is None:
            raise LookupError(f"título {title_id} não encontrado")
        self.session.execute(
            update(TransactionRow)
            .where(TransactionRow.title_id == title_id)
            .values(title_id=None)
        )
        self.session.delete(row)

    def delete_title_series(self, recurrence_id: str) -> dict[str, int]:
        """Remove as parcelas em aberto da série; preserva pagas/parciais."""
        if not recurrence_id:
            raise ValueError("série inválida")
        stmt = select(TitleRow).where(TitleRow.recurrence_id == recurrence_id)
        stmt = self._scope(stmt, TitleRow)
        rows = list(self.session.scalars(stmt))
        if not rows:
            raise LookupError("série não encontrada")
        deleted = 0
        kept = 0
        deleted_ids: list[int] = []
        for row in rows:
            if row.status in ("open", "cancelled"):
                deleted_ids.append(row.id)
                self.session.delete(row)
                deleted += 1
            else:
                kept += 1
        if deleted_ids:
            self.session.execute(
                update(TransactionRow)
                .where(TransactionRow.title_id.in_(deleted_ids))
                .values(title_id=None)
            )
        return {"deleted": deleted, "kept": kept}

    def _to_title(self, row: TitleRow) -> Title:
        return Title(
            id=row.id,
            type=row.type,
            description=row.description or "",
            amount=row.amount or 0,
            due_date=row.due_date or "",
            status=row.status or "open",
            account_id=row.account_id,
            category_id=row.category_id,
            cost_center_id=row.cost_center_id,
            favorecido=row.favorecido or "",
            favorecido_id=row.favorecido_id,
            notes=row.notes or "",
            paid_date=row.paid_date or "",
            paid_amount=row.paid_amount or 0,
            recurrence_id=row.recurrence_id or "",
            recurrence_kind=row.recurrence_kind or "",
            recurrence_interval=row.recurrence_interval or "",
            installment_no=row.installment_no or 1,
            installment_total=row.installment_total or 1,
            invoice_id=row.invoice_id,
            card_invoice_id=row.card_invoice_id,
            updated_at=row.updated_at or "",
        )

    # --- favorecidos ---
    def list_favorecidos(self, *, active_only: bool = False) -> list[Favorecido]:
        stmt = select(FavorecidoRow).order_by(FavorecidoRow.name)
        stmt = self._scope(stmt, FavorecidoRow)
        if active_only:
            stmt = stmt.where(FavorecidoRow.active.is_(True))
        return [self._to_favorecido(row) for row in self.session.scalars(stmt)]

    def get_favorecido(self, favorecido_id: int) -> Favorecido:
        row = self.session.get(FavorecidoRow, favorecido_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"favorecido {favorecido_id} não encontrado")
        return self._to_favorecido(row)

    def add_favorecido(self, favorecido: Favorecido) -> Favorecido:
        row = FavorecidoRow(
            profile_id=self.profile_id,
            name=_norm_text(favorecido.name),
            kind=favorecido.kind,
            document=_norm_text(favorecido.document),
            phone=_norm_text(favorecido.phone),
            email=_norm_text(favorecido.email),
            notes=_norm_text(favorecido.notes),
            active=favorecido.active,
            payment_terms_days=favorecido.payment_terms_days,
            credit_limit=favorecido.credit_limit,
        )
        self.session.add(row)
        self.session.flush()
        return self._to_favorecido(row)

    def update_favorecido(self, favorecido: Favorecido) -> Favorecido:
        if favorecido.id is None:
            raise ValueError("favorecido sem id")
        row = self.session.get(FavorecidoRow, favorecido.id)
        if row is None:
            raise LookupError(f"favorecido {favorecido.id} não encontrado")
        row.name = _norm_text(favorecido.name)
        row.kind = favorecido.kind
        row.document = _norm_text(favorecido.document)
        row.phone = _norm_text(favorecido.phone)
        row.email = _norm_text(favorecido.email)
        row.notes = _norm_text(favorecido.notes)
        row.active = favorecido.active
        row.payment_terms_days = favorecido.payment_terms_days
        row.credit_limit = favorecido.credit_limit
        return self._to_favorecido(row)

    def delete_favorecido(self, favorecido_id: int) -> None:
        row = self.session.get(FavorecidoRow, favorecido_id)
        if row is None:
            raise LookupError(f"favorecido {favorecido_id} não encontrado")
        referenced = (
            self.session.scalar(
                select(func.count()).select_from(TitleRow).where(
                    TitleRow.favorecido_id == favorecido_id
                )
            )
            or self.session.scalar(
                select(func.count()).select_from(InvoiceRow).where(
                    InvoiceRow.favorecido_id == favorecido_id
                )
            )
            or self.session.scalar(
                select(func.count()).select_from(TimeEntryRow).where(
                    TimeEntryRow.favorecido_id == favorecido_id
                )
            )
        )
        if referenced:
            raise ValueError(
                "favorecido está vinculado a títulos, faturas ou horas e não pode ser excluído"
            )
        self.session.delete(row)

    def _to_favorecido(self, row: FavorecidoRow) -> Favorecido:
        return Favorecido(
            id=row.id,
            name=row.name or "",
            kind=row.kind or "supplier",
            document=row.document or "",
            phone=row.phone or "",
            email=row.email or "",
            notes=row.notes or "",
            active=bool(row.active),
            payment_terms_days=row.payment_terms_days or 0,
            credit_limit=row.credit_limit or 0,
        )

    # --- negócio: catálogo, faturas e horas ---

    def list_catalog_items(self, *, active_only: bool = False) -> list[CatalogItem]:
        stmt = select(CatalogItemRow).order_by(CatalogItemRow.name)
        stmt = self._scope(stmt, CatalogItemRow)
        if active_only:
            stmt = stmt.where(CatalogItemRow.active.is_(True))
        return [self._to_catalog_item(row) for row in self.session.scalars(stmt)]

    def get_catalog_item(self, item_id: int) -> CatalogItem:
        row = self.session.get(CatalogItemRow, item_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"item {item_id} não encontrado")
        return self._to_catalog_item(row)

    def add_catalog_item(self, item: CatalogItem) -> CatalogItem:
        row = CatalogItemRow(
            profile_id=self.profile_id,
            name=_norm_text(item.name),
            kind=item.kind,
            unit_price=item.unit_price,
            unit=_norm_text(item.unit or "UN"),
            description=_norm_text(item.description),
            tax_code=item.tax_code or "",
            stock_qty=str(item.stock_qty),
            min_stock=str(item.min_stock),
            active=item.active,
        )
        self.session.add(row)
        self.session.flush()
        return self._to_catalog_item(row)

    def update_catalog_item(self, item: CatalogItem) -> CatalogItem:
        if item.id is None:
            raise ValueError("item sem id")
        row = self.session.get(CatalogItemRow, item.id)
        if row is None:
            raise LookupError(f"item {item.id} não encontrado")
        row.name = _norm_text(item.name)
        row.kind = item.kind
        row.unit_price = item.unit_price
        row.unit = _norm_text(item.unit or "UN")
        row.description = _norm_text(item.description)
        row.tax_code = item.tax_code or ""
        row.stock_qty = str(item.stock_qty)
        row.min_stock = str(item.min_stock)
        row.active = item.active
        self.session.flush()
        return self._to_catalog_item(row)

    def delete_catalog_item(self, item_id: int) -> None:
        row = self.session.get(CatalogItemRow, item_id)
        if row is None:
            raise LookupError(f"item {item_id} não encontrado")
        referenced = self.session.scalar(
            select(func.count()).select_from(InvoiceItemRow).where(
                InvoiceItemRow.catalog_item_id == item_id
            )
        )
        if referenced:
            raise ValueError("item está vinculado a itens de fatura e não pode ser excluído")
        self.session.delete(row)

    def adjust_catalog_stock(self, item_id: int, delta) -> CatalogItem:
        """Soma `delta` (Decimal) ao estoque do item (baixa/restauro de fatura)."""
        row = self.session.get(CatalogItemRow, item_id)
        if row is None:
            raise LookupError(f"item {item_id} não encontrado")
        new_qty = parse_qty(row.stock_qty or "0") + parse_qty(delta)
        row.stock_qty = str(new_qty)
        self.session.flush()
        return self._to_catalog_item(row)

    def _to_catalog_item(self, row: CatalogItemRow) -> CatalogItem:
        return CatalogItem(
            id=row.id,
            name=row.name or "",
            kind=row.kind or "product",
            unit_price=row.unit_price or 0,
            unit=row.unit or "UN",
            description=row.description or "",
            tax_code=row.tax_code or "",
            stock_qty=row.stock_qty or "0",
            min_stock=row.min_stock or "0",
            active=bool(row.active),
        )

    def add_invoice(self, invoice: Invoice) -> Invoice:
        row = InvoiceRow(
            profile_id=self.profile_id,
            favorecido_id=invoice.favorecido_id,
            issue_date=invoice.issue_date or "",
            due_date=invoice.due_date or "",
            status=invoice.status,
            account_id=invoice.account_id,
            category_id=invoice.category_id,
            cost_center_id=invoice.cost_center_id,
            notes=_norm_text(invoice.notes),
            pix_key=invoice.pix_key or "",
            pix_txid=invoice.pix_txid or "",
            pix_status=invoice.pix_status or "",
            nfse_protocol=invoice.nfse_protocol or "",
            nfse_status=invoice.nfse_status or "",
            discount_amount=invoice.discount_amount,
        )
        self.session.add(row)
        self.session.flush()
        for item in invoice.items:
            self.session.add(InvoiceItemRow(
                invoice_id=row.id,
                catalog_item_id=item.catalog_item_id,
                time_entry_id=item.time_entry_id,
                description=_norm_text(item.description),
                kind=item.kind,
                qty=str(item.qty),
                unit_price=item.unit_price,
                tax_code=item.tax_code or "",
            ))
        self.session.flush()
        return self._to_invoice(row)

    def get_invoice(self, invoice_id: int) -> Invoice:
        row = self.session.get(InvoiceRow, invoice_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"fatura {invoice_id} não encontrada")
        return self._to_invoice(row)

    def list_invoices(
        self, *, favorecido_id: int | None = None, status: str | None = None
    ) -> list[Invoice]:
        stmt = (
            select(InvoiceRow)
            .order_by(InvoiceRow.issue_date.desc(), InvoiceRow.id.desc())
        )
        stmt = self._scope(stmt, InvoiceRow)
        if favorecido_id is not None:
            stmt = stmt.where(InvoiceRow.favorecido_id == favorecido_id)
        if status:
            stmt = stmt.where(InvoiceRow.status == status)
        return [self._to_invoice(row) for row in self.session.scalars(stmt)]

    def update_invoice(self, invoice: Invoice) -> Invoice:
        """Atualiza cabeçalho/valores de uma fatura (itens são imutáveis)."""
        if invoice.id is None:
            raise ValueError("fatura sem id")
        row = self.session.get(InvoiceRow, invoice.id)
        if row is None:
            raise LookupError(f"fatura {invoice.id} não encontrada")
        row.favorecido_id = invoice.favorecido_id
        row.issue_date = invoice.issue_date or ""
        row.due_date = invoice.due_date or ""
        row.status = invoice.status
        row.account_id = invoice.account_id
        row.category_id = invoice.category_id
        row.cost_center_id = invoice.cost_center_id
        row.notes = _norm_text(invoice.notes)
        row.pix_key = invoice.pix_key or ""
        row.pix_txid = invoice.pix_txid or ""
        row.pix_status = invoice.pix_status or ""
        row.nfse_protocol = invoice.nfse_protocol or ""
        row.nfse_status = invoice.nfse_status or ""
        row.discount_amount = invoice.discount_amount
        self.session.flush()
        return self._to_invoice(row)

    def delete_invoice(self, invoice_id: int) -> None:
        row = self.session.get(InvoiceRow, invoice_id)
        if row is None:
            raise LookupError(f"fatura {invoice_id} não encontrada")
        self.session.delete(row)

    def _to_invoice(self, row: InvoiceRow) -> Invoice:
        items = [
            InvoiceItem(
                id=item_row.id,
                description=item_row.description or "",
                qty=item_row.qty or "1",
                unit_price=item_row.unit_price or 0,
                kind=item_row.kind or "custom",
                catalog_item_id=item_row.catalog_item_id,
                time_entry_id=item_row.time_entry_id,
                tax_code=item_row.tax_code or "",
            )
            for item_row in sorted(row.items, key=lambda r: r.id or 0)
        ]
        return Invoice(
            id=row.id,
            favorecido_id=row.favorecido_id,
            issue_date=row.issue_date or "",
            due_date=row.due_date or "",
            status=row.status or "draft",
            account_id=row.account_id,
            category_id=row.category_id,
            cost_center_id=row.cost_center_id,
            notes=row.notes or "",
            pix_key=row.pix_key or "",
            pix_txid=row.pix_txid or "",
            pix_status=row.pix_status or "",
            nfse_protocol=row.nfse_protocol or "",
            nfse_status=row.nfse_status or "",
            discount_amount=row.discount_amount or 0,
            items=items,
        )

    def list_time_entries(
        self, *, favorecido_id: int | None = None, only_unbilled: bool = False
    ) -> list[TimeEntry]:
        stmt = (
            select(TimeEntryRow)
            .order_by(TimeEntryRow.work_date.desc(), TimeEntryRow.id.desc())
        )
        stmt = self._scope(stmt, TimeEntryRow)
        if favorecido_id is not None:
            stmt = stmt.where(TimeEntryRow.favorecido_id == favorecido_id)
        if only_unbilled:
            stmt = stmt.where(TimeEntryRow.invoice_id.is_(None))
        return [self._to_time_entry(row) for row in self.session.scalars(stmt)]

    def get_time_entry(self, entry_id: int) -> TimeEntry:
        row = self.session.get(TimeEntryRow, entry_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"apontamento {entry_id} não encontrado")
        return self._to_time_entry(row)

    def add_time_entry(self, entry: TimeEntry) -> TimeEntry:
        row = TimeEntryRow(
            profile_id=self.profile_id,
            favorecido_id=entry.favorecido_id,
            cost_center_id=entry.cost_center_id,
            description=_norm_text(entry.description),
            work_date=entry.work_date,
            hours=str(entry.hours),
            hourly_rate=entry.hourly_rate,
            invoice_id=entry.invoice_id,
        )
        self.session.add(row)
        self.session.flush()
        return self._to_time_entry(row)

    def update_time_entry(self, entry: TimeEntry) -> TimeEntry:
        if entry.id is None:
            raise ValueError("apontamento sem id")
        row = self.session.get(TimeEntryRow, entry.id)
        if row is None:
            raise LookupError(f"apontamento {entry.id} não encontrado")
        row.favorecido_id = entry.favorecido_id
        row.cost_center_id = entry.cost_center_id
        row.description = _norm_text(entry.description)
        row.work_date = entry.work_date
        row.hours = str(entry.hours)
        row.hourly_rate = entry.hourly_rate
        row.invoice_id = entry.invoice_id
        self.session.flush()
        return self._to_time_entry(row)

    def delete_time_entry(self, entry_id: int) -> None:
        row = self.session.get(TimeEntryRow, entry_id)
        if row is None:
            raise LookupError(f"apontamento {entry_id} não encontrado")
        if row.invoice_id is not None:
            raise ValueError("apontamento já faturado não pode ser excluído")
        self.session.delete(row)

    def _to_time_entry(self, row: TimeEntryRow) -> TimeEntry:
        return TimeEntry(
            id=row.id,
            favorecido_id=row.favorecido_id,
            cost_center_id=row.cost_center_id,
            description=row.description or "",
            work_date=row.work_date or "",
            hours=row.hours or "0",
            hourly_rate=row.hourly_rate or 0,
            invoice_id=row.invoice_id,
        )

    # --- faturas de cartão ---

    def get_or_create_card_invoice(
        self, account_id: int, period_start: str, period_end: str, due_date: str
    ) -> CardInvoice:
        stmt = select(CardInvoiceRow).where(
            CardInvoiceRow.account_id == account_id,
            CardInvoiceRow.period_end == period_end,
        )
        stmt = self._scope(stmt, CardInvoiceRow)
        row = self.session.scalar(stmt)
        if row is None:
            row = CardInvoiceRow(
                profile_id=self.profile_id,
                account_id=account_id,
                period_start=period_start,
                period_end=period_end,
                due_date=due_date,
            )
            self.session.add(row)
            self.session.flush()
        return self._to_card_invoice(row)

    def get_card_invoice(self, invoice_id: int) -> CardInvoice:
        row = self.session.get(CardInvoiceRow, invoice_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"fatura de cartão {invoice_id} não encontrada")
        return self._to_card_invoice(row)

    def list_card_invoices(self, *, account_id: int | None = None) -> list[CardInvoice]:
        stmt = (
            select(CardInvoiceRow)
            .order_by(CardInvoiceRow.period_end.desc(), CardInvoiceRow.id.desc())
        )
        stmt = self._scope(stmt, CardInvoiceRow)
        if account_id is not None:
            stmt = stmt.where(CardInvoiceRow.account_id == account_id)
        return [self._to_card_invoice(row) for row in self.session.scalars(stmt)]

    def _to_card_invoice(self, row: CardInvoiceRow) -> CardInvoice:
        return CardInvoice(
            id=row.id,
            account_id=row.account_id,
            period_start=row.period_start or "",
            period_end=row.period_end or "",
            due_date=row.due_date or "",
        )

    # --- investimentos (B3) ---

    def list_investment_assets(self, *, active_only: bool = False) -> list[InvestmentAsset]:
        stmt = select(InvestmentAssetRow).order_by(InvestmentAssetRow.ticker)
        stmt = self._scope(stmt, InvestmentAssetRow)
        if active_only:
            stmt = stmt.where(InvestmentAssetRow.active.is_(True))
        return [self._to_investment_asset(row) for row in self.session.scalars(stmt)]

    def get_investment_asset(self, asset_id: int) -> InvestmentAsset:
        row = self.session.get(InvestmentAssetRow, asset_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"ativo {asset_id} não encontrado")
        return self._to_investment_asset(row)

    def get_asset_by_ticker(self, ticker: str) -> InvestmentAsset | None:
        stmt = select(InvestmentAssetRow).where(
            InvestmentAssetRow.ticker == str(ticker or "").strip().upper()
        )
        stmt = self._scope(stmt, InvestmentAssetRow)
        row = self.session.scalar(stmt)
        return self._to_investment_asset(row) if row else None

    def add_investment_asset(self, asset: InvestmentAsset) -> InvestmentAsset:
        if self.get_asset_by_ticker(asset.ticker) is not None:
            raise ValueError(f"ativo {asset.ticker} já cadastrado")
        row = InvestmentAssetRow(
            profile_id=self.profile_id,
            ticker=asset.ticker,
            name=_norm_text(asset.name),
            asset_class=asset.asset_class,
            indexator=asset.indexator,
            contracted_rate=str(asset.contracted_rate),
            current_price=asset.current_price_cents,
            active=asset.active,
        )
        self.session.add(row)
        self.session.flush()
        return self._to_investment_asset(row)

    def update_investment_asset(self, asset: InvestmentAsset) -> InvestmentAsset:
        if asset.id is None:
            raise ValueError("ativo sem id")
        row = self.session.get(InvestmentAssetRow, asset.id)
        if row is None:
            raise LookupError(f"ativo {asset.id} não encontrado")
        row.name = _norm_text(asset.name)
        row.asset_class = asset.asset_class
        row.indexator = asset.indexator
        row.contracted_rate = str(asset.contracted_rate)
        row.current_price = asset.current_price_cents
        row.active = asset.active
        self.session.flush()
        return self._to_investment_asset(row)

    def delete_investment_asset(self, asset_id: int) -> None:
        row = self.session.get(InvestmentAssetRow, asset_id)
        if row is None:
            raise LookupError(f"ativo {asset_id} não encontrado")
        used = self.session.scalar(
            select(func.count()).select_from(InvestmentEventRow).where(
                InvestmentEventRow.asset_id == asset_id
            )
        )
        if used:
            raise ValueError("ativo possui eventos; desative em vez de excluir")
        self.session.delete(row)

    def _to_investment_asset(self, row: InvestmentAssetRow) -> InvestmentAsset:
        return InvestmentAsset(
            id=row.id,
            ticker=row.ticker or "",
            asset_class=row.asset_class or "stock",
            name=row.name or "",
            indexator=row.indexator or "prefixado",
            contracted_rate=row.contracted_rate or "0",
            current_price_cents=row.current_price,
            active=bool(row.active),
        )

    def list_investment_events(self, asset_id: int) -> list[InvestmentEvent]:
        stmt = (
            select(InvestmentEventRow)
            .where(InvestmentEventRow.asset_id == asset_id)
            .order_by(InvestmentEventRow.date, InvestmentEventRow.id)
        )
        stmt = self._scope(stmt, InvestmentEventRow)
        return [self._to_investment_event(row) for row in self.session.scalars(stmt)]

    def get_event_by_external_id(self, external_id: str) -> InvestmentEvent | None:
        if not external_id:
            return None
        stmt = select(InvestmentEventRow).where(
            InvestmentEventRow.external_id == external_id
        )
        stmt = self._scope(stmt, InvestmentEventRow)
        row = self.session.scalar(stmt)
        return self._to_investment_event(row) if row else None

    def add_investment_event(self, event: InvestmentEvent) -> InvestmentEvent:
        row = InvestmentEventRow(
            profile_id=self.profile_id,
            asset_id=event.asset_id,
            date=event.date,
            type=event.type,
            qty=str(event.qty),
            unit_price=event.unit_price_cents,
            amount=event.amount_cents,
            external_id=event.external_id or "",
            notes=_norm_text(event.notes),
        )
        self.session.add(row)
        self.session.flush()
        return self._to_investment_event(row)

    def delete_investment_event(self, event_id: int) -> None:
        row = self.session.get(InvestmentEventRow, event_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"evento {event_id} não encontrado")
        self.session.delete(row)

    def _to_investment_event(self, row: InvestmentEventRow) -> InvestmentEvent:
        return InvestmentEvent(
            id=row.id,
            asset_id=row.asset_id,
            date=row.date or "",
            type=row.type or "buy",
            qty=row.qty or "0",
            unit_price_cents=row.unit_price or 0,
            amount_cents=row.amount or 0,
            external_id=row.external_id or "",
            notes=row.notes or "",
        )

    # --- plataforma: Open Finance, Pix/NFS-e e sync ----------

    def get_transaction_by_external_id(
        self, account_id: int, external_id: str
    ) -> Transaction | None:
        if not external_id:
            return None
        stmt = select(TransactionRow).where(
            TransactionRow.account_id == account_id,
            TransactionRow.external_id == external_id,
        )
        stmt = self._scope(stmt, TransactionRow)
        row = self.session.scalar(stmt)
        return self._to_transaction(row) if row else None

    def get_invoice_by_pix_txid(self, txid: str) -> Invoice | None:
        if not txid:
            return None
        stmt = select(InvoiceRow).where(InvoiceRow.pix_txid == txid)
        stmt = self._scope(stmt, InvoiceRow)
        row = self.session.scalar(stmt)
        return self._to_invoice(row) if row else None

    def find_invoice_profile_id_by_pix_txid(self, txid: str) -> int | None:
        """Perfil dono da fatura com este Pix txid (webhook sem sessão)."""
        if not txid:
            return None
        stmt = (
            select(InvoiceRow.profile_id)
            .where(InvoiceRow.pix_txid == txid)
            .limit(1)
        )
        return self.session.scalar(stmt)

    def list_open_finance_connections(self) -> list[OpenFinanceConnection]:
        stmt = select(OpenFinanceConnectionRow).order_by(OpenFinanceConnectionRow.id)
        stmt = self._scope(stmt, OpenFinanceConnectionRow)
        return [self._to_connection(row) for row in self.session.scalars(stmt)]

    def get_open_finance_connection(self, connection_id: int) -> OpenFinanceConnection:
        row = self.session.get(OpenFinanceConnectionRow, connection_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"conexão {connection_id} não encontrada")
        return self._to_connection(row)

    def add_open_finance_connection(
        self, connection: OpenFinanceConnection
    ) -> OpenFinanceConnection:
        self.get_account(connection.account_id)
        row = OpenFinanceConnectionRow(
            profile_id=self.profile_id,
            provider=connection.provider,
            external_account_id=connection.external_account_id or "",
            account_id=connection.account_id,
            status=connection.status,
            scopes=connection.scopes or "",
            access_token_enc=connection.access_token_enc or "",
            refresh_token_enc=connection.refresh_token_enc or "",
            token_expires_at=connection.token_expires_at or "",
            consent_expires_at=connection.consent_expires_at or "",
            created_at=connection.created_at or _now_stamp(),
        )
        self.session.add(row)
        self.session.flush()
        return self._to_connection(row)

    def update_open_finance_connection(
        self, connection: OpenFinanceConnection
    ) -> OpenFinanceConnection:
        if connection.id is None:
            raise ValueError("conexão sem id")
        row = self.session.get(OpenFinanceConnectionRow, connection.id)
        if row is None:
            raise LookupError(f"conexão {connection.id} não encontrada")
        row.status = connection.status
        row.scopes = connection.scopes or ""
        row.access_token_enc = connection.access_token_enc
        row.refresh_token_enc = connection.refresh_token_enc
        row.token_expires_at = connection.token_expires_at or ""
        row.consent_expires_at = connection.consent_expires_at or ""
        self.session.flush()
        return self._to_connection(row)

    def delete_open_finance_connection(self, connection_id: int) -> None:
        row = self.session.get(OpenFinanceConnectionRow, connection_id)
        if row is None:
            raise LookupError(f"conexão {connection_id} não encontrada")
        self.session.delete(row)

    def _to_connection(self, row: OpenFinanceConnectionRow) -> OpenFinanceConnection:
        return OpenFinanceConnection(
            id=row.id,
            provider=row.provider or "mock",
            external_account_id=row.external_account_id or "",
            account_id=row.account_id,
            status=row.status or "active",
            scopes=row.scopes or "",
            access_token_enc=row.access_token_enc or "",
            refresh_token_enc=row.refresh_token_enc or "",
            token_expires_at=row.token_expires_at or "",
            consent_expires_at=row.consent_expires_at or "",
            created_at=row.created_at or "",
        )

    def list_updated_since(
        self, *, model, since: str, account_id: int | None = None
    ) -> list:
        """Linhas com `updated_at` posterior a `since` (vazios = legado, entram)."""
        stmt = select(model).where(
            (model.updated_at > since) | (model.updated_at == "")
        )
        if hasattr(model, "profile_id"):
            stmt = self._scope(stmt, model)
        if account_id is not None and hasattr(model, "account_id"):
            stmt = stmt.where(model.account_id == account_id)
        stmt = stmt.order_by(model.updated_at, model.id)
        converter = self._to_transaction if model is TransactionRow else self._to_title
        return [converter(row) for row in self.session.scalars(stmt)]

    def delete_profile_data(self) -> dict[str, int]:
        """LGPD: apaga todos os dados do perfil atual (mantém o perfil vazio)."""
        if self.profile_id is None:
            raise ValueError("nenhum perfil ativo")
        profile_id = self.profile_id
        counts: dict[str, int] = {}

        def delete_model(model, label: str) -> None:
            result = self.session.execute(
                delete(model).where(model.profile_id == profile_id)
            )
            counts[label] = int(result.rowcount or 0)

        # Itens de fatura via faturas do perfil (sem profile_id próprio).
        result = self.session.execute(
            delete(InvoiceItemRow).where(
                InvoiceItemRow.invoice_id.in_(
                    select(InvoiceRow.id).where(InvoiceRow.profile_id == profile_id)
                )
            )
        )
        counts["invoice_items"] = int(result.rowcount or 0)
        result = self.session.execute(
            delete(PurposeCheckinRow).where(
                PurposeCheckinRow.cycle_id.in_(
                    select(PurposeCycleRow.id).where(
                        PurposeCycleRow.profile_id == profile_id
                    )
                )
            )
        )
        counts["purpose_checkins"] = int(result.rowcount or 0)
        result = self.session.execute(
            delete(SplitRow).where(
                SplitRow.transaction_id.in_(
                    select(TransactionRow.id).where(
                        TransactionRow.profile_id == profile_id
                    )
                )
            )
        )
        counts["splits"] = int(result.rowcount or 0)
        for model, label in (
            (TransactionRow, "transactions"),
            (TitleRow, "titles"),
            (InvoiceRow, "invoices"),
            (TimeEntryRow, "time_entries"),
            (ScheduledTransactionRow, "scheduled_transactions"),
            (AlertRuleRow, "alert_rules"),
            (ReconcileSessionRow, "reconcile_sessions"),
            (OpenFinanceConnectionRow, "open_finance_connections"),
            (CardInvoiceRow, "card_invoices"),
            (InvestmentEventRow, "investment_events"),
            (InvestmentAssetRow, "investment_assets"),
            (CatalogItemRow, "catalog_items"),
            (FavorecidoRow, "favorecidos"),
            (CostCenterRow, "cost_centers"),
            (BudgetRow, "budgets"),
            (AnnualBudgetRow, "annual_budgets"),
            (PurposeCycleRow, "purpose_cycles"),
            (CategoryRow, "categories"),
            (AccountRow, "accounts"),
        ):
            delete_model(model, label)
        self.session.flush()
        return counts

    # --- centros de custo ---
    def list_cost_centers(self, *, active_only: bool = False) -> list[CostCenter]:
        stmt = select(CostCenterRow).order_by(CostCenterRow.name)
        stmt = self._scope(stmt, CostCenterRow)
        if active_only:
            stmt = stmt.where(CostCenterRow.active.is_(True))
        return [self._to_cost_center(row) for row in self.session.scalars(stmt)]

    def get_cost_center(self, cost_center_id: int) -> CostCenter:
        row = self.session.get(CostCenterRow, cost_center_id)
        if row is None or (self.profile_id is not None and row.profile_id != self.profile_id):
            raise LookupError(f"centro de custo {cost_center_id} não encontrado")
        return self._to_cost_center(row)

    def add_cost_center(self, cost_center: CostCenter) -> CostCenter:
        row = CostCenterRow(
            profile_id=self.profile_id,
            name=_norm_text(cost_center.name),
            active=cost_center.active,
        )
        self.session.add(row)
        self.session.flush()
        return self._to_cost_center(row)

    def update_cost_center(self, cost_center: CostCenter) -> CostCenter:
        if cost_center.id is None:
            raise ValueError("centro de custo sem id")
        row = self.session.get(CostCenterRow, cost_center.id)
        if row is None:
            raise LookupError(f"centro de custo {cost_center.id} não encontrado")
        row.name = _norm_text(cost_center.name)
        row.active = cost_center.active
        return self._to_cost_center(row)

    def delete_cost_center(self, cost_center_id: int) -> None:
        row = self.session.get(CostCenterRow, cost_center_id)
        if row is None:
            raise LookupError(f"centro de custo {cost_center_id} não encontrado")
        self.session.delete(row)

    def _to_cost_center(self, row: CostCenterRow) -> CostCenter:
        return CostCenter(id=row.id, name=row.name or "", active=bool(row.active))

    # --- propósito 90 dias ---
    def get_purpose_cycle(self) -> PurposeCycle | None:
        stmt = select(PurposeCycleRow).order_by(PurposeCycleRow.id.desc()).limit(1)
        stmt = self._scope(stmt, PurposeCycleRow)
        row = self.session.scalar(stmt)
        return self._to_purpose_cycle(row) if row is not None else None

    def save_purpose_cycle(
        self, text: str, reason: str = "", *, start_date: str | None = None
    ) -> PurposeCycle:
        now = datetime.now().isoformat(timespec="seconds")
        current = self.get_purpose_cycle()
        if current is None:
            row = PurposeCycleRow(
                profile_id=self.profile_id,
                text=_norm_text(text),
                reason=_norm_text(reason),
                start_date=start_date or date.today().isoformat(),
                created_at=now,
            )
            self.session.add(row)
            self.session.flush()
            return self._to_purpose_cycle(row)
        row = self.session.get(PurposeCycleRow, current.id)
        if row is None:
            raise LookupError(f"propósito {current.id} não encontrado")
        row.text = _norm_text(text)
        row.reason = _norm_text(reason)
        if start_date is not None:
            row.start_date = start_date
        return self._to_purpose_cycle(row)

    def restart_purpose_cycle(self, *, start_date: str | None = None) -> PurposeCycle:
        current = self.get_purpose_cycle()
        if current is None:
            raise LookupError("nenhum propósito definido")
        row = self.session.get(PurposeCycleRow, current.id)
        if row is None:
            raise LookupError(f"propósito {current.id} não encontrado")
        row.start_date = start_date or date.today().isoformat()
        self.session.execute(
            delete(PurposeCheckinRow).where(PurposeCheckinRow.cycle_id == current.id)
        )
        return self._to_purpose_cycle(row)

    def list_purpose_checkins(self, cycle_id: int | None = None) -> list[PurposeCheckin]:
        if cycle_id is None:
            cycle = self.get_purpose_cycle()
            if cycle is None:
                return []
            cycle_id = cycle.id
        stmt = (
            select(PurposeCheckinRow)
            .where(PurposeCheckinRow.cycle_id == cycle_id)
            .order_by(PurposeCheckinRow.check_date, PurposeCheckinRow.slot)
        )
        return [self._to_purpose_checkin(row) for row in self.session.scalars(stmt)]

    def add_purpose_checkin(
        self, cycle_id: int, check_date: str, slot: str
    ) -> PurposeCheckin:
        stmt = select(PurposeCheckinRow).where(
            PurposeCheckinRow.cycle_id == cycle_id,
            PurposeCheckinRow.check_date == check_date,
            PurposeCheckinRow.slot == slot,
        )
        existing = self.session.scalar(stmt)
        if existing is not None:
            return self._to_purpose_checkin(existing)
        row = PurposeCheckinRow(
            cycle_id=cycle_id,
            check_date=check_date,
            slot=slot,
            created_at=datetime.now().isoformat(timespec="seconds"),
        )
        self.session.add(row)
        self.session.flush()
        return self._to_purpose_checkin(row)

    def delete_purpose_checkin(self, cycle_id: int, check_date: str, slot: str) -> bool:
        result = self.session.execute(
            delete(PurposeCheckinRow).where(
                PurposeCheckinRow.cycle_id == cycle_id,
                PurposeCheckinRow.check_date == check_date,
                PurposeCheckinRow.slot == slot,
            )
        )
        return bool(result.rowcount)

    # --- usuários ---

    def count_users(self) -> int:
        return self.session.scalar(select(func.count()).select_from(UserRow)) or 0

    def get_user(self, username: str) -> UserRow | None:
        normalized = _norm_text(username)
        user = self.session.scalar(
            select(UserRow).where(UserRow.username == normalized)
        )
        if user is None and normalized != username:
            user = self.session.scalar(
                select(UserRow).where(UserRow.username == username)
            )
        return user

    def add_user(self, username: str, password_hash: str, salt: str) -> UserRow:
        row = UserRow(username=_norm_text(username), password_hash=password_hash, salt=salt)
        self.session.add(row)
        self.session.flush()
        return row

    # --- serialização ---

    @staticmethod
    def _to_purpose_cycle(row: PurposeCycleRow) -> PurposeCycle:
        return PurposeCycle(
            id=row.id,
            text=row.text or "",
            reason=row.reason or "",
            start_date=row.start_date,
        )

    @staticmethod
    def _to_purpose_checkin(row: PurposeCheckinRow) -> PurposeCheckin:
        return PurposeCheckin(
            id=row.id,
            cycle_id=row.cycle_id,
            check_date=row.check_date,
            slot=row.slot or "morning",
        )

    @staticmethod
    def _to_profile(row: ProfileRow) -> Profile:
        return Profile(
            id=row.id,
            name=row.name,
            kind=ProfileKind(row.kind or "personal"),
            cnpj=row.cnpj or "",
            legal_name=row.legal_name or "",
            trade_name=row.trade_name or "",
            opened_on=row.opened_on or "",
            annual_limit=row.annual_limit or 0,
            activity=row.activity or "servicos",
            active=bool(row.active),
        )

    @staticmethod
    def _to_account(row: AccountRow) -> Account:
        return Account(
            id=row.id,
            name=row.name,
            type=AccountType(row.type),
            initial_balance=row.initial_balance,
            active=row.active,
            credit_limit=row.credit_limit or 0,
            closing_day=row.closing_day,
            due_day=row.due_day,
            loan_monthly_rate=row.loan_rate or "0",
            loan_min_payment=row.loan_min_payment or 0,
        )

    @staticmethod
    def _to_transaction(row: TransactionRow) -> Transaction:
        return Transaction(
            id=row.id,
            date=row.date,
            description=row.description,
            account_id=row.account_id,
            amount=row.amount,
            category_id=row.category_id,
            transfer_account_id=row.transfer_account_id,
            splits=[
            Split(category_id=s.category_id, amount=s.amount, cost_center_id=s.cost_center_id)
            for s in row.splits
        ],
        cost_center_id=row.cost_center_id,
            notes=row.notes,
            reconciled=row.reconciled,
            reconciled_at=row.reconciled_at or "",
            reconcile_session_id=row.reconcile_session_id,
            external_id=row.external_id or "",
            updated_at=row.updated_at or "",
            doc_issued=bool(row.doc_issued),
            title_id=row.title_id,
        )
