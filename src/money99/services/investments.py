"""Investimentos (B3): posições, accrual de renda fixa e importação.

O resumo recalcula cada posição a partir dos eventos (custo médio na
renda variável; lotes FIFO na renda fixa). Séries de índices (CDI/IPCA)
vêm do BCB-SGS com cache local em `data/bcb_cache/`; sem rede, a renda
fixa indexada é avaliada pelo custo e sinalizada com
`accrual_unavailable`.
"""

from __future__ import annotations

import base64
import csv
import io
import json
import re
import unicodedata
import urllib.request
import zipfile
from datetime import date
from decimal import ROUND_HALF_UP, Decimal
from pathlib import Path
from xml.etree import ElementTree

from money99.db.repository import Repository
from money99.domain.business import line_total_cents, parse_qty
from money99.domain.investments import (
    Indexator,
    InvestmentAsset,
    InvestmentEvent,
    compute_position,
)
from money99.domain.money import format_brl, parse_brl, parse_iso_date

CDI_SERIES = 432
IPCA_SERIES = 433


def _default_fetcher(url: str) -> list[dict]:
    request = urllib.request.Request(url, headers={"User-Agent": "Money2026-Investimentos"})
    with urllib.request.urlopen(request, timeout=20) as response:
        return json.loads(response.read().decode("utf-8"))


def _cache_dir(cache_dir: Path | None) -> Path:
    if cache_dir is not None:
        cache_dir.mkdir(parents=True, exist_ok=True)
        return cache_dir
    from money99.data_path import data_dir

    path = data_dir() / "bcb_cache"
    path.mkdir(parents=True, exist_ok=True)
    return path


def _bcb_rows(
    code: int,
    start: date,
    end: date,
    *,
    fetcher=None,
    cache_dir: Path | None = None,
) -> list[tuple[date, Decimal]]:
    cache_path = _cache_dir(cache_dir) / f"bcb_{code}_{start.isoformat()}_{end.isoformat()}.json"
    if cache_path.exists():
        raw = json.loads(cache_path.read_text(encoding="utf-8"))
    else:
        fetch = fetcher or _default_fetcher
        url = (
            "https://api.bcb.gov.br/dadosabertosserie/portugues/serie/json/"
            f"{code}?dataInicial={start:%d/%m/%Y}&dataFinal={end:%d/%m/%Y}"
        )
        raw = fetch(url)
        cache_path.write_text(json.dumps(raw), encoding="utf-8")
    rows: list[tuple[date, Decimal]] = []
    for item in raw or []:
        try:
            day_text = str(item.get("data") or "")
            parsed = parse_iso_date(
                f"{day_text[6:10]}-{day_text[3:5]}-{day_text[0:2]}"
                if len(day_text) == 10 and day_text[2] == "/"
                else day_text
            )
            value = Decimal(str(item.get("valor")).replace(",", "."))
        except (ValueError, ArithmeticError):
            continue
        rows.append((date(int(parsed[0]), int(parsed[1]), int(parsed[2])), value))
    return rows


def _annualized_factor(rate_pct: Decimal, days: int) -> Decimal:
    """(1 + taxa a.a.)^(dias/365) com Decimal exato via ln/exp."""
    if days <= 0 or rate_pct == 0:
        return Decimal("1")
    base = Decimal("1") + rate_pct / Decimal("100")
    return (base.ln() * Decimal(days) / Decimal(365)).exp()


def accrual_factor(
    asset: InvestmentAsset,
    from_date: date,
    to_date: date,
    *,
    fetcher=None,
    cache_dir: Path | None = None,
) -> Decimal | None:
    """Fator de correção do indexador entre duas datas (None = indisponível)."""
    if to_date <= from_date:
        return Decimal("1")
    rate = asset.contracted_rate
    try:
        if asset.indexator == Indexator.PREFIXED:
            return _annualized_factor(rate, (to_date - from_date).days)
        if asset.indexator == Indexator.CDI:
            factor = Decimal("1")
            found = False
            for row_date, daily_pct in _bcb_rows(
                CDI_SERIES, from_date, to_date, fetcher=fetcher, cache_dir=cache_dir
            ):
                if from_date < row_date <= to_date:
                    factor *= Decimal("1") + daily_pct * rate / Decimal("10000")
                    found = True
            return factor if found else None
        if asset.indexator == Indexator.IPCA:
            factor = Decimal("1")
            found = False
            for row_date, monthly_pct in _bcb_rows(
                IPCA_SERIES, from_date, to_date, fetcher=fetcher, cache_dir=cache_dir
            ):
                if from_date < row_date <= to_date:
                    factor *= Decimal("1") + monthly_pct / Decimal("100")
                    found = True
            if not found:
                return None
            return factor * _annualized_factor(rate, (to_date - from_date).days)
    except Exception:
        return None
    return None


