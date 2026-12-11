"""Favorecidos (clientes/fornecedores) — puro domínio."""

from __future__ import annotations

from dataclasses import dataclass, field


class FavorecidoKind(str):
    CUSTOMER = "customer"
    SUPPLIER = "supplier"
    BOTH = "both"


@dataclass
class Favorecido:
    name: str
    kind: str = FavorecidoKind.SUPPLIER
    document: str = ""
    phone: str = ""
    email: str = ""
    notes: str = ""
    active: bool = True
    payment_terms_days: int = 0  # prazo padrão de pagamento (dias); 0 = sem prazo
    credit_limit: int = 0  # limite de crédito do cliente (centavos); 0 = sem limite
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        if not self.name.strip():
            raise ValueError("nome do favorecido é obrigatório")
        if self.kind not in (FavorecidoKind.CUSTOMER, FavorecidoKind.SUPPLIER, FavorecidoKind.BOTH):
            raise ValueError("tipo inválido")
        self.payment_terms_days = int(self.payment_terms_days or 0)
        self.credit_limit = int(self.credit_limit or 0)
        if self.payment_terms_days < 0:
            raise ValueError("prazo de pagamento não pode ser negativo")
        if self.credit_limit < 0:
            raise ValueError("limite de crédito não pode ser negativo")