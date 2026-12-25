use super::*;
fn options() -> CsvOptions {
    CsvOptions {
        delimiter: ";".into(),
        decimal: ",".into(),
        date_format: "dd/MM/yyyy".into(),
        date_column: 0,
        description_column: 1,
        amount_column: 2,
        type_column: None,
        metadata_columns: BTreeMap::new(),
    }
}

#[test]
fn csv_optional_mapping_is_explicit_distinct_and_preserves_review_values() {
    let mut options = options();
    options.metadata_columns.insert("merchant".into(), 3);
    options.metadata_columns.insert("installments".into(), 4);
    let text = "Data;Descrição;Valor;Loja;Parcelas\n21/09/2026;Compra;-10,01;Loja;3/12";
    let parsed = parse_csv(text, &options).unwrap();
    assert_eq!(parsed.rows[0].metadata["merchant"], "Loja");
    assert_eq!(parsed.rows[0].metadata["installments"], "3/12");
    options.metadata_columns.insert("channel".into(), 3);
    assert!(parse_csv(text, &options).is_err());
    options.metadata_columns.remove("channel");
    options.metadata_columns.insert("unknown".into(), 5);
    assert!(parse_csv(text, &options).is_err());
    options.metadata_columns.remove("unknown");
    options.metadata_columns.insert("invoice".into(), 90);
    assert!(parse_csv(text, &options).is_err());
}
#[test]
fn csv_quotes_bom_linebreaks_delimiters_and_exact_money() {
    let p=parse_csv("\u{feff}Data;Descrição;Valor\r\n11/09/2026;\"Mercado; \"\"Centro\"\"\nLoja\";-12,34\r\n12/09/2026;Salário;90071992547409,91",&options()).unwrap();
    assert_eq!(p.rows.len(), 2);
    assert_eq!(p.rows[0].description, "Mercado; \"Centro\" Loja");
    assert_eq!(p.rows[0].date, "2026-09-11");
    assert_eq!(p.rows[0].amount, 1234);
    assert_eq!(p.rows[0].kind, "expense");
    assert_eq!(p.rows[1].amount, MAX_CENTS);
    assert_eq!(signed_cents("+1.2", ".").unwrap(), 120);
    for s in [
        "1.234,56",
        "1,234",
        "1e3",
        "NaN",
        "90071992547409,92",
        "=1+2",
    ] {
        assert!(signed_cents(s, ",").is_err());
    }
    assert!(csv_records("a;b\n\"unclosed", ";").is_err());
    assert!(csv_records("a;b\n\"x\"bad;1", ";").is_err());
    assert!(parse_csv("a;b;c\n1;2", &options()).is_err());
    assert!(csv_records(&vec!["x"; 101].join(","), ",").is_err());
    assert_eq!(parse_csv("a;b;c\n;;\n", &options()).unwrap().rows.len(), 1);
}
pub fn ofx(xml: bool) -> String {
    let leaf = |tag: &str, value: &str| {
        if xml {
            format!("<{tag}>{value}</{tag}>")
        } else {
            format!("<{tag}>{value}\n")
        }
    };
    format!("OFXHEADER:100\n<OFX><BANKMSGSRSV1><STMTTRNRS><STMTRS>{}<BANKACCTFROM>{}{}</BANKACCTFROM><BANKTRANLIST><STMTTRN>{}{}{}{}{}{}</STMTTRN></BANKTRANLIST></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>",leaf("CURDEF","BRL"),leaf("BANKID","001"),leaf("ACCTID","123"),leaf("TRNTYPE","DEBIT"),leaf("DTPOSTED","20260911120000[-3:BRT]"),leaf("TRNAMT","-10.50"),leaf("FITID","id-1"),leaf("NAME","Loja &amp; Cia"),leaf("MEMO","Compra"))
}
#[test]
fn ofx_xml_and_sgml_decode_values_and_reject_unsupported_documents() {
    for xml in [true, false] {
        let p = parse_ofx(&ofx(xml)).unwrap();
        assert_eq!(p.currency.as_deref(), Some("BRL"));
        assert_eq!(p.rows[0].amount, 1050);
        assert_eq!(p.rows[0].kind, "expense");
        assert_eq!(p.rows[0].description, "Loja & Cia");
        assert_eq!(p.rows[0].date, "2026-09-11");
        assert!(p.rows[0].external_id.as_ref().unwrap().contains("id-1"));
    }
    for text in [
        ofx(true).replace("</OFX>", ""),
        ofx(true).replace("</BANKTRANLIST>", ""),
        ofx(true).replace("</STMTRS>", ""),
        ofx(true).replace("<BANKTRANLIST>", ""),
        ofx(true).replace("<OFX>", "<!DOCTYPE x><OFX>"),
        ofx(true).replace("<STMTTRN>", "<STMTTRN><CORRECTFITID>x</CORRECTFITID>"),
        ofx(true).replace("<FITID>id-1</FITID>", ""),
        ofx(true).replace("</STMTRS>", "</STMTRS><STMTRS></STMTRS>"),
        ofx(true).replace("&amp;", "&unknown;"),
    ] {
        assert!(parse_ofx(&text).is_err());
    }
}
#[test]
fn limits_and_invalid_rows_are_not_silently_dropped() {
    assert!(csv_records(&"x".repeat(MAX_FILE + 1), ",").is_err());
    assert!(csv_records(&format!("a,b\n{}", "x,y\n".repeat(MAX_ROWS + 1)), ",").is_err());
    let p = parse_csv("Data;Descrição;Valor\n31/02/2026;=formula;abc", &options()).unwrap();
    assert_eq!(p.rows.len(), 1);
    assert_eq!(p.rows[0].amount, 0);
    assert_eq!(p.rows[0].raw_amount, "abc");
    assert_eq!(p.rows[0].description, "=formula");
}
use crate::domain::MAX_CENTS;