def _parse_as_of(as_of: str | None) -> date:
    if not as_of:
        return date.today()
    parsed = parse_iso_date(as_of)
    return date(int(parsed[0]), int(parsed[1]), int(parsed[2]))


def asset_position_summary(
    repo: Repository,
    asset: InvestmentAsset,
    *,
    as_of: str | None = None,
    fetcher=None,
    cache_dir: Path | None = None,
) -> dict:
    reference = _parse_as_of(as_of)
    events = repo.list_investment_events(asset.id)
    position = compute_position(asset, events)
    market_value: int | None = None
    accrual_unavailable = False
    if position.qty > 0:
        if asset.is_variable:
            if asset.current_price_cents is not None:
                market_value = line_total_cents(position.qty, asset.current_price_cents)
        else:
            total = Decimal("0")
            unavailable = False
            for lot_date_text, lot_qty, lot_price in position.lots:
                lot_date = _parse_as_of(lot_date_text)
                factor = accrual_factor(
                    asset, lot_date, reference, fetcher=fetcher, cache_dir=cache_dir
                )
                if factor is None:
                    unavailable = True
                    break
                total += Decimal(lot_qty) * Decimal(lot_price) * factor
            if unavailable:
                accrual_unavailable = True
            else:
                market_value = int(total.quantize(Decimal("1"), rounding=ROUND_HALF_UP))
    unrealized = (
        market_value - position.cost_basis_cents if market_value is not None else None
    )
    return {
        "asset_id": asset.id,
        "ticker": asset.ticker,
        "name": asset.name,
        "asset_class": asset.asset_class,
        "indexator": asset.indexator if not asset.is_variable else "",
        "contracted_rate": str(asset.contracted_rate),
        "current_price_cents": asset.current_price_cents,
        "qty": str(position.qty),
        "avg_cost_cents": str(position.avg_cost_cents),
        "cost_basis_cents": position.cost_basis_cents,
        "market_value_cents": market_value,
        "unrealized_gain_cents": unrealized,
        "realized_gain_cents": position.realized_gain_cents,
        "income_cents": position.income_cents,
        "accrual_unavailable": accrual_unavailable,
    }


def portfolio_summary(
    repo: Repository,
    *,
    as_of: str | None = None,
    fetcher=None,
    cache_dir: Path | None = None,
) -> dict:
    assets = repo.list_investment_assets()
    summaries = [
        asset_position_summary(repo, asset, as_of=as_of, fetcher=fetcher, cache_dir=cache_dir)
        for asset in assets
    ]
    known_market = sum(
        s["market_value_cents"] for s in summaries if s["market_value_cents"] is not None
    )
    allocation: dict[str, dict] = {}
    for summary in summaries:
        market = summary["market_value_cents"]
        if market is None:
            continue
        bucket = allocation.setdefault(
            summary["asset_class"], {"market_value_cents": 0, "pct": 0.0}
        )
        bucket["market_value_cents"] += market
    for bucket in allocation.values():
        bucket["pct"] = (
            round(bucket["market_value_cents"] * 100 / known_market, 2)
            if known_market > 0
            else 0.0
        )
    return {
        "as_of": _parse_as_of(as_of).isoformat(),
        "assets": summaries,
        "allocation_by_class": allocation,
        "totals": {
            "market_value_cents": known_market,
            "cost_basis_cents": sum(s["cost_basis_cents"] for s in summaries),
            "unrealized_gain_cents": sum(
                s["unrealized_gain_cents"] or 0 for s in summaries
            ),
            "realized_gain_cents": sum(s["realized_gain_cents"] for s in summaries),
            "income_cents": sum(s["income_cents"] for s in summaries),
        },
    }


