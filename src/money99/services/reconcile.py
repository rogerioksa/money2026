"""Conciliação: resumo por conta (conciliado x pendente x saldo do extrato)."""

from __future__ import annotations

from money99.db.repository import Repository


def reconciliation_summary(repo: Repository, account_id: int) -> dict:
    """Resumo de conciliação: saldo atual, conciliado, pendentes, diferença."""
    balance = repo.account_balance(account_id)
    reconciled_total = 0
    pending_count = 0
    pending_total = 0
    for txn in repo.list_transactions(account_id=account_id):
        signed = txn.amount if txn.account_id == account_id else -txn.amount
        if txn.reconciled:
            reconciled_total += signed
        else:
            pending_count += 1
            pending_total += signed
    return {
        "account_id": account_id,
        "balance": balance,
        "reconciled_total": reconciled_total,
        "pending_count": pending_count,
        "pending_total": pending_total,
        "difference": balance - reconciled_total,
    }


def _signed_for_account(txn, account_id: int) -> int:
    return txn.amount if txn.account_id == account_id else -txn.amount


def session_summary(repo: Repository, session_obj) -> dict:
    """Totais da sessão na perspectiva da conta, até a data do extrato."""
    reconciled_total = 0
    pending_count = 0
    pending_total = 0
    for txn in repo.list_transactions(account_id=session_obj.account_id):
        if txn.date > session_obj.statement_date:
            continue
        signed = _signed_for_account(txn, session_obj.account_id)
        if txn.reconciled:
            reconciled_total += signed
        else:
            pending_count += 1
            pending_total += signed
    return {
        "id": session_obj.id,
        "account_id": session_obj.account_id,
        "statement_date": session_obj.statement_date,
        "statement_balance": session_obj.statement_balance,
        "status": session_obj.status,
        "created_at": session_obj.created_at,
        "closed_at": session_obj.closed_at,
        "reconciled_total_up_to": reconciled_total,
        "pending_count_up_to": pending_count,
        "pending_total_up_to": pending_total,
        "difference": session_obj.statement_balance - reconciled_total,
    }


def start_session(repo: Repository, account_id: int, statement_date: str, statement_balance: int):
    from money99.domain.reconcile import ReconcileSession

    return repo.create_reconcile_session(ReconcileSession(
        account_id=int(account_id),
        statement_date=str(statement_date),
        statement_balance=int(statement_balance),
    ))


def reconcile_up_to(repo: Repository, session_id: int, transaction_ids=None) -> dict:
    """Concilia lançamentos até a data do extrato dentro da sessão aberta."""
    session_obj = repo.get_reconcile_session(session_id)
    if session_obj.status != "open":
        raise ValueError("conciliação encerrada não aceita lançamentos")
    txns = [
        t for t in repo.list_transactions(account_id=session_obj.account_id)
        if t.date <= session_obj.statement_date and not t.reconciled
    ]
    if transaction_ids is not None:
        wanted = {int(i) for i in transaction_ids}
        txns = [t for t in txns if t.id in wanted]
        if len(txns) != len(wanted):
            raise ValueError(
                "alguns lançamentos não estão pendentes até a data do extrato desta conta"
            )
    for txn in txns:
        repo.set_reconciled(txn.id, True, session_id=session_obj.id)
    return session_summary(repo, session_obj)


def close_session(repo: Repository, session_id: int) -> dict:
    session_obj = repo.get_reconcile_session(session_id)
    if session_obj.status != "open":
        raise ValueError("conciliação já está encerrada")
    summary = session_summary(repo, session_obj)
    if summary["pending_count_up_to"] > 0:
        raise ValueError(
            f"restam {summary['pending_count_up_to']} lançamento(s) até "
            f"{session_obj.statement_date} sem conciliar"
        )
    closed = repo.set_reconcile_session_status(session_id, "closed")
    return session_summary(repo, closed)


def reopen_session(repo: Repository, session_id: int) -> dict:
    session_obj = repo.get_reconcile_session(session_id)
    if session_obj.status != "closed":
        raise ValueError("conciliação já está aberta")
    reopened = repo.set_reconcile_session_status(session_id, "open")
    return session_summary(repo, reopened)


def suggest_matches(repo, account_id: int, *, day_window: int = 3) -> list[dict]:
    """Sugere pares de lançamentos não conciliados com mesmo valor (absoluto)
    e datas próximas, para revisão em lote na conciliação."""
    from datetime import date

    txns = [
        t for t in repo.list_transactions(account_id=account_id)
        if not t.reconciled
    ]
    # normaliza para a perspectiva da conta
    items = []
    for t in txns:
        signed = t.amount if t.account_id == account_id else -t.amount
        items.append({"txn": t, "signed": signed, "abs": abs(signed)})

    groups: list[dict] = []
    used: set[int] = set()
    # ordena por data para agrupar
    items.sort(key=lambda x: x["txn"].date)
    for i, a in enumerate(items):
        if a["txn"].id in used:
            continue
        candidates = []
        for b in items[i + 1 :]:
            if b["txn"].id in used:
                continue
            if a["abs"] != b["abs"] or a["abs"] == 0:
                continue
            try:
                da = date.fromisoformat(a["txn"].date)
                db = date.fromisoformat(b["txn"].date)
            except ValueError:
                continue
            if abs((da - db).days) <= day_window:
                candidates.append(b)
        if candidates:
            used.add(a["txn"].id)
            for c in candidates:
                used.add(c["txn"].id)
            groups.append({
                "amount": a["abs"],
                "transactions": [
                    {
                        "id": a["txn"].id,
                        "date": a["txn"].date,
                        "description": a["txn"].description,
                        "amount": a["signed"],
                    }
                ] + [
                    {
                        "id": c["txn"].id,
                        "date": c["txn"].date,
                        "description": c["txn"].description,
                        "amount": c["signed"],
                    }
                    for c in candidates
                ],
            })
    return groups
