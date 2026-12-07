"""Baixa de títulos (CAR/CAP) por conciliação com transações.

Uma transação importada pode ser vinculada a um título em aberto/parcial: o
vínculo marca a transação como conciliada e atualiza o valor pago do título,
sem criar um lançamento duplicado. O vínculo fica em `transactions.title_id`.
"""

from __future__ import annotations

from money99.db.repository import Repository
from money99.domain.title import Title, TitleStatus, TitleType
from money99.domain.transaction import Transaction


def remaining_amount(title: Title) -> int:
    """Saldo em aberto do título (nunca negativo)."""
    return max(0, title.amount - max(0, title.paid_amount))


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