def create_event(repo: Repository, payload: dict) -> tuple[InvestmentEvent, bool]:
    """Cria evento validando a posição; external_id repetido devolve o existente."""
    external_id = str(payload.get("external_id") or "").strip()
    if external_id:
        existing = repo.get_event_by_external_id(external_id)
        if existing is not None:
            return existing, False
    asset_id = payload.get("asset_id")
    if asset_id is None or asset_id == "":
        raise ValueError("informe o ativo")
    asset = repo.get_investment_asset(int(asset_id))
    event = InvestmentEvent(
        asset_id=asset.id,
        date=str(payload.get("date") or ""),
        type=str(payload.get("type") or "buy"),
        qty=payload.get("qty", 0),
        unit_price_cents=int(payload.get("unit_price_cents") or 0),
        amount_cents=int(payload.get("amount_cents") or 0),
        external_id=external_id,
        notes=str(payload.get("notes") or ""),
    )
    # Valida a posição resultante (venda maior que a posição falha aqui).
    compute_position(asset, [*repo.list_investment_events(asset.id), event])
    return repo.add_investment_event(event), True


def _normalize_header(value: str) -> str:
    decomposed = unicodedata.normalize("NFKD", value or "")
    plain = "".join(c for c in decomposed if not unicodedata.combining(c))
    return re.sub(r"[^a-z0-9]", "", plain.lower())


_HEADER_ALIASES = {
    "data": "date", "date": "date", "dia": "date",
    "ativo": "ticker", "ticker": "ticker", "papel": "ticker", "codigo": "ticker",
    "nome": "name", "nomeativo": "name",
    "classe": "asset_class", "classeativo": "asset_class", "tipoativo": "asset_class",
    "tipo": "type", "operacao": "type", "evento": "type", "movimentacao": "type", "type": "type",
    "quantidade": "qty", "quant": "qty", "qty": "qty", "quantidadeaçoes": "qty",
    "preco": "unit_price", "preco medio": "unit_price", "preco unitario": "unit_price",
    "valor": "amount", "total": "amount", "valor total": "amount",
    "id": "external_id", "externalid": "external_id", "codigoexterno": "external_id",
}

_TYPE_MAP = {
    "compra": "buy", "buy": "buy", "c": "buy",
    "venda": "sell", "sell": "sell", "v": "sell",
    "dividendo": "dividend", "dividend": "dividend", "div": "dividend", "rendimento": "dividend",
    "jcp": "jcp", "juros sobre capital": "jcp", "jurossobrecapital": "jcp",
    "desdobramento": "split", "grupamento": "split", "split": "split", "bonificacao": "split",
}


def _rows_to_dicts(rows: list[list[str]]) -> list[dict]:
    if not rows:
        return []
    headers = []
    for cell in rows[0]:
        key = _HEADER_ALIASES.get(_normalize_header(str(cell)))
        headers.append(key)
    result = []
    for row in rows[1:]:
        if not any(str(c).strip() for c in row):
            continue
        item = {}
        for idx, key in enumerate(headers):
            if key and idx < len(row):
                item[key] = str(row[idx]).strip()
        result.append(item)
    return result


def _xlsx_rows(data: bytes) -> list[list[str]]:
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        names = archive.namelist()
        shared: list[str] = []
        if "xl/sharedStrings.xml" in names:
            root = ElementTree.fromstring(archive.read("xl/sharedStrings.xml"))
            for si in root:
                texts = []
                for node in si.iter():
                    if node.tag.split("}")[-1] == "t":
                        texts.append(node.text or "")
                shared.append("".join(texts))
        sheet_name = None
        for candidate in ("xl/worksheets/sheet1.xml",):
            if candidate in names:
                sheet_name = candidate
                break
        if sheet_name is None:
            sheets = sorted(
                n for n in names
                if n.startswith("xl/worksheets/") and n.endswith(".xml")
            )
            if not sheets:
                raise ValueError("planilha sem abas")
            sheet_name = sheets[0]
        root = ElementTree.fromstring(archive.read(sheet_name))
        rows: list[list[str]] = []
        for row_node in root.iter():
            if row_node.tag.split("}")[-1] != "row":
                continue
            cells: dict[int, str] = {}
            max_idx = -1
            for cell in row_node:
                if cell.tag.split("}")[-1] != "c":
                    continue
                ref = cell.get("r", "")
                letters = "".join(ch for ch in ref if ch.isalpha())
                col = 0
                for ch in letters:
                    col = col * 26 + (ord(ch.upper()) - 64)
                col_idx = col - 1
                value = ""
                for child in cell:
                    local = child.tag.split("}")[-1]
                    if local == "v":
                        value = child.text or ""
                        if cell.get("t") == "s" and value.isdigit():
                            value = shared[int(value)] if int(value) < len(shared) else ""
                    elif local == "is":
                        value = "".join(
                            n.text or ""
                            for n in child.iter()
                            if n.tag.split("}")[-1] == "t"
                        )
                cells[col_idx] = value
                max_idx = max(max_idx, col_idx)
            rows.append([cells.get(i, "") for i in range(max_idx + 1)])
        return rows


