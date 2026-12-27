use super::*;

const QIF_SAMPLE: &str = "!Type:Bank
D12/31'99
T-50.00
PMERCADO XYZ
MMeat
N123
^
D01/15/2000
T1500.00
PAYMENT
LSalary
^
";

const OFX_SAMPLE: &str = "OFXHEADER:100
DATA:OFXSGML
<OFX>
<BANKMSGSRSV1>
<STMTTRNRS>
<STMTRS>
<BANKTRANLIST>
<STMTTRN>
<TRNTYPE>DEBIT
<DTPOSTED>20260315120000
<TRNAMT>-42.50
<FITID>ABC123
<NAME>SUPERMERCADO
<MEMO>Compra semanal
</STMTTRN>
<STMTTRN>
<TRNTYPE>CREDIT
<DTPOSTED>20260401
<TRNAMT>2000.00
<FITID>XYZ789
<NAME>SALARIO
</STMTTRN>
</BANKTRANLIST>
</STMTRS>
</STMTTRNRS>
</BANKMSGSRSV1>
</OFX>
";

const PASTE_SAMPLE: &str = "Data Descrição Valor Saldo
Quinta, 22 de outubro de 2026
22/10/2026 Pix enviado-R$ 49,42 R$ 800,62 Caixa Economica Feder
Terça, 20 de outubro de 2026
20/10/2026 Pix enviado-R$ 322,23 R$ 850,04 Elektro Redes S A
20/10/2026 Debito aut. titulo capitalizacao-R$ 50,00 R$ 1.172,27 Iaj60336758
20/10/2026 Pix recebido R$ 1.165,60 R$ 1.222,27 Saulo P. Lima - Me
";

#[test]
fn qif_matches_legacy_sampler() {
    let rows = parse_qif(QIF_SAMPLE).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].date, "1999-12-31");
    assert_eq!(rows[0].amount, -5000);
    assert_eq!(rows[0].description, "MERCADO XYZ MEAT");
    assert_eq!(rows[0].external_id, "123");
    assert_eq!(rows[1].date, "2000-01-15");
    assert_eq!(rows[1].amount, 150000);
    assert_eq!(rows[1].raw_category, "SALARY");
    let iso = parse_qif("!Type:Bank\nD2026-03-15\nT-10.00\nPTest\n^\n").unwrap();
    assert_eq!(iso[0].date, "2026-03-15");
    assert_eq!(iso[0].amount, -1000);
}

#[test]
fn qif_accepts_dd_mm_yyyy_and_br_money_like_amounts() {
    let rows = parse_qif("!Type:Bank\nD25/12/2026\nT-1,234.56\nPCompra\n^\n").unwrap();
    assert_eq!(rows[0].date, "2026-12-25");
    assert_eq!(rows[0].amount, -123456);
}

#[test]
fn ofx_matches_legacy_sampler_and_ignores_incomplete_blocks() {
    let rows = parse_ofx(OFX_SAMPLE).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].date, "2026-03-15");
    assert_eq!(rows[0].amount, -4250);
    assert_eq!(rows[0].description, "SUPERMERCADO COMPRA SEMANAL");
    assert_eq!(rows[0].external_id, "ABC123");
    assert_eq!(rows[1].amount, 200000);
    assert_eq!(rows[1].date, "2026-04-01");
    assert_eq!(
        parse_ofx("<OFX><STMTTRN><NAME>sem data</NAME></STMTTRN></OFX>").unwrap(),
        Vec::<ImportedTransaction>::new()
    );
}

#[test]
fn pasted_bank_text_matches_legacy_sampler() {
    let rows = parse_statement(PASTE_SAMPLE, "extrato.txt").unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].date, "2026-10-22");
    assert_eq!(rows[0].amount, -4942);
    assert_eq!(rows[0].description, "PIX ENVIADO CAIXA ECONOMICA FEDER");
    assert_eq!(rows[1].amount, -32223);
    assert_eq!(rows[2].amount, -5000);
    assert_eq!(rows[3].amount, 116560);
    assert_eq!(rows[3].description, "PIX RECEBIDO SAULO P. LIMA - ME");
}

#[test]
fn csv_detects_preamble_header_and_columns() {
    let content = "\u{feff}Extrato Bancário\n\nData;Descrição;Detalhe;Valor;Saldo\n22/10/2026;Pix enviado;Caixa;-49,42;800,62\n22/10/2026;Pix recebido;;1.165,60;1.222,27\n23/10/2026;Sem valor;;0,00;1.222,27\n";
    let rows = parse_statement(content, "extrato.CSV").unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].date, "2026-10-22");
    assert_eq!(rows[0].amount, -4942);
    assert_eq!(rows[0].description, "PIX ENVIADO CAIXA");
    assert_eq!(rows[1].amount, 116560);
    assert_eq!(rows[1].description, "PIX RECEBIDO");
}

#[test]
fn csv_without_header_or_with_quotes_is_parsed() {
    let rows = parse_csv("22/10/2026;\"Mercado; \"\"Centro\"\"\";-49,42\n").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].description, "MERCADO; \"CENTRO\"");
    assert_eq!(rows[0].amount, -4942);
    let rows = parse_csv("2026-10-22,Salario,2000.00\n").unwrap();
    assert_eq!(rows[0].amount, 200000);
    assert_eq!(rows[0].description, "SALARIO");
}

#[test]
fn dispatch_detects_format_and_rejects_unknown() {
    assert_eq!(parse_statement(QIF_SAMPLE, "e.qif").unwrap().len(), 2);
    assert_eq!(parse_statement(OFX_SAMPLE, "e.ofx").unwrap().len(), 2);
    assert_eq!(parse_statement(PASTE_SAMPLE, "e.txt").unwrap().len(), 4);
    assert!(parse_statement("isso nao e um extrato", "x.txt").is_err());
    assert!(parse_statement("", "e.qif").unwrap().is_empty());
}