const QIF_SAMPLE: &str = "!Type:Bank\nD12/31'99\nT-50.00\nPMERCADO XYZ\nMMeat\nN123\n^\nD01/15/2000\nT1500.00\nPAYMENT\nLSalary\n^\n";
const PASTE_SAMPLE: &str = "Data Descrição Valor Saldo\nQuinta, 22 de outubro de 2026\n22/10/2026 Pix enviado-R$ 49,42 R$ 800,62 Caixa Economica Feder\n20/10/2026 Pix recebido R$ 1.165,60 R$ 1.222,27 Saulo P. Lima - Me\n";

#[test]
fn parses_qif_like_legacy_importer() {
    let p = parse_qif(QIF_SAMPLE).unwrap();
    assert_eq!(p.rows.len(), 2);
    assert!(!p.card_statement);
    assert_eq!(p.rows[0].date, "1999-12-31");
    assert_eq!(p.rows[0].amount, 5_000);
    assert_eq!(p.rows[0].kind, "expense");
    assert_eq!(p.rows[0].description, "MERCADO XYZ MEAT");
    assert_eq!(p.rows[0].external_id.as_deref(), Some("123"));
    assert_eq!(p.rows[1].amount, 150_000);
    assert_eq!(p.rows[1].kind, "income");
    assert_eq!(p.rows[1].notes.as_deref(), Some("SALARY"));

    let iso = parse_qif("!Type:Bank\nD2026-03-15\nT-10.00\nPTest\n^\n").unwrap();
    assert_eq!(iso.rows[0].date, "2026-03-15");
    assert_eq!(iso.rows[0].amount, 1_000);
    assert!(
        parse_qif("!Type:CCard\nD03/15/2026\nT-10.00\nPLoja\n^\n")
            .unwrap()
            .card_statement
    );
}

