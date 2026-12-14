//! Investimentos (B3) — puro domínio, portado de `domain/investments.py`.
//!
//! Dinheiro em centavos inteiros; quantidades em milésimos inteiros.
//! Renda variável: custo médio. Renda fixa: lotes FIFO. O accrual por
//! indexador (CDI/IPCA via BCB-SGS no legado) fica para a camada de
//! serviços; aqui a posição é reconstruída só dos eventos.

use crate::business::line_total_cents;
use crate::date::IsoDate;
use crate::error::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};

pub const VARIABLE_CLASSES: &[&str] = &["stock", "fii", "etf", "bdr", "crypto", "option"];
pub const FIXED_CLASSES: &[&str] = &["treasury", "cdb", "lci", "lca"];
pub const INDEXATORS: &[&str] = &["prefixado", "cdi", "ipca"];
pub const EVENT_TYPES: &[&str] = &["buy", "sell", "dividend", "jcp", "split", "expire"];

fn invalid(campo: &'static str, valor: impl ToString) -> CoreError {
    CoreError::InvalidField {
        campo,
        valor: valor.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvestmentAsset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub ticker: String,
    #[serde(default = "default_stock")]
    pub asset_class: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_indexator")]
    pub indexator: String,
    /// Taxa contratada em % (texto decimal exato: "10.5" ou "110" = 110% do CDI).
    #[serde(default = "default_rate")]
    pub contracted_rate: String,
    /// Cotação manual em centavos (renda variável).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_price_cents: Option<i64>,
    /// Só para asset_class "option": "call" | "put".
    #[serde(default)]
    pub option_type: String,
    /// Só para opções: ticker do ativo-objeto (ex.: PETR4).
    #[serde(default)]
    pub underlying_ticker: String,
    /// Só para opções: preço de exercício em centavos.
    #[serde(default)]
    pub strike_price_cents: i64,
    /// Só para opções: vencimento ISO (AAAA-MM-DD).
    #[serde(default)]
    pub expiry_date: String,
    #[serde(default = "default_true")]
    pub active: bool,
}

fn default_stock() -> String {
    "stock".to_string()
}
fn default_indexator() -> String {
    "prefixado".to_string()
}
fn default_rate() -> String {
    "0".to_string()
}
fn default_true() -> bool {
    true
}

impl InvestmentAsset {
    pub fn is_variable(&self) -> bool {
        VARIABLE_CLASSES.contains(&self.asset_class.as_str())
    }

    pub fn validate(&self) -> CoreResult<()> {
        if self.ticker.trim().is_empty() {
            return Err(CoreError::MissingField("ticker do ativo"));
        }
        let all: Vec<&str> = VARIABLE_CLASSES
            .iter()
            .chain(FIXED_CLASSES.iter())
            .copied()
            .collect();
        if !all.contains(&self.asset_class.as_str()) {
            return Err(invalid("classe de ativo", self.asset_class.clone()));
        }
        if FIXED_CLASSES.contains(&self.asset_class.as_str())
            && !INDEXATORS.contains(&self.indexator.as_str())
        {
            return Err(invalid("indexador", self.indexator.clone()));
        }
        if !valid_decimal_rate(&self.contracted_rate) {
            return Err(invalid("taxa contratada", self.contracted_rate.clone()));
        }
        if let Some(price) = self.current_price_cents {
            if price < 0 {
                return Err(invalid("cotação", price));
            }
        }
        if self.asset_class == "option" {
            if !["call", "put"].contains(&self.option_type.trim().to_lowercase().as_str()) {
                return Err(invalid(
                    "tipo da opção (CALL/PUT)",
                    self.option_type.clone(),
                ));
            }
            if self.underlying_ticker.trim().is_empty() {
                return Err(CoreError::MissingField("ativo-objeto da opção"));
            }
            if self.strike_price_cents <= 0 {
                return Err(invalid("strike da opção", self.strike_price_cents));
            }
            if IsoDate::parse(&self.expiry_date).is_err() {
                return Err(invalid("vencimento da opção", self.expiry_date.clone()));
            }
        }
        Ok(())
    }
}

/// Taxa decimal não-negativa em texto ("10", "10.5", "10,5").
fn valid_decimal_rate(text: &str) -> bool {
    let cleaned = text.trim().replace(',', ".");
    if cleaned.is_empty() {
        return false;
    }
    let mut seen_dot = false;
    let mut seen_digit = false;
    for c in cleaned.chars() {
        match c {
            '0'..='9' => seen_digit = true,
            '.' if !seen_dot => seen_dot = true,
            _ => return false,
        }
    }
    seen_digit
}

/// Símbolo para busca de cotação (Yahoo Finance) a partir do ticker digitado
/// **sem sufixo**: B3 ganha `.SA` (PETR4 → PETR4.SA), cripto ganha `-USD`
/// (BTC → BTC-USD). Ticker já com sufixo (`.` ou `-`) é usado como está;
/// opções usam o ativo-objeto com `.SA` (cotação do objeto, p/ payoff).
pub fn quote_symbol(asset: &InvestmentAsset) -> String {
    let ticker = asset.ticker.trim().to_uppercase();
    if asset.asset_class == "option" {
        let underlying = asset.underlying_ticker.trim().to_uppercase();
        if underlying.is_empty() {
            return ticker;
        }
        if underlying.contains('.') || underlying.contains('-') {
            return underlying;
        }
        return format!("{underlying}.SA");
    }
    if ticker.contains('.') || ticker.contains('-') {
        return ticker;
    }
    if asset.asset_class == "crypto" {
        return format!("{ticker}-USD");
    }
    format!("{ticker}.SA")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvestmentEvent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub asset_id: i64,
    pub date: IsoDate,
    #[serde(rename = "type")]
    pub event_type: String,
    /// Quantidade em milésimos (fator no split).
    #[serde(default)]
    pub qty_milli: i64,
    #[serde(default)]
    pub unit_price_cents: i64,
    /// Dividendos/JCP: total recebido em centavos.
    #[serde(default)]
    pub amount_cents: i64,
    #[serde(default)]
    pub external_id: String,
    #[serde(default)]
    pub notes: String,
}

impl InvestmentEvent {
    pub fn trade_total_cents(&self) -> i64 {
        if matches!(self.event_type.as_str(), "buy" | "sell") {
            line_total_cents(self.qty_milli, self.unit_price_cents)
        } else {
            self.amount_cents
        }
    }

    pub fn validate(&self) -> CoreResult<()> {
        if !self.date.is_valid() {
            return Err(CoreError::InvalidDate(self.date.to_string()));
        }
        if !EVENT_TYPES.contains(&self.event_type.as_str()) {
            return Err(invalid("tipo de evento", self.event_type.clone()));
        }
        if self.qty_milli < 0 || self.unit_price_cents < 0 || self.amount_cents < 0 {
            return Err(invalid("valores do evento", "negativo"));
        }
        match self.event_type.as_str() {
            "buy" | "sell" => {
                if self.qty_milli <= 0 {
                    return Err(invalid("quantidade", self.qty_milli));
                }
                if self.unit_price_cents <= 0 {
                    return Err(invalid("preço unitário", self.unit_price_cents));
                }
            }
            "split" => {
                if self.qty_milli <= 0 {
                    return Err(invalid("fator do desdobramento", self.qty_milli));
                }
            }
            "expire" => {
                // Vencimento de opção: sem quantidade/preço (zeragem no calculo).
            }
            _ => {
                if self.amount_cents <= 0 && self.qty_milli <= 0 {
                    return Err(invalid(
                        "valor recebido",
                        "informe o valor ou a quantidade de referência",
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvestmentLot {
    pub date: String,
    pub qty_milli: i64,
    pub unit_price_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub qty_milli: i64,
    /// Custo médio em milésimos de centavo por unidade (RV) ou derivado dos lotes (RF).
    pub avg_cost_milli_cents: i64,
    pub cost_basis_cents: i64,
    pub realized_gain_cents: i64,
    pub income_cents: i64,
    pub lots: Vec<InvestmentLot>,
}

fn round_half_up_div(numerator: i128, denominator: i128) -> i64 {
    // Valores não-negativos neste domínio.
    ((numerator + denominator / 2) / denominator) as i64
}

/// Reconstrói a posição a partir dos eventos em ordem cronológica.
/// Venda maior que a posição é erro (paridade com o legado).
pub fn compute_position(
    asset: &InvestmentAsset,
    events: &[InvestmentEvent],
) -> CoreResult<Position> {
    let mut ordered: Vec<&InvestmentEvent> = events.iter().collect();
    ordered.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then_with(|| a.id.unwrap_or(0).cmp(&b.id.unwrap_or(0)))
    });
    let mut pos = Position {
        qty_milli: 0,
        avg_cost_milli_cents: 0,
        cost_basis_cents: 0,
        realized_gain_cents: 0,
        income_cents: 0,
        lots: Vec::new(),
    };
    let mut total_cost_cents: i128 = 0;
    for event in ordered {
        event.validate()?;
        if asset.is_variable() {
            match event.event_type.as_str() {
                "buy" => {
                    total_cost_cents += i128::from(event.trade_total_cents());
                    pos.qty_milli += event.qty_milli;
                    if pos.qty_milli > 0 {
                        pos.avg_cost_milli_cents = round_half_up_div(
                            total_cost_cents * 1_000_000,
                            i128::from(pos.qty_milli),
                        );
                    }
                }
                "sell" => {
                    if event.qty_milli > pos.qty_milli {
                        return Err(invalid("venda maior que a posição", asset.ticker.clone()));
                    }
                    let cost_sold = (i128::from(pos.avg_cost_milli_cents)
                        * i128::from(event.qty_milli))
                        / 1_000_000;
                    pos.realized_gain_cents += event.trade_total_cents() - cost_sold as i64;
                    pos.qty_milli -= event.qty_milli;
                    total_cost_cents = i128::from(pos.avg_cost_milli_cents)
                        * i128::from(pos.qty_milli)
                        / 1_000_000;
                    if pos.qty_milli == 0 {
                        total_cost_cents = 0;
                        pos.avg_cost_milli_cents = 0;
                    }
                }
                "split" => {
                    if pos.qty_milli > 0 {
                        pos.qty_milli = round_half_up_div(
                            i128::from(pos.qty_milli) * i128::from(event.qty_milli),
                            1000,
                        );
                        if pos.qty_milli > 0 {
                            pos.avg_cost_milli_cents = round_half_up_div(
                                total_cost_cents * 1_000_000,
                                i128::from(pos.qty_milli),
                            );
                        }
                    }
                }
                "expire" => {
                    if asset.asset_class != "option" {
                        return Err(invalid(
                            "evento de vencimento (só opções)",
                            asset.ticker.clone(),
                        ));
                    }
                    // Opcao comprada vencida: perde o custo integral.
                    pos.realized_gain_cents -= total_cost_cents as i64;
                    pos.qty_milli = 0;
                    total_cost_cents = 0;
                    pos.avg_cost_milli_cents = 0;
                }
                "dividend" | "jcp" => {
                    pos.income_cents += event.amount_cents;
                }
                _ => {}
            }
        } else {
            match event.event_type.as_str() {
                "buy" => {
                    pos.lots.push(InvestmentLot {
                        date: event.date.to_string(),
                        qty_milli: event.qty_milli,
                        unit_price_cents: event.unit_price_cents,
                    });
                    pos.qty_milli += event.qty_milli;
                }
                "sell" => {
                    let mut remaining = event.qty_milli;
                    let mut cost_sold: i64 = 0;
                    while remaining > 0 {
                        let Some(lot) = pos.lots.first_mut() else {
                            break;
                        };
                        let take = lot.qty_milli.min(remaining);
                        cost_sold += line_total_cents(take, lot.unit_price_cents);
                        lot.qty_milli -= take;
                        remaining -= take;
                        if lot.qty_milli <= 0 {
                            pos.lots.remove(0);
                        }
                    }
                    if remaining > 0 {
                        return Err(invalid("venda maior que a posição", asset.ticker.clone()));
                    }
                    pos.realized_gain_cents += event.trade_total_cents() - cost_sold;
                    pos.qty_milli -= event.qty_milli;
                }
                "split" => {
                    for lot in &mut pos.lots {
                        lot.qty_milli = round_half_up_div(
                            i128::from(lot.qty_milli) * i128::from(event.qty_milli),
                            1000,
                        );
                    }
                    pos.qty_milli = round_half_up_div(
                        i128::from(pos.qty_milli) * i128::from(event.qty_milli),
                        1000,
                    );
                }
                "expire" => {
                    return Err(invalid(
                        "evento de vencimento (só opções)",
                        asset.ticker.clone(),
                    ));
                }
                "dividend" | "jcp" => {
                    pos.income_cents += event.amount_cents;
                }
                _ => {}
            }
        }
    }
    if asset.is_variable() {
        pos.cost_basis_cents = total_cost_cents as i64;
    } else {
        pos.cost_basis_cents = pos
            .lots
            .iter()
            .map(|lot| line_total_cents(lot.qty_milli, lot.unit_price_cents))
            .sum();
        if pos.qty_milli > 0 {
            pos.avg_cost_milli_cents = round_half_up_div(
                i128::from(pos.cost_basis_cents) * 1_000_000,
                i128::from(pos.qty_milli),
            );
        }
    }
    Ok(pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(class: &str) -> InvestmentAsset {
        InvestmentAsset {
            id: Some(1),
            ticker: "TEST11".to_string(),
            asset_class: class.to_string(),
            name: String::new(),
            indexator: "prefixado".to_string(),
            contracted_rate: "0".to_string(),
            current_price_cents: None,
            option_type: String::new(),
            underlying_ticker: String::new(),
            strike_price_cents: 0,
            expiry_date: String::new(),
            active: true,
        }
    }

    fn ev(
        id: i64,
        date: &str,
        ty: &str,
        qty_milli: i64,
        price: i64,
        amount: i64,
    ) -> InvestmentEvent {
        InvestmentEvent {
            id: Some(id),
            asset_id: 1,
            date: IsoDate::parse(date).unwrap(),
            event_type: ty.to_string(),
            qty_milli,
            unit_price_cents: price,
            amount_cents: amount,
            external_id: String::new(),
            notes: String::new(),
        }
    }

    #[test]
    fn variable_average_cost_and_realized_gain() {
        let a = asset("stock");
        let events = vec![
            ev(1, "2026-01-05", "buy", 10_000, 1000, 0),
            ev(2, "2026-02-05", "buy", 10_000, 2000, 0),
            ev(3, "2026-03-05", "dividend", 0, 0, 250),
            ev(4, "2026-04-05", "sell", 5_000, 3000, 0),
        ];
        let pos = compute_position(&a, &events).unwrap();
        assert_eq!(pos.qty_milli, 15_000);
        assert_eq!(pos.avg_cost_milli_cents, 1_500_000); // R$ 15,00/un
        assert_eq!(pos.cost_basis_cents, 22_500);
        assert_eq!(pos.realized_gain_cents, 15_000 - 7_500);
        assert_eq!(pos.income_cents, 250);
    }

    #[test]
    fn sell_above_position_is_rejected() {
        let a = asset("fii");
        let events = vec![ev(1, "2026-01-05", "sell", 1000, 1000, 0)];
        assert!(compute_position(&a, &events).is_err());
    }

    #[test]
    fn split_adjusts_quantity_and_average_cost() {
        let a = asset("stock");
        let events = vec![
            ev(1, "2026-01-05", "buy", 10_000, 1000, 0),
            ev(2, "2026-02-05", "split", 10_000, 0, 0), // fator 10
        ];
        let pos = compute_position(&a, &events).unwrap();
        assert_eq!(pos.qty_milli, 100_000);
        assert_eq!(pos.avg_cost_milli_cents, 100_000); // R$ 1,00/un
        assert_eq!(pos.cost_basis_cents, 10_000);
    }

    #[test]
    fn fixed_income_fifo_lots() {
        let a = asset("cdb");
        let events = vec![
            ev(1, "2026-01-05", "buy", 10_000, 1000, 0),
            ev(2, "2026-02-05", "buy", 10_000, 2000, 0),
            ev(3, "2026-03-05", "sell", 15_000, 3000, 0),
        ];
        let pos = compute_position(&a, &events).unwrap();
        assert_eq!(pos.qty_milli, 5_000);
        assert_eq!(pos.cost_basis_cents, 10_000);
        assert_eq!(pos.realized_gain_cents, 45_000 - 20_000);
        assert_eq!(pos.lots.len(), 1);
        assert_eq!(pos.lots[0].qty_milli, 5_000);
    }

    #[test]
    fn validates_asset_and_events() {
        let mut a = asset("unknown");
        assert!(a.validate().is_err());
        a = asset("cdb");
        a.indexator = "selic".to_string();
        assert!(a.validate().is_err());
        a = asset("stock");
        a.contracted_rate = "-1".to_string();
        assert!(a.validate().is_err());
        assert!(ev(1, "2026-01-05", "buy", 0, 1000, 0).validate().is_err());
        assert!(ev(1, "2026-01-05", "dividend", 0, 0, 0).validate().is_err());
    }

    #[test]
    fn crypto_and_options_rules() {
        // Cripto: variavel (custo medio como acoes).
        let btc = asset("crypto");
        assert!(btc.is_variable());
        assert!(btc.validate().is_ok());

        // Opcao valida: CALL com objeto/strike/vencimento.
        let mut opt = asset("option");
        opt.ticker = "PETR4C450".to_string();
        opt.option_type = "call".to_string();
        opt.underlying_ticker = "PETR4".to_string();
        opt.strike_price_cents = 4500;
        opt.expiry_date = "2026-12-18".to_string();
        assert!(opt.validate().is_ok(), "{:?}", opt.validate());
        opt.option_type = "straddle".to_string();
        assert!(opt.validate().is_err());
        opt.option_type = "put".to_string();
        opt.strike_price_cents = 0;
        assert!(opt.validate().is_err());
        opt.strike_price_cents = 4500;
        opt.expiry_date = "18/12/2026".to_string();
        assert!(opt.validate().is_err());
        opt.expiry_date = "2026-12-18".to_string();

        // Compra de opcao + vencimento: zera e realiza a perda do premio.
        let events = vec![
            ev(1, "2026-11-02", "buy", 100_000, 200, 0),
            ev(2, "2026-12-18", "expire", 0, 0, 0),
        ];
        let pos = compute_position(&opt, &events).unwrap();
        assert_eq!(pos.qty_milli, 0);
        assert_eq!(pos.cost_basis_cents, 0);
        assert_eq!(pos.realized_gain_cents, -20_000);

        // Vencimento em ativo que nao e opcao: rejeitado.
        let stock = asset("stock");
        let bad = vec![ev(1, "2026-12-18", "expire", 0, 0, 0)];
        assert!(compute_position(&stock, &bad).is_err());
    }

    #[test]
    fn quote_symbol_appends_suffixes_automatically() {
        let mut a = asset("stock");
        a.ticker = "PETR4".to_string();
        assert_eq!(quote_symbol(&a), "PETR4.SA");
        a.ticker = "PETR4.SA".to_string();
        assert_eq!(quote_symbol(&a), "PETR4.SA");
        a.ticker = "AAPL".to_string();
        assert_eq!(quote_symbol(&a), "AAPL.SA"); // B3 por padrao

        let mut btc = asset("crypto");
        btc.ticker = "BTC".to_string();
        assert_eq!(quote_symbol(&btc), "BTC-USD");
        btc.ticker = "BTC-USD".to_string();
        assert_eq!(quote_symbol(&btc), "BTC-USD");

        let mut opt = asset("option");
        opt.ticker = "PETR4C450".to_string();
        opt.underlying_ticker = "PETR4".to_string();
        assert_eq!(quote_symbol(&opt), "PETR4.SA");
    }

    #[test]
    fn randomized_trading_keeps_position_consistent() {
        let mut state: u64 = 0x1AE5_77A1;
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            state >> 11
        };
        for class in ["stock", "cdb"] {
            let a = asset(class);
            let mut events: Vec<InvestmentEvent> = Vec::new();
            let mut model_qty: i64 = 0;
            for step in 0..120 {
                let id = step + 1;
                // Datas monotonicas: compute_position ordena por (data, id).
                let date = IsoDate::parse("2026-01-01")
                    .unwrap()
                    .add_days(step * 3)
                    .to_string();
                match next() % 4 {
                    0 => {
                        let qty = 1000 + (next() % 50_000) as i64;
                        let price = 100 + (next() % 10_000) as i64;
                        events.push(ev(id, &date, "buy", qty, price, 0));
                        model_qty += qty;
                    }
                    1 => {
                        // As vezes vende alem da posicao: deve ser rejeitado.
                        let qty = 1000 + (next() % 60_000) as i64;
                        let price = 100 + (next() % 10_000) as i64;
                        let candidate = ev(id, &date, "sell", qty, price, 0);
                        let mut trial = events.clone();
                        trial.push(candidate);
                        let result = compute_position(&a, &trial);
                        if qty > model_qty {
                            assert!(result.is_err(), "venda acima da posicao aceita ({class})");
                            continue;
                        }
                        result.unwrap();
                        events.push(ev(id, &date, "sell", qty, price, 0));
                        model_qty -= qty;
                    }
                    2 => {
                        let amount = (next() % 5000) as i64;
                        events.push(ev(id, &date, "dividend", 0, 0, amount));
                    }
                    _ => {
                        let factor = if next() % 2 == 0 { 2000 } else { 500 };
                        events.push(ev(id, &date, "split", factor, 0, 0));
                        model_qty = (model_qty * factor + 500) / 1000;
                    }
                }
                let pos = compute_position(&a, &events).unwrap();
                assert_eq!(pos.qty_milli, model_qty, "classe {class} passo {step}");
                assert!(pos.cost_basis_cents >= 0);
                if pos.qty_milli > 0 {
                    assert!(pos.avg_cost_milli_cents >= 0);
                } else {
                    assert_eq!(pos.cost_basis_cents, 0);
                }
            }
        }
    }
}
