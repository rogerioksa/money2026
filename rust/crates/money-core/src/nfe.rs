//! Importação da NF-e (XML) do fornecedor: leitura do documento autorizado
//! de entrada (`nfeProc`/`NFe`/`infNFe`) para lançar a compra no Money —
//! fornecedor, itens (catálogo/estoque) e títulos a pagar pelas duplicatas.
//!
//! O parser é propositalmente tolerante (campos ausentes viram zero/vazio) e
//! não usa `float`: valores monetários em centavos e quantidades em
//! milésimos, com arredondamento HALF_UP na conversão de decimais.

use crate::business::parse_qty_milli;
use crate::date::IsoDate;
use crate::error::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NfeItem {
    pub number: i64,
    pub code: String,
    pub gtin: String,
    pub description: String,
    pub ncm: String,
    pub cest: String,
    pub cfop: String,
    pub unit: String,
    /// Quantidade em milésimos.
    pub qty_milli: i64,
    /// Centavos.
    pub unit_price: i64,
    /// Centavos.
    pub total: i64,
    pub icms_cst: String,
    pub icms_origin: String,
    pub icms_rate_bp: i64,
    pub ipi_cst: String,
    pub ipi_rate_bp: i64,
    pub pis_cst: String,
    pub pis_rate_bp: i64,
    pub cofins_cst: String,
    pub cofins_rate_bp: i64,
    // Reforma tributária (bloco IBSCBS, quando presente no XML).
    pub cst_ibs_cbs: String,
    pub c_class_trib: String,
    pub ibs_uf_rate_bp: i64,
    pub ibs_mun_rate_bp: i64,
    pub cbs_rate_bp: i64,
    pub ibs_cbs_bc_reduction_bp: i64,
    pub ibs_cbs_aliquot_reduction_bp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NfeDuplicate {
    pub number: String,
    pub due_date: String,
    /// Centavos.
    pub amount: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NfeData {
    /// Chave de acesso (44 dígitos, sem o prefixo "NFe").
    pub access_key: String,
    pub number: String,
    pub series: String,
    pub model: String,
    /// tpNF: "1" entrada, "2" saída.
    pub entry_type: String,
    pub nature: String,
    /// ISO AAAA-MM-DD (data de emissão).
    pub emit_date: String,
    /// Protocolo de autorização (protNFe), quando presente.
    #[serde(default)]
    pub protocol: String,
    pub emitter_name: String,
    pub emitter_fantasy: String,
    pub emitter_document: String,
    pub emitter_ie: String,
    pub emitter_address: String,
    pub recipient_document: String,
    pub recipient_name: String,
    // Totais (centavos).
    pub products_total: i64,
    pub discount: i64,
    pub freight: i64,
    pub insurance: i64,
    pub other: i64,
    pub icms_total: i64,
    pub ipi_total: i64,
    pub pis_total: i64,
    pub cofins_total: i64,
    pub total: i64,
    pub items: Vec<NfeItem>,
    pub duplicates: Vec<NfeDuplicate>,
    pub payment_type: String,
    pub payment_amount: i64,
}

impl NfeData {
    pub fn is_entry(&self) -> bool {
        self.entry_type == "1"
    }

    pub fn items_total(&self) -> i64 {
        self.items.iter().map(|item| item.total).sum()
    }

    pub fn duplicates_total(&self) -> i64 {
        self.duplicates.iter().map(|dup| dup.amount).sum()
    }
}

/// Dígito verificador da chave de acesso (44 dígitos; módulo 11, pesos 2–9).
pub fn access_key_check_digit(base43: &str) -> Option<u32> {
    if base43.len() != 43 || !base43.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut sum: u32 = 0;
    for (i, c) in base43.chars().rev().enumerate() {
        let weight = 2 + (i % 8) as u32;
        sum += c.to_digit(10).unwrap() * weight;
    }
    let rest = sum % 11;
    Some(if rest < 2 { 0 } else { 11 - rest })
}

pub fn validate_access_key(key: &str) -> bool {
    let digits: String = key.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() != 44 {
        return false;
    }
    let (base, dv) = digits.split_at(43);
    access_key_check_digit(base) == dv.parse::<u32>().ok()
}

/// Avisos de conferência do XML (não bloqueiam a leitura; a UI exibe no preview).
pub fn nfe_warnings(nfe: &NfeData) -> Vec<String> {
    let mut warnings = Vec::new();
    if !nfe.is_entry() {
        warnings.push(format!(
            "tpNF={} (saída): o XML não é uma NF-e de entrada de fornecedor.",
            nfe.entry_type
        ));
    }
    if !validate_access_key(&nfe.access_key) {
        warnings.push("Chave de acesso inválida (44 dígitos ou DV incorreto).".to_string());
    } else {
        let emitter_digits = digits_only(&nfe.emitter_document);
        if !emitter_digits.is_empty() && nfe.access_key[6..20] != emitter_digits {
            warnings
                .push("CNPJ do emitente na chave de acesso difere do emitente do XML.".to_string());
        }
        let key_number = nfe.access_key[25..34].trim_start_matches('0');
        let doc_number = nfe.number.trim_start_matches('0');
        if !doc_number.is_empty() && key_number != doc_number {
            warnings
                .push("Número da NF-e difere do número embutido na chave de acesso.".to_string());
        }
    }
    if nfe.products_total > 0 && nfe.items_total() != nfe.products_total {
        warnings.push(format!(
            "Soma dos itens ({}) difere do total de produtos do XML ({}).",
            nfe.items_total(),
            nfe.products_total
        ));
    }
    if nfe.duplicates.is_empty() {
        warnings.push(
            "XML sem duplicatas (cobrança): será lançado um título único pelo total.".to_string(),
        );
    } else if nfe.total > 0 && nfe.duplicates_total() != nfe.total {
        warnings.push(format!(
            "Soma das duplicatas ({}) difere do total da NF-e ({}).",
            nfe.duplicates_total(),
            nfe.total
        ));
    }
    warnings
}

fn digits_only(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_digit()).collect()
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos + 1..];
        match tail.find(';') {
            Some(end) if end <= 10 => {
                let entity = &tail[..end];
                let decoded: Option<char> = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => entity
                        .strip_prefix('#')
                        .and_then(|num| num.parse::<u32>().ok())
                        .and_then(char::from_u32),
                };
                match decoded {
                    Some(c) => out.push(c),
                    None => out.push_str(&rest[pos..=pos + end]),
                }
                rest = &tail[end + 1..];
            }
            _ => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Remove prefixos de namespace dos nomes das tags (`ns:det` -> `det`),
/// preservando atributos e conteúdo.
fn strip_tag_prefixes(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut chars = xml.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '<' {
            out.push(c);
            continue;
        }
        out.push('<');
        if chars.peek() == Some(&'/') {
            out.push(chars.next().unwrap());
        }
        let mut name = String::new();
        while let Some(&nc) = chars.peek() {
            if nc.is_whitespace() || nc == '>' || nc == '/' {
                break;
            }
            name.push(chars.next().unwrap());
        }
        let cleaned = if name.starts_with('?') || name.starts_with('!') {
            name
        } else {
            match name.rsplit_once(':') {
                Some((_, local)) => local.to_string(),
                None => name,
            }
        };
        out.push_str(&cleaned);
    }
    out
}

