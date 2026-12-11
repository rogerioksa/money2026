"""Parser de boleto pela linha digitável (47 dígitos) — puro domínio.

Valida os DVs de campo (módulo 10) e o DV geral do código de barras
(módulo 11), extraindo banco, fator de vencimento e valor (centavos).
O fator de vencimento roda em ciclos de 9000 dias desde 1997-10-07
(nova era a partir de 2026-02-22); o parser escolhe a data mais próxima
de hoje entre os ciclos possíveis. O CNPJ do beneficiário não consta da
linha digitável padrão, por isso não é inferido.
"""

from __future__ import annotations

from datetime import date, timedelta

FACTOR_BASE = date(1997, 10, 7)
FACTOR_NEW_ERA = date(2026, 2, 22)


def _mod10_digit(field: str) -> str:
    total = 0
    weight = 2
    for ch in reversed(field):
        product = int(ch) * weight
        if product > 9:
            product -= 9
        total += product
        weight = 1 if weight == 2 else 2
    return str((10 - (total % 10)) % 10)


def _mod11_barcode_digit(barcode_without_dv: str) -> str:
    total = 0
    weight = 2
    for ch in reversed(barcode_without_dv):
        total += int(ch) * weight
        weight = weight + 1 if weight < 9 else 2
    remainder = total % 11
    if remainder in (0, 1):
        return "1"
    digit = 11 - remainder
    return str(digit if digit <= 9 else 1)


def _due_date_from_factor(factor: int, *, today: date | None = None) -> date:
    reference = today or date.today()
    candidates = [FACTOR_BASE + timedelta(days=factor)]
    if factor >= 1000:
        candidates.append(FACTOR_NEW_ERA + timedelta(days=factor - 1000))
    return min(candidates, key=lambda d: abs((d - reference).days))


def parse_boleto_line(text: str, *, today: date | None = None) -> dict:
    """Converte a linha digitável (com ou sem formatação) nos dados do boleto."""
    digits = "".join(ch for ch in str(text or "") if ch.isdigit())
    if len(digits) != 47:
        raise ValueError("linha digitável deve ter 47 dígitos")
    field1 = digits[0:10]
    field2 = digits[10:21]
    field3 = digits[21:32]
    general_dv = digits[32]
    field5 = digits[33:47]
    if _mod10_digit(field1[:9]) != field1[9]:
        raise ValueError("dígito verificador do campo 1 inválido")
    if _mod10_digit(field2[:10]) != field2[10]:
        raise ValueError("dígito verificador do campo 2 inválido")
    if _mod10_digit(field3[:10]) != field3[10]:
        raise ValueError("dígito verificador do campo 3 inválido")

    bank_code = field1[0:3]
    currency = field1[3]
    free_field = field1[4:9] + field2[:10] + field3[:10]
    factor_text = field5[0:4]
    amount_text = field5[4:14]
    factor = int(factor_text)
    amount_cents = int(amount_text)
    barcode_without_dv = bank_code + currency + factor_text + amount_text + free_field
    if _mod11_barcode_digit(barcode_without_dv) != general_dv:
        raise ValueError("dígito verificador geral do boleto inválido")
    if amount_cents <= 0:
        raise ValueError("valor do boleto deve ser positivo")
    return {
        "bank_code": bank_code,
        "currency": currency,
        "amount_cents": amount_cents,
        "due_date": _due_date_from_factor(factor, today=today).isoformat(),
        "barcode": barcode_without_dv[:4] + general_dv + barcode_without_dv[4:],
        "linha_digitavel": digits,
    }