def parse_import_rows(content, filename: str = "") -> list[dict]:
    lowered = str(filename or "").lower()
    is_xlsx = lowered.endswith(".xlsx") or (
        isinstance(content, (bytes, bytearray)) and content[:2] == b"PK"
    )
    if is_xlsx:
        if isinstance(content, (bytes, bytearray)):
            data = bytes(content)
        else:
            data = base64.b64decode(str(content))
        return _rows_to_dicts(_xlsx_rows(data))
    if isinstance(content, (bytes, bytearray)):
        text = content.decode("utf-8-sig", errors="replace")
    else:
        text = str(content)
    text = text.lstrip("\ufeff")
    lines = [line for line in text.splitlines() if line.strip()]
    if not lines:
        return []
    delimiter = ";" if ";" in lines[0] else ","
    reader = csv.reader(io.StringIO(text), delimiter=delimiter)
    return _rows_to_dicts([row for row in reader if any(c.strip() for c in row)])


def _parse_import_date(value: str) -> str:
    text = str(value or "").strip()
    match = re.match(r"^(\d{4})-(\d{2})-(\d{2})", text)
    if match:
        iso = text[:10]
    else:
        match = re.match(r"^(\d{1,2})[/.\-](\d{1,2})[/.\-](\d{4})", text)
        if not match:
            raise ValueError(f"data inválida: {value}")
        iso = f"{int(match.group(3)):04d}-{int(match.group(2)):02d}-{int(match.group(1)):02d}"
    parse_iso_date(iso)
    return iso


def _parse_import_qty(value) -> object:
    text = str(value or "").strip()
    if re.match(r"^\d{1,3}(\.\d{3})+(,\d+)?$", text):
        text = text.replace(".", "").replace(",", ".")
    return parse_qty(text)


def _parse_import_money(value) -> int:
    text = str(value or "").strip()
    if not text:
        return 0
    try:
        return parse_brl(text)
    except ValueError:
        if "," in text:
            return int(Decimal(text.replace(".", "").replace(",", ".")) * 100)
        return int(Decimal(text) * 100)


def import_events(repo: Repository, rows: list[dict]) -> dict:
    imported = 0
    skipped_duplicates = 0
    skipped_invalid: list[dict] = []
    created_assets: list[str] = []
    for index, row in enumerate(rows, start=1):
        try:
            ticker = str(row.get("ticker") or "").strip().upper()
            if not ticker:
                raise ValueError("ticker ausente")
            asset = repo.get_asset_by_ticker(ticker)
            if asset is None:
                valid_classes = {
                    "stock", "fii", "etf", "bdr", "treasury", "cdb", "lci", "lca",
                }
                raw_class = _normalize_header(str(row.get("asset_class") or ""))
                asset = repo.add_investment_asset(InvestmentAsset(
                    ticker=ticker,
                    asset_class=raw_class if raw_class in valid_classes else "stock",
                    name=str(row.get("name") or ticker),
                ))
                created_assets.append(ticker)
            raw_type = _normalize_header(str(row.get("type") or "compra"))
            event_type = _TYPE_MAP.get(raw_type, raw_type)
            event_date = _parse_import_date(str(row.get("date") or ""))
            qty = _parse_import_qty(row.get("qty")) if row.get("qty") not in (None, "") else 0
            unit_price = _parse_import_money(row.get("unit_price")) if row.get("unit_price") else 0
            amount = _parse_import_money(row.get("amount")) if row.get("amount") else 0
            if event_type in ("dividend", "jcp") and amount <= 0:
                amount = unit_price
                unit_price = 0
            external_id = str(row.get("external_id") or "").strip() or (
                f"IMP|{ticker}|{event_date}|{event_type}|{qty}|{unit_price}|{amount}"
            )
            _, created = create_event(repo, {
                "asset_id": asset.id,
                "date": event_date,
                "type": event_type,
                "qty": qty,
                "unit_price_cents": unit_price,
                "amount_cents": amount,
                "external_id": external_id,
            })
            if created:
                imported += 1
            else:
                skipped_duplicates += 1
        except Exception as exc:  # linha inválida não derruba a importação
            skipped_invalid.append({"row": index, "error": str(exc)})
    return {
        "imported": imported,
        "skipped_duplicates": skipped_duplicates,
        "skipped_invalid": skipped_invalid,
        "created_assets": created_assets,
    }


def format_money_from_cents(cents: int) -> str:
    return format_brl(cents, with_symbol=True)