fn find_tag_start(xml: &str, tag: &str, from: usize) -> Option<usize> {
    let hay = &xml[from.min(xml.len())..];
    let plain = format!("<{tag}>");
    let with_attr = format!("<{tag} ");
    let self_closing = format!("<{tag}/>");
    let mut best: Option<usize> = None;
    for needle in [&plain, &with_attr, &self_closing] {
        if let Some(pos) = hay.find(needle.as_str()) {
            let abs = from + pos;
            if best.is_none_or(|b| abs < b) {
                best = Some(abs);
            }
        }
    }
    best
}

/// Conteúdo (texto) da primeira ocorrência de `<tag>…</tag>`; vazio se ausente.
fn tag_text(xml: &str, tag: &str) -> String {
    let Some(start) = find_tag_start(xml, tag, 0) else {
        return String::new();
    };
    let after = start + tag.len() + 1;
    if xml[after..].starts_with("/>") {
        return String::new();
    }
    let Some(gt) = xml[after..].find('>') else {
        return String::new();
    };
    let content_start = after + gt + 1;
    let close = format!("</{tag}>");
    let Some(end) = xml[content_start..].find(&close) else {
        return String::new();
    };
    unescape(xml[content_start..content_start + end].trim())
}

/// Bloco completo da primeira ocorrência de `<tag>…</tag>` (conteúdo interno).
fn section<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let start = find_tag_start(xml, tag, 0)?;
    let after = start + tag.len() + 1;
    if xml[after..].starts_with("/>") {
        return Some("");
    }
    let content_start = xml[after..].find('>')? + after + 1;
    let close = format!("</{tag}>");
    let end = xml[content_start..].find(&close)? + content_start;
    Some(&xml[content_start..end])
}

