"""Payload Pix BR Code (copia e cola) — puro domínio, sem QR-image.

Monta o payload EMV do Banco Central (GUI com.br.bcb.pix) com CRC16-CCITT,
a partir de chave, valor em centavos inteiros, txid e recebedor. A imagem
do QR é apresentação (fase posterior); o payload é o artefato canônico.
"""

from __future__ import annotations

import re
import unicodedata


def _normalize_text(value: str, *, max_len: int) -> str:
    decomposed = unicodedata.normalize("NFKD", value or "")
    ascii_only = "".join(c for c in decomposed if not unicodedata.combining(c))
    cleaned = re.sub(r"[^A-Za-z0-9 ]", " ", ascii_only).strip().upper()
    cleaned = re.sub(r"\s+", " ", cleaned)
    return cleaned[:max_len] or "CLIENTE"


def _field(field_id: str, value: str) -> str:
    return f"{field_id}{len(value):02d}{value}"


def crc16_ccitt(payload: str) -> str:
    """CRC16-CCITT (0xFFFF) sobre o payload ASCII, como no BR Code."""
    crc = 0xFFFF
    for ch in payload:
        crc ^= ord(ch) << 8
        for _ in range(8):
            crc = (crc << 1) ^ 0x1021 if crc & 0x8000 else crc << 1
            crc &= 0xFFFF
    return f"{crc:04X}"


def sanitize_txid(value: str) -> str:
    cleaned = re.sub(r"[^A-Za-z0-9]", "", value or "")[:25]
    return cleaned or "FATURA"


def build_pix_payload(
    *,
    pix_key: str,
    amount_cents: int,
    txid: str,
    receiver_name: str = "",
    receiver_city: str = "",
) -> str:
    """BR Code copia-e-cola para Pix estático (valor presente)."""
    key = (pix_key or "").strip()
    if not key:
        raise ValueError("chave Pix é obrigatória")
    if amount_cents <= 0:
        raise ValueError("valor do Pix deve ser positivo")
    amount = f"{amount_cents // 100}.{amount_cents % 100:02d}"
    gui = _field("00", "BR.GOV.BCB.PIX") + _field("01", key)
    merchant = (
        _field("00", "01")
        + _field("26", gui)
        + _field("52", "0000")
        + _field("53", "986")
        + _field("54", amount)
        + _field("55", "0")
        + _field("58", "BR")
        + _field("59", _normalize_text(receiver_name, max_len=25))
        + _field("60", _normalize_text(receiver_city or "BRASIL", max_len=15))
        + _field("62", _field("05", sanitize_txid(txid)))
    )
    base = merchant + "6304"
    return base + crc16_ccitt(base)
