use pdf_core::utils::get_formatter_context;
use serde_json::{json, Value};

/// Config thật vaOne gửi sang, có nhiều trường tiền tệ null.
fn vaone_config() -> Value {
    json!({
        "continuousPageNumbering": false,
        "currency": {
            "code": "VND",
            "currencyNameEN": null,
            "currencyNameVN": "",
            "decimalConversionRate": null,
            "decimalNameEN": null,
            "decimalNameVN": null,
            "separatorEN": null,
            "separatorVN": null
        },
        "decimal": {
            "decimalSeparator": ".",
            "displayZero": "",
            "exchangeRateDecimalPlaces": 2,
            "foreignCurrencyDecimalPlaces": 2,
            "foreignUnitPriceDecimalPlaces": 2,
            "localCurrencyDecimalPlaces": 0,
            "localUnitPriceDecimalPlaces": 2,
            "quantityDecimalPlaces": 2,
            "ratioDecimalPlaces": 0,
            "thousandSeparator": " "
        },
        "lang": "vi",
        "now": "2026-12-29",
        "textDemo": "VACOM"
    })
}

#[test]
fn null_currency_fields_use_defaults_and_keep_the_rest() {
    let ctx = get_formatter_context(&json!({ "config": vaone_config() }));

    assert_eq!(ctx.currency.currency_name_vn, "đồng");
    assert_eq!(ctx.currency.currency_name_en, "dong");
    assert_eq!(ctx.currency.separator_vn, "và");
    assert_eq!(ctx.currency.separator_en, "and");
    assert_eq!(ctx.currency.decimal_name_vn, "xu");
    assert_eq!(ctx.currency.decimal_name_en, "xu");
    assert_eq!(ctx.currency.decimal_conversion_rate, Some(100));

    assert!(!ctx.continuous_page_numbering);
    assert_eq!(ctx.text_demo.as_deref(), Some("VACOM"));
    assert_eq!(ctx.decimal.thousand_separator, " ");
    assert_eq!(ctx.decimal.decimal_separator, ".");
    assert_eq!(ctx.decimal.local_unit_price_decimal_places, 2);
    assert_eq!(ctx.decimal.ratio_decimal_places, 0);
}

#[test]
fn null_or_missing_sections_use_defaults() {
    let mut config = vaone_config();
    config["currency"] = Value::Null;
    config["lang"] = Value::Null;
    config["decimal"]["quantityDecimalPlaces"] = Value::Null;
    config["decimal"].as_object_mut().unwrap().remove("displayZero");
    let ctx = get_formatter_context(&json!({ "config": config }));

    assert_eq!(ctx.currency.code, "VND");
    assert_eq!(ctx.lang, "vi");
    assert_eq!(ctx.decimal.quantity_decimal_places, 2);
    assert_eq!(ctx.decimal.thousand_separator, " ");
}

#[test]
fn foreign_currency_without_a_name_is_not_called_dong() {
    let mut config = vaone_config();
    config["currency"]["code"] = json!("USD");
    let ctx = get_formatter_context(&json!({ "config": config }));
    assert_eq!(ctx.currency.currency_name_vn, "USD");
    assert_eq!(ctx.currency.currency_name_en, "USD");

    config["currency"]["currencyNameVN"] = json!("đô la Mỹ");
    let ctx = get_formatter_context(&json!({ "config": config }));
    assert_eq!(ctx.currency.currency_name_vn, "đô la Mỹ");
}