#[test]
fn parses_pasted_bank_text() {
    let p = parse_pasted_text_with_year(PASTE_SAMPLE, 2026).unwrap();
    assert_eq!(p.rows.len(), 2);
    assert!(!p.card_statement);
    assert_eq!(p.rows[0].date, "2026-10-22");
    assert_eq!(p.rows[0].amount, 4_942);
    assert_eq!(p.rows[0].kind, "expense");
    assert_eq!(p.rows[0].description, "PIX ENVIADO CAIXA ECONOMICA FEDER");
    assert_eq!(p.rows[1].amount, 116_560);
    assert_eq!(p.rows[1].kind, "income");
    assert_eq!(p.rows[1].description, "PIX RECEBIDO SAULO P. LIMA - ME");
    assert!(parse_pasted_text_with_year("isso não é um extrato", 2026).is_err());
}

#[test]
fn parses_card_invoice_pasted_variants_like_legacy_importer() {
    let santander = "Pagamento e Demais Créditos\n\
        Compra Data Descrição Parcela R$ US$\n\
        10/01 PAGAMENTO DE FATURA-INTERNET -1.305,12\n\
        Parcelamentos\n\
        Compra Data Descrição Parcela R$ US$\n\
        20/12 AUTO PECAS M E V LTDA 02/02 161,43\n\
        24/01 MP *JULIACARSUPERT 01/02 140,00\n\
        Despesas\n\
        Compra Data Descrição Parcela R$ US$\n\
        08/01 55 587.71 MICHELLE APA 26,00\n\
        10/01 MINI MERCADO UETI LTDA 41,43\n\
        20/01 55 587.71 MICHELLE APA 50,00\n\
        31/01 SUPERGASBRAS MACIEL 224,00\n\
        VALOR TOTAL 911,10 0,00\n";
    let txns = parse_pasted_text_with_year(santander, 2026).unwrap();
    assert!(txns.card_statement);
    assert_eq!(txns.rows.len(), 7);
    assert_eq!(txns.rows[0].date, "2026-01-10");
    assert_eq!(txns.rows[0].amount, 130_512);
    assert_eq!(txns.rows[0].kind, "income");
    assert_eq!(txns.rows[1].description, "AUTO PECAS M E V LTDA 02/02");
    assert_eq!(txns.rows[1].amount, 16_143);
    assert_eq!(txns.rows[1].kind, "expense");
    assert_eq!(txns.rows[1].metadata["installments"], "2");
    assert_eq!(txns.rows[2].amount, 14_000);
    assert_eq!(txns.rows[2].metadata["installments"], "2");
    assert_eq!(txns.rows[3].amount, 2_600);
    assert_eq!(txns.rows[3].metadata["installments"], "1");
    assert_eq!(txns.rows[6].date, "2026-01-31");

    let itau = "DATA ESTABELECIMENTO VALOR EM R$\n\
        11/01 GRAN CENTRO UN 01/04 134,84\n\
        educacao CURITIBA\n\
        Lançamentos no cartão 134,84\n\
        Total dos lançamentos atuais 134,84\n\
        Compras parceladas - próximas faturas\n\
        DATA ESTABELECIMENTO VALOR EM R$\n\
        11/01 GRAN CENTRO UN 02/04 134,83\n\
        Próxima fatura 134,83\n\
        Demais faturas 269,66\n\
        Total para próximas faturas 404,49\n";
    let txns = parse_pasted_text_with_year(itau, 2026).unwrap();
    assert_eq!(txns.rows.len(), 2);
    assert_eq!(
        txns.rows[0].description,
        "GRAN CENTRO UN 01/04 EDUCACAO CURITIBA"
    );
    assert_eq!(txns.rows[0].amount, 13_484);
    assert_eq!(txns.rows[0].metadata["installments"], "4");
    assert_eq!(txns.rows[1].amount, 13_483);
    assert_eq!(txns.rows[1].metadata["installments"], "4");
}