/// Todos os blocos `<tag>…</tag>` (conteúdos internos).
fn blocks(xml: &str, tag: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut from = 0usize;
    while let Some(start) = find_tag_start(xml, tag, from) {
        let after = start + tag.len() + 1;
        if xml[after..].starts_with("/>") {
            from = after + 2;
            continue;
        }
        let Some(gt_rel) = xml[after..].find('>') else {
            break;
        };
        let content_start = after + gt_rel + 1;
        let close = format!("</{tag}>");
        let Some(end_rel) = xml[content_start..].find(&close) else {
            break;
        };
        let end = content_start + end_rel;
        result.push(xml[content_start..end].to_string());
        from = end + close.len();
    }
    result
}

fn tag_attr(xml: &str, tag: &str, attr: &str) -> String {
    let Some(start) = find_tag_start(xml, tag, 0) else {
        return String::new();
    };
    let Some(gt) = xml[start..].find('>') else {
        return String::new();
    };
    let open_tag = &xml[start..start + gt];
    let needle = format!("{attr}=\"");
    let Some(pos) = open_tag.find(&needle) else {
        return String::new();
    };
    let value_start = pos + needle.len();
    let Some(end) = open_tag[value_start..].find('"') else {
        return String::new();
    };
    open_tag[value_start..value_start + end].to_string()
}

/// Decimal textual -> inteiro escalado (HALF_UP), sem float. Ex.: ("1.65", 2) = 165.
fn parse_scaled(text: &str, scale: u32) -> Option<i64> {
    let cleaned: String = text.trim().chars().filter(|c| *c != ',').collect();
    let cleaned = cleaned.replace(',', ".");
    let (negative, body) = match cleaned.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, cleaned.strip_prefix('+').unwrap_or(cleaned.as_str())),
    };
    let (int_part, frac_part) = match body.split_once('.') {
        Some((i, f)) => (i, f),
        None => (body, ""),
    };
    if int_part.is_empty() && frac_part.is_empty() {
        return None;
    }
    if !int_part.chars().all(|c| c.is_ascii_digit())
        || !frac_part.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let scale = scale as usize;
    let mut value: i64 = int_part.parse::<i64>().unwrap_or(0) * 10i64.pow(scale as u32);
    let frac: String = frac_part.chars().take(scale).collect();
    if !frac.is_empty() {
        let padded = format!("{frac:0<width$}", width = scale);
        value += padded.parse::<i64>().unwrap_or(0);
    }
    if frac_part.len() > scale {
        let next_digit = frac_part.as_bytes()[scale];
        if next_digit >= b'5' {
            value += 1;
        }
    }
    Some(if negative { -value } else { value })
}

fn cents(text: &str) -> i64 {
    parse_scaled(text, 2).unwrap_or(0)
}

/// Percentual textual ("18.0000") -> pontos-base (1800).
fn percent_bp(text: &str) -> i64 {
    parse_scaled(text, 2).unwrap_or(0)
}

fn qty_milli(text: &str) -> CoreResult<i64> {
    parse_qty_milli(text).map_err(|_| CoreError::InvalidField {
        campo: "quantidade do item da NF-e",
        valor: text.to_string(),
    })
}

