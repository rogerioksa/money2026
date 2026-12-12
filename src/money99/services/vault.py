"""Cofre de tokens (Open Finance/PSP): cifragem autenticada com stdlib.

Cifra de fluxo HMAC-SHA256 (chave derivada do arquivo de segredo local) +
MAC encrypt-then-MAC truncado, formato base64url(nonce|tag|cifra).
Suficiente para tokens de provedor em repouso no app local; a chave-mestra
deve migrar para cofre do SO (DPAPI/Keychain) numa fase de nuvem.
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import os

_NONCE_LEN = 16
_TAG_LEN = 16


def _derive_key(key: bytes | None) -> bytes:
    if key is not None:
        return hashlib.sha256(key).digest()
    from money99.data_path import secret_key

    return hashlib.sha256(secret_key().encode()).digest()


def _keystream(key: bytes, nonce: bytes, length: int) -> bytes:
    blocks = []
    counter = 0
    total = 0
    while total < length:
        block = hmac.new(
            key,
            b"vault-stream:" + nonce + counter.to_bytes(4, "big"),
            hashlib.sha256,
        ).digest()
        blocks.append(block)
        total += len(block)
        counter += 1
    return b"".join(blocks)[:length]


def encrypt_token(plaintext: str, *, key: bytes | None = None) -> str:
    if not plaintext:
        return ""
    derived = _derive_key(key)
    nonce = os.urandom(_NONCE_LEN)
    raw = plaintext.encode("utf-8")
    cipher = bytes(b ^ s for b, s in zip(raw, _keystream(derived, nonce, len(raw)), strict=True))
    tag = hmac.new(derived, b"vault-mac:" + nonce + cipher, hashlib.sha256).digest()[:_TAG_LEN]
    return base64.urlsafe_b64encode(nonce + tag + cipher).decode("ascii")


def decrypt_token(token: str, *, key: bytes | None = None) -> str:
    if not token:
        return ""
    derived = _derive_key(key)
    try:
        blob = base64.urlsafe_b64decode(token.encode("ascii"))
    except Exception:
        raise ValueError("token inválido no cofre") from None
    if len(blob) < _NONCE_LEN + _TAG_LEN:
        raise ValueError("token inválido no cofre")
    nonce = blob[:_NONCE_LEN]
    tag = blob[_NONCE_LEN:_NONCE_LEN + _TAG_LEN]
    cipher = blob[_NONCE_LEN + _TAG_LEN:]
    expected = hmac.new(derived, b"vault-mac:" + nonce + cipher, hashlib.sha256).digest()[:_TAG_LEN]
    if not hmac.compare_digest(tag, expected):
        raise ValueError("token adulterado ou chave divergente")
    raw = bytes(b ^ s for b, s in zip(cipher, _keystream(derived, nonce, len(cipher)), strict=True))
    return raw.decode("utf-8")
