"""DDA (captura de boletos): entrada em lote pela linha digitável.

Quando houver convênio DDA/Open Finance, o provedor entrega as linhas e
esta rotina cria os títulos; hoje o mesmo caminho serve para colar várias
linhas digitáveis de uma vez. Deduplicação pela linha gravada em `notes`.
"""

from __future__ import annotations

from money99.db.repository import Repository
from money99.domain.boleto import parse_boleto_line
from money99.domain.title import Title


def import_dda_lines(
    repo: Repository, lines, *, account_id=None
) -> dict:
    if account_id not in (None, ""):
        repo.get_account(int(account_id))
    existing_notes = {
        str(t.notes or "")
        for t in repo.list_titles()
    }
    created = 0
    skipped_duplicates = 0
    invalid: list[dict] = []
    for index, raw_line in enumerate(lines or [], start=1):
        line = str(raw_line or "").strip()
        if not line:
            continue
        try:
            parsed = parse_boleto_line(line)
        except (ValueError, TypeError) as exc:
            invalid.append({"row": index, "error": str(exc)})
            continue
        marker = f"Linha digitável: {parsed['linha_digitavel']}"
        if any(parsed["linha_digitavel"] in notes for notes in existing_notes):
            skipped_duplicates += 1
            continue
        repo.add_title(Title(
            type="payable",
            description=f"Boleto DDA {parsed['bank_code']} …{parsed['barcode'][-4:]}",
            amount=parsed["amount_cents"],
            due_date=parsed["due_date"],
            account_id=int(account_id) if account_id not in (None, "") else None,
            notes=marker,
        ))
        existing_notes.add(marker)
        created += 1
    return {
        "created": created,
        "skipped_duplicates": skipped_duplicates,
        "invalid": invalid,
    }