fn iso_date_part(text: &str) -> CoreResult<String> {
    let date = text.get(..10).unwrap_or("");
    if IsoDate::parse(date).is_ok() {
        Ok(date.to_string())
    } else {
        Err(CoreError::InvalidDate(text.to_string()))
    }
}

fn parse_item(det: &str) -> CoreResult<NfeItem> {
    let prod = section(det, "prod").unwrap_or("");
    let imposto = section(det, "imposto").unwrap_or("");
    let icms = section(imposto, "ICMS").unwrap_or("");
    let ipi = section(imposto, "IPI").unwrap_or("");
    let pis = section(imposto, "PIS").unwrap_or("");
    let cofins = section(imposto, "COFINS").unwrap_or("");
    let ibscbs = section(imposto, "IBSCBS").unwrap_or("");
    let ibs_uf = section(ibscbs, "gIBSUF").unwrap_or("");
    let ibs_mun = section(ibscbs, "gIBSMun").unwrap_or("");
    let cbs = section(ibscbs, "gCBS").unwrap_or("");
    let ean = tag_text(prod, "cEAN");
    Ok(NfeItem {
        number: tag_text(det, "nItem").parse::<i64>().unwrap_or(0),
        code: tag_text(prod, "cProd"),
        gtin: if ean.eq_ignore_ascii_case("SEM GTIN") {
            String::new()
        } else {
            digits_only(&ean)
        },
        description: tag_text(prod, "xProd"),
        ncm: digits_only(&tag_text(prod, "NCM")),
        cest: digits_only(&tag_text(prod, "CEST")),
        cfop: digits_only(&tag_text(prod, "CFOP")),
        unit: tag_text(prod, "uCom").to_uppercase(),
        qty_milli: qty_milli(&tag_text(prod, "qCom"))?,
        unit_price: cents(&tag_text(prod, "vUnCom")),
        total: cents(&tag_text(prod, "vProd")),
        icms_cst: {
            let cst = tag_text(icms, "CST");
            if cst.is_empty() {
                tag_text(icms, "CSOSN")
            } else {
                cst
            }
        },
        icms_origin: tag_text(icms, "orig"),
        icms_rate_bp: percent_bp(&tag_text(icms, "pICMS")),
        ipi_cst: tag_text(ipi, "CST"),
        ipi_rate_bp: percent_bp(&tag_text(ipi, "pIPI")),
        pis_cst: tag_text(pis, "CST"),
        pis_rate_bp: percent_bp(&tag_text(pis, "pPIS")),
        cofins_cst: tag_text(cofins, "CST"),
        cofins_rate_bp: percent_bp(&tag_text(cofins, "pCOFINS")),
        cst_ibs_cbs: tag_text(ibscbs, "CST"),
        c_class_trib: digits_only(&tag_text(ibscbs, "cClassTrib")),
        ibs_uf_rate_bp: percent_bp(&tag_text(ibs_uf, "pIBSUF")),
        ibs_mun_rate_bp: percent_bp(&tag_text(ibs_mun, "pIBSMun")),
        cbs_rate_bp: percent_bp(&tag_text(cbs, "pCBS")),
        ibs_cbs_bc_reduction_bp: percent_bp(&tag_text(ibscbs, "pRedBC")),
        ibs_cbs_aliquot_reduction_bp: percent_bp(&tag_text(ibscbs, "pRedAliq")),
    })
}

