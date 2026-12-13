//! Consulta de CNPJ: normalização/validação (dígitos verificadores),
//! inferência da atividade do Caderno do MEI pelo CNAE e parsing da
//! resposta da BrasilAPI (paridade com `money99.services.cnpj`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondaryCnae {
    pub codigo: String,
    pub descricao: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CnpjData {
    pub cnpj: String,
    pub legal_name: String,
    pub trade_name: String,
    pub opened_on: String,
    pub status: String,
    pub city: String,
    pub state: String,
    pub cnae: String,
    pub cnae_description: String,
    pub secondary_cnaes: Vec<SecondaryCnae>,
    /// Atividade inferida do CNAE principal: comercio|industria|servicos ("" se desconhecida).
    pub activity: String,
}

/// Resultado da comparação CNAE × ocupações permitidas ao MEI (Anexo XI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityCheck {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub checked_cnaes: Vec<String>,
    #[serde(default)]
    pub allowed_cnaes: Vec<String>,
    #[serde(default)]
    pub disallowed_cnaes: Vec<String>,
    #[serde(default)]
    pub all_allowed: bool,
    #[serde(default)]
    pub reference_month: String,
}

pub fn normalize_cnpj(value: &str) -> Result<String, String> {
    let digits: String = value.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() != 14 {
        return Err("CNPJ deve ter 14 dígitos".to_string());
    }
    Ok(digits)
}

pub fn validate_cnpj(digits: &str) -> bool {
    if digits.len() != 14
        || digits
            .chars()
            .all(|c| c == digits.chars().next().unwrap_or('0'))
    {
        return false;
    }
    let weights = [6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
    for size in [12usize, 13] {
        let total: i64 = digits[..size]
            .bytes()
            .zip(&weights[weights.len() - size..])
            .map(|(d, w)| i64::from(d - b'0') * i64::from(*w))
            .sum();
        let mut check = 11 - (total % 11);
        if check >= 10 {
            check = 0;
        }
        if digits.as_bytes()[size] - b'0' != check as u8 {
            return false;
        }
    }
    true
}

/// Mapeia o CNAE (divisão) para a atividade do Caderno do MEI.
pub fn infer_activity(cnae: &str) -> String {
    let digits: String = cnae.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 2 {
        return String::new();
    }
    let division: i64 = digits[..2].parse().unwrap_or(0);
    if (45..=47).contains(&division) {
        "comercio".to_string()
    } else if (10..=33).contains(&division) {
        "industria".to_string()
    } else {
        "servicos".to_string()
    }
}

/// Normaliza um código CNAE para 7 dígitos (sem pontuação).
pub fn normalize_cnae_code(value: &str) -> String {
    let digits: String = value.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        String::new()
    } else {
        format!("{digits:0>7}")
    }
}

/// Extrai códigos CNAE no formato `####-#/#` de um texto (ex.: Anexo XI em PDF).
pub fn extract_cnae_codes(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut codes = Vec::new();
    let mut i = 0usize;
    while i + 9 <= bytes.len() {
        let window = &bytes[i..i + 9];
        let pattern_ok = window[0].is_ascii_digit()
            && window[1].is_ascii_digit()
            && window[2].is_ascii_digit()
            && window[3].is_ascii_digit()
            && window[4] == b'-'
            && window[5].is_ascii_digit()
            && window[6] == b'/'
            && window[7].is_ascii_digit()
            && window[8].is_ascii_digit();
        if pattern_ok {
            let raw = std::str::from_utf8(window).unwrap_or("");
            let code = normalize_cnae_code(raw);
            if !codes.contains(&code) {
                codes.push(code);
            }
            i += 9;
        } else {
            i += 1;
        }
    }
    codes
}

/// Formata um CNAE de 7 dígitos como `####-#/#`.
pub fn format_cnae(code: &str) -> String {
    let digits = normalize_cnae_code(code);
    if digits.len() == 7 {
        format!("{}-{}/{}", &digits[..4], &digits[4..5], &digits[5..])
    } else {
        code.to_string()
    }
}

fn text_field(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Converte o payload da BrasilAPI (`GET /api/cnpj/v1/{cnpj}`) em `CnpjData`.
pub fn parse_brasilapi_json(body: &str) -> Result<CnpjData, String> {
    let data: serde_json::Value = serde_json::from_str(body)
        .map_err(|_| "Resposta inválida do serviço de CNPJ".to_string())?;
    let get = |key: &str| data.get(key).map(text_field).unwrap_or_default();

    let mut secondary_cnaes = Vec::new();
    if let Some(items) = data.get("cnaes_secundarios").and_then(|v| v.as_array()) {
        for item in items {
            if item.is_object() {
                secondary_cnaes.push(SecondaryCnae {
                    codigo: text_field(&item["codigo"]),
                    descricao: text_field(&item["descricao"]),
                });
            } else {
                secondary_cnaes.push(SecondaryCnae {
                    codigo: text_field(item),
                    descricao: String::new(),
                });
            }
        }
    }

    let cnae = get("cnae_fiscal");
    Ok(CnpjData {
        cnpj: normalize_cnpj(&get("cnpj")).unwrap_or_default(),
        legal_name: get("razao_social"),
        trade_name: get("nome_fantasia"),
        opened_on: get("data_inicio_atividade"),
        status: get("descricao_situacao_cadastral"),
        city: get("municipio"),
        state: get("uf"),
        activity: infer_activity(&cnae),
        cnae,
        cnae_description: get("cnae_fiscal_descricao"),
        secondary_cnaes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_cnpj_check_digits() {
        assert!(validate_cnpj("11222333000181"));
        assert!(!validate_cnpj("11222333000182"));
        assert!(!validate_cnpj("00000000000000"));
        assert_eq!(
            normalize_cnpj("11.222.333/0001-81").unwrap(),
            "11222333000181"
        );
        assert!(normalize_cnpj("123").is_err());
    }

    #[test]
    fn infers_activity_from_cnae_division() {
        assert_eq!(infer_activity("4711301"), "comercio");
        assert_eq!(infer_activity("1091101"), "industria");
        assert_eq!(infer_activity("4930202"), "servicos");
        assert_eq!(infer_activity(""), "");
    }

    #[test]
    fn formats_and_extracts_cnae_codes() {
        assert_eq!(format_cnae("4711301"), "4711-3/01");
        let codes = extract_cnae_codes("Ocupações: 4711-3/01 e 4930-2/02, repetido 4711-3/01.");
        assert_eq!(codes, vec!["4711301".to_string(), "4930202".to_string()]);
    }

    #[test]
    fn parses_brasilapi_payload() {
        let body = r#"{
            "cnpj": "11222333000181",
            "razao_social": "EMPRESA TESTE LTDA",
            "nome_fantasia": "Teste",
            "data_inicio_atividade": "2020-01-15",
            "descricao_situacao_cadastral": "ATIVA",
            "municipio": "SAO PAULO",
            "uf": "SP",
            "cnae_fiscal": 4711301,
            "cnae_fiscal_descricao": "Comercio varejista",
            "cnaes_secundarios": [{"codigo": 4930202, "descricao": "Transporte rodoviario"}]
        }"#;
        let data = parse_brasilapi_json(body).unwrap();
        assert_eq!(data.legal_name, "EMPRESA TESTE LTDA");
        assert_eq!(data.trade_name, "Teste");
        assert_eq!(data.opened_on, "2020-01-15");
        assert_eq!(data.cnae, "4711301");
        assert_eq!(data.activity, "comercio");
        assert_eq!(data.secondary_cnaes.len(), 1);
        assert_eq!(data.secondary_cnaes[0].codigo, "4930202");
    }
}
