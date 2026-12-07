"""Baixa de títulos (CAR/CAP) por conciliação com transações.

Uma transação importada pode ser vinculada a um título em aberto/parcial: o
vínculo marca a transação como conciliada e atualiza o valor pago do título,
sem criar um lançamento duplicado. O vínculo fica em `transactions.title_id`.
"""

from __future__ import annotations

from datetime import date, timedelta

from money99.db.repository import Repository
from money99.domain.title import Title, TitleStatus, TitleType
from money99.domain.transaction import Transaction


def remaining_amount(title: Title) -> int:
    """Saldo em aberto do título (nunca negativo)."""
    return max(0, title.amount - max(0, title.paid_amount))


_BATCH_EDITABLE_FIELDS = {
    "category_id",
    "cost_center_id",
    "account_id",
    "description",
    "amount",
    "due_date_shift_days",
}


def _clean_batch_id(value, field: str) -> int:
    if isinstance(value, bool):
        raise ValueError(f"{field} inválido")
    try:
        return int(value)
    except (TypeError, ValueError):
        raise ValueError(f"{field} inválido") from None


def batch_edit_titles(
    repo: Repository, ids, changes: dict | None
) -> list[Title]:
    """Edita vários títulos em aberto/parciais de uma só vez.

    `changes` só pode trazer `category_id`, `cost_center_id`, `account_id`
    (int ou `None` para limpar), `description` (texto não vazio), `amount`
    (novo valor em centavos para todos) e `due_date_shift_days` (desloca o
    vencimento de todos pelo mesmo nº de dias). Campos ausentes mantêm o
    valor atual de cada título. A operação é uma só transação: qualquer
    erro desfaz tudo.
    """
    if not isinstance(ids, (list, tuple)) or not ids:
        raise ValueError("informe ao menos um título")
    if not isinstance(changes, dict) or not changes:
        raise ValueError("nada para alterar")
    unknown = sorted(set(changes) - _BATCH_EDITABLE_FIELDS)
    if unknown:
        raise ValueError(f"campo não permitido em lote: {unknown[0]}")

    unique_ids: list[int] = []
    seen: set[int] = set()
    for raw in ids:
        title_id = _clean_batch_id(raw, "id do título")
        if title_id <= 0:
            raise ValueError("id do título inválido")
        if title_id not in seen:
            seen.add(title_id)
            unique_ids.append(title_id)
    if len(unique_ids) > 5000:
        raise ValueError("lote grande demais")

    effective: dict = {}
    for field in ("category_id", "cost_center_id", "account_id"):
        if field in changes:
            value = changes[field]
            effective[field] = (
                None if value is None else _clean_batch_id(value, field)
            )
    if "description" in changes:
        description = str(changes["description"] or "").strip()
        if description:
            effective["description"] = description
    if "amount" in changes:
        amount = _clean_batch_id(changes["amount"], "valor")
        if amount <= 0:
            raise ValueError("valor deve ser positivo")
        effective["amount"] = amount
    shift_days = 0
    if "due_date_shift_days" in changes:
        shift_days = _clean_batch_id(
            changes["due_date_shift_days"], "deslocamento de vencimento"
        )
        if abs(shift_days) > 3660:
            raise ValueError("deslocamento de vencimento inválido")
        if shift_days:
            effective["due_date_shift_days"] = shift_days
    if not effective:
        raise ValueError("nada para alterar")

    if effective.get("category_id") is not None:
        repo.get_category(effective["category_id"])
    if effective.get("cost_center_id") is not None:
        repo.get_cost_center(effective["cost_center_id"])
    if effective.get("account_id") is not None:
        repo.get_account(effective["account_id"])

    titles = [repo.get_title(title_id) for title_id in unique_ids]
    for title in titles:
        if title.status not in (TitleStatus.OPEN, TitleStatus.PARTIAL):
            raise ValueError(
                "só é possível editar em lote títulos em aberto/parciais"
            )
        if "amount" in effective and title.paid_amount > effective["amount"]:
            raise ValueError(
                "o novo valor é menor que o já pago de um dos títulos"
            )

    for title in titles:
        if "category_id" in effective:
            title.category_id = effective["category_id"]
        if "cost_center_id" in effective:
            title.cost_center_id = effective["cost_center_id"]
        if "account_id" in effective:
            title.account_id = effective["account_id"]
        if "description" in effective:
            title.description = effective["description"]
        if "amount" in effective:
            title.amount = effective["amount"]
        if shift_days:
            title.due_date = (
                date.fromisoformat(title.due_date) + timedelta(days=shift_days)
            ).isoformat()
    return [repo.update_title(title) for title in titles]


