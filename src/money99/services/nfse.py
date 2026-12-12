"""NFS-e (Fase 6): RPS em XML (subconjunto ABRASF) + emissor plugável.

Cada município tem provedor/credenciamento próprios (certificado A1 do
prestador); por isso o emissor real é HTTP+mTLS configurável por ambiente
(`MONEY99_NFSE_PROVIDER=http`, base URL e certificado), com mock local
determinístico para homologação. O XML gerado é um subconjunto mínimo e
documentado — o layout final deve seguir o manual do município.
"""

from __future__ import annotations

import os
import re
import ssl
import urllib.request
from xml.sax.saxutils import escape

from money99.db.repository import Repository
from money99.services import invoicing


def _profile_name(profile) -> str:
    return str(
        getattr(profile, "legal_name", "") or getattr(profile, "name", "")
    )


def build_rps_xml(
    *,
    invoice,
    favorecido,
    profile,
    service_description: str = "",
    tax_code: str = "",
) -> str:
    prestador_cnpj = (
        str(getattr(profile, "cnpj", "") or "")
        .replace(".", "")
        .replace("/", "")
        .replace("-", "")
    )
    tomador_doc = (
        str(getattr(favorecido, "document", "") or "")
        .replace(".", "")
        .replace("/", "")
        .replace("-", "")
        .replace(" ", "")
    )
    tomador_name = str(getattr(favorecido, "name", "") or "")
    descricao = service_description or f"Fatura #{invoice.id} Money 2026"
    valor = f"{invoice.total_amount // 100}.{invoice.total_amount % 100:02d}"
    return (
        '<?xml version="1.0" encoding="UTF-8"?>'
        "<Rps><InfDeclaracaoPrestacaoServico>"
        f"<Numero>{invoice.id}</Numero>"
        f"<DataEmissao>{invoice.issue_date}</DataEmissao>"
        "<Prestador>"
        f"<CpfCnpj><Cnpj>{escape(prestador_cnpj)}</Cnpj></CpfCnpj>"
        f"<RazaoSocial>{escape(_profile_name(profile))}</RazaoSocial>"
        "</Prestador>"
        "<Tomador>"
        f"<Nome>{escape(tomador_name)}</Nome>"
        f"<CpfCnpj><NumDoc>{escape(tomador_doc)}</NumDoc></CpfCnpj>"
        "</Tomador>"
        "<Servico>"
        f"<Discriminacao>{escape(descricao)}</Discriminacao>"
        f"<CodigoTributacaoMunicipio>{escape(str(tax_code or ''))}</CodigoTributacaoMunicipio>"
        f"<Valores><ValorServicos>{valor}</ValorServicos></Valores>"
        "</Servico>"
        "</InfDeclaracaoPrestacaoServico></Rps>"
    )


class MockNfseProvider:
    name = "mock"

    def emit(self, xml: str, *, invoice_id: int) -> dict:
        return {"protocol": f"MOCKNFSE{invoice_id:06d}", "status": "authorized"}


class HttpNfseProvider:
    name = "http"

    def __init__(
        self,
        base_url: str,
        cert_path: str = "",
        key_path: str = "",
        *,
        timeout: float = 60.0,
    ):
        self.base_url = str(base_url or "").rstrip("/")
        if not self.base_url:
            raise ValueError("MONEY99_NFSE_BASE_URL não configurada")
        self.cert_path = cert_path
        self.key_path = key_path
        self.timeout = timeout

    def emit(self, xml: str, *, invoice_id: int) -> dict:
        context = ssl._create_unverified_context()
        if self.cert_path:
            context.load_cert_chain(certfile=self.cert_path, keyfile=self.key_path or None)
        request = urllib.request.Request(
            self.base_url,
            data=xml.encode("utf-8"),
            method="POST",
            headers={"Content-Type": "text/xml; charset=utf-8", "Accept": "application/xml"},
        )
        with urllib.request.urlopen(request, timeout=self.timeout, context=context) as response:
            text = response.read().decode("utf-8", errors="replace")
        match = re.search(r"<(?:[^>]*:)?Numero>([^<]+)</", text)
        return {
            "protocol": match.group(1) if match else "",
            "status": "authorized" if response.status == 200 else "rejected",
        }


def get_nfse_provider():
    if str(os.environ.get("MONEY99_NFSE_PROVIDER", "mock")).lower() == "http":
        return HttpNfseProvider(
            os.environ.get("MONEY99_NFSE_BASE_URL", ""),
            os.environ.get("MONEY99_NFSE_CERT", ""),
            os.environ.get("MONEY99_NFSE_KEY", ""),
        )
    return MockNfseProvider()


def emit_invoice_nfse(
    repo: Repository,
    invoice_id: int,
    *,
    description: str = "",
    tax_code: str = "",
    provider=None,
) -> dict:
    invoice = repo.get_invoice(invoice_id)
    if invoicing.get_invoice_title(repo, invoice) is None:
        raise ValueError("emita a fatura antes de emitir a NFS-e")
    if invoice.nfse_protocol:
        return {
            "invoice_id": invoice.id,
            "nfse_protocol": invoice.nfse_protocol,
            "nfse_status": invoice.nfse_status or "authorized",
            "already_emitted": True,
        }
    if invoice.favorecido_id is None:
        raise ValueError("fatura sem cliente para a NFS-e")
    favorecido = repo.get_favorecido(invoice.favorecido_id)
    if repo.profile_id is None:
        raise ValueError("nenhum perfil ativo")
    profile = repo.get_profile(repo.profile_id)
    if not str(getattr(profile, "cnpj", "") or "").strip():
        raise ValueError("perfil sem CNPJ para emitir NFS-e")
    xml = build_rps_xml(
        invoice=invoice,
        favorecido=favorecido,
        profile=profile,
        service_description=description,
        tax_code=tax_code,
    )
    result = (provider or get_nfse_provider()).emit(xml, invoice_id=invoice.id)
    invoice.nfse_protocol = str(result.get("protocol") or "")
    invoice.nfse_status = str(result.get("status") or "")
    repo.update_invoice(invoice)
    return {
        "invoice_id": invoice.id,
        "nfse_protocol": invoice.nfse_protocol,
        "nfse_status": invoice.nfse_status,
        "already_emitted": False,
    }
