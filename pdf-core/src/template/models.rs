use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FormatterContext {
    pub continuous_page: Option<bool>,

    pub continuous_page_numbering: bool,
    pub text_demo: Option<String>,
    pub lang: String,
    pub decimal: DecimalConfig,
    pub currency: CurrencyConfig,
}

impl Default for FormatterContext {
    fn default() -> Self {
        Self {
            continuous_page: Some(false),
            continuous_page_numbering: true,
            lang: "vi".to_string(),
            text_demo: None,
            decimal: DecimalConfig::default(),
            currency: CurrencyConfig::default(),
        }
    }
}

impl Default for DecimalConfig {
    fn default() -> Self {
        Self {
            display_zero: "".to_string(),
            thousand_separator: ".".to_string(),
            decimal_separator: ",".to_string(),

            local_currency_decimal_places: 0,
            foreign_currency_decimal_places: 2,

            local_unit_price_decimal_places: 0,
            foreign_unit_price_decimal_places: 2,

            quantity_decimal_places: 2,
            exchange_rate_decimal_places: 2,
            ratio_decimal_places: 2,
        }
    }
}

impl Default for CurrencyConfig {
    fn default() -> Self {
        Self {
            code: "VND".to_string(),

            currency_name_en: "dong".to_string(),
            separator_en: "and".to_string(),
            decimal_name_en: "xu".to_string(),

            currency_name_vn: "đồng".to_string(),
            separator_vn: "và".to_string(),
            decimal_name_vn: "xu".to_string(),

            decimal_conversion_rate: Some(100),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DecimalConfig {
    pub display_zero: String,
    pub thousand_separator: String,
    pub decimal_separator: String,
    pub local_currency_decimal_places: usize,
    pub foreign_currency_decimal_places: usize,
    pub local_unit_price_decimal_places: usize,
    pub foreign_unit_price_decimal_places: usize,
    pub quantity_decimal_places: usize,
    pub exchange_rate_decimal_places: usize,
    pub ratio_decimal_places: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CurrencyConfig {
    pub code: String,

    #[serde(rename = "currencyNameEN")]
    pub currency_name_en: String,

    #[serde(rename = "separatorEN")]
    pub separator_en: String,

    #[serde(rename = "decimalNameEN")]
    pub decimal_name_en: String,

    #[serde(rename = "currencyNameVN")]
    pub currency_name_vn: String,

    #[serde(rename = "separatorVN")]
    pub separator_vn: String,

    #[serde(rename = "decimalNameVN")]
    pub decimal_name_vn: String,

    pub decimal_conversion_rate: Option<i64>,
}