/// Lê um XML de NF-e (autorizada ou não; `nfeProc` ou `NFe` avulsa).
pub fn parse_nfe_xml(content: &str) -> CoreResult<NfeData> {
    let xml = strip_tag_prefixes(content);
    let inf = section(&xml, "infNFe").ok_or(CoreError::MissingField("infNFe da NF-e"))?;
    let ide = section(inf, "ide").ok_or(CoreError::MissingField("ide da NF-e"))?;
    let emit = section(inf, "emit").ok_or(CoreError::MissingField("emitente da NF-e"))?;
    let dest = section(inf, "dest").unwrap_or("");
    let total_sec = section(inf, "total").unwrap_or("");
    let icms_tot = section(total_sec, "ICMSTot").unwrap_or("");
    let cobr = section(inf, "cobr").unwrap_or("");
    let pag = section(inf, "pag").unwrap_or("");

    let access_key = digits_only(&tag_attr(&xml, "infNFe", "Id"));
    if access_key.is_empty() {
        return Err(CoreError::MissingField("chave de acesso da NF-e"));
    }
    let raw_emit_date = {
        let dh = tag_text(ide, "dhEmi");
        if dh.is_empty() {
            tag_text(ide, "dEmi")
        } else {
            dh
        }
    };
    let emit_date = iso_date_part(&raw_emit_date)?;

    let ender = section(emit, "enderEmit").unwrap_or("");
    let emitter_address = {
        let mut parts: Vec<String> = Vec::new();
        let street = tag_text(ender, "xLgr");
        let number = tag_text(ender, "nro");
        let street_full = match (street.is_empty(), number.is_empty()) {
            (true, _) => number,
            (_, true) => street,
            _ => format!("{street}, {number}"),
        };
        if !street_full.is_empty() {
            parts.push(street_full);
        }
        let district = tag_text(ender, "xBairro");
        if !district.is_empty() {
            parts.push(district);
        }
        let city = tag_text(ender, "xMun");
        let uf = tag_text(ender, "UF");
        let city_full = match (city.is_empty(), uf.is_empty()) {
            (true, _) => uf,
            (_, true) => city,
            _ => format!("{city}/{uf}"),
        };
        if !city_full.is_empty() {
            parts.push(city_full);
        }
        let cep = digits_only(&tag_text(ender, "CEP"));
        if !cep.is_empty() {
            parts.push(format!("CEP {cep}"));
        }
        parts.join(" · ")
    };

    let mut items = Vec::new();
    for det in blocks(inf, "det") {
        items.push(parse_item(&det)?);
    }
    if items.is_empty() {
        return Err(CoreError::MissingField("itens (det) da NF-e"));
    }

    let mut duplicates = Vec::new();
    for dup in blocks(cobr, "dup") {
        let due_raw = tag_text(&dup, "dVenc");
        let due_date = if due_raw.is_empty() {
            emit_date.clone()
        } else {
            iso_date_part(&due_raw)?
        };
        duplicates.push(NfeDuplicate {
            number: tag_text(&dup, "nDup"),
            due_date,
            amount: cents(&tag_text(&dup, "vDup")),
        });
    }

    let protocol = {
        let prot = section(&xml, "infProt").unwrap_or("");
        tag_text(prot, "nProt")
    };

    Ok(NfeData {
        access_key,
        number: tag_text(ide, "nNF"),
        series: tag_text(ide, "serie"),
        model: tag_text(ide, "mod"),
        entry_type: tag_text(ide, "tpNF"),
        nature: tag_text(ide, "natOp"),
        emit_date,
        protocol,
        emitter_name: tag_text(emit, "xNome"),
        emitter_fantasy: tag_text(emit, "xFant"),
        emitter_document: {
            let cnpj = tag_text(emit, "CNPJ");
            if cnpj.is_empty() {
                digits_only(&tag_text(emit, "CPF"))
            } else {
                digits_only(&cnpj)
            }
        },
        emitter_ie: tag_text(emit, "IE"),
        emitter_address,
        recipient_document: {
            let cnpj = tag_text(dest, "CNPJ");
            if cnpj.is_empty() {
                digits_only(&tag_text(dest, "CPF"))
            } else {
                digits_only(&cnpj)
            }
        },
        recipient_name: tag_text(dest, "xNome"),
        products_total: cents(&tag_text(icms_tot, "vProd")),
        discount: cents(&tag_text(icms_tot, "vDesc")),
        freight: cents(&tag_text(icms_tot, "vFrete")),
        insurance: cents(&tag_text(icms_tot, "vSeg")),
        other: cents(&tag_text(icms_tot, "vOutro")),
        icms_total: cents(&tag_text(icms_tot, "vICMS")),
        ipi_total: cents(&tag_text(icms_tot, "vIPI")),
        pis_total: cents(&tag_text(icms_tot, "vPIS")),
        cofins_total: cents(&tag_text(icms_tot, "vCOFINS")),
        total: cents(&tag_text(icms_tot, "vNF")),
        items,
        duplicates,
        payment_type: tag_text(pag, "tPag"),
        payment_amount: cents(&tag_text(pag, "vPag")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_xml() -> String {
        let base = "3526122800198300010855001000001234100000123";
        let key = format!("NFe{base}{}", access_key_check_digit(base).unwrap());
        r#"<?xml version="1.0" encoding="UTF-8"?>
<nfeProc xmlns="http://www.portalfiscal.inf.br/nfe"><NFe><infNFe Id="__CHAVE__" versao="4.00">
<ide><cUF>35</cUF><natOp>COMPRA PARA COMERCIALIZACAO</natOp><tpNF>1</tpNF><mod>55</mod><serie>1</serie><nNF>1234</nNF><dhEmi>2026-12-10T09:30:00-03:00</dhEmi><tpAmb>1</tpAmb><fin>1</fin></ide>
<emit><CNPJ>28001983000108</CNPJ><xNome>FORNECEDOR TESTE LTDA</xNome><xFant>FORNECEDOR TESTE</xFant><enderEmit><xLgr>RUA DAS FLORES</xLgr><nro>100</nro><xBairro>CENTRO</xBairro><cMun>3550308</cMun><xMun>SAO PAULO</xMun><UF>SP</UF><CEP>01001000</CEP></enderEmit><IE>123456789</IE></emit>
<dest><CNPJ>12345678000190</CNPJ><xNome>MINHA EMPRESA LTDA</xNome></dest>
<det nItem="1"><prod><cProd>F001</cProd><cEAN>7891234567895</cEAN><xProd>PARAFUSO &amp; PORCA</xProd><NCM>73180000</NCM><CEST>1234567</CEST><CFOP>5102</CFOP><uCom>UN</uCom><qCom>10.0000</qCom><vUnCom>5.0000000000</vUnCom><vProd>50.00</vProd><indTot>1</indTot></prod>
<imposto><vTotTrib>12.50</vTotTrib><ICMS><orig>0</orig><CST>000</CST><pICMS>18.00</pICMS><vICMS>9.00</vICMS></ICMS><IPI><CST>50</CST><pIPI>0.00</pIPI></IPI><PIS><CST>01</CST><pPIS>1.65</pPIS></PIS><COFINS><CST>01</CST><pCOFINS>7.60</pCOFINS></COFINS><IBSCBS><CST>000</CST><cClassTrib>000001</cClassTrib><gIBSUF><pIBSUF>0.0000</pIBSUF></gIBSUF><gIBSMun><pIBSMun>0.1000</pIBSMun></gIBSMun><gCBS><pCBS>0.9000</pCBS></gCBS></IBSCBS></imposto></det>
<det nItem="2"><prod><cProd>F002</cProd><cEAN>SEM GTIN</cEAN><xProd>SERVICO ASSOCIADO</xProd><NCM>12345678</NCM><CFOP>5102</CFOP><uCom>UN</uCom><qCom>2.5000</qCom><vUnCom>40.0000000000</vUnCom><vProd>100.00</vProd><indTot>1</indTot></prod>
<imposto><ICMS><orig>0</orig><CSOSN>102</CSOSN></ICMS><PIS><CST>01</CST><pPIS>0.65</pPIS></PIS><COFINS><CST>01</CST><pCOFINS>3.00</pCOFINS></COFINS></imposto></det>
<total><ICMSTot><vProd>150.00</vProd><vFrete>0.00</vFrete><vSeg>0.00</vSeg><vDesc>0.00</vDesc><vPIS>4.13</vPIS><vCOFINS>11.40</vCOFINS><vOutro>0.00</vOutro><vNF>150.00</vNF></ICMSTot></total>
<cobr><fat><nFat>1234</nFat></fat><dup><nDup>001</nDup><dVenc>2027-01-10</dVenc><vDup>100.00</vDup></dup><dup><nDup>002</nDup><dVenc>2027-02-10</dVenc><vDup>50.00</vDup></dup></cobr>
<pag><detPag><tPag>15</tPag><vPag>150.00</vPag></detPag></pag>
</infNFe></NFe><protNFe><infProt><tpAmb>1</tpAmb><nProt>135260000000001</nProt></infProt></protNFe></nfeProc>"#
            .replace("__CHAVE__", &key)
    }

    #[test]
    fn parses_supplier_nfe_xml() {
        let nfe = parse_nfe_xml(&sample_xml()).unwrap();
        assert!(nfe.is_entry());
        assert_eq!(nfe.number, "1234");
        assert_eq!(nfe.series, "1");
        assert_eq!(nfe.emit_date, "2026-12-10");
        assert_eq!(nfe.emitter_document, "28001983000108");
        assert_eq!(nfe.emitter_ie, "123456789");
        assert!(
            nfe.emitter_address.contains("SAO PAULO/SP"),
            "{}",
            nfe.emitter_address
        );
        assert_eq!(nfe.recipient_document, "12345678000190");
        assert_eq!(nfe.total, 15_000);
        assert_eq!(nfe.items.len(), 2);
        let first = &nfe.items[0];
        assert_eq!(first.description, "PARAFUSO & PORCA");
        assert_eq!(first.gtin, "7891234567895");
        assert_eq!(first.qty_milli, 10_000);
        assert_eq!(first.unit_price, 500);
        assert_eq!(first.ncm, "73180000");
        assert_eq!(first.cfop, "5102");
        assert_eq!(first.icms_cst, "000");
        assert_eq!(first.icms_rate_bp, 1800);
        assert_eq!(first.pis_rate_bp, 165);
        assert_eq!(first.cofins_rate_bp, 760);
        assert_eq!(first.cst_ibs_cbs, "000");
        assert_eq!(first.ibs_mun_rate_bp, 10);
        assert_eq!(first.cbs_rate_bp, 90);
        assert_eq!(nfe.items[1].gtin, "");
        assert_eq!(nfe.items[1].qty_milli, 2500);
        assert_eq!(nfe.items[1].icms_cst, "102");
        assert_eq!(nfe.duplicates.len(), 2);
        assert_eq!(nfe.duplicates[0].due_date, "2027-01-10");
        assert_eq!(nfe.duplicates_total(), 15_000);
        assert_eq!(nfe.protocol, "135260000000001");
        assert!(validate_access_key(&nfe.access_key));
        assert!(nfe_warnings(&nfe).is_empty(), "{:?}", nfe_warnings(&nfe));
    }

    #[test]
    fn access_key_check_digit_known_vector() {
        // Base 43 com DV calculado: valida e rejeita DV alterado.
        let base = "3526122800198300010855001000001234100000123";
        assert_eq!(base.len(), 43);
        let dv = access_key_check_digit(base).unwrap();
        let key = format!("{base}{dv}");
        assert!(validate_access_key(&key));
        let bad = format!("{base}{}", (dv + 1) % 10);
        assert!(!validate_access_key(&bad));
        assert!(!validate_access_key("123"));
    }

    #[test]
    fn rejects_non_nfe_xml() {
        assert!(parse_nfe_xml("<foo><bar>1</bar></foo>").is_err());
        assert!(parse_nfe_xml("").is_err());
    }

    #[test]
    fn warns_on_outgoing_and_total_mismatch() {
        let mut xml = sample_xml();
        xml = xml.replace("<tpNF>1</tpNF>", "<tpNF>2</tpNF>");
        xml = xml.replace("<vNF>150.00</vNF>", "<vNF>151.00</vNF>");
        let nfe = parse_nfe_xml(&xml).unwrap();
        let warnings = nfe_warnings(&nfe);
        assert!(warnings.iter().any(|w| w.contains("saída")), "{warnings:?}");
        assert!(
            warnings.iter().any(|w| w.contains("duplicatas")),
            "{warnings:?}"
        );
    }
}