def _settlement_amount(title: Title, txn: Transaction) -> int:
    """Valor que a transação abate do título, validando o sentido do dinheiro."""
    if title.type == TitleType.PAYABLE:
        if txn.amount >= 0:
            raise ValueError("um título a pagar exige uma saída (valor negativo)")
        return -txn.amount
    if txn.amount <= 0:
        raise ValueError("um título a receber exige uma entrada (valor positivo)")
    return txn.amount


def _apply_payment(repo: Repository, title: Title, amount: int, paid_date: str) -> None:
    title.paid_amount = min(title.amount, max(0, title.paid_amount) + amount)
    title.paid_date = paid_date
    if title.paid_amount >= title.amount:
        title.paid_amount = title.amount
        title.status = TitleStatus.PAID
    elif title.paid_amount > 0:
        title.status = TitleStatus.PARTIAL
    else:
        title.status = TitleStatus.OPEN
        title.paid_date = ""
    repo.update_title(title)


def settle_title(
    repo: Repository, title_id: int, transaction_id: int
) -> tuple[Title, Transaction]:
    """Vincula a transação ao título e registra a baixa."""
    title = repo.get_title(title_id)
    txn = repo.get_transaction(transaction_id)
    if title.status not in (TitleStatus.OPEN, TitleStatus.PARTIAL):
        raise ValueError("o título não está em aberto")
    if txn.title_id is not None:
        if txn.title_id == title_id:
            return title, txn
        raise ValueError("a transação já está vinculada a outro título")
    if title.account_id is not None and txn.account_id != title.account_id:
        raise ValueError("a conta da transação difere da conta do título")
    amount = _settlement_amount(title, txn)
    if amount > remaining_amount(title):
        raise ValueError("o valor da transação excede o saldo em aberto do título")
    _apply_payment(repo, title, amount, txn.date)
    repo.set_transaction_title(transaction_id, title_id, reconciled=True)
    return repo.get_title(title_id), repo.get_transaction(transaction_id)


def unsettle_transaction(repo: Repository, transaction_id: int) -> Title | None:
    """Desfaz a baixa: o título volta ao saldo anterior e a transação é liberada."""
    txn = repo.get_transaction(transaction_id)
    if txn.title_id is None:
        return None
    title = repo.get_title(txn.title_id)
    title.paid_amount = max(0, title.paid_amount - abs(txn.amount))
    if title.paid_amount <= 0:
        title.paid_amount = 0
        title.paid_date = ""
        title.status = TitleStatus.OPEN
    elif title.paid_amount >= title.amount:
        title.paid_amount = title.amount
        title.status = TitleStatus.PAID
    else:
        title.status = TitleStatus.PARTIAL
    repo.update_title(title)
    repo.set_transaction_title(transaction_id, None, reconciled=False)
    return title


def adjust_linked_transaction(
    repo: Repository, before: Transaction, after: Transaction
) -> None:
    """Mantém o título coerente quando uma transação vinculada é editada."""
    if before.title_id is None:
        return
    if after.title_id != before.title_id:
        raise ValueError("desvincule a transação antes de trocar o título")
    title = repo.get_title(before.title_id)
    if title.account_id is not None and after.account_id != title.account_id:
        raise ValueError("a conta da transação difere da conta do título")
    amount = _settlement_amount(title, after)
    paid = title.paid_amount + amount - abs(before.amount)
    if paid < 0 or paid > title.amount:
        raise ValueError("a alteração deixaria o título inconsistente")
    title.paid_amount = paid
    if paid >= title.amount:
        title.paid_amount = title.amount
        title.status = TitleStatus.PAID
    elif paid > 0:
        title.status = TitleStatus.PARTIAL
    else:
        title.status = TitleStatus.OPEN
        title.paid_date = ""
    if paid > 0:
        title.paid_date = after.date
    repo.update_title(title)
